/* Direction detection and per-block bidi handling (parity with v2). */

(function () {
  "use strict";

  const RTL_RE = /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/g;
  const RTL_CHAR_SINGLE_RE = /[\u0591-\u07FF\uFB1D-\uFDFD\uFE70-\uFEFC]/;
  const RTL_CHAR_GLOBAL_RE = /[\u0591-\u07FF\uFB1D-\uFDFD\uFE70-\uFEFC]/g;
  const LTR_CHAR_SINGLE_RE = /[A-Za-z\u00C0-\u024F]/;
  const LTR_CHAR_GLOBAL_RE = /[A-Za-z\u00C0-\u024F]/g;
  const RTL_WORD_RE = /[\u0591-\u07FF\uFB1D-\uFDFD\uFE70-\uFEFC\u200C]+/g;

  /* Document level: share of RTL letters decides the overall direction. */
  function detectDir(text) {
    const sample = String(text || "").replace(/```[\s\S]*?```/g, "").slice(0, 4000);
    const rtl = (sample.match(RTL_RE) || []).length;
    const letters = (sample.match(/\p{L}/gu) || []).length;
    if (!letters) return "ltr";
    return rtl / letters > 0.25 ? "rtl" : "ltr";
  }

  /* Block level: first strong character wins, then a ratio test. */
  function detectBlockDirection(text) {
    if (!text) return null;
    const trimmed = String(text).trim();
    if (!trimmed) return null;

    let firstStrong = null;
    for (const ch of trimmed) {
      if (RTL_CHAR_SINGLE_RE.test(ch)) {
        firstStrong = "rtl";
        break;
      }
      if (LTR_CHAR_SINGLE_RE.test(ch)) {
        firstStrong = "ltr";
        break;
      }
    }

    const rtlCount = (trimmed.match(RTL_CHAR_GLOBAL_RE) || []).length;
    const ltrCount = (trimmed.match(LTR_CHAR_GLOBAL_RE) || []).length;
    if (rtlCount === 0 && ltrCount === 0) return null;
    if (rtlCount === 0) return "ltr";
    if (ltrCount === 0) return "rtl";
    if (firstStrong === "rtl") return "rtl";

    const rtlRatio = rtlCount / (rtlCount + ltrCount);
    const rtlWords = (trimmed.match(RTL_WORD_RE) || []).length;
    if ((rtlWords >= 3 && rtlRatio >= 0.25) || rtlRatio >= 0.7) {
      return "rtl";
    }
    return "ltr";
  }

  /* An author-written dir/style must never be overridden. */
  function isAuthorManagedDir(el, boundary) {
    let cur = el;
    while (cur && cur !== boundary) {
      if (cur.nodeType === 1) {
        if (cur.hasAttribute("dir")) return true;
        const st = cur.style;
        if (st && (st.direction || st.textAlign)) return true;
      }
      cur = cur.parentElement;
    }
    return false;
  }

  function applySmartDirection(root) {
    const body = root.querySelector(".markdown-body");
    if (!body) return;

    body.querySelectorAll("h1, h2, h3, h4, h5, h6, p, li, blockquote, dt, dd").forEach(function (el) {
      if (el.closest("pre, code, svg, .mermaid-block")) return;
      if (isAuthorManagedDir(el, body)) return;
      const dir = detectBlockDirection(el.textContent);
      if (dir) el.setAttribute("dir", dir);
    });

    body.querySelectorAll("ul, ol").forEach(function (listEl) {
      if (listEl.closest("pre, code, svg, .mermaid-block")) return;
      if (isAuthorManagedDir(listEl, body)) return;
      const directItems = Array.from(listEl.children).filter(function (c) {
        return c.tagName === "LI";
      });
      if (directItems.length === 0) return;
      const dirs = directItems.map(function (li) { return li.getAttribute("dir"); }).filter(Boolean);
      if (dirs.length === directItems.length && dirs.every(function (d) { return d === dirs[0]; })) {
        listEl.setAttribute("dir", dirs[0]);
      }
    });

    body.querySelectorAll("td, th").forEach(function (cell) {
      if (cell.closest("pre, code, svg, .mermaid-block")) return;
      if (isAuthorManagedDir(cell, body)) return;
      const dir = detectBlockDirection(cell.textContent);
      if (dir) cell.setAttribute("dir", dir);
    });
  }

  window.MVDirection = {
    detectDir: detectDir,
    detectBlockDirection: detectBlockDirection,
    applySmartDirection: applySmartDirection
  };
})();
