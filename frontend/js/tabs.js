/* Tab model: create, activate, close, reorder, context menu.
 * The actual document state lives here; app.js drives rendering. */

(function () {
  "use strict";

  const tabList = document.getElementById("tabList");
  const contextMenu = document.getElementById("tabContextMenu");

  let tabs = [];
  let activeTabId = null;
  let nextTabId = 1;
  let draggedTabId = null;
  let contextTabId = null;

  function normPath(path) {
    return String(path || "").toLowerCase().replace(/\\/g, "/");
  }

  function all() {
    return tabs;
  }

  function active() {
    return tabs.find(function (t) { return t.id === activeTabId; }) || null;
  }

  function byId(id) {
    return tabs.find(function (t) { return t.id === id; }) || null;
  }

  function findByPath(path) {
    if (!path) return null;
    const norm = normPath(path);
    return tabs.find(function (t) { return t.path && normPath(t.path) === norm; }) || null;
  }

  function render(handlers) {
    if (!tabList) return;
    tabList.innerHTML = "";
    tabs.forEach(function (tab) {
      const item = document.createElement("div");
      item.className =
        "tab-item" + (tab.id === activeTabId ? " active" : "") + (tab.dirty ? " dirty" : "");
      item.title = tab.path || tab.name;
      item.draggable = true;

      item.addEventListener("dragstart", function (event) {
        draggedTabId = tab.id;
        item.classList.add("dragging-tab");
        if (event.dataTransfer) {
          event.dataTransfer.setData("text/plain", String(tab.id));
          event.dataTransfer.effectAllowed = "move";
        }
      });

      item.addEventListener("dragend", function (event) {
        item.classList.remove("dragging-tab");
        const targetId = draggedTabId;
        draggedTabId = null;
        const outside =
          event.screenX < window.screenX ||
          event.screenX > window.screenX + window.outerWidth ||
          event.screenY < window.screenY ||
          event.screenY > window.screenY + window.outerHeight;
        const inContent =
          event.clientY > 65 && event.clientX >= 0 && event.clientX <= window.innerWidth;
        if ((outside || inContent) && targetId && handlers.moveToNewWindow) {
          handlers.moveToNewWindow(targetId);
        }
      });

      item.addEventListener("dragover", function (event) {
        event.preventDefault();
        if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
      });

      item.addEventListener("drop", function (event) {
        event.preventDefault();
        if (draggedTabId && draggedTabId !== tab.id) {
          const from = tabs.findIndex(function (t) { return t.id === draggedTabId; });
          const to = tabs.findIndex(function (t) { return t.id === tab.id; });
          if (from !== -1 && to !== -1) {
            const moved = tabs.splice(from, 1)[0];
            tabs.splice(to, 0, moved);
            render(handlers);
          }
        }
      });

      item.addEventListener("contextmenu", function (event) {
        event.preventDefault();
        event.stopPropagation();
        openContextMenu(event, tab.id);
      });

      const title = document.createElement("span");
      title.className = "tab-title";
      title.textContent = tab.name;
      item.appendChild(title);

      const close = document.createElement("button");
      close.className = "tab-close";
      close.type = "button";
      close.textContent = "×";
      close.title = "Close Tab (Ctrl+W)";
      close.addEventListener("click", function (event) {
        event.stopPropagation();
        if (handlers.close) handlers.close(tab.id);
      });
      item.appendChild(close);

      item.addEventListener("click", function () {
        if (handlers.activate) handlers.activate(tab.id);
      });
      item.addEventListener("auxclick", function (event) {
        if (event.button === 1) {
          event.preventDefault();
          if (handlers.close) handlers.close(tab.id);
        }
      });

      tabList.appendChild(item);
    });
  }

  function openContextMenu(event, tabId) {
    contextTabId = tabId;
    if (!contextMenu) return;
    contextMenu.classList.add("visible");
    const menuWidth = 190;
    const menuHeight = 120;
    const x = Math.min(event.clientX, window.innerWidth - menuWidth - 8);
    const y = Math.min(event.clientY, window.innerHeight - menuHeight - 8);
    contextMenu.style.left = Math.max(8, x) + "px";
    contextMenu.style.top = Math.max(8, y) + "px";
  }

  function closeContextMenu() {
    if (contextMenu) contextMenu.classList.remove("visible");
    contextTabId = null;
  }

  window.addEventListener("click", closeContextMenu);
  window.addEventListener("blur", closeContextMenu);

  function bindContextActions(handlers) {
    const move = document.getElementById("ctxMoveNewWindow");
    const close = document.getElementById("ctxCloseTab");
    const others = document.getElementById("ctxCloseOthers");
    if (move) {
      move.addEventListener("click", function () {
        if (contextTabId !== null && handlers.moveToNewWindow) {
          handlers.moveToNewWindow(contextTabId);
        }
        closeContextMenu();
      });
    }
    if (close) {
      close.addEventListener("click", function () {
        if (contextTabId !== null && handlers.close) handlers.close(contextTabId);
        closeContextMenu();
      });
    }
    if (others) {
      others.addEventListener("click", function () {
        if (contextTabId !== null && handlers.closeOthers) handlers.closeOthers(contextTabId);
        closeContextMenu();
      });
    }
  }

  function create(options, handlers) {
    const path = options.path || null;
    if (path) {
      const existing = findByPath(path);
      if (existing) {
        if (handlers.activate) handlers.activate(existing.id);
        return existing;
      }
    }
    const tab = {
      id: nextTabId++,
      path: path,
      name: options.name || (path ? path.split(/[/\\]/).pop() : "Untitled"),
      content: options.content || "",
      savedContent: options.content || "",
      dirty: !!options.dirty,
      dirMode: options.dirMode || "auto",
      sourceScroll: 0,
      previewScroll: 0,
      showSource: !!options.showSource,
      externalChange: false
    };
    tabs.push(tab);
    return tab;
  }

  function remove(tabId) {
    const index = tabs.findIndex(function (t) { return t.id === tabId; });
    if (index === -1) return null;
    const removed = tabs.splice(index, 1)[0];
    return { removed: removed, index: index };
  }

  function setActiveId(id) {
    activeTabId = id;
  }

  function activeId() {
    return activeTabId;
  }

  function replaceAll(nextTabs) {
    tabs = nextTabs;
  }

  window.MVTabs = {
    all: all,
    active: active,
    byId: byId,
    findByPath: findByPath,
    create: create,
    remove: remove,
    render: render,
    bindContextActions: bindContextActions,
    setActiveId: setActiveId,
    activeId: activeId,
    replaceAll: replaceAll,
    normPath: normPath
  };
})();
