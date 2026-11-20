/**
 * LGateway Themeable UI Kit (`static/ui_kit.js`)
 *
 * Themes are just 10 CSS-variable tokens (`THEMES`) applied to `:root`.
 * Every shell component (`drawHeader`, `drawTabs`, `drawAddressBar`, `drawPanel`,
 * `drawRhexGrid`, `drawLights`, `drawModal`) and every form widget (`drawFields`)
 * reads those variables automatically—so changing a theme updates 100% of the UI.
 *
 * Example 1 — Clone & customize a theme (e.g., for visual accessibility):
 *   LGatewayUI.registerTheme("custom", {
 *     ...LGatewayUI.THEMES.highContrast,
 *     label: "My Custom Theme",
 *     accent: "#00ff88",
 *   });
 *   LGatewayUI.setTheme("custom");
 *
 * Example 2 — Build a page block with `draw*` helpers:
 *   el.innerHTML = LGatewayUI.drawPanel({
 *     label: "My Section",
 *     body: LGatewayUI.drawButton({ id: "goBtn", label: "Run", tone: "normal" }),
 *   });
 */
(function (global) {
  // ==========================================================================
  // 1. THEME TOKENS (Just 10 tokens per theme — drives the entire console)
  // ==========================================================================
  const THEMES = {
    darkPurple: {
      id: "darkPurple",
      label: "Dark Purple + Mint",
      bg: "#0d0717",
      surface: "#19102d",
      surfaceAlt: "#110a1f",
      surfaceHover: "#261942",
      border: "#2f204f",
      borderWidth: "1px",
      text: "#f1f5f9",
      muted: "#94a3b8",
      accent: "#2ef2b8",
      accentText: "#090412",
      warn: "#f59e0b",
      warnText: "#090412",
      critical: "#ff2e7e",
      criticalText: "#ffffff",
      fontSize: "13px",
    },
    business: {
      id: "business",
      label: "Boring Business",
      bg: "#f8fafc",
      surface: "#ffffff",
      surfaceAlt: "#f1f5f9",
      surfaceHover: "#e2e8f0",
      border: "#cbd5e1",
      borderWidth: "1px",
      text: "#0f172a",
      muted: "#64748b",
      accent: "#2563eb",
      accentText: "#ffffff",
      warn: "#d97706",
      warnText: "#ffffff",
      critical: "#dc2626",
      criticalText: "#ffffff",
      fontSize: "13px",
    },
    highContrast: {
      id: "highContrast",
      label: "High Contrast (Accessible)",
      bg: "#000000",
      surface: "#0a0a0a",
      surfaceAlt: "#000000",
      surfaceHover: "#1f1f1f",
      border: "#ffffff",
      borderWidth: "2px",
      text: "#ffffff",
      muted: "#e5e5e5",
      accent: "#fde047",
      accentText: "#000000",
      warn: "#fb923c",
      warnText: "#000000",
      critical: "#ff4d94",
      criticalText: "#000000",
      fontSize: "15px",
    },
  };

  let activeTheme = THEMES.darkPurple;

  // Inject shared CSS rules once using the `:root` theme variables
  function ensureBaseStyles() {
    if (document.getElementById("lg-ui-kit-styles")) return;
    const style = document.createElement("style");
    style.id = "lg-ui-kit-styles";
    style.textContent = `
      :root {
        --lg-bg: #0d0717; --lg-surface: #19102d; --lg-surface-alt: #110a1f;
        --lg-surface-hover: #261942; --lg-border: #2f204f; --lg-bw: 1px;
        --lg-text: #f1f5f9; --lg-muted: #94a3b8;
        --lg-accent: #2ef2b8; --lg-accent-text: #090412;
        --lg-warn: #f59e0b; --lg-warn-text: #090412;
        --lg-critical: #ff2e7e; --lg-critical-text: #ffffff;
        --lg-fs: 13px;
      }
      body { background: var(--lg-bg); color: var(--lg-text); font-size: var(--lg-fs); font-family: 'Inter', system-ui, sans-serif; }
      code, pre, .mono { font-family: 'JetBrains Mono', ui-monospace, monospace; }
      .lg-header { background: var(--lg-surface); border-bottom: var(--lg-bw) solid var(--lg-border); }
      .lg-card { background: var(--lg-surface); border: var(--lg-bw) solid var(--lg-border); border-radius: 14px; }
      .lg-surface-alt { background: var(--lg-surface-alt); border: var(--lg-bw) solid var(--lg-border); border-radius: 10px; }
      .lg-panel { background: var(--lg-surface-alt); border: var(--lg-bw) solid var(--lg-border); border-radius: 12px; overflow: hidden; }
      .lg-panel-hdr { background: var(--lg-surface); border-bottom: var(--lg-bw) solid var(--lg-border); }
      .lg-input { background: var(--lg-surface-alt); color: var(--lg-text); border: var(--lg-bw) solid var(--lg-border); border-radius: 8px; padding: 7px 11px; width: 100%; font-size: 12px; }
      .lg-input:focus { outline: none; border-color: var(--lg-accent); }
      .lg-btn { border-radius: 10px; padding: 7px 14px; font-weight: 600; font-size: 12px; cursor: pointer; transition: opacity .15s ease, transform .1s ease; border: var(--lg-bw) solid transparent; }
      .lg-btn:hover:not(:disabled) { opacity: .9; }
      .lg-btn:disabled { opacity: .55; cursor: not-allowed; }
      .lg-btn-primary { background: var(--lg-accent); color: var(--lg-accent-text); }
      .lg-btn-secondary { background: var(--lg-surface-hover); color: var(--lg-text); border-color: var(--lg-border); }
      .lg-tab-active { background: var(--lg-accent); color: var(--lg-accent-text); border-color: var(--lg-accent); }
      .lg-tab-idle { background: var(--lg-surface); color: var(--lg-muted); border-color: var(--lg-border); }
      .lg-tab-idle:hover { color: var(--lg-text); }
      .lg-muted { color: var(--lg-muted); }
      .lg-accent-text { color: var(--lg-accent); }
      .lg-tone-normal { --t-color: var(--lg-accent); --t-text: var(--lg-accent-text); }
      .lg-tone-warn { --t-color: var(--lg-warn); --t-text: var(--lg-warn-text); }
      .lg-tone-critical { --t-color: var(--lg-critical); --t-text: var(--lg-critical-text); }
      .lg-tone-box { border: var(--lg-bw) solid var(--t-color, var(--lg-border)); border-radius: 10px; background: var(--lg-surface-alt); }
      .lg-pill { border-radius: 7px; padding: 3px 9px; font-size: 11px; font-weight: 600; border: var(--lg-bw) solid var(--lg-border); background: var(--lg-surface-hover); color: var(--lg-text); cursor: pointer; }
      .lg-pill-on { background: var(--t-color, var(--lg-accent)); color: var(--t-text, var(--lg-accent-text)); border-color: var(--t-color, var(--lg-accent)); }
      .lg-light { width: 14px; height: 14px; border-radius: 999px; background: var(--lg-surface-hover); border: var(--lg-bw) solid var(--lg-border); display: inline-block; transition: all .2s ease; }
      .lg-light-green { background: var(--lg-accent); border-color: var(--lg-accent); box-shadow: 0 0 10px var(--lg-accent); transform: scale(1.12); }
      .lg-light-yellow { background: var(--lg-warn); border-color: var(--lg-warn); box-shadow: 0 0 10px var(--lg-warn); transform: scale(1.12); }
      .lg-tile { background: var(--lg-surface-alt); border: var(--lg-bw) solid var(--lg-border); border-radius: 12px; padding: 12px; text-align: left; transition: border-color .15s ease, opacity .15s ease; }
      .lg-tile:hover { border-color: var(--lg-accent); }
      
      .lg-switch { position: relative; display: inline-flex; align-items: center; width: 38px; height: 22px; flex-shrink: 0; }
      .lg-switch input { position: absolute; opacity: 0; width: 0; height: 0; }
      .lg-switch-track { box-sizing: border-box; width: 38px; height: 22px; border-radius: 999px; background: var(--lg-surface-hover); border: var(--lg-bw) solid var(--lg-border); transition: background .2s ease, border-color .2s ease; }
      .lg-switch-dot { position: absolute; left: 3px; top: 50%; width: 16px; height: 16px; border-radius: 999px; background: var(--lg-muted); transform: translate(0, -50%); transition: transform .2s ease, background .2s ease; }
      .lg-switch input:checked + .lg-switch-track { background: var(--t-color, var(--lg-accent)); border-color: var(--t-color, var(--lg-accent)); }
      .lg-switch input:checked + .lg-switch-track + .lg-switch-dot { transform: translate(16px, -50%); background: var(--t-text, var(--lg-accent-text)); }
      .lg-sig-branch { border-left: 2px solid var(--sig-color, var(--lg-border)); padding-left: 10px; margin-left: 6px; }

      @keyframes rhexExplode { 0% { opacity: 0; transform: scale(.94); } 100% { opacity: 1; transform: scale(1); } }
      .rhex-explode { animation: rhexExplode .2s ease forwards; }
    `;
    document.head.appendChild(style);
  }

  function applyThemeVars(theme) {
    ensureBaseStyles();
    activeTheme = theme || THEMES.darkPurple;
    const r = document.documentElement.style;
    r.setProperty("--lg-bg", activeTheme.bg);
    r.setProperty("--lg-surface", activeTheme.surface);
    r.setProperty("--lg-surface-alt", activeTheme.surfaceAlt);
    r.setProperty("--lg-surface-hover", activeTheme.surfaceHover);
    r.setProperty("--lg-border", activeTheme.border);
    r.setProperty("--lg-bw", activeTheme.borderWidth || "1px");
    r.setProperty("--lg-text", activeTheme.text);
    r.setProperty("--lg-muted", activeTheme.muted);
    r.setProperty("--lg-accent", activeTheme.accent);
    r.setProperty("--lg-accent-text", activeTheme.accentText);
    r.setProperty("--lg-warn", activeTheme.warn);
    r.setProperty("--lg-warn-text", activeTheme.warnText);
    r.setProperty("--lg-critical", activeTheme.critical);
    r.setProperty("--lg-critical-text", activeTheme.criticalText);
    r.setProperty("--lg-fs", activeTheme.fontSize || "13px");
  }

  // ==========================================================================
  // 2. HELPERS
  // ==========================================================================
  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function toBase64Url(uint8) {
    let bin = "";
    for (let i = 0; i < uint8.length; i++) bin += String.fromCharCode(uint8[i]);
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  function toneMeta(f, ctx) {
    const tone = f?.tone || f?.widget?.tone || "normal";
    const toneCls = tone === "warn" ? "lg-tone-warn" : tone === "critical" ? "lg-tone-critical" : "lg-tone-normal";
    const show = Boolean(f?.showBadge ?? f?.widget?.showBadge ?? ctx?.showBadges);
    const ro = Boolean(f?.readOnly ?? f?.widget?.readOnly ?? ctx?.readOnly);
    const badge = show && tone !== "normal"
      ? `<span class="ml-1.5 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase" style="background:var(--t-color);color:var(--t-text)">${tone}</span>`
      : "";
    const lock = ro ? `<span class="ml-1 text-[10px]" title="Read-only">🔒</span>` : "";
    return { tone, toneCls, badge: badge + lock, ro, roAttr: ro ? "disabled" : "" };
  }

  // ==========================================================================
  // 3. SHELL `draw*` COMPONENTS (Header, Tabs, AddressBar, Panel, Lights, Modal)
  // ==========================================================================
  function drawHeader({ title = "LGateway", subtitle = "Key-Native R⬢ DAG Console", actionsHtml = "" } = {}) {
    return `
      <header class="lg-header sticky top-0 z-30">
        <div class="max-w-7xl mx-auto px-4 sm:px-6 py-3 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <div class="w-9 h-9 rounded-lg flex items-center justify-center font-bold text-lg" style="background:var(--lg-surface-hover);border:var(--lg-bw) solid var(--lg-accent);color:var(--lg-accent)">⬢</div>
            <div>
              <h1 class="text-base sm:text-lg font-semibold leading-tight">${esc(title)}</h1>
              <p class="text-xs lg-muted">${esc(subtitle)}</p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2">${actionsHtml}</div>
        </div>
      </header>`;
  }

  function drawTabs(tabs, activeId) {
    return `
      <nav class="flex flex-wrap gap-2 pb-3" style="border-bottom:var(--lg-bw) solid var(--lg-border)">
        ${tabs.map((t) => `
          <button type="button" data-tab="${esc(t.id)}"
            class="tab-btn lg-btn ${t.id === activeId ? "lg-tab-active" : "lg-tab-idle"}">
            ${esc(t.label)}
          </button>`).join("")}
      </nav>`;
  }

  function drawPanel({ label, body, tone = "normal", collapsible = true, collapsed = false, badge = "" }) {
    const toneCls = tone === "warn" ? "lg-tone-warn" : tone === "critical" ? "lg-tone-critical" : "lg-tone-normal";
    return `
      <section class="lg-panel ${toneCls}" style="border-color:var(--t-color, var(--lg-border))" data-widget-panel>
        <div class="lg-panel-hdr px-3.5 py-2.5 flex items-center justify-between gap-2 ${collapsible ? "cursor-pointer" : ""}" ${collapsible ? "data-panel-toggle" : ""}>
          <div class="text-xs font-semibold tracking-wide" style="color:var(--t-color)">${esc(label)}${badge}</div>
          ${collapsible ? `<span class="text-xs lg-muted mono" data-panel-arrow>${collapsed ? "+" : "−"}</span>` : ""}
        </div>
        <div class="p-3.5 space-y-3 ${collapsed ? "hidden" : ""}" data-panel-body>${body}</div>
      </section>`;
  }

  function drawButton({ id = "", label, variant = "primary", type = "button", extra = "" }) {
    const cls = variant === "primary" ? "lg-btn lg-btn-primary" : "lg-btn lg-btn-secondary";
    return `<button ${id ? `id="${esc(id)}"` : ""} type="${esc(type)}" class="${cls}" ${extra}>${esc(label)}</button>`;
  }

  function drawModal({ id, titleId, title = "", bodyId, bodyHtml = "", closeId, okId }) {
    return `
      <div id="${esc(id)}" class="hidden fixed inset-0 z-40 bg-black/75 flex items-center justify-center p-4">
        <div class="lg-card max-w-lg w-full p-6 space-y-4 shadow-2xl">
          <div class="flex items-center justify-between">
            <h3 ${titleId ? `id="${esc(titleId)}"` : ""} class="text-base font-semibold lg-accent-text">${esc(title)}</h3>
            <button id="${esc(closeId)}" type="button" class="lg-muted text-lg leading-none cursor-pointer">&times;</button>
          </div>
          <div ${bodyId ? `id="${esc(bodyId)}"` : ""} class="text-sm leading-relaxed space-y-2">${bodyHtml}</div>
          ${okId ? `<div class="flex justify-end pt-2"><button id="${esc(okId)}" type="button" class="lg-btn lg-btn-secondary">Close</button></div>` : ""}
        </div>
      </div>`;
  }

  // ==========================================================================
  // 4. FORM WIDGET RENDERERS (`draw*` / `renderFields`)
  // ==========================================================================
  const renderers = {
    default(f, ctx) {
      const k = f.kind || "text";
      if (k === "boolean") return renderers.toggle(f, ctx);
      const m = toneMeta(f, ctx);
      const borderStyle = m.tone === "normal" ? "" : `style="border-color:var(--t-color)"`;
      if (k === "json" || k === "pubkey_list") {
        const val = k === "json"
          ? JSON.stringify(f.default_value ?? [], null, 2)
          : Array.isArray(f.default_value) ? f.default_value.join(", ") : String(f.default_value ?? "");
        return `
          <div class="${m.toneCls}">
            <label class="block text-xs mb-1">${esc(f.label)}${m.badge} <span class="lg-muted mono">(${esc(k)})</span></label>
            <textarea rows="2" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" ${m.roAttr} ${borderStyle} class="lg-input mono">${esc(val)}</textarea>
          </div>`;
      }
      return `
        <div class="${m.toneCls}">
          <label class="block text-xs mb-1">${esc(f.label)}${m.badge} <span class="lg-muted mono">(${esc(k)})</span></label>
          <input type="${k === "number" ? "number" : "text"}" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" value="${esc(f.default_value ?? "")}" ${m.roAttr} ${borderStyle} class="lg-input mono" />
        </div>`;
    },

    slider(f, ctx) {
      const m = toneMeta(f, ctx);
      const min = f.widget?.min ?? 0, max = f.widget?.max ?? 100, step = f.widget?.step ?? 1;
      const val = f.default_value ?? min;
      return `
        <div class="lg-tone-box ${m.toneCls} p-2.5 space-y-1.5">
          <div class="flex items-center justify-between text-xs">
            <span>${esc(f.label)}${m.badge}</span>
            <span class="mono font-semibold" style="color:var(--t-color)" data-slider-readout="${esc(f.name)}">${esc(val)}</span>
          </div>
          <input type="range" min="${min}" max="${max}" step="${step}" value="${esc(val)}"
            data-tpl-field="${esc(f.name)}" data-tpl-kind="number" data-widget-slider="${esc(f.name)}" ${m.roAttr}
            class="w-full cursor-pointer" style="accent-color:var(--t-color)" />
          <div class="flex justify-between text-[10px] lg-muted mono"><span>${min}</span><span>${max}</span></div>
        </div>`;
    },

    dial(f, ctx) {
      const m = toneMeta(f, ctx);
      const min = Number(f.widget?.min ?? 0), max = Number(f.widget?.max ?? 100), step = Number(f.widget?.step ?? 1);
      const unit = f.widget?.unit ? ` ${esc(f.widget.unit)}` : "";
      const val = Number(f.default_value ?? min);
      const angle = -135 + (max > min ? (val - min) / (max - min) : 0) * 270;
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 flex items-center justify-between gap-4" data-widget-dial-root="${esc(f.name)}" data-min="${min}" data-max="${max}" data-step="${step}">
          <div>
            <div class="text-xs font-medium">${esc(f.label)}${m.badge}</div>
            <div class="text-sm font-semibold mono mt-0.5" style="color:var(--t-color)"><span data-dial-readout="${esc(f.name)}">${val}</span>${unit}</div>
            <div class="flex items-center gap-1.5 mt-2 ${m.ro ? "hidden" : ""}">
              <button type="button" data-dial-dec="${esc(f.name)}" class="lg-btn lg-btn-secondary px-2 py-0.5">−</button>
              <button type="button" data-dial-inc="${esc(f.name)}" class="lg-btn lg-btn-secondary px-2 py-0.5">+</button>
            </div>
          </div>
          <svg class="w-14 h-14 shrink-0" viewBox="0 0 64 64">
            <circle cx="32" cy="32" r="24" fill="var(--lg-bg)" stroke="var(--lg-border)" stroke-width="4" />
            <g data-dial-needle="${esc(f.name)}" transform="rotate(${angle} 32 32)">
              <line x1="32" y1="32" x2="32" y2="11" stroke="var(--t-color)" stroke-width="3" stroke-linecap="round" />
              <circle cx="32" cy="32" r="4" fill="var(--t-color)" />
            </g>
          </svg>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="number" value="${val}" />
        </div>`;
    },

    toggle(f, ctx) {
      const m = toneMeta(f, ctx);
      const checked = Boolean(f.default_value);
      return `
        <label class="lg-tone-box ${m.toneCls} p-2.5 flex items-center justify-between gap-3 ${m.ro ? "opacity-75 cursor-not-allowed" : "cursor-pointer"}">
          <span class="text-xs">${esc(f.label)}${m.badge}</span>
          <span class="lg-switch">
            <input type="checkbox" data-tpl-field="${esc(f.name)}" data-tpl-kind="boolean" ${checked ? "checked" : ""} ${m.roAttr} />
            <span class="lg-switch-track"></span>
            <span class="lg-switch-dot"></span>
          </span>
        </label>`;
    },

    select(f, ctx) {
      const m = toneMeta(f, ctx);
      const opts = (f.widget?.options || []).map((o) => {
        const [val, label] = Array.isArray(o) ? o : [o, o];
        return `<option value="${esc(val)}" ${String(f.default_value ?? "") === String(val) ? "selected" : ""}>${esc(label)}</option>`;
      }).join("");
      return `
        <div class="${m.toneCls}">
          <label class="block text-xs mb-1">${esc(f.label)}${m.badge}</label>
          <select data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(f.kind || "text")}" ${m.roAttr}
            style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}" class="lg-input mono">${opts}</select>
        </div>`;
    },

    multi_select(f, ctx) {
      const m = toneMeta(f, ctx);
      const initial = Array.isArray(f.default_value) ? f.default_value : [];
      const opts = (f.widget?.options || []).map((o) => {
        const [val, label] = Array.isArray(o) ? o : [o, o];
        const active = initial.includes(val);
        return `<button type="button" ${m.roAttr} data-ms-item="${esc(val)}" data-ms-active="${active ? "1" : "0"}"
          class="lg-pill ${active ? "lg-pill-on" : ""}">${esc(label)}</button>`;
      }).join("");
      return `
        <div class="lg-tone-box ${m.toneCls} p-2.5 space-y-1.5" data-widget-multiselect="${esc(f.name)}">
          <div class="text-xs">${esc(f.label)}${m.badge}</div>
          <div class="flex flex-wrap gap-1.5">${opts}</div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="json" value="${esc(JSON.stringify(initial))}" />
        </div>`;
    },

    tag_chips(f, ctx) {
      const m = toneMeta(f, ctx);
      const initial = Array.isArray(f.default_value) ? f.default_value : [];
      return `
        <div class="${m.toneCls} space-y-1.5" data-widget-chips="${esc(f.name)}" data-ro="${m.ro ? "1" : "0"}">
          <label class="block text-xs">${esc(f.label)}${m.badge}</label>
          <div class="lg-tone-box p-2 flex flex-wrap gap-1.5">
            <div class="flex flex-wrap gap-1.5" data-chips-list="${esc(f.name)}"></div>
            <input type="text" data-chips-input="${esc(f.name)}" placeholder="Add & press Enter..." ${m.roAttr}
              class="${m.ro ? "hidden" : ""} flex-1 min-w-[110px] bg-transparent text-xs mono focus:outline-none" />
          </div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="json" value="${esc(JSON.stringify(initial))}" />
        </div>`;
    },

    key_picker(f, ctx) {
      const m = toneMeta(f, ctx);
      const keys = ctx?.keys || [];
      const opts = keys.map((k) => `<option value="${esc(k.pubkey)}" ${String(f.default_value ?? "") === k.pubkey ? "selected" : ""}>${esc(k.sigil)} ${esc(k.label)}</option>`).join("");
      return `
        <div class="${m.toneCls} space-y-1.5">
          <label class="block text-xs">${esc(f.label)}${m.badge}</label>
          <select data-widget-keypicker="${esc(f.name)}" ${m.roAttr} style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}" class="lg-input mono">
            ${opts}<option value="__custom__">Custom pubkey...</option>
          </select>
          <input type="text" data-tpl-field="${esc(f.name)}" data-tpl-kind="pubkey" value="${esc(f.default_value || (keys[0]?.pubkey ?? ""))}"
            placeholder="Paste base64url pubkey" class="hidden lg-input mono" />
        </div>`;
    },

    file_base64(f, ctx) {
      const m = toneMeta(f, ctx);
      return `
        <div class="lg-tone-box ${m.toneCls} p-2.5 space-y-1.5" data-widget-file="${esc(f.name)}">
          <label class="block text-xs">${esc(f.label)}${m.badge} <span class="lg-muted mono">(base64url)</span></label>
          <input type="file" data-file-input="${esc(f.name)}" ${m.roAttr} class="${m.ro ? "hidden" : ""} text-xs lg-muted" />
          <input type="text" data-tpl-field="${esc(f.name)}" data-tpl-kind="binary" ${m.roAttr} value="${esc(f.default_value ?? "")}" placeholder="Or paste base64url bytes" class="lg-input mono" />
        </div>`;
    },

    datetime(f, ctx) {
      const m = toneMeta(f, ctx);
      const ms = Number(f.default_value || Date.now());
      const d = new Date(ms);
      const display = Number.isNaN(d.getTime()) ? "Select date & time..." : d.toLocaleString();
      return `
        <div class="${m.toneCls} space-y-1.5 relative" data-widget-datetime="${esc(f.name)}">
          <div class="flex items-center justify-between">
            <label class="block text-xs">${esc(f.label)}${m.badge}</label>
            <span class="text-[10px] mono" style="color:var(--t-color)" data-dt-epoch="${esc(f.name)}">${ms}</span>
          </div>
          <div class="flex items-center gap-1.5">
            <button type="button" ${m.roAttr} data-dt-toggle="${esc(f.name)}" class="lg-input mono flex-1 text-left flex items-center justify-between gap-2" style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}">
              <span data-dt-display="${esc(f.name)}">${esc(display)}</span>
              <span style="color:var(--t-color)">📅</span>
            </button>
            <button type="button" ${m.roAttr} data-dt-quick="now" class="lg-btn lg-btn-secondary px-2 py-1.5 text-[10px]">Now</button>
            <button type="button" ${m.roAttr} data-dt-quick="86400000" class="lg-btn lg-btn-secondary px-2 py-1.5 text-[10px]">+24h</button>
          </div>
          <div data-dt-popover="${esc(f.name)}" class="hidden lg-card z-30 mt-1 p-3 shadow-2xl space-y-2.5" style="border-color:var(--t-color)">
            <div class="flex items-center justify-between">
              <button type="button" data-dt-prev-month class="lg-btn lg-btn-secondary px-2 py-0.5">&lsaquo;</button>
              <span data-dt-month-label class="text-xs font-semibold" style="color:var(--t-color)"></span>
              <button type="button" data-dt-next-month class="lg-btn lg-btn-secondary px-2 py-0.5">&rsaquo;</button>
            </div>
            <div class="grid grid-cols-7 gap-1 text-center text-[10px] lg-muted mono"><span>Su</span><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span></div>
            <div data-dt-days class="grid grid-cols-7 gap-1 text-center text-xs"></div>
            <div class="flex items-center justify-between gap-2 pt-2" style="border-top:var(--lg-bw) solid var(--lg-border)">
              <div class="flex items-center gap-1 text-xs mono">
                <input type="number" min="0" max="23" data-dt-hour class="lg-input w-12 text-center" />
                <span>:</span>
                <input type="number" min="0" max="59" data-dt-min class="lg-input w-12 text-center" />
              </div>
              <button type="button" data-dt-done class="lg-btn text-xs" style="background:var(--t-color);color:var(--t-text)">Done</button>
            </div>
          </div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="number" value="${ms}" />
        </div>`;
    },

    textarea(f, ctx) {
      const m = toneMeta(f, ctx);
      return `
        <div class="${m.toneCls}">
          <label class="block text-xs mb-1">${esc(f.label)}${m.badge}</label>
          <textarea rows="2" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(f.kind || "text")}" ${m.roAttr}
            style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}" class="lg-input mono">${esc(f.default_value ?? "")}</textarea>
        </div>`;
    },
  };

  function hydrate(container) {
    container.querySelectorAll("[data-widget-slider]").forEach((el) => {
      el.addEventListener("input", () => {
        const out = container.querySelector(`[data-slider-readout="${el.dataset.widgetSlider}"]`);
        if (out) out.textContent = el.value;
      });
    });

    container.querySelectorAll("[data-widget-dial-root]").forEach((root) => {
      const name = root.dataset.widgetDialRoot;
      const min = Number(root.dataset.min), max = Number(root.dataset.max), step = Number(root.dataset.step);
      const hidden = root.querySelector(`[data-tpl-field="${name}"]`);
      const readout = root.querySelector(`[data-dial-readout="${name}"]`);
      const needle = root.querySelector(`[data-dial-needle="${name}"]`);
      const setVal = (next) => {
        const clamped = Math.min(max, Math.max(min, next));
        hidden.value = clamped;
        if (readout) readout.textContent = clamped;
        const pct = max > min ? (clamped - min) / (max - min) : 0;
        if (needle) needle.setAttribute("transform", `rotate(${-135 + pct * 270} 32 32)`);
      };
      root.querySelector(`[data-dial-dec="${name}"]`)?.addEventListener("click", () => setVal(Number(hidden.value) - step));
      root.querySelector(`[data-dial-inc="${name}"]`)?.addEventListener("click", () => setVal(Number(hidden.value) + step));
    });

    container.querySelectorAll("[data-widget-multiselect]").forEach((wrap) => {
      const hidden = wrap.querySelector(`[data-tpl-field="${wrap.dataset.widgetMultiselect}"]`);
      wrap.querySelectorAll("[data-ms-item]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const active = btn.dataset.msActive === "1";
          btn.dataset.msActive = active ? "0" : "1";
          btn.className = `lg-pill ${!active ? "lg-pill-on" : ""}`;
          hidden.value = JSON.stringify(Array.from(wrap.querySelectorAll('[data-ms-active="1"]')).map((b) => b.dataset.msItem));
        });
      });
    });

    container.querySelectorAll("[data-widget-chips]").forEach((wrap) => {
      const name = wrap.dataset.widgetChips;
      const hidden = wrap.querySelector(`[data-tpl-field="${name}"]`);
      const list = wrap.querySelector(`[data-chips-list="${name}"]`);
      const input = wrap.querySelector(`[data-chips-input="${name}"]`);
      const isRo = wrap.dataset.ro === "1";
      let chips = [];
      try { chips = JSON.parse(hidden.value || "[]"); } catch (_) { chips = []; }
      const redraw = () => {
        hidden.value = JSON.stringify(chips);
        list.innerHTML = "";
        chips.forEach((c, idx) => {
          const pill = document.createElement("span");
          pill.className = "lg-pill lg-pill-on mono inline-flex items-center gap-1";
          pill.innerHTML = isRo ? esc(c) : `${esc(c)} <button type="button">&times;</button>`;
          if (!isRo) pill.querySelector("button").addEventListener("click", () => { chips.splice(idx, 1); redraw(); });
          list.appendChild(pill);
        });
      };
      input.addEventListener("keydown", (e) => {
        if (e.key === "Enter" || e.key === ",") {
          e.preventDefault();
          const v = input.value.replace(/,/g, "").trim();
          if (v && !chips.includes(v)) chips.push(v);
          input.value = "";
          redraw();
        }
      });
      redraw();
    });

    container.querySelectorAll("[data-widget-keypicker]").forEach((sel) => {
      const inp = container.querySelector(`[data-tpl-field="${sel.dataset.widgetKeypicker}"]`);
      sel.addEventListener("change", () => {
        if (sel.value === "__custom__") inp.classList.remove("hidden");
        else { inp.classList.add("hidden"); inp.value = sel.value; }
      });
    });

    container.querySelectorAll("[data-file-input]").forEach((fileInput) => {
      const target = container.querySelector(`[data-tpl-field="${fileInput.dataset.fileInput}"]`);
      fileInput.addEventListener("change", async () => {
        const file = fileInput.files?.[0];
        if (!file) return;
        target.value = toBase64Url(new Uint8Array(await file.arrayBuffer()));
      });
    });

    container.querySelectorAll("[data-widget-datetime]").forEach((wrap) => {
      const name = wrap.dataset.widgetDatetime;
      const target = wrap.querySelector(`[data-tpl-field="${name}"]`);
      const displayEl = wrap.querySelector(`[data-dt-display="${name}"]`);
      const epochEl = wrap.querySelector(`[data-dt-epoch="${name}"]`);
      const popover = wrap.querySelector(`[data-dt-popover="${name}"]`);
      const monthLabel = wrap.querySelector("[data-dt-month-label]");
      const daysGrid = wrap.querySelector("[data-dt-days]");
      const hourInput = wrap.querySelector("[data-dt-hour]");
      const minInput = wrap.querySelector("[data-dt-min]");

      let selected = new Date(Number(target.value || Date.now()));
      if (Number.isNaN(selected.getTime())) selected = new Date();
      let viewYear = selected.getFullYear(), viewMonth = selected.getMonth();

      const syncOutputs = () => {
        target.value = selected.getTime();
        if (epochEl) epochEl.textContent = selected.getTime();
        if (displayEl) displayEl.textContent = selected.toLocaleString();
        hourInput.value = String(selected.getHours()).padStart(2, "0");
        minInput.value = String(selected.getMinutes()).padStart(2, "0");
      };

      const renderCal = () => {
        const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        monthLabel.textContent = `${months[viewMonth]} ${viewYear}`;
        daysGrid.innerHTML = "";
        const firstDay = new Date(viewYear, viewMonth, 1).getDay();
        const daysInMonth = new Date(viewYear, viewMonth + 1, 0).getDate();
        for (let i = 0; i < firstDay; i++) daysGrid.appendChild(document.createElement("span"));
        for (let d = 1; d <= daysInMonth; d++) {
          const btn = document.createElement("button");
          btn.type = "button";
          const isSel = selected.getFullYear() === viewYear && selected.getMonth() === viewMonth && selected.getDate() === d;
          btn.className = "py-1 rounded-md mono text-xs cursor-pointer";
          if (isSel) { btn.style.background = "var(--t-color)"; btn.style.color = "var(--t-text)"; btn.style.fontWeight = "700"; }
          btn.textContent = d;
          btn.addEventListener("click", () => { selected.setFullYear(viewYear, viewMonth, d); syncOutputs(); renderCal(); });
          daysGrid.appendChild(btn);
        }
      };

      wrap.querySelector(`[data-dt-toggle="${name}"]`).addEventListener("click", () => { popover.classList.toggle("hidden"); renderCal(); });
      wrap.querySelector("[data-dt-done]").addEventListener("click", () => popover.classList.add("hidden"));
      wrap.querySelector("[data-dt-prev-month]").addEventListener("click", () => { viewMonth -= 1; if (viewMonth < 0) { viewMonth = 11; viewYear -= 1; } renderCal(); });
      wrap.querySelector("[data-dt-next-month]").addEventListener("click", () => { viewMonth += 1; if (viewMonth > 11) { viewMonth = 0; viewYear += 1; } renderCal(); });
      hourInput.addEventListener("input", () => { selected.setHours(Math.min(23, Math.max(0, Number(hourInput.value || 0)))); syncOutputs(); });
      minInput.addEventListener("input", () => { selected.setMinutes(Math.min(59, Math.max(0, Number(minInput.value || 0)))); syncOutputs(); });
      wrap.querySelectorAll("[data-dt-quick]").forEach((q) => {
        q.addEventListener("click", () => {
          const mode = q.dataset.dtQuick;
          selected = mode === "now" ? new Date() : new Date(Date.now() + Number(mode));
          viewYear = selected.getFullYear(); viewMonth = selected.getMonth();
          syncOutputs(); renderCal();
        });
      });
      syncOutputs();
    });
  }

  function renderItem(item, ctx) {
    if (Array.isArray(item?.entries) || item?.type === "panel" || item?.type === "block") {
      const m = toneMeta(item, ctx);
      return drawPanel({
        label: item.label || "Panel",
        tone: m.tone,
        badge: m.badge,
        collapsible: item.collapsible,
        collapsed: item.collapsed,
        body: (item.entries || []).map((child) => renderItem(child, ctx)).join(""),
      });
    }
    const wType = item?.widget?.type || "default";
    const fn = renderers[wType] || renderers.default;
    return fn(item, ctx);
  }

  function renderFields(container, fields, ctx = {}) {
    container.innerHTML = (fields || []).map((item) => renderItem(item, ctx)).join("");
    container.querySelectorAll("[data-panel-toggle]").forEach((hdr) => {
      hdr.addEventListener("click", () => {
        const body = hdr.closest("[data-widget-panel]")?.querySelector("[data-panel-body]");
        const arrow = hdr.querySelector("[data-panel-arrow]");
        if (!body) return;
        const hidden = body.classList.toggle("hidden");
        if (arrow) arrow.textContent = hidden ? "+" : "−";
      });
    });
    hydrate(container);
  }

  function collectValues(container) {
    const obj = {};
    container.querySelectorAll("[data-tpl-field]").forEach((el) => {
      const key = el.dataset.tplField, kind = el.dataset.tplKind || "text";
      if (el.type === "checkbox" || kind === "boolean") obj[key] = el.checked;
      else if (kind === "number") obj[key] = Number(el.value);
      else if (kind === "json") { try { obj[key] = JSON.parse(el.value || "null"); } catch (_) { obj[key] = el.value; } }
      else if (kind === "pubkey_list") obj[key] = el.value.split(/[\n,]+/).map((s) => s.trim()).filter(Boolean);
      else obj[key] = el.value;
    });
    return obj;
  }


  function drawSigTree(sigs) {
    const items = sigs || [];
    if (!items.length) return '<div class="text-xs lg-muted mono">No signatures</div>';
    const order = ["author", "usher", "quorum", "observer", "other"];
    const sigPalette = {
      author: activeTheme.accent,
      usher: "#818cf8",
      quorum: "#c084fc",
      observer: activeTheme.warn,
      other: activeTheme.muted,
    };
    const grouped = {};
    items.forEach((s) => {
      const k = order.includes(s.t) ? s.t : "other";
      (grouped[k] = grouped[k] || []).push(s);
    });
    return `
      <div class="space-y-2">
        ${order.filter((k) => grouped[k]?.length).map((role) => {
          const color = sigPalette[role] || activeTheme.accent;
          const leaves = grouped[role].map((s) => `
            <div class="flex items-center justify-between gap-2 text-[11px] mono py-0.5">
              <span class="truncate"><span style="color:${color}">├─</span> ${esc(s.key?.key ? s.key.key.slice(0, 14) + "…" : role)}</span>
              <span class="lg-muted shrink-0">${esc((s.sig || "").slice(0, 18))}…</span>
            </div>`).join("");
          return `
            <div style="--sig-color:${color}">
              <div class="flex items-center gap-1.5 text-[11px] font-semibold mono" style="color:${color}">
                <span class="w-2 h-2 rounded-full inline-block" style="background:${color}"></span>
                <span>${role} (${grouped[role].length})</span>
              </div>
              <div class="lg-sig-branch mt-1">${leaves}</div>
            </div>`;
        }).join("")}
      </div>`;
  }

  applyThemeVars(activeTheme);

  global.LGatewayUI = {
    THEMES,
    registerTheme(id, theme) { THEMES[id] = { ...theme, id }; },
    getTheme: () => activeTheme,
    setTheme(themeOrName) {
      const next = typeof themeOrName === "string" ? THEMES[themeOrName] : themeOrName;
      if (next) applyThemeVars(next);
      return activeTheme;
    },
    drawHeader,
    drawTabs,
    drawPanel,
    drawButton,
    drawModal,
    drawSigTree,
    renderers,
    registerWidget(typeName, fn) { renderers[typeName] = fn; },
    renderFields,
    collectValues,
  };
  global.LGatewayWidgets = global.LGatewayUI;
})(window);
