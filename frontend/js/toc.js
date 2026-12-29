/* Table of contents panel. Hidden unless View > Table of Contents is on. */

(function () {
  "use strict";

  const panel = document.getElementById("tocPanel");
  const list = document.getElementById("tocList");
  let visible = false;
  let activeId = null;
  let observer = null;

  function setVisible(next) {
    visible = !!next;
    panel.hidden = !visible;
    if (visible) rebuild(document.getElementById("preview"));
  }

  function isVisible() {
    return visible;
  }

  function scrollToHeading(id) {
    const preview = document.getElementById("preview");
    if (!preview || !id) return;
    let target = null;
    try {
      target = preview.querySelector('[id="' + CSS.escape(id) + '"]');
    } catch (err) {
      target = document.getElementById(id);
    }
    if (!target) return;
    target.scrollIntoView({ behavior: "smooth", block: "start" });
    markActive(id);
  }

  function markActive(id) {
    activeId = id;
    list.querySelectorAll(".toc-item").forEach(function (item) {
      item.classList.toggle("active", item.dataset.id === id);
    });
  }

  function rebuild(preview) {
    if (!visible) return;
    list.innerHTML = "";
    if (!preview) return;

    const headings = Array.from(
      preview.querySelectorAll(".markdown-body h1, .markdown-body h2, .markdown-body h3, .markdown-body h4, .markdown-body h5, .markdown-body h6")
    );
    if (headings.length === 0) {
      const empty = document.createElement("div");
      empty.className = "toc-empty";
      empty.textContent = "No headings";
      list.appendChild(empty);
      return;
    }

    const dir = preview.dataset.dir === "rtl" || preview.style.direction === "rtl" ? "rtl" : "ltr";
    list.setAttribute("dir", dir);
    panel.setAttribute("dir", dir);

    headings.forEach(function (heading, index) {
      if (!heading.id) heading.id = "heading-" + index;
      const item = document.createElement("button");
      item.type = "button";
      item.className = "toc-item";
      item.dataset.level = heading.tagName.slice(1);
      item.dataset.id = heading.id;
      item.textContent = heading.textContent.trim() || heading.id;
      item.title = item.textContent;
      item.addEventListener("click", function () {
        scrollToHeading(heading.id);
      });
      list.appendChild(item);
    });

    if (observer) observer.disconnect();
    if (typeof IntersectionObserver === "function") {
      const pane = document.querySelector(".pane.preview");
      observer = new IntersectionObserver(
        function (entries) {
          const visibleEntry = entries
            .filter(function (e) { return e.isIntersecting; })
            .sort(function (a, b) { return a.boundingClientRect.top - b.boundingClientRect.top; })[0];
          if (visibleEntry && visibleEntry.target.id) markActive(visibleEntry.target.id);
        },
        { root: pane || null, rootMargin: "0px 0px -70% 0px", threshold: 0 }
      );
      headings.forEach(function (h) { observer.observe(h); });
    } else if (activeId) {
      markActive(activeId);
    }
  }

  window.MVToc = {
    setVisible: setVisible,
    isVisible: isVisible,
    rebuild: rebuild,
    scrollToHeading: scrollToHeading
  };
})();
