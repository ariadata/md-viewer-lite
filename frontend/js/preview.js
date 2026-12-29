/* Preview rendering.
 *
 * Markdown is parsed by Rust (`render_markdown`). This module only receives
 * HTML, inserts it, and post-processes the DOM: copy buttons, table wrappers,
 * Mermaid diagrams, code highlight, smart direction and the TOC. */

(function () {
  "use strict";

  const MV = window.MV;
  const Direction = window.MVDirection;

  const preview = document.getElementById("preview");
  const EMPTY_HTML =
    '<div class="markdown-body empty">' +
    'Create a new file, open a <code>.md</code>, or paste Markdown source.<br />' +
    'Inline HTML like <code>&lt;div dir="rtl"&gt;</code> is rendered too.' +
    "</div>";

  let renderSeq = 0;
  let mermaidSeq = 0;
  let mermaidReady = false;
  let highlightReady = false;

  function initMermaid() {
    if (mermaidReady || !window.mermaid) return;
    mermaidReady = true;
    window.mermaid.initialize({
      startOnLoad: false,
      theme: "default",
      securityLevel: "strict",
      fontFamily: '"IBM Plex Sans", "Vazirmatn", Tahoma, sans-serif',
      flowchart: {
        useMaxWidth: true,
        htmlLabels: true,
        wrappingWidth: 340,
        padding: 18,
        nodeSpacing: 50,
        rankSpacing: 55,
        subGraphTitleMargin: { top: 8, bottom: 12 }
      }
    });
  }

  function enhanceCodeBlocks(root) {
    root.querySelectorAll("pre").forEach(function (pre) {
      if (pre.closest(".mermaid-block")) return;
      if (pre.parentElement && pre.parentElement.classList.contains("code-block")) return;
      const wrap = document.createElement("div");
      wrap.className = "code-block";
      pre.parentNode.insertBefore(wrap, pre);
      wrap.appendChild(pre);
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "copy-btn";
      btn.textContent = "Copy";
      btn.setAttribute("aria-label", "Copy code");
      wrap.appendChild(btn);
    });
  }

  function enhanceTables(root) {
    root.querySelectorAll("table").forEach(function (table) {
      if (table.closest(".mermaid-block")) return;
      if (table.parentElement && table.parentElement.classList.contains("table-wrap")) return;
      const wrap = document.createElement("div");
      wrap.className = "table-wrap";
      const firstRow = table.rows && table.rows[0];
      const colCount = firstRow ? firstRow.cells.length : 0;
      if (colCount >= 5) wrap.classList.add("is-wide");
      table.parentNode.insertBefore(wrap, table);
      wrap.appendChild(table);
      if (!wrap.classList.contains("is-wide") && table.scrollWidth > wrap.clientWidth + 4) {
        wrap.classList.add("is-wide");
      }
    });
  }

  /* ---------- Mermaid (normalize / retry behaviour from v2) ---------- */

  function normalizeMermaidCode(code) {
    if (!code || !/^\s*(?:flowchart|graph)\b/im.test(code)) return code;
    return code.replace(/(?<!\\|[A-Za-z]:)\\n/g, "<br/>");
  }

  function sanitizeMermaidFallback(code) {
    if (!code || !/^\s*(?:flowchart|graph)\b/im.test(code)) return code;
    return code.replace(
      /((?:<)?(?:--|-\.|==|~~)[->=.~ox]*)\|([^|\r\n]+)\|/g,
      function (full, arrow, label) {
        const trimmed = label.trim();
        if (!trimmed || (trimmed.startsWith('"') && trimmed.endsWith('"'))) return full;
        return arrow + '|"' + trimmed.replace(/"/g, "'") + '"|';
      }
    );
  }

  function cleanupMermaidStranded(id) {
    const d = document.getElementById("d" + id);
    if (d) d.remove();
    const s = document.getElementById(id);
    if (s) s.remove();
  }

  async function renderMermaidBlocks(root, seq) {
    const codes = Array.from(root.querySelectorAll("pre > code.language-mermaid"));
    if (codes.length === 0) return;
    const pass = ++mermaidSeq;

    const jobs = codes.map(function (codeEl, idx) {
      const pre = codeEl.parentElement;
      const graphCode = (codeEl.textContent || "").trim();
      const block = document.createElement("div");
      block.className = "mermaid-block";
      block.setAttribute("dir", "ltr");

      const renderTarget = document.createElement("div");
      renderTarget.className = "mermaid-render";
      const loading = document.createElement("div");
      loading.className = "mermaid-loading";
      loading.textContent = "Rendering diagram…";
      renderTarget.appendChild(loading);
      block.appendChild(renderTarget);

      const hiddenSource = document.createElement("pre");
      hiddenSource.style.display = "none";
      const hiddenCode = document.createElement("code");
      hiddenCode.textContent = graphCode;
      hiddenSource.appendChild(hiddenCode);
      block.appendChild(hiddenSource);

      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "copy-btn";
      copyBtn.textContent = "Copy";
      copyBtn.setAttribute("aria-label", "Copy Mermaid source");
      block.appendChild(copyBtn);

      pre.parentNode.replaceChild(block, pre);
      return { renderTarget: renderTarget, graphCode: graphCode, id: "mmd-" + pass + "-" + idx };
    });

    if (!window.mermaid) {
      try {
        await MV.ensureMermaid();
      } catch (err) {
        jobs.forEach(function (job) {
          job.renderTarget.innerHTML = "";
          const pre = document.createElement("pre");
          const code = document.createElement("code");
          code.textContent = job.graphCode;
          pre.appendChild(code);
          job.renderTarget.appendChild(pre);
        });
        return;
      }
      if (seq !== renderSeq || pass !== mermaidSeq) return;
    }
    initMermaid();

    for (const job of jobs) {
      if (seq !== renderSeq || pass !== mermaidSeq) return;
      const normalized = normalizeMermaidCode(job.graphCode);
      let lastErr = null;
      let rendered = null;
      try {
        rendered = await window.mermaid.render(job.id, normalized, job.renderTarget);
      } catch (err) {
        lastErr = err;
        cleanupMermaidStranded(job.id);
        const sanitized = sanitizeMermaidFallback(normalized);
        if (sanitized !== normalized) {
          const retryId = job.id + "-retry";
          try {
            rendered = await window.mermaid.render(retryId, sanitized, job.renderTarget);
            lastErr = null;
          } catch (retryErr) {
            cleanupMermaidStranded(retryId);
            lastErr = retryErr;
          }
        }
      }
      if (seq !== renderSeq || pass !== mermaidSeq) return;

      if (rendered && !lastErr) {
        job.renderTarget.innerHTML = rendered.svg;
        if (typeof rendered.bindFunctions === "function") {
          rendered.bindFunctions(job.renderTarget);
        }
        continue;
      }
      job.renderTarget.innerHTML = "";
      const errWrap = document.createElement("div");
      errWrap.className = "mermaid-error";
      const msg = document.createElement("div");
      msg.className = "mermaid-error-msg";
      msg.textContent =
        "Mermaid syntax error: " + (lastErr && lastErr.message ? lastErr.message : String(lastErr));
      const pre = document.createElement("pre");
      const code = document.createElement("code");
      code.textContent = job.graphCode;
      pre.appendChild(code);
      errWrap.appendChild(msg);
      errWrap.appendChild(pre);
      job.renderTarget.appendChild(errWrap);
    }
  }

  async function highlightCodeBlocks(root, seq) {
    const blocks = root.querySelectorAll("pre > code");
    if (blocks.length === 0) return;
    if (!window.hljs) {
      try {
        await MV.ensureHighlight();
      } catch (err) {
        return;
      }
      if (seq !== renderSeq) return;
    }
    highlightReady = true;
    blocks.forEach(function (code) {
      if (code.classList.contains("language-mermaid")) return;
      try {
        window.hljs.highlightElement(code);
      } catch (err) {
        /* unknown language: leave the plain code block */
      }
    });
  }

  async function copyCodeFromButton(btn) {
    const wrap = btn.closest(".code-block, .mermaid-block");
    const codeEl = wrap && wrap.querySelector("pre code, pre");
    if (!codeEl) return;
    const text = codeEl.textContent || "";
    try {
      await navigator.clipboard.writeText(text);
    } catch (err) {
      const ta = document.createElement("textarea");
      ta.value = text;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      ta.remove();
    }
    btn.textContent = "Copied";
    btn.classList.add("copied");
    clearTimeout(btn._copyTimer);
    btn._copyTimer = setTimeout(function () {
      btn.textContent = "Copy";
      btn.classList.remove("copied");
    }, 1400);
  }

  /**
   * Render one document.
   * options: { source, docPath, dirMode, findActive, onRendered }
   */
  async function render(options) {
    const seq = ++renderSeq;
    const source = options.source || "";
    const mode = options.dirMode || "auto";
    const dir = mode === "auto" ? Direction.detectDir(source) : mode;

    preview.dataset.dir = mode === "auto" ? "auto" : dir;
    if (mode === "auto") {
      preview.style.direction = dir;
      preview.style.textAlign = dir === "rtl" ? "right" : "left";
    } else {
      preview.style.direction = "";
      preview.style.textAlign = "";
    }

    function painted() {
      if (options.onPainted) options.onPainted();
    }

    if (!source.trim()) {
      preview.innerHTML = EMPTY_HTML;
      painted();
      if (window.MVToc) window.MVToc.rebuild(preview);
      if (options.onRendered) options.onRendered({ empty: true });
      return;
    }

    let result;
    try {
      result = await MV.renderMarkdown(source, options.docPath || null);
    } catch (err) {
      preview.innerHTML =
        '<div class="markdown-body"><p>Preview failed: ' +
        String(err).replace(/[<>&]/g, "") +
        "</p></div>";
      painted();
      return;
    }
    if (seq !== renderSeq) return;

    preview.innerHTML = '<div class="markdown-body">' + result.html + "</div>";
    painted();

    if (result.hasMermaid) {
      await renderMermaidBlocks(preview, seq);
      if (seq !== renderSeq) return;
    }
    enhanceCodeBlocks(preview);
    enhanceTables(preview);
    if (mode === "auto") Direction.applySmartDirection(preview);
    if (result.hasCode) await highlightCodeBlocks(preview, seq);
    if (seq !== renderSeq) return;

    if (window.MVToc) window.MVToc.rebuild(preview);
    if (options.onRendered) options.onRendered({ empty: false, result: result });
  }

  /* ---------- link handling ---------- */

  function scrollToAnchor(anchorName) {
    if (!anchorName) return;
    const raw = anchorName.replace(/^#/, "");
    let decoded = raw;
    try {
      decoded = decodeURIComponent(raw).trim();
    } catch (err) {
      decoded = raw.trim();
    }
    let target = null;
    try {
      target = preview.querySelector('[id="' + CSS.escape(decoded) + '"]');
    } catch (err) {
      target = null;
    }
    if (!target) {
      try {
        target = preview.querySelector('a[name="' + CSS.escape(decoded) + '"]');
      } catch (err) {
        target = null;
      }
    }
    if (!target) {
      const headings = preview.querySelectorAll("h1, h2, h3, h4, h5, h6");
      for (const h of headings) {
        const text = h.textContent.trim();
        const slug = text.toLowerCase().replace(/[^\w\u0600-\u06FF]+/g, "-");
        if (slug === decoded.toLowerCase() || text === decoded || h.id === decoded) {
          target = h;
          break;
        }
      }
    }
    if (target) target.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  preview.addEventListener("click", async function (event) {
    const copyBtn = event.target.closest(".copy-btn");
    if (copyBtn) {
      event.preventDefault();
      copyCodeFromButton(copyBtn);
      return;
    }
    const anchor = event.target.closest("a[href]");
    if (!anchor) return;
    const href = anchor.getAttribute("href") || "";
    if (!href) return;
    event.preventDefault();

    if (href.startsWith("#")) {
      scrollToAnchor(href);
      return;
    }
    if (/^(https?:\/\/|mailto:)/i.test(href)) {
      MV.openExternal(href).catch(function () {});
      return;
    }

    const app = window.MVApp;
    if (!app) return;
    try {
      const res = await MV.resolveLink(href, app.currentPath() || "");
      if (!res) return;
      if (res.type === "anchor") {
        scrollToAnchor(res.anchor);
        return;
      }
      if (res.type === "web") {
        MV.openExternal(res.resolvedPath).catch(function () {});
        return;
      }
      if (res.type === "internal") {
        await app.openResolvedDocument(res.resolvedPath, res.anchor);
        return;
      }
      if (res.type === "external_file" || res.type === "folder") {
        const opened = await MV.openSystemPath(res.resolvedPath);
        if (!opened) {
          await MV.infoDialog("Cannot open file", "This file cannot be opened from a Markdown link:\n" + (res.resolvedPath || href));
        }
        return;
      }
      if (res.type === "not_found") {
        await MV.infoDialog("File not found", "File not found:\n" + (res.resolvedPath || href));
      }
    } catch (err) {
      console.error("Resolve link error:", err);
    }
  });

  window.MVPreview = {
    render: render,
    scrollToAnchor: scrollToAnchor,
    element: preview,
    isHighlightReady: function () { return highlightReady; }
  };
})();
