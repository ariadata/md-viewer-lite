/* Application controller: tabs, open/save, reload, watch, shortcuts. */

(function () {
  "use strict";

  const MV = window.MV;
  const Tabs = window.MVTabs;
  const Editor = window.MVEditor;
  const Preview = window.MVPreview;
  const Find = window.MVFind;
  const Toc = window.MVToc;

  const layout = document.getElementById("layout");
  const noticeBar = document.getElementById("noticeBar");
  const noticeText = document.getElementById("noticeText");

  let currentPath = null;
  let documentDisplayName = "Untitled";
  let savedContent = "";
  let dirty = false;
  let currentDirMode = "auto";
  let windowMode = "tabs";
  let pageWidth = "standard";
  let isReloading = false;
  let previewToken = 0;
  let previewTimer = null;
  let previewPainted = Promise.resolve();

  function currentTab() {
    return Tabs.active();
  }

  function currentPathValue() {
    return currentPath;
  }

  function fileNameOf(path, fallback) {
    if (!path) return fallback || "Untitled";
    return path.split(/[/\\]/).pop() || fallback || "Untitled";
  }

  function updateTitle() {
    const name = currentPath ? fileNameOf(currentPath) : documentDisplayName || "Untitled";
    const title = (dirty ? "• " : "") + (name ? name + " — " : "") + "MD Viewer Lite";
    document.title = title;
    MV.setWindowTitle(title).catch(function () {});
  }

  function renderTabs() {
    Tabs.render(tabHandlers);
  }

  function captureActiveState() {
    const tab = currentTab();
    if (!tab) return;
    tab.content = Editor.value();
    tab.savedContent = savedContent;
    tab.dirty = dirty;
    tab.path = currentPath;
    tab.name = documentDisplayName;
    tab.dirMode = currentDirMode;
    tab.sourceScroll = Editor.scrollTop();
    const pane = document.querySelector(".pane.preview");
    tab.previewScroll = pane ? pane.scrollTop : 0;
    tab.showSource = Editor.isVisible();
  }

  function setDirty(next) {
    dirty = !!next;
    const tab = currentTab();
    if (tab) {
      tab.dirty = dirty;
      tab.content = Editor.value();
    }
    updateTitle();
    renderTabs();
  }

  function showNotice(message) {
    noticeText.textContent = message;
    noticeBar.hidden = false;
  }

  function hideNotice() {
    noticeBar.hidden = true;
  }

  function schedulePreview() {
    const token = ++previewToken;
    const run = function () {
      if (token !== previewToken) return;
      previewTimer = null;
      renderPreview();
    };
    if (typeof window.requestIdleCallback === "function") {
      window.requestIdleCallback(run, { timeout: 350 });
    } else {
      previewTimer = setTimeout(run, 60);
    }
  }

  function cancelPreview() {
    previewToken += 1;
    if (previewTimer !== null) {
      clearTimeout(previewTimer);
      previewTimer = null;
    }
  }

  function renderPreview() {
    previewPainted = new Promise(function (resolve) {
      let settled = false;
      const done = function () {
        if (settled) return;
        settled = true;
        resolve();
      };
      Preview.render({
        source: Editor.value(),
        docPath: currentPath,
        dirMode: currentDirMode,
        onPainted: done,
        onRendered: function () {
          Find.refresh();
          done();
        }
      }).catch(function (err) {
        console.warn("preview:", err);
        done();
      });
    });
    return previewPainted;
  }

  function renderAll() {
    Editor.highlight();
    renderPreview();
  }

  function applyTabToUi(tab) {
    currentPath = tab.path;
    documentDisplayName = tab.name;
    savedContent = tab.savedContent;
    dirty = tab.dirty;
    currentDirMode = tab.dirMode || "auto";
    Editor.setValue(tab.content);
    Editor.show(!!tab.showSource);
    cancelPreview();
    renderAll();
    updateTitle();
    renderTabs();
    requestAnimationFrame(function () {
      Editor.setScrollTop(tab.sourceScroll || 0);
      const pane = document.querySelector(".pane.preview");
      if (pane) pane.scrollTop = tab.previewScroll || 0;
    });
    MV.notifyDirection(currentDirMode).catch(function () {});
    if (tab.externalChange && tab.dirty) {
      showNotice(tab.name + " changed on disk. Reload or keep your edits.");
    } else {
      hideNotice();
    }
  }

  function activateTab(tabId, options) {
    const reload = options && options.reload;
    const target = Tabs.byId(tabId);
    if (!target) return;

    if (Tabs.activeId() !== null && Tabs.activeId() !== tabId) {
      captureActiveState();
    } else if (!reload && Tabs.activeId() === tabId) {
      renderTabs();
      return;
    }
    Tabs.setActiveId(target.id);
    applyTabToUi(target);
  }

  function createTab(options, makeActive) {
    const tab = Tabs.create(
      Object.assign({ showSource: Editor.isVisible() }, options || {}),
      { activate: function (id) { activateTab(id); } }
    );
    if (makeActive !== false || Tabs.activeId() === null) {
      activateTab(tab.id, { reload: true });
    } else {
      renderTabs();
    }
    return tab;
  }

  async function ensureCanDiscard(message) {
    if (!dirty) return true;
    try {
      return await MV.confirmDiscard(message || "You have unsaved changes. Discard them?");
    } catch (err) {
      return window.confirm(message || "You have unsaved changes. Discard them?");
    }
  }

  async function closeTab(tabId) {
    const tab = Tabs.byId(tabId);
    if (!tab) return;
    if (tab.dirty) {
      if (Tabs.activeId() !== tabId) activateTab(tabId);
      const ok = await ensureCanDiscard(
        "You have unsaved changes in " + tab.name + ". Discard them?"
      );
      if (!ok) return;
    }
    if (tab.path) MV.unwatchFile(tab.path).catch(function () {});
    const result = Tabs.remove(tabId);
    if (!result) return;
    if (Tabs.all().length === 0) {
      createTab({ path: null, name: "Untitled", content: "" }, true);
      return;
    }
    if (Tabs.activeId() === tabId) {
      const nextIndex = Math.min(result.index, Tabs.all().length - 1);
      activateTab(Tabs.all()[nextIndex].id, { reload: true });
    } else {
      renderTabs();
    }
  }

  async function closeOtherTabs(tabId) {
    const others = Tabs.all().filter(function (t) { return t.id !== tabId; });
    for (const tab of others) {
      if (tab.dirty) {
        activateTab(tab.id);
        const ok = await ensureCanDiscard(
          "You have unsaved changes in " + tab.name + ". Discard them?"
        );
        if (!ok) return;
      }
    }
    others.forEach(function (tab) {
      if (tab.path) MV.unwatchFile(tab.path).catch(function () {});
    });
    Tabs.replaceAll(Tabs.all().filter(function (t) { return t.id === tabId; }));
    activateTab(tabId, { reload: true });
  }

  async function moveTabToNewWindow(tabId) {
    const tab = Tabs.byId(tabId);
    if (!tab) return;
    if (tab.dirty && !tab.path) {
      const ok = await ensureCanDiscard(
        "You have unsaved changes in " + tab.name + ". Move to new window anyway?"
      );
      if (!ok) return;
    }
    try {
      await MV.newWindow(tab.path || "");
    } catch (err) {
      console.error("New window failed:", err);
      return;
    }
    await closeTab(tab.id);
  }

  const tabHandlers = {
    activate: function (id) { activateTab(id); },
    close: function (id) { closeTab(id); },
    closeOthers: function (id) { closeOtherTabs(id); },
    moveToNewWindow: function (id) { moveTabToNewWindow(id); }
  };

  function applyDocument(doc, options) {
    const path = doc.path || null;
    const name = doc.name || fileNameOf(path);
    const content = doc.content || "";
    const showSource = !!(options && options.showSource);

    if (Tabs.all().length === 0) {
      createTab({ path: path, name: name, content: content, showSource: showSource }, true);
      afterOpen(path);
      return;
    }

    const current = currentTab();
    const pristine =
      current && !current.path && !current.dirty && (!current.content || !current.content.trim());
    if (pristine) {
      current.path = path;
      current.name = name;
      current.content = content;
      current.savedContent = content;
      current.dirty = false;
      current.dirMode = "auto";
      current.showSource = showSource;
      current.externalChange = false;
      activateTab(current.id, { reload: true });
      afterOpen(path);
      return;
    }

    if (path) {
      const existing = Tabs.findByPath(path);
      if (existing) {
        existing.content = content;
        existing.savedContent = content;
        existing.dirty = false;
        existing.externalChange = false;
        activateTab(existing.id, { reload: true });
        afterOpen(path);
        return;
      }
    }

    if (windowMode === "windows" && current) {
      current.path = path;
      current.name = name;
      current.content = content;
      current.savedContent = content;
      current.dirty = false;
      current.dirMode = "auto";
      current.showSource = showSource;
      current.externalChange = false;
      activateTab(current.id, { reload: true });
      afterOpen(path);
      return;
    }

    createTab({ path: path, name: name, content: content, showSource: showSource }, true);
    afterOpen(path);
  }

  function afterOpen(path) {
    if (path) {
      MV.setDocPath(path).catch(function () {});
      MV.refreshMenus().catch(function () {});
    }
  }

  async function newFile() {
    if (windowMode === "windows") {
      MV.newWindow("").catch(function () {});
      return;
    }
    createTab({ path: null, name: "Untitled", content: "" }, true);
  }

  async function openViaDialog() {
    try {
      const payload = await MV.openFileDialog();
      if (payload) applyDocument(payload);
    } catch (err) {
      console.error("open dialog failed:", err);
    }
  }

  async function save() {
    const content = Editor.value();
    if (currentPath) {
      try {
        const result = await MV.saveFile(currentPath, content);
        if (!result || !result.ok) {
          await MV.infoDialog("Save failed", (result && result.error) || "Save failed");
          return;
        }
        savedContent = content;
        setDirty(false);
        const tab = currentTab();
        if (tab) {
          tab.savedContent = content;
          tab.content = content;
          tab.externalChange = false;
        }
        hideNotice();
      } catch (err) {
        await MV.infoDialog("Save failed", String(err));
      }
      return;
    }
    await saveAs();
  }

  async function saveAs() {
    const suggested = currentPath
      ? fileNameOf(currentPath)
      : documentDisplayName || "untitled.md";
    try {
      const result = await MV.saveFileDialog(Editor.value(), suggested);
      if (!result || result.canceled) return;
      if (!result.ok) {
        await MV.infoDialog("Save failed", result.error || "Save failed");
        return;
      }
      currentPath = result.path;
      documentDisplayName = result.name;
      savedContent = Editor.value();
      setDirty(false);
      const tab = currentTab();
      if (tab) {
        tab.path = result.path;
        tab.name = result.name;
        tab.savedContent = Editor.value();
        tab.content = Editor.value();
        tab.externalChange = false;
      }
      renderTabs();
      updateTitle();
      hideNotice();
      afterOpen(result.path);
    } catch (err) {
      await MV.infoDialog("Save failed", String(err));
    }
  }

  async function reloadFile(options) {
    if (isReloading) return;
    isReloading = true;
    try {
      if (!currentPath) {
        renderAll();
        return;
      }
      const force = options && options.force;
      if (dirty && !force) {
        const ok = await ensureCanDiscard();
        if (!ok) return;
      }
      const payload = await MV.readFile(currentPath);
      if (!payload || payload.content === undefined) return;
      const pane = document.querySelector(".pane.preview");
      const prevPreview = pane ? pane.scrollTop : 0;
      const prevSource = Editor.scrollTop();
      const tab = currentTab();
      if (tab) {
        tab.content = payload.content;
        tab.savedContent = payload.content;
        tab.dirty = false;
        tab.externalChange = false;
      }
      savedContent = payload.content;
      Editor.setValue(payload.content);
      dirty = false;
      renderAll();
      updateTitle();
      renderTabs();
      hideNotice();
      if (pane) pane.scrollTop = prevPreview;
      Editor.setScrollTop(prevSource);
    } catch (err) {
      console.error("Reload error:", err);
    } finally {
      setTimeout(function () { isReloading = false; }, 200);
    }
  }

  async function openResolvedDocument(path, anchor) {
    if (windowMode === "windows") {
      MV.newWindow(path).catch(function () {});
      return;
    }
    const existing = Tabs.findByPath(path);
    if (existing) {
      activateTab(existing.id);
      if (anchor) setTimeout(function () { Preview.scrollToAnchor(anchor); }, 120);
      return;
    }
    try {
      const payload = await MV.readFile(path);
      if (payload && payload.content !== undefined) {
        applyDocument(payload);
        if (anchor) setTimeout(function () { Preview.scrollToAnchor(anchor); }, 150);
      }
    } catch (err) {
      await MV.infoDialog("Open failed", String(err));
    }
  }

  function selectAllInContext() {
    if (
      document.activeElement === Editor.source ||
      (Editor.isVisible() && document.getElementById("codeEditor").contains(document.activeElement))
    ) {
      Editor.source.focus();
      Editor.source.select();
      return;
    }
    const body = Preview.element.querySelector(".markdown-body");
    if (!body) return;
    const range = document.createRange();
    range.selectNodeContents(body);
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
  }

  function setDirectionMode(mode) {
    currentDirMode = mode || "auto";
    const tab = currentTab();
    if (tab) tab.dirMode = currentDirMode;
    renderPreview();
    MV.notifyDirection(currentDirMode).catch(function () {});
  }

  function setWindowMode(mode) {
    windowMode = mode === "windows" ? "windows" : "tabs";
    document.body.classList.toggle("mode-windows", windowMode === "windows");
  }

  function setPageWidth(width) {
    if (width !== "wide" && width !== "full") width = "standard";
    pageWidth = width;
    document.body.dataset.pageWidth = width;
  }

  function handleExternalChanges(events) {
    if (!Array.isArray(events)) return;
    events.forEach(function (event) {
      if (!event || !event.path) return;
      const tab = Tabs.findByPath(event.path);
      if (!tab) return;
      if (tab.dirty || (Tabs.activeId() === tab.id && dirty)) {
        tab.externalChange = true;
        if (Tabs.activeId() === tab.id) {
          showNotice(tab.name + " changed on disk. Reload or keep your edits.");
        }
        renderTabs();
        return;
      }
      if (Tabs.activeId() === tab.id) {
        reloadFile({ force: true });
      } else {
        MV.readFile(tab.path)
          .then(function (payload) {
            if (!payload) return;
            tab.content = payload.content;
            tab.savedContent = payload.content;
            tab.dirty = false;
            tab.externalChange = false;
          })
          .catch(function () {});
      }
    });
  }

  async function handleDroppedPath(path) {
    try {
      const payload = await MV.allowDroppedFile(path);
      if (payload) applyDocument(payload);
    } catch (err) {
      await MV.infoDialog("Drop failed", String(err));
    }
  }

  /* HTML5 drop fallback when the native path is unavailable. */
  ["dragenter", "dragover"].forEach(function (name) {
    window.addEventListener(name, function (event) {
      event.preventDefault();
      document.body.classList.add("dragging");
    });
  });
  ["dragleave", "drop"].forEach(function (name) {
    window.addEventListener(name, function (event) {
      event.preventDefault();
      if (name === "dragleave" && event.relatedTarget) return;
      document.body.classList.remove("dragging");
    });
  });
  window.addEventListener("drop", async function (event) {
    event.preventDefault();
    document.body.classList.remove("dragging");
    // Native Tauri drop is preferred; this is the untitled fallback.
    if (MV.isTauri && window.__TAURI__ && window.__TAURI__.webview) return;
    const file = event.dataTransfer && event.dataTransfer.files && event.dataTransfer.files[0];
    if (!file) return;
    const text = await file.text();
    const filePath = file.path && typeof file.path === "string" ? file.path : null;
    if (filePath) {
      await handleDroppedPath(filePath);
      return;
    }
    applyDocument({ path: null, name: file.name, content: text });
    setDirty(true);
    documentDisplayName = file.name;
    const tab = currentTab();
    if (tab) tab.name = file.name;
    renderTabs();
    updateTitle();
  });

  Editor.source.addEventListener("input", function () {
    setDirty(Editor.value() !== savedContent);
    Editor.highlight();
    schedulePreview();
  });

  const newTabBtn = document.getElementById("newTabBtn");
  if (newTabBtn) newTabBtn.addEventListener("click", function () { newFile(); });

  document.getElementById("noticeReload").addEventListener("click", function () {
    reloadFile({ force: true });
  });
  document.getElementById("noticeDismiss").addEventListener("click", function () {
    const tab = currentTab();
    if (tab) tab.externalChange = false;
    hideNotice();
  });

  window.addEventListener("keydown", function (event) {
    const key = event.key.toLowerCase();
    const mod = event.ctrlKey || event.metaKey;

    if (mod && key === "t") { event.preventDefault(); newFile(); return; }
    if (mod && key === "w") { event.preventDefault(); closeTab(Tabs.activeId()); return; }
    if (mod && key === "tab") {
      event.preventDefault();
      const tabs = Tabs.all();
      if (tabs.length > 1) {
        const cur = tabs.findIndex(function (t) { return t.id === Tabs.activeId(); });
        const next = event.shiftKey
          ? (cur - 1 + tabs.length) % tabs.length
          : (cur + 1) % tabs.length;
        activateTab(tabs[next].id);
      }
      return;
    }
    if ((mod && key === "r") || event.key === "F5") {
      event.preventDefault();
      reloadFile();
      return;
    }
    if (mod && key === "f") { event.preventDefault(); Find.open(); return; }
    if (event.key === "F3") {
      event.preventDefault();
      if (!Find.isOpen()) Find.open();
      else Find.next(!event.shiftKey);
      return;
    }
    if (event.key === "Escape" && Find.isOpen()) {
      event.preventDefault();
      Find.close();
      return;
    }
    if (mod && key === "a") { event.preventDefault(); selectAllInContext(); return; }
    if (mod && key === "s") {
      event.preventDefault();
      if (event.shiftKey) saveAs();
      else save();
      return;
    }
    if (mod && key === "p") { event.preventDefault(); window.print(); return; }
    if (mod && key === "n" && !event.shiftKey) { event.preventDefault(); newFile(); return; }
    if (mod && key === "o" && !event.shiftKey) { event.preventDefault(); openViaDialog(); return; }
    if (mod && key === "e") { event.preventDefault(); Editor.toggle(); return; }
  });

  MV.listen("file-opened", function (payload) {
    if (payload) applyDocument(payload);
  });
  MV.listen("edit-command", function (command) {
    if (command === "select-all") selectAllInContext();
    else if (command === "new-tab" || command === "new-file") newFile();
    else if (command === "close-tab") closeTab(Tabs.activeId());
    else if (command === "save") save();
    else if (command === "save-as") saveAs();
    else if (command === "find") Find.open();
    else if (command === "find-next") {
      if (!Find.isOpen()) Find.open();
      else Find.next(true);
    } else if (command === "find-prev") {
      if (!Find.isOpen()) Find.open();
      else Find.next(false);
    } else if (command === "toggle-source") Editor.toggle();
    else if (command === "print") window.print();
    else if (command === "refresh") reloadFile();
    else if (command === "dir-auto") setDirectionMode("auto");
    else if (command === "dir-rtl") setDirectionMode("rtl");
    else if (command === "dir-ltr") setDirectionMode("ltr");
  });
  MV.listen("window-mode-changed", setWindowMode);
  MV.listen("page-width-changed", setPageWidth);
  MV.listen("toc-visibility-changed", function (show) {
    Toc.setVisible(!!show);
  });
  MV.listen("file-external-change", handleExternalChanges);

  MV.onNativeDrop(handleDroppedPath);
  Tabs.bindContextActions(tabHandlers);

  async function boot() {
    setPageWidth("standard");
    createTab({ path: null, name: "Untitled", content: "" }, true);
    try {
      const settings = await MV.getSettings();
      if (settings) {
        if (settings.windowMode) setWindowMode(settings.windowMode);
        if (settings.pageWidth) setPageWidth(settings.pageWidth);
        Toc.setVisible(!!settings.showToc);
      }
      const initial = await MV.getInitialFile();
      if (initial && initial.content !== undefined) applyDocument(initial);
      // Wait for the first preview so a CLI file is on screen before the
      // window is revealed. requestAnimationFrame is skipped: a hidden
      // WebView may not fire it.
      await previewPainted;
    } catch (err) {
      console.warn("boot:", err);
    }
    try {
      await MV.showMainWindow();
    } catch (err) {
      console.warn("show:", err);
    }
  }

  window.MVApp = {
    currentPath: currentPathValue,
    openResolvedDocument: openResolvedDocument,
    applyDocument: applyDocument
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
