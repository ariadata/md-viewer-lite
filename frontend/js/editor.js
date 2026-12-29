/* Source editor with the Markdown highlight overlay (parity with v2). */

(function () {
  "use strict";

  const MV = window.MV;
  const source = document.getElementById("source");
  const sourceHighlight = document.getElementById("sourceHighlight");
  const codeEditor = document.getElementById("codeEditor");
  const layout = document.getElementById("layout");

  let highlightWanted = false;

  function syncEditorSize() {
    source.style.height = "auto";
    const parent = codeEditor.parentElement;
    const h = Math.max(parent ? parent.clientHeight : 0, source.scrollHeight);
    source.style.height = h + "px";
    if (sourceHighlight.parentElement) {
      sourceHighlight.parentElement.style.height = source.style.height;
    }
  }

  /* The textarea glyphs are transparent, so the overlay must always be
   * painted. Before highlight.js is loaded the overlay shows plain text,
   * which keeps first paint fast. */
  function highlightSource() {
    const value = source.value;
    const forHighlight = value.endsWith("\n") ? value + " " : value || " ";
    if (window.hljs) {
      try {
        sourceHighlight.innerHTML = window.hljs.highlight(forHighlight, {
          language: "markdown",
          ignoreIllegals: true
        }).value;
      } catch (err) {
        sourceHighlight.textContent = forHighlight;
      }
    } else {
      sourceHighlight.textContent = forHighlight;
      if (!highlightWanted && layout.classList.contains("split")) {
        highlightWanted = true;
        MV.ensureHighlight()
          .then(function () { highlightSource(); })
          .catch(function () {});
      }
    }
    syncEditorSize();
  }

  function isVisible() {
    return layout.classList.contains("split");
  }

  function show(showFlag) {
    layout.classList.toggle("split", !!showFlag);
    if (showFlag) {
      requestAnimationFrame(function () {
        highlightSource();
        source.focus();
      });
    }
  }

  function toggle() {
    show(!isVisible());
    return isVisible();
  }

  window.addEventListener("resize", syncEditorSize);

  window.MVEditor = {
    source: source,
    highlight: highlightSource,
    syncSize: syncEditorSize,
    show: show,
    toggle: toggle,
    isVisible: isVisible,
    value: function () { return source.value; },
    setValue: function (text) { source.value = text || ""; },
    scrollTop: function () { return source.scrollTop; },
    setScrollTop: function (value) { source.scrollTop = value || 0; }
  };
})();
