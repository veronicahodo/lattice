/**
 * MarkRhex Markup Processor (`static/markrhex.js`)
 *
 * Optional Markdown + Lattice R⬢ reference processor (`window.MarkRhex`).
 * Supports:
 *  - Standard Markdown (headings, bold/italic/code, lists, blockquotes, tables, fenced code)
 *  - Image blobs: ![alt](blob:<ticket>) / ![alt](iroh:<ticket>) / ![alt](lattice://blob/<ticket>)
 *  - Lattice URIs: lattice://scope.name, lattice://scope.name/@alias, lattice://scope.name/base64:...,
 *    lattice://scope.name/hex:... or lattice://scope.name/<hex>
 *  - Current-scope wildcards: {scope}, $scope, @this, and relative .subscope
 *  - Shorthand bracket refs: [@alias], [base64:xxx], [hex:xxx], [aaabbbccc],
 *    and [label](@alias | base64:xxx | hex:xxx | aaabbbccc | .subscope)
 *  - Explicit non-Lattice protocols (https:, http:, ftp:, mailto:) remain standard links.
 */
(function (global) {
  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function resolveScopeWildcard(rawScope, currentScope) {
    const raw = (rawScope || "").trim();
    const cur = (currentScope || "").trim();
    if (!raw) return cur;
    if (raw.startsWith(".")) return cur ? `${cur}${raw}` : raw.slice(1);
    let out = raw.replace(/\{scope\}|\$scope|@this/g, cur);
    if (out.startsWith(".")) out = out.slice(1);
    return out;
  }

  function classifyIdentifier(rawId) {
    const id = (rawId || "").trim();
    if (!id) return null;
    if (id.startsWith("@")) return { kind: "alias", raw: id, display: id };
    if (id.startsWith("base64:")) return { kind: "base64", raw: id, display: id };
    if (id.startsWith("hex:")) return { kind: "hex", raw: id, display: id };
    // Assume hex if it doesn't fit @alias or base64:
    return { kind: "hex", raw: `hex:${id}`, display: id };
  }

  function parseLatticeTarget(href, currentScope = "") {
    let raw = (href || "").trim();
    if (!raw) return null;
    if (/^rhex:\/\//i.test(raw)) return null;

    // External non-Lattice protocol check (e.g. https:, http:, ftp:, mailto:)
    const protoMatch = raw.match(/^([a-zA-Z][a-zA-Z0-9+.-]*):(.*)$/);
    if (protoMatch && !raw.startsWith("::")) {
      const proto = protoMatch[1].toLowerCase();
      if (proto !== "lattice" && proto !== "base64" && proto !== "hex" && proto !== "blob" && proto !== "iroh") {
        return { external: true, url: raw };
      }
    }

    if (/^lattice:\/\//i.test(raw)) {
      raw = raw.slice(10);
    }

    // Extract optional ::var.name suffix
    let varName = null;
    const dblColon = raw.indexOf("::");
    if (dblColon !== -1) {
      varName = raw.slice(dblColon + 2).trim() || null;
      raw = raw.slice(0, dblColon).trim();
    }

    if (!raw) {
      return { external: false, scope: (currentScope || "").trim(), id: null, varName };
    }

    // Shorthand identifier in current scope: @alias, base64:..., hex:..., or bare hex
    if (raw.startsWith("@") || raw.startsWith("base64:") || raw.startsWith("hex:") || /^[0-9a-fA-F]{6,}$/.test(raw)) {
      return { external: false, scope: (currentScope || "").trim(), id: classifyIdentifier(raw), varName };
    }

    const slashIdx = raw.indexOf("/");
    if (slashIdx === -1) {
      return { external: false, scope: resolveScopeWildcard(raw, currentScope), id: null, varName };
    }
    const scopePart = raw.slice(0, slashIdx);
    const idPart = raw.slice(slashIdx + 1);
    return {
      external: false,
      scope: scopePart ? resolveScopeWildcard(scopePart, currentScope) : (currentScope || "").trim(),
      id: classifyIdentifier(idPart),
      varName,
    };
  }

  function renderLinkPill(label, target) {
    if (target.external) {
      return `<a href="${esc(target.url)}" target="_blank" rel="noopener noreferrer" class="underline" style="color:var(--lg-accent)">${esc(label)}</a>`;
    }
    const sc = target.scope || "";
    const idRaw = target.id ? target.id.raw : "";
    const varName = target.varName || "";
    const title = `lattice://${sc || "-root-"}${idRaw ? `/${idRaw}` : ""}${varName ? `::${varName}` : ""}`;
    const badge = varName
      ? `<span class="opacity-75 text-[10px] ml-1">::${esc(varName)}</span>`
      : target.id
      ? `<span class="opacity-75 text-[10px] ml-1">${esc(target.id.kind)}</span>`
      : "";
    return `<button type="button" data-markrhex-link data-mr-scope="${esc(sc)}" data-mr-id="${esc(idRaw)}" data-mr-var="${esc(varName)}" title="${esc(title)}"
      class="inline-flex items-center gap-1 px-1.5 py-0.5 rounded mono text-[11px] font-medium cursor-pointer hover:opacity-90 align-baseline"
      style="background:var(--lg-surface-hover);border:var(--lg-bw) solid var(--lg-accent);color:var(--lg-accent)">⬢ ${esc(label)}${badge}</button>`;
  }

  function renderImage(alt, src, currentScope, hideImages = false, blobQuery = "") {
    if (hideImages) {
      return `
        <div class="my-2 lg-surface-alt p-3 rounded-lg text-xs space-y-2">
          <div class="lg-muted">Image hidden${alt ? ` (${esc(alt)})` : ""} — permission required.</div>
          <div class="flex flex-wrap gap-2">
            <button type="button" data-img-allow-item class="lg-btn lg-btn-primary px-2 py-0.5 text-[11px]">Show This Image</button>
            <button type="button" data-img-allow-scope class="lg-btn lg-btn-secondary px-2 py-0.5 text-[11px]">Allow All in Scope</button>
          </div>
        </div>`;
    }
    const raw = (src || "").trim();
    let imgUrl = raw;
    let isBlob = false;
    if (raw.startsWith("blob:")) {
      imgUrl = `/blob/${encodeURIComponent(raw.slice(5))}`;
      isBlob = true;
    } else if (raw.startsWith("iroh:")) {
      imgUrl = `/blob/${encodeURIComponent(raw.slice(5))}`;
      isBlob = true;
    } else if (/^lattice:\/\/blob\//i.test(raw)) {
      imgUrl = `/blob/${encodeURIComponent(raw.slice(15))}`;
      isBlob = true;
    } else if (raw.startsWith("/blob/")) {
      isBlob = true;
    } else if (!/^https?:\/\//i.test(raw) && !raw.startsWith("data:") && !/^rhex:\/\//i.test(raw)) {
      const target = parseLatticeTarget(raw, currentScope);
      if (target && !target.external) {
        const sc = target.scope || "";
        const idRaw = target.id ? target.id.raw : "";
        const varName = target.varName || "";
        return `
          <figure class="my-2 inline-block lg-surface-alt p-2 rounded-lg max-w-full" data-mr-img-scope="${esc(sc)}" data-mr-img-id="${esc(idRaw)}" data-mr-img-var="${esc(varName)}" data-mr-blob-q="${esc(blobQuery)}">
            <img alt="${esc(alt)}" class="max-h-56 rounded object-contain hidden" />
            <div class="text-[11px] lg-muted mono px-2 py-3" data-mr-img-status>Loading ${esc(sc || "-root-")}${idRaw ? `/${esc(idRaw)}` : ""}${varName ? `::${esc(varName)}` : ""}...</div>
            ${alt ? `<figcaption class="text-[10px] lg-muted mono mt-1">${esc(alt)}</figcaption>` : ""}
          </figure>`;
      }
    }
    if (isBlob && blobQuery && !imgUrl.includes("?")) {
      imgUrl = `${imgUrl}?${blobQuery}`;
    }
    return `
      <figure class="my-2 inline-block lg-surface-alt p-2 rounded-lg max-w-full">
        <img src="${esc(imgUrl)}" alt="${esc(alt)}" class="max-h-56 rounded object-contain" />
        ${alt || isBlob ? `<figcaption class="text-[10px] lg-muted mono mt-1 flex items-center justify-between gap-2"><span>${esc(alt)}</span>${isBlob ? '<span class="lg-accent-text">iroh-blob</span>' : ""}</figcaption>` : ""}
      </figure>`;
  }

  function renderInline(text, currentScope, hideImages = false, blobQuery = "") {
    // Protect inline code spans first
    const codeTokens = [];
    let s = String(text ?? "").replace(/`([^`]+)`/g, (_, code) => {
      const idx = codeTokens.length;
      codeTokens.push(`<code class="px-1 py-0.5 rounded text-[11px] mono" style="background:var(--lg-surface-hover)">${esc(code)}</code>`);
      return `\u0000CODE${idx}\u0000`;
    });

    // Images: ![alt](src)
    const htmlTokens = [];
    const pushToken = (html) => {
      const idx = htmlTokens.length;
      htmlTokens.push(html);
      return `\u0000HTML${idx}\u0000`;
    };

    s = s.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, (_, alt, src) => pushToken(renderImage(alt, src, currentScope, hideImages, blobQuery)));

    // Explicit markdown links: [label](target)
    s = s.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label, href) => {
      const target = parseLatticeTarget(href, currentScope);
      return target ? pushToken(renderLinkPill(label, target)) : esc(label);
    });

    // Bare shorthand brackets: [@alias], [base64:xxx], [hex:xxx], [aaabbbccc]
    s = s.replace(/\[(@[a-zA-Z0-9._-]+|base64:[A-Za-z0-9+/=_-]+|hex:[0-9a-fA-F]+|[0-9a-fA-F]{6,})\]/g, (_, ref) => {
      const target = parseLatticeTarget(ref, currentScope);
      return target ? pushToken(renderLinkPill(ref, target)) : esc(ref);
    });

    // Escape remaining plain text
    s = esc(s);

    // Bold & italic
    s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    s = s.replace(/\*([^*]+)\*/g, "<em>$1</em>");

    // Restore tokens
    s = s.replace(/\u0000HTML(\d+)\u0000/g, (_, i) => htmlTokens[Number(i)]);
    s = s.replace(/\u0000CODE(\d+)\u0000/g, (_, i) => codeTokens[Number(i)]);
    return s;
  }

  function render(source, opts = {}) {
    const currentScope = opts.scope || "";
    const hideImages = Boolean(opts.hideImages);
    const blobQuery = opts.blobQuery || "";
    const lines = String(source ?? "").replace(/\r\n/g, "\n").split("\n");
    const out = [];
    let i = 0;

    while (i < lines.length) {
      const line = lines[i];

      // Fenced code block
      if (line.trim().startsWith("```")) {
        const codeLines = [];
        i++;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i++;
        }
        i++;
        out.push(`<pre class="lg-surface-alt p-2.5 rounded-lg text-xs mono overflow-x-auto">${esc(codeLines.join("\n"))}</pre>`);
        continue;
      }

      // Blank line
      if (!line.trim()) {
        i++;
        continue;
      }

      // Headings
      const hMatch = line.match(/^(#{1,3})\s+(.+)$/);
      if (hMatch) {
        const lvl = hMatch[1].length;
        const cls = lvl === 1 ? "text-base font-bold" : lvl === 2 ? "text-sm font-semibold" : "text-xs font-semibold lg-accent-text";
        out.push(`<h${lvl} class="${cls} mt-2 mb-1">${renderInline(hMatch[2], currentScope)}</h${lvl}>`);
        i++;
        continue;
      }

      // Horizontal rule
      if (/^---+$/.test(line.trim())) {
        out.push('<hr style="border-color:var(--lg-border)" class="my-2" />');
        i++;
        continue;
      }

      // Blockquote
      if (line.trim().startsWith("> ")) {
        const bq = [];
        while (i < lines.length && lines[i].trim().startsWith("> ")) {
          bq.push(renderInline(lines[i].trim().slice(2), currentScope));
          i++;
        }
        out.push(`<blockquote class="pl-3 py-1 text-xs lg-muted italic" style="border-left:3px solid var(--lg-accent)">${bq.join("<br/>")}</blockquote>`);
        continue;
      }

      // Unordered list
      if (/^\s*[-*]\s+/.test(line)) {
        const items = [];
        while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
          items.push(`<li>${renderInline(lines[i].replace(/^\s*[-*]\s+/, ""), currentScope)}</li>`);
          i++;
        }
        out.push(`<ul class="list-disc pl-5 space-y-1 text-xs">${items.join("")}</ul>`);
        continue;
      }

      // Table
      if (line.includes("|") && i + 1 < lines.length && /^\s*\|?[\s:-]+\|/.test(lines[i + 1])) {
        const splitRow = (r) => r.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
        const headers = splitRow(line);
        i += 2; // skip header & separator
        const rows = [];
        while (i < lines.length && lines[i].includes("|") && lines[i].trim()) {
          rows.push(splitRow(lines[i]));
          i++;
        }
        out.push(`
          <div class="overflow-x-auto lg-surface-alt rounded-lg">
            <table class="w-full border-collapse text-xs">
              <thead><tr>${headers.map((h) => `<th class="text-left px-2.5 py-1.5 text-[10px] uppercase lg-muted" style="border-bottom:var(--lg-bw) solid var(--lg-border)">${renderInline(h, currentScope, hideImages, blobQuery)}</th>`).join("")}</tr></thead>
              <tbody>${rows.map((r) => `<tr>${r.map((c) => `<td class="px-2.5 py-1.5" style="border-bottom:1px solid var(--lg-border)">${renderInline(c, currentScope, hideImages, blobQuery)}</td>`).join("")}</tr>`).join("")}</tbody>
            </table>
          </div>`);
        continue;
      }

      // Paragraph
      const para = [];
      while (i < lines.length && lines[i].trim() && !/^(#{1,3}\s|>\s|```|\s*[-*]\s|---+$)/.test(lines[i])) {
        para.push(renderInline(lines[i], currentScope, hideImages, blobQuery));
        i++;
      }
      out.push(`<p class="text-xs leading-relaxed">${para.join(" ")}</p>`);
    }

    return `<div class="space-y-2 markrhex-doc">${out.join("")}</div>`;
  }

  function hydrate(container) {
    if (!container) return;
    container.querySelectorAll("[data-markrhex-link]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (typeof global.__lgNavHandler === "function") {
          const scope = btn.dataset.mrScope || "";
          const id = btn.dataset.mrId || "";
          global.__lgNavHandler({
            action: "scope",
            scope,
            identifiers: id ? [id] : [],
          });
        }
      });
    });

    container.querySelectorAll("[data-mr-img-scope]").forEach(async (fig) => {
      const sc = fig.dataset.mrImgScope || "";
      const id = fig.dataset.mrImgId || "";
      const varName = fig.dataset.mrImgVar || "";
      const bq = fig.dataset.mrBlobQ || "";
      const img = fig.querySelector("img");
      const status = fig.querySelector("[data-mr-img-status]");
      const Shell = global.LGateway?.Shell;
      if (!Shell?.apiPost || !img) return;
      try {
        const res = await Shell.apiPost(`/scope/${encodeURIComponent(sc || "-root-")}`, {
          scope: sc,
          identifiers: id && id.toLowerCase() !== "@latest" ? [id] : [],
          as_key: Shell.state?.browsingKey || null,
        });
        const items = res.rhex || [];
        const target = items[items.length - 1];
        let ticket = "";
        if (target) {
          if (varName && target.data_view?.json && target.data_view.json[varName]) {
            ticket = String(target.data_view.json[varName]);
          } else if (target.data_view?.ticket) {
            ticket = String(target.data_view.ticket);
          } else if (target.data_view?.json?.ticket) {
            ticket = String(target.data_view.json.ticket);
          }
        }
        if (!ticket) {
          if (status) status.textContent = "Image record not found";
          return;
        }
        let url = ticket.startsWith("/") || ticket.startsWith("http") || ticket.startsWith("data:")
          ? ticket
          : `/blob/${encodeURIComponent(ticket)}`;
        if (url.startsWith("/blob/") && bq && !url.includes("?")) url = `${url}?${bq}`;
        img.src = url;
        img.classList.remove("hidden");
        status?.remove();
      } catch (e) {
        if (status) status.textContent = `Failed to load image: ${e.message}`;
      }
    });
  }

  global.MarkRhex = {
    render,
    hydrate,
    parseLatticeTarget,
    resolveScopeWildcard,
  };
})(window);
