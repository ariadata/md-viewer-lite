/* Find in page with CSS Custom Highlight API (parity with v2). */

(function () {
  "use strict";

  const findBar = document.getElementById("findBar");
  const findInput = document.getElementById("findInput");
  const findCount = document.getElementById("findCount");
  const findPrevBtn = document.getElementById("findPrev");
  const findNextBtn = document.getElementById("findNext");
  const findCloseBtn = document.getElementById("findClose");

  let findOpen = false;
  let findDebounce = null;
  let ranges = [];
  let activeIdx = -1;
  let currentQuery = "";

  function clearHighlights() {
    ranges = [];
    activeIdx = -1;
    currentQuery = "";
    if (window.CSS && CSS.highlights) {
      CSS.highlights.delete("search-results");
      CSS.highlights.delete("search-active");
    }
  }

  function search(text, options) {
    const forward = !options || options.forward !== false;
    const findNext = !!(options && options.findNext);

    if (!text || !text.trim()) {
      clearHighlights();
      return { matches: 0, activeMatchOrdinal: 0 };
    }
    const query = text.trim();
    const previewEl = document.getElementById("preview");
    if (!previewEl) return { matches: 0, activeMatchOrdinal: 0 };

    if (
      query.toLowerCase() !== currentQuery.toLowerCase() ||
      ranges.length === 0 ||
      !findNext
    ) {
      clearHighlights();
      currentQuery = query;
      const collected = [];
      const walker = document.createTreeWalker(previewEl, NodeFilter.SHOW_TEXT, {
        acceptNode: function (node) {
          if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
          const parent = node.parentElement;
          if (parent && (parent.tagName === "SCRIPT" || parent.tagName === "STYLE")) {
            return NodeFilter.FILTER_REJECT;
          }
          return NodeFilter.FILTER_ACCEPT;
        }
      });
      const lower = query.toLowerCase();
      let node;
      while ((node = walker.nextNode())) {
        const value = node.nodeValue.toLowerCase();
        let pos = 0;
        while ((pos = value.indexOf(lower, pos)) !== -1) {
          try {
            const range = new Range();
            range.setStart(node, pos);
            range.setEnd(node, pos + query.length);
            collected.push(range);
          } catch (err) {
            /* node mutated mid-walk: skip */
          }
          pos += query.length;
        }
      }
      ranges = collected;
      activeIdx = collected.length > 0 ? 0 : -1;
    } else if (ranges.length > 0) {
      activeIdx = forward
        ? (activeIdx + 1) % ranges.length
        : (activeIdx - 1 + ranges.length) % ranges.length;
    }

    const total = ranges.length;
    const current = total > 0 && activeIdx >= 0 ? activeIdx + 1 : 0;

    if (total > 0 && activeIdx >= 0) {
      const activeRange = ranges[activeIdx];
      if (window.CSS && CSS.highlights) {
        CSS.highlights.set("search-results", new Highlight(...ranges));
        CSS.highlights.set("search-active", new Highlight(activeRange));
      }
      const container = activeRange.startContainer.parentElement;
      if (container && container.scrollIntoView) {
        container.scrollIntoView({ block: "center", behavior: "smooth" });
      }
    } else if (window.CSS && CSS.highlights) {
      CSS.highlights.delete("search-results");
      CSS.highlights.delete("search-active");
    }
    return { matches: total, activeMatchOrdinal: current };
  }

  function updateCount(result) {
    if (!result || !findInput.value.trim()) {
      findCount.textContent = "";
      findCount.classList.remove("none");
      return;
    }
    if (!result.matches) {
      findCount.textContent = "No results";
      findCount.classList.add("none");
      return;
    }
    findCount.textContent = result.activeMatchOrdinal + " / " + result.matches;
    findCount.classList.remove("none");
  }

  function run(options) {
    updateCount(search(findInput.value, options || {}));
  }

  function open() {
    findBar.classList.add("open");
    findOpen = true;
    const selection = window.getSelection && window.getSelection();
    const selected = selection && String(selection).trim();
    if (selected && selected.length < 200 && !selected.includes("\n")) {
      findInput.value = selected;
    }
    setTimeout(function () {
      findInput.focus();
      findInput.select();
    }, 20);
    if (findInput.value.trim()) {
      run({ forward: true, findNext: false });
    } else {
      updateCount(null);
    }
  }

  function close() {
    findBar.classList.remove("open");
    findOpen = false;
    findCount.textContent = "";
    findCount.classList.remove("none");
    clearHighlights();
    if (window.MVEditor && window.MVEditor.isVisible()) {
      window.MVEditor.source.focus();
    }
  }

  function schedule() {
    clearTimeout(findDebounce);
    findDebounce = setTimeout(function () {
      run({ forward: true, findNext: false });
    }, 50);
  }

  findInput.addEventListener("input", schedule);
  findNextBtn.addEventListener("click", function () {
    run({ forward: true, findNext: true });
    findInput.focus();
  });
  findPrevBtn.addEventListener("click", function () {
    run({ forward: false, findNext: true });
    findInput.focus();
  });
  findCloseBtn.addEventListener("click", close);
  findInput.addEventListener("keydown", function (event) {
    if (event.key === "Enter") {
      event.preventDefault();
      run({ forward: !event.shiftKey, findNext: true });
    } else if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
  });

  window.MVFind = {
    open: open,
    close: close,
    isOpen: function () { return findOpen; },
    next: function (forward) { run({ forward: forward !== false, findNext: true }); },
    refresh: function () {
      if (findOpen && findInput.value.trim()) schedule();
    }
  };
})();
