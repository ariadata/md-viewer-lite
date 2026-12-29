/* Bridge to the Rust backend.
 *
 * Only this file knows about Tauri. Everything else calls window.MV.* so the
 * UI code stays plain DOM code (and stays testable in a browser). */

(function () {
  "use strict";

  const T = window.__TAURI__ || null;
  const core = T && T.core ? T.core : null;
  const eventApi = T && T.event ? T.event : null;
  const webviewApi = T && T.webview ? T.webview : null;

  function invoke(cmd, args) {
    if (!core || typeof core.invoke !== "function") {
      return Promise.reject(new Error("Tauri backend unavailable"));
    }
    return core.invoke(cmd, args || {});
  }

  function listen(name, handler) {
    if (!eventApi || typeof eventApi.listen !== "function") return Promise.resolve(function () {});
    return eventApi.listen(name, function (event) {
      handler(event.payload);
    }).catch(function (err) {
      console.error("listen(" + name + ") failed:", err);
      return function () {};
    });
  }

  /* --------------------------------------------------------------------- */
  /* Lazy vendor loading                                                    */
  /* --------------------------------------------------------------------- */

  const loading = Object.create(null);

  function loadScript(src) {
    if (loading[src]) return loading[src];
    loading[src] = new Promise(function (resolve, reject) {
      const el = document.createElement("script");
      el.src = src;
      el.async = true;
      el.onload = function () { resolve(true); };
      el.onerror = function () {
        delete loading[src];
        reject(new Error("failed to load " + src));
      };
      document.head.appendChild(el);
    });
    return loading[src];
  }

  /* highlight.js is only needed for documents with fenced code or when the
   * source editor becomes visible; mermaid only for ```mermaid fences. */
  let hljsPromise = null;
  function ensureHighlight() {
    if (window.hljs) return Promise.resolve(window.hljs);
    if (!hljsPromise) {
      hljsPromise = loadScript("./vendor/hljs/highlight.min.js")
        .then(function () { return loadScript("./vendor/hljs/markdown.min.js"); })
        .then(function () {
          if (!window.hljs) throw new Error("highlight.js missing after load");
          return window.hljs;
        })
        .catch(function (err) {
          hljsPromise = null;
          throw err;
        });
    }
    return hljsPromise;
  }

  let mermaidPromise = null;
  function ensureMermaid() {
    if (window.mermaid) return Promise.resolve(window.mermaid);
    if (!mermaidPromise) {
      mermaidPromise = loadScript("./vendor/mermaid.min.js")
        .then(function () {
          if (!window.mermaid) throw new Error("mermaid missing after load");
          return window.mermaid;
        })
        .catch(function (err) {
          mermaidPromise = null;
          throw err;
        });
    }
    return mermaidPromise;
  }

  /* --------------------------------------------------------------------- */
  /* Public API                                                             */
  /* --------------------------------------------------------------------- */

  const api = {
    invoke: invoke,
    listen: listen,
    ensureHighlight: ensureHighlight,
    ensureMermaid: ensureMermaid,
    isTauri: !!core,

    /* documents */
    getInitialFile: function () { return invoke("get_initial_file"); },
    readFile: function (path) { return invoke("read_file", { path: path }); },
    allowDroppedFile: function (path) { return invoke("allow_dropped_file", { path: path }); },
    openFileDialog: function () { return invoke("open_file_dialog"); },
    saveFile: function (path, content) {
      return invoke("save_file", { path: path, content: content });
    },
    saveFileDialog: function (content, suggestedName) {
      return invoke("save_file_dialog", { content: content, suggestedName: suggestedName });
    },
    confirmDiscard: function (message) { return invoke("confirm_discard", { message: message }); },
    infoDialog: function (title, message) {
      return invoke("info_dialog", { title: title, message: message });
    },

    /* rendering */
    renderMarkdown: function (source, docPath) {
      return invoke("render_markdown", { source: source, docPath: docPath || null });
    },
    setDocPath: function (path) { return invoke("set_doc_path", { path: path }); },
    unwatchFile: function (path) { return invoke("unwatch_file", { path: path }); },

    /* links & OS */
    resolveLink: function (link, currentPath) {
      return invoke("resolve_link", { link: link, currentPath: currentPath || "" });
    },
    openExternal: function (url) { return invoke("open_external", { url: url }); },
    openSystemPath: function (path) { return invoke("open_system_path", { path: path }); },
    revealInExplorer: function (path) { return invoke("reveal_in_explorer", { path: path }); },

    /* settings */
    getSettings: function () { return invoke("get_settings"); },
    setWindowMode: function (mode) { return invoke("set_window_mode", { mode: mode }); },
    setPageWidth: function (width) { return invoke("set_page_width", { width: width }); },
    setShowToc: function (show) { return invoke("set_show_toc", { show: !!show }); },
    getRecentFiles: function () { return invoke("get_recent_files"); },
    clearRecentFiles: function () { return invoke("clear_recent_files"); },

    /* window */
    showMainWindow: function () { return invoke("show_main_window"); },
    setWindowTitle: function (title) { return invoke("set_window_title", { title: title }); },
    newWindow: function (path) { return invoke("new_window", { filePath: path || "" }); },
    toggleFullscreen: function () { return invoke("toggle_fullscreen"); },
    notifyDirection: function (dir) { return invoke("notify_dir_changed", { dir: dir }); },
    printPage: function () { return invoke("print_page"); },
    refreshMenus: function () { return invoke("refresh_menus"); },
    appVersion: function () { return invoke("app_version"); },
    quitApp: function () { return invoke("quit_app"); },
    log: function (message) { invoke("debug_log", { message: String(message) }).catch(function () {}); }
  };

  /* Native drag & drop: Tauri gives us the real path, which the HTML5
   * DataTransfer API never exposes in WebView2. */
  api.onNativeDrop = function (handler) {
    listen("native-file-drop", function (path) {
      if (path) handler(String(path));
    });
    if (!webviewApi || typeof webviewApi.getCurrentWebview !== "function") return;
    let current = null;
    try {
      current = webviewApi.getCurrentWebview();
    } catch (err) {
      return;
    }
    if (!current || typeof current.onDragDropEvent !== "function") return;

    let inside = false;
    current.onDragDropEvent(function (evt) {
      const payload = (evt && evt.payload) || {};
      if (payload.type === "enter" || payload.type === "over") {
        if (!inside) {
          inside = true;
          document.body.classList.add("dragging");
        }
      } else if (payload.type === "leave") {
        inside = false;
        document.body.classList.remove("dragging");
      } else if (payload.type === "drop") {
        inside = false;
        document.body.classList.remove("dragging");
      }
    }).catch(function (err) {
      console.warn("drag-drop listener unavailable:", err);
    });
  };

  window.MV = api;
})();
