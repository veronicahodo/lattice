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
      disabled: "#475569",
      disabledText: "#94a3b8",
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
      disabled: "#94a3b8",
      disabledText: "#475569",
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
      disabled: "#737373",
      disabledText: "#000000",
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
        --lg-disabled: #475569; --lg-disabled-text: #94a3b8;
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
      .lg-tone-disabled { --t-color: var(--lg-disabled); --t-text: var(--lg-disabled-text); opacity: .72; }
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
      .lg-switch-track { box-sizing: border-box; width: 38px; height: 22px; border-radius: 999px; background: var(--lg-surface-hover); border: var(--lg-bw) solid var(--t-color, var(--lg-border)); transition: background .2s ease, border-color .2s ease; }
      .lg-switch-dot { position: absolute; left: 3px; top: 50%; width: 16px; height: 16px; border-radius: 999px; background: var(--lg-muted); transform: translate(0, -50%); transition: transform .2s ease, background .2s ease; }
      .lg-switch input:checked + .lg-switch-track { background: var(--t-color, var(--lg-accent)); border-color: var(--t-color, var(--lg-accent)); }
      .lg-switch input:checked + .lg-switch-track + .lg-switch-dot { transform: translate(16px, -50%); background: var(--t-text, var(--lg-accent-text)); }
      .lg-tone-disabled .lg-switch-track { background: var(--lg-surface-alt); border-color: var(--lg-disabled); }
      .lg-tone-disabled .lg-switch input:checked + .lg-switch-track { background: var(--lg-disabled); border-color: var(--lg-disabled); }
      .lg-progress-track { background: var(--lg-surface-hover); border: var(--lg-bw) solid var(--lg-border); border-radius: 999px; overflow: hidden; box-sizing: border-box; }
      .lg-progress-fill { height: 100%; background: var(--lg-accent); border-radius: 999px; transition: width .2s ease; }
      .lg-sig-branch { border-left: 2px solid var(--sig-color, var(--lg-border)); padding-left: 10px; margin-left: 6px; }
      .lg-dense .lg-input { padding: 4px 8px; font-size: 11px; }
      .lg-dense .lg-tone-box { padding: 6px 8px; }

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
    r.setProperty("--lg-disabled", activeTheme.disabled || "#475569");
    r.setProperty("--lg-disabled-text", activeTheme.disabledText || "#94a3b8");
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
    const isDisabled = Boolean(f?.disabled || f?.widget?.disabled || f?.tone === "disabled" || f?.widget?.tone === "disabled");
    const tone = isDisabled ? "disabled" : (f?.tone || f?.widget?.tone || "normal");
    const toneCls =
      tone === "disabled"
        ? "lg-tone-disabled"
        : tone === "warn"
        ? "lg-tone-warn"
        : tone === "critical"
        ? "lg-tone-critical"
        : "lg-tone-normal";
    const show = Boolean(f?.showBadge ?? f?.widget?.showBadge ?? ctx?.showBadges);
    const ro = Boolean(isDisabled || f?.readOnly || f?.widget?.readOnly || ctx?.readOnly);
    const badge = show && tone !== "normal"
      ? `<span class="ml-1.5 px-1.5 py-0.5 rounded text-[10px] font-bold uppercase" style="background:var(--t-color);color:var(--t-text)">${tone}</span>`
      : "";
    const src = f?.sourceScope
      ? `<span class="relative inline-flex items-center group ml-1.5 cursor-help"><span class="px-1 py-0.5 rounded text-[10px] mono leading-none" style="background:var(--lg-surface-hover);border:var(--lg-bw) solid var(--lg-border);color:var(--lg-accent)">↗</span><span class="hidden group-hover:block absolute left-0 bottom-full mb-1 px-2 py-1 rounded text-[10px] mono whitespace-nowrap shadow-xl z-30" style="background:var(--lg-surface);border:var(--lg-bw) solid var(--lg-accent);color:var(--lg-text)">${esc(f.sourceScope)}${f?.bind ? "::" + esc(String(f.bind).replace(/^.*::/, "")) : ""}</span></span>`
      : "";
    const lock = ro && !isDisabled ? `<span class="inline-block w-1.5 h-1.5 rounded-full ml-1.5 opacity-30 align-middle" style="background:var(--lg-muted)" title="Read-only"></span>` : "";
    const iconName = f?.icon || f?.widget?.icon || "";
    const icon = iconName && typeof global.drawIcon === "function"
      ? `<span class="inline-flex items-center mr-1.5 align-middle" style="color:var(--t-color)">${global.drawIcon(iconName, { size: 13 })}</span>`
      : "";
    return { tone, toneCls, icon, badge: badge + src + lock, ro, isDisabled, roAttr: ro ? "disabled" : "" };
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

  function drawPanel({ label, icon = "", body, tone = "normal", collapsible = true, collapsed = false, dense = false, badge = "" }) {
    const iconHtml = icon && typeof global.drawIcon === "function"
      ? `<span class="inline-flex items-center mr-1.5 align-middle">${global.drawIcon(icon, { size: 15 })}</span>`
      : "";
    const toneCls = tone === "disabled" ? "lg-tone-disabled" : tone === "warn" ? "lg-tone-warn" : tone === "critical" ? "lg-tone-critical" : "lg-tone-normal";
    return `
      <section class="col-span-12 lg-panel ${toneCls} ${dense ? "lg-dense" : ""}" style="border-color:var(--t-color, var(--lg-border))" data-widget-panel>
        <div class="lg-panel-hdr px-3.5 py-2.5 flex items-center justify-between gap-2 ${collapsible ? "cursor-pointer" : ""}" ${collapsible ? "data-panel-toggle" : ""}>
          <div class="text-xs font-semibold tracking-wide flex items-center" style="color:var(--t-color)">${iconHtml}<span>${esc(label)}</span>${badge}</div>
          ${collapsible ? `<span class="text-xs lg-muted mono" data-panel-arrow>${collapsed ? "+" : "−"}</span>` : ""}
        </div>
        <div class="${dense ? "p-2.5 gap-2" : "p-3.5 gap-3"} grid grid-cols-1 md:grid-cols-12 items-stretch ${collapsed ? "hidden" : ""}" data-panel-body>${body}</div>
      </section>`;
  }

  function drawButton({ id = "", label, variant = "primary", tone = "normal", type = "button", extra = "" }) {
    const toneCls = tone === "disabled" ? "lg-tone-disabled" : tone === "warn" ? "lg-tone-warn" : tone === "critical" ? "lg-tone-critical" : "lg-tone-normal";
    if (variant === "primary") {
      return `<button ${id ? `id="${esc(id)}"` : ""} type="${esc(type)}" class="lg-btn ${toneCls}" style="background:var(--t-color);color:var(--t-text)" ${extra}>${esc(label)}</button>`;
    }
    const borderStyle = tone === "normal" ? "" : `style="border-color:var(--t-color);color:var(--t-color)"`;
    return `<button ${id ? `id="${esc(id)}"` : ""} type="${esc(type)}" class="lg-btn lg-btn-secondary ${toneCls}" ${borderStyle} ${extra}>${esc(label)}</button>`;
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
  function coerceNumeric(val, fallback = 0) {
    if (typeof val === "number") return Number.isFinite(val) ? val : fallback;
    if (typeof val === "boolean") return val ? 1 : 0;
    if (typeof val === "string") {
      const trimmed = val.trim();
      if (!trimmed) return fallback;
      const direct = Number(trimmed);
      if (Number.isFinite(direct)) return direct;
      const parsed = parseFloat(trimmed);
      if (Number.isFinite(parsed)) return parsed;
    }
    return fallback;
  }

  function hasNumericValue(val) {
    if (typeof val === "number") return Number.isFinite(val);
    if (typeof val === "boolean") return true;
    if (typeof val === "string") {
      const t = val.trim();
      return t.length > 0 && Number.isFinite(parseFloat(t));
    }
    return false;
  }

  const renderers = {
    default(f, ctx) {
      const rawK = (f.kind || f.data_type || f.widget?.data_type || "string").toLowerCase();
      const k = rawK === "text" ? "string" : rawK;
      if (k === "boolean") return renderers.toggle(f, ctx);
      const m = toneMeta(f, ctx);
      const borderStyle = m.tone === "normal" ? "" : `style="border-color:var(--t-color)"`;
      if (k === "json" || k === "pubkey_list") {
        const val = k === "json"
          ? (typeof f.default_value === "string" ? f.default_value : JSON.stringify(f.default_value ?? [], null, 2))
          : Array.isArray(f.default_value) ? f.default_value.join(", ") : String(f.default_value ?? "");
        return `
          <div class="${m.toneCls} h-full flex flex-col justify-center">
            <label class="block text-xs mb-1">${m.icon}${esc(f.label)}${m.badge} <span class="lg-muted mono">(${esc(k)})</span></label>
            <textarea rows="2" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" ${m.roAttr} ${borderStyle} class="lg-input mono">${esc(val)}</textarea>
          </div>`;
      }
      const isInt = k === "number" || k === "int" || k === "integer";
      const isFloat = k === "float" || k === "decimal" || k === "double";
      const inputType = isInt || isFloat ? "number" : "text";
      const stepAttr = isFloat ? 'step="any"' : isInt ? 'step="1"' : "";
      let valAttr = f.default_value === null || f.default_value === undefined
        ? ""
        : (typeof f.default_value === "object" ? JSON.stringify(f.default_value) : String(f.default_value));
      if (inputType === "number") {
        valAttr = hasNumericValue(f.default_value) ? String(coerceNumeric(f.default_value, "")) : "";
      }
      return `
        <div class="${m.toneCls} h-full flex flex-col justify-center">
          <label class="block text-xs mb-1">${m.icon}${esc(f.label)}${m.badge} <span class="lg-muted mono">(${esc(k)})</span></label>
          <input type="${inputType}" ${stepAttr} data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" value="${esc(valAttr)}" ${m.roAttr} ${borderStyle} class="lg-input mono" />
        </div>`;
    },

    input(f, ctx) {
      return renderers.default(f, ctx);
    },

    slider(f, ctx) {
      const m = toneMeta(f, ctx);
      const min = coerceNumeric(f.widget?.min, 0);
      const rawMax = coerceNumeric(f.widget?.max, 100);
      const max = rawMax >= min ? rawMax : min + 100;
      const kind = (f.kind || f.data_type || "number").toLowerCase();
      const rawStep = f.widget?.step;
      const hasVal = hasNumericValue(f.default_value);
      const val = hasVal ? coerceNumeric(f.default_value, min) : min;
      const step = rawStep !== undefined && rawStep !== ""
        ? coerceNumeric(rawStep, 1)
        : (kind === "float" || kind === "decimal" || !Number.isInteger(val) ? "any" : 1);
      const sliderPos = Math.min(max, Math.max(min, val));
      const readoutText = hasVal ? val : "—";
      const outKind = kind === "float" || kind === "decimal" || kind === "double" ? kind : "number";
      return `
        <div class="lg-tone-box ${m.toneCls} p-2.5 space-y-1.5 h-full flex flex-col justify-center">
          <div class="flex items-center justify-between text-xs">
            <span>${m.icon}${esc(f.label)}${m.badge}</span>
            <span class="mono font-semibold" style="color:var(--t-color)" data-slider-readout="${esc(f.name)}">${esc(readoutText)}</span>
          </div>
          <input type="range" min="${min}" max="${max}" step="${step}" value="${esc(sliderPos)}"
            data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(outKind)}" data-widget-slider="${esc(f.name)}" ${m.roAttr}
            class="w-full cursor-pointer" style="accent-color:var(--t-color)" />
          <div class="flex justify-between text-[10px] lg-muted mono"><span>${min}</span><span>${max}</span></div>
        </div>`;
    },

    dial(f, ctx) {
      const m = toneMeta(f, ctx);
      const min = coerceNumeric(f.widget?.min, 0);
      const rawMax = coerceNumeric(f.widget?.max, 100);
      const max = rawMax >= min ? rawMax : min + 100;
      const kind = (f.kind || f.data_type || "number").toLowerCase();
      const step = coerceNumeric(f.widget?.step, kind === "float" || kind === "decimal" ? 0.1 : 1) || 1;
      const unit = f.widget?.unit ? ` ${esc(f.widget.unit)}` : "";
      const hasVal = hasNumericValue(f.default_value);
      const val = hasVal ? coerceNumeric(f.default_value, min) : min;
      const pct = max > min ? Math.min(1, Math.max(0, (val - min) / (max - min))) : 0;
      const angle = -135 + pct * 270;
      const readoutText = hasVal ? val : "—";
      const outKind = kind === "float" || kind === "decimal" || kind === "double" ? kind : "number";
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 flex items-center justify-between gap-4 h-full" data-widget-dial-root="${esc(f.name)}" data-min="${min}" data-max="${max}" data-step="${step}">
          <div>
            <div class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</div>
            <div class="text-sm font-semibold mono mt-0.5" style="color:var(--t-color)"><span data-dial-readout="${esc(f.name)}">${esc(readoutText)}</span>${unit}</div>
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
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(outKind)}" value="${esc(val)}" />
        </div>`;
    },

    toggle(f, ctx) {
      const m = toneMeta(f, ctx);
      const checked = Boolean(f.default_value);
      return `
        <label class="lg-tone-box ${m.toneCls} p-2.5 flex items-center justify-between gap-3 h-full ${m.ro ? "cursor-not-allowed" : "cursor-pointer"}">
          <span class="text-xs">${m.icon}${esc(f.label)}${m.badge}</span>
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
        <div class="${m.toneCls} h-full flex flex-col justify-center">
          <label class="block text-xs mb-1">${m.icon}${esc(f.label)}${m.badge}</label>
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
          <div class="text-xs">${m.icon}${esc(f.label)}${m.badge}</div>
          <div class="flex flex-wrap gap-1.5">${opts}</div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="json" value="${esc(JSON.stringify(initial))}" />
        </div>`;
    },

    tag_chips(f, ctx) {
      const m = toneMeta(f, ctx);
      const initial = Array.isArray(f.default_value)
        ? f.default_value.map((x) => String(x).trim()).filter(Boolean)
        : typeof f.default_value === "string"
        ? f.default_value.split(",").map((s) => s.trim()).filter(Boolean)
        : (f.default_value !== undefined && f.default_value !== null && f.default_value !== "" ? [String(f.default_value)] : []);
      return `
        <div class="${m.toneCls} space-y-1.5" data-widget-chips="${esc(f.name)}" data-ro="${m.ro ? "1" : "0"}">
          <label class="block text-xs">${m.icon}${esc(f.label)}${m.badge}</label>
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
          <label class="block text-xs">${m.icon}${esc(f.label)}${m.badge}</label>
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
          <label class="block text-xs">${m.icon}${esc(f.label)}${m.badge} <span class="lg-muted mono">(base64url)</span></label>
          <input type="file" data-file-input="${esc(f.name)}" ${m.roAttr} class="${m.ro ? "hidden" : ""} text-xs lg-muted" />
          <input type="text" data-tpl-field="${esc(f.name)}" data-tpl-kind="binary" ${m.roAttr} value="${esc(f.default_value ?? "")}" placeholder="Or paste base64url bytes" class="lg-input mono" />
        </div>`;
    },

    datetime(f, ctx) {
      const m = toneMeta(f, ctx);
      const isUnixMs = f.name === "at" || f.widget?.unit === "ms";
      const rawVal = Number(f.default_value);
      const genesisMs = global.LGatewayTime ? global.LGatewayTime.getGenesisMs() : 0;
      let ms = Date.now();
      let storedVal = rawVal;
      let display = "Select date & time...";
      let badgeVal = "";
      if (isUnixMs) {
        ms = Number.isFinite(rawVal) && rawVal > 0 ? rawVal : Date.now();
        storedVal = ms;
        const d = new Date(ms);
        display = Number.isNaN(d.getTime()) ? "Invalid date" : d.toLocaleString();
        badgeVal = `${ms} ms`;
      } else if (m.ro) {
        const gt = Number.isFinite(rawVal) && rawVal >= 0 ? rawVal : 0;
        storedVal = gt;
        badgeVal = global.LGatewayTime ? global.LGatewayTime.formatGTShort(gt) : `GT[${gt}]`;
        if (gt === 0) {
          display = genesisMs > 0 ? new Date(genesisMs).toLocaleString() : "Genesis (GT 0)";
        } else if (genesisMs > 0) {
          const convMs = global.LGatewayTime.micromarksToMs(gt);
          const d = new Date(convMs);
          display = !Number.isNaN(d.getTime()) && Math.abs(convMs) < 8.64e15 ? d.toLocaleString() : badgeVal;
        } else {
          display = badgeVal;
        }
      } else {
        const hasValidGt = Number.isFinite(rawVal) && rawVal > 0 && rawVal < 100000000000000;
        ms = hasValidGt && genesisMs > 0 ? global.LGatewayTime.micromarksToMs(rawVal) : Date.now();
        const d = new Date(ms);
        const gt = global.LGatewayTime ? global.LGatewayTime.msToMicromarks(ms) : ms;
        storedVal = gt;
        display = Number.isNaN(d.getTime()) ? "Select date & time..." : d.toLocaleString();
        badgeVal = global.LGatewayTime ? global.LGatewayTime.formatGTShort(gt) : String(gt);
      }
      return `
        <div class="${m.toneCls} space-y-1.5 relative" data-widget-datetime="${esc(f.name)}" data-dt-ro="${m.ro ? "1" : "0"}" data-dt-unit="${isUnixMs ? "ms" : "gt"}">
          <div class="flex items-center justify-between">
            <label class="block text-xs">${m.icon}${esc(f.label)}${m.badge}</label>
            <span class="text-[10px] mono" style="color:var(--t-color)" data-dt-epoch="${esc(f.name)}">${esc(badgeVal)}</span>
          </div>
          <div class="flex items-center gap-1.5">
            <button type="button" ${m.roAttr} data-dt-toggle="${esc(f.name)}" class="lg-input mono flex-1 text-left flex items-center justify-between gap-2" style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}">
              <span data-dt-display="${esc(f.name)}">${esc(display)}</span>
              <span style="color:var(--t-color)">📅</span>
            </button>
            ${m.ro ? "" : `<button type="button" data-dt-quick="now" class="lg-btn lg-btn-secondary px-2 py-1.5 text-[10px]">Now</button>
            <button type="button" data-dt-quick="86400000" class="lg-btn lg-btn-secondary px-2 py-1.5 text-[10px]">+24h</button>`}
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
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="number" value="${storedVal}" />
        </div>`;
    },

    button(f, ctx) {
      const m = toneMeta(f, ctx);
      const w = f.widget || {};
      const action = w.action || "scope";
      const scope = w.target_scope ?? "";
      const rt = w.rt ?? "";
      const schema = w.schema ?? "";
      const pinCurrent = Boolean(w.pin_current || action === "pin_and_scope");
      const variant = w.variant || "primary";
      return `
        <div class="${m.toneCls} flex items-center h-full">
          ${drawButton({
            label: f.label || "Open",
            variant,
            tone: m.tone,
            extra: `${m.isDisabled ? "disabled " : ""}data-widget-nav-btn data-nav-action="${esc(action)}" data-nav-scope="${esc(scope)}" data-nav-rt="${esc(rt)}" data-nav-schema="${esc(schema)}" data-nav-pin="${pinCurrent ? "1" : "0"}" style="${variant === "primary" ? "width:100%;background:var(--t-color);color:var(--t-text)" : "width:100%"}"`,
          })}
        </div>`;
    },


    timeseries(f, ctx) {
      const m = toneMeta(f, ctx);
      const pts = Array.isArray(f.history) ? f.history : Array.isArray(f.default_value) ? f.default_value : [];
      const unit = f.widget?.unit ? ` ${esc(f.widget.unit)}` : "";
      const nums = pts.map((p) => Number(p.value)).filter((n) => !Number.isNaN(n));
      let sparkHtml = "";
      if (nums.length >= 2) {
        const min = Math.min(...nums), max = Math.max(...nums);
        const span = max - min || 1;
        const w = 110, h = 24;
        const coords = nums.map((n, i) => {
          const x = (i / (nums.length - 1)) * (w - 4) + 2;
          const y = h - 3 - ((n - min) / span) * (h - 6);
          return `${x.toFixed(1)},${y.toFixed(1)}`;
        }).join(" ");
        sparkHtml = `<svg class="w-28 h-6 shrink-0" viewBox="0 0 ${w} ${h}"><polyline fill="none" stroke="var(--t-color)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="${coords}" /></svg>`;
      }
      const rows = pts.slice().reverse().map((p, idx) => {
        const ts = global.LGatewayTime ? global.LGatewayTime.formatGTShort(p.at || 0) : `GT[${p.at || 0}]`;
        const isLatest = idx === 0;
        return `
          <div class="flex items-center justify-between gap-2 text-[11px] mono py-1 px-2 rounded ${isLatest ? "font-semibold" : "lg-muted"}" style="${isLatest ? "background:var(--lg-surface-hover)" : ""}">
            <span class="truncate">${esc(ts)}</span>
            <span style="${isLatest ? "color:var(--t-color)" : ""}">${esc(p.value)}${unit}</span>
          </div>`;
      }).join("") || '<div class="text-[11px] lg-muted mono py-1">No history points yet.</div>';
      return `
        <div class="lg-tone-box ${m.toneCls} p-2.5 space-y-2">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
            ${sparkHtml}
          </div>
          <div class="max-h-28 overflow-y-auto space-y-0.5">${rows}</div>
        </div>`;
    },


    toolbar(f, ctx) {
      const m = toneMeta(f, ctx);
      const items = f.items || f.widget?.items || [];
      const iconFn = typeof global.drawIcon === "function" ? global.drawIcon : () => "";
      const btns = items.map((it) => {
        const itTone = it.disabled || m.isDisabled ? "disabled" : (it.tone || "normal");
        const itToneCls = itTone === "disabled" ? "lg-tone-disabled" : itTone === "warn" ? "lg-tone-warn" : itTone === "critical" ? "lg-tone-critical" : "lg-tone-normal";
        const action = it.action || "scope";
        const scope = it.target_scope ?? "";
        const rt = it.rt ?? "";
        const schema = it.schema ?? "";
        const pinCurrent = Boolean(it.pin_current || action === "pin_and_scope");
        const variant = it.variant || "secondary";
        const iconHtml = it.icon ? iconFn(it.icon, { size: 14, className: "shrink-0" }) : "";
        const lblHtml = it.label ? `<span>${esc(it.label)}</span>` : "";
        const dis = (it.disabled || m.isDisabled) ? "disabled" : "";
        const styleAttr = variant === "primary"
          ? "background:var(--t-color);color:var(--t-text)"
          : itTone !== "normal"
          ? "border-color:var(--t-color);color:var(--t-color)"
          : "";
        return `<button type="button" ${dis} title="${esc(it.title || it.label || scope || rt)}"
          data-widget-nav-btn data-nav-action="${esc(action)}" data-nav-scope="${esc(scope)}"
          data-nav-rt="${esc(rt)}" data-nav-schema="${esc(schema)}" data-nav-pin="${pinCurrent ? "1" : "0"}"
          class="lg-btn ${variant === "primary" ? "" : "lg-btn-secondary"} ${itToneCls} inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs"
          style="${styleAttr}">${iconHtml}${lblHtml}</button>`;
      }).join("");
      return `
        <div class="lg-tone-box ${m.toneCls} px-3 py-2 flex flex-wrap items-center justify-between gap-2 h-full">
          ${f.label ? `<span class="text-xs font-medium lg-muted shrink-0 inline-flex items-center">${m.icon}${esc(f.label)}</span>` : ""}
          <div class="flex flex-wrap items-center gap-1.5">${btns}</div>
        </div>`;
    },


    video_player(f, ctx) {
      const m = toneMeta(f, ctx);
      const raw = String(f.default_value ?? "").trim();
      const prefix = f.widget?.blob_prefix || "/blob/";
      const q = ctx?.blobQuery ? `?${ctx.blobQuery}` : "";
      let srcUrl = "";
      if (raw) {
        if (raw.startsWith("data:") || raw.startsWith("http")) srcUrl = raw;
        else {
          const base = raw.startsWith("/") ? raw : `${prefix}${encodeURIComponent(raw)}`;
          srcUrl = base.startsWith("/blob/") && q && !base.includes("?") ? `${base}${q}` : base;
        }
      }
      const gated = Boolean(ctx?.imageConsent && !ctx.imageConsent.allowed);
      if (gated && srcUrl) {
        return `
          <div class="lg-tone-box ${m.toneCls} p-3 space-y-2.5 h-full flex flex-col justify-between" data-widget-video-gated>
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
              <span class="text-[10px] lg-muted mono">video hidden</span>
            </div>
            <div class="lg-surface-alt rounded-lg p-5 text-center space-y-3">
              <div class="text-xs lg-muted">Video hidden until you grant permission.</div>
              <div class="flex flex-wrap items-center justify-center gap-2">
                <button type="button" data-img-allow-item class="lg-btn lg-btn-primary px-2.5 py-1 text-xs">Show This Media</button>
                <button type="button" data-img-allow-scope class="lg-btn lg-btn-secondary px-2.5 py-1 text-xs">Allow All in Scope</button>
              </div>
            </div>
          </div>`;
      }
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2.5 h-full flex flex-col justify-between" data-widget-video>
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
          </div>
          ${srcUrl ? `
            <div class="lg-surface-alt rounded-lg overflow-hidden bg-black flex items-center justify-center">
              <video controls preload="metadata" src="${esc(srcUrl)}" class="w-full max-h-96 rounded"></video>
            </div>
          ` : `<div class="lg-surface-alt p-6 text-center text-xs lg-muted">No video attached</div>`}
        </div>`;
    },

    image_gallery(f, ctx) {
      const m = toneMeta(f, ctx);
      const isSingle = Boolean(f.widget?.single);
      const raw = Array.isArray(f.default_value)
        ? f.default_value
        : f.default_value
        ? [f.default_value]
        : [];
      const prefix = f.widget?.blob_prefix || "/blob/";
      const q = ctx?.blobQuery ? `?${ctx.blobQuery}` : "";
      const urls = raw.map((t) => {
        const s = String(t);
        if (s.startsWith("data:") || s.startsWith("http")) return s;
        const base = s.startsWith("/") ? s : `${prefix}${encodeURIComponent(s)}`;
        return base.startsWith("/blob/") && q && !base.includes("?") ? `${base}${q}` : base;
      });
      const gated = Boolean(ctx?.imageConsent && !ctx.imageConsent.allowed);
      if (gated && urls.length) {
        const countText = isSingle ? "1 image" : `${urls.length} image${urls.length === 1 ? "" : "s"}`;
        return `
          <div class="lg-tone-box ${m.toneCls} p-3 space-y-2.5 h-full flex flex-col justify-between" data-widget-gallery-gated>
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
              <span class="text-[10px] lg-muted mono">${countText} hidden</span>
            </div>
            <div class="lg-surface-alt rounded-lg p-5 text-center space-y-3">
              <div class="text-xs lg-muted">Image hidden until you grant permission.</div>
              <div class="flex flex-wrap items-center justify-center gap-2">
                <button type="button" data-img-allow-item class="lg-btn lg-btn-primary px-2.5 py-1 text-xs">Show This Image</button>
                <button type="button" data-img-allow-scope class="lg-btn lg-btn-secondary px-2.5 py-1 text-xs">Allow All in Scope</button>
              </div>
            </div>
          </div>`;
      }
      const thumbs = isSingle ? "" : urls.map((u, i) => `
        <button type="button" data-gal-thumb="${i}" class="w-12 h-12 rounded-lg overflow-hidden shrink-0 cursor-pointer border-2 transition-all ${i === 0 ? "opacity-100" : "opacity-60 hover:opacity-100"}" style="border-color:${i === 0 ? "var(--t-color)" : "var(--lg-border)"}">
          <img src="${esc(u)}" alt="thumb ${i + 1}" class="w-full h-full object-cover" />
        </button>`).join("");
      const counterHtml = isSingle && urls.length
        ? ""
        : `<span class="text-[10px] lg-muted mono" data-gal-counter>${urls.length ? `1 / ${urls.length}` : "0 photos"}</span>`;
      const navHtml = !isSingle && urls.length
        ? `<div class="flex items-center gap-2 overflow-x-auto pb-0.5" data-gal-urls='${esc(JSON.stringify(urls))}'>${thumbs}</div>`
        : "";
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2.5 h-full flex flex-col justify-between" data-widget-gallery>
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
            ${counterHtml}
          </div>
          ${urls.length ? `
            <div class="lg-surface-alt rounded-lg overflow-hidden flex items-center justify-center bg-black/20" style="height:${isSingle ? "220px" : "170px"}">
              <img data-gal-main src="${esc(urls[0])}" alt="${esc(f.label)}" class="max-h-full max-w-full object-contain" />
            </div>
            ${navHtml}
          ` : `<div class="lg-surface-alt p-6 text-center text-xs lg-muted">No images attached</div>`}
        </div>`;
    },

    table(f, ctx) {
      const m = toneMeta(f, ctx);
      const rows = Array.isArray(f.default_value) ? f.default_value : [];
      const cols = Array.isArray(f.widget?.columns) && f.widget.columns.length
        ? f.widget.columns.map((c) => (typeof c === "string" ? { key: c, label: c } : c))
        : rows.length && typeof rows[0] === "object"
        ? Object.keys(rows[0]).map((k) => ({ key: k, label: k }))
        : [];
      const headHtml = cols.map((c) => `<th class="text-left px-2.5 py-1.5 text-[10px] uppercase tracking-wider lg-muted font-semibold" style="border-bottom:var(--lg-bw) solid var(--lg-border)">${esc(c.label)}</th>`).join("");
      const bodyHtml = rows.map((r) => `
        <tr class="hover:bg-white/5">
          ${cols.map((c) => `<td class="px-2.5 py-1.5 text-xs mono" style="border-bottom:1px solid var(--lg-border)">${esc(r?.[c.key] ?? "—")}</td>`).join("")}
        </tr>`).join("");
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2 h-full flex flex-col">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
            <span class="lg-pill text-[10px]">${rows.length}</span>
          </div>
          ${rows.length ? `
            <div class="overflow-x-auto lg-surface-alt rounded-lg">
              <table class="w-full border-collapse">${cols.length ? `<thead><tr>${headHtml}</tr></thead>` : ""}<tbody>${bodyHtml}</tbody></table>
            </div>
          ` : `<div class="lg-surface-alt p-4 text-center text-xs lg-muted">No rows</div>`}
        </div>`;
    },

    qr_code(f, ctx) {
      const m = toneMeta(f, ctx);
      const text = String(f.default_value ?? f.widget?.value ?? "");
      // Deterministic 21x21 QR-style matrix with 3 finder patterns + hash payload
      const size = 21;
      let h = 2166136261;
      for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 16777619); }
      const isFinder = (r, c, fr, fc) => {
        const dr = r - fr, dc = c - fc;
        if (dr < 0 || dr > 6 || dc < 0 || dc > 6) return null;
        if (dr === 0 || dr === 6 || dc === 0 || dc === 6) return true;
        if (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4) return true;
        return false;
      };
      let rects = "";
      for (let r = 0; r < size; r++) {
        for (let c = 0; c < size; c++) {
          let on = isFinder(r, c, 0, 0) ?? isFinder(r, c, 0, 14) ?? isFinder(r, c, 14, 0);
          if (on === null) {
            const bit = ((h ^ (r * 31 + c * 17)) >>> ((r + c) % 16)) & 1;
            on = Boolean(bit);
          }
          if (on) rects += `<rect x="${c + 2}" y="${r + 2}" width="1" height="1" fill="#0f172a"/>`;
        }
      }
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 flex flex-col items-center justify-center gap-2 h-full text-center">
          <div class="text-xs font-medium self-start">${m.icon}${esc(f.label)}${m.badge}</div>
          <div class="bg-white p-2 rounded-lg shadow-inner">
            <svg width="112" height="112" viewBox="0 0 25 25" shape-rendering="crispEdges">${rects}</svg>
          </div>
          <div class="text-[11px] mono lg-muted break-all">${esc(text || "lattice://")}</div>
        </div>`;
    },

    scope_list(f, ctx) {
      const m = toneMeta(f, ctx);
      const items = Array.isArray(f.default_value) ? f.default_value : [];
      const iconFn = typeof global.drawIcon === "function" ? global.drawIcon : () => "";
      const action = f.widget?.action || "pin_and_scope";
      const rows = items.map((it) => {
        const obj = typeof it === "string" ? { scope: it, label: it } : it;
        const sc = obj.scope || "";
        const lbl = obj.label || sc;
        const meta = obj.meta || "";
        const itTone = obj.tone || "normal";
        const tCol = itTone === "critical" ? "var(--lg-critical)" : itTone === "warn" ? "var(--lg-warn)" : "var(--lg-accent)";
        return `
          <div class="lg-surface-alt px-3 py-2 flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <span class="w-2 h-2 rounded-full shrink-0" style="background:${tCol}"></span>
              <div class="min-w-0">
                <div class="text-xs font-semibold truncate">${esc(lbl)}</div>
                <div class="text-[11px] mono lg-muted truncate">lattice://${esc(sc)}${meta ? ` · ${esc(meta)}` : ""}</div>
              </div>
            </div>
            <button type="button" data-widget-nav-btn data-nav-action="${esc(action)}" data-nav-scope="${esc(sc)}" data-nav-pin="${action === "pin_and_scope" ? "1" : "0"}"
              class="lg-btn lg-btn-secondary px-2.5 py-1 text-[11px] inline-flex items-center gap-1 shrink-0" title="Pin & Open ${esc(sc)}">
              ${iconFn("pin", { size: 12 })}<span>Open</span>
            </button>
          </div>`;
      }).join("") || '<div class="lg-surface-alt p-4 text-center text-xs lg-muted">No child scopes</div>';
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2 h-full flex flex-col">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
            <span class="lg-pill text-[10px]">${items.length}</span>
          </div>
          <div class="space-y-1.5 max-h-60 overflow-y-auto">${rows}</div>
        </div>`;
    },


    spec_sheet(f, ctx) {
      const m = toneMeta(f, ctx);
      const items = f.items || f.widget?.items || [];
      const cols = Number(f.widget?.cols || 4);
      const gridCls = cols >= 6 ? "grid-cols-2 sm:grid-cols-3 md:grid-cols-6" : cols === 3 ? "grid-cols-2 sm:grid-cols-3" : "grid-cols-2 sm:grid-cols-4";
      const cells = items.map((it) => {
        const itTone = it.tone || "normal";
        const unit = it.unit ? ` ${esc(it.unit)}` : "";
        const val = it.default_value !== undefined ? `${esc(it.default_value)}${unit}` : "—";
        const borderCol = itTone === "critical" ? "var(--lg-critical)" : itTone === "warn" ? "var(--lg-warn)" : "var(--lg-border)";
        const valCol = itTone === "critical" ? "var(--lg-critical)" : itTone === "warn" ? "var(--lg-warn)" : "var(--lg-text)";
        return `
          <div class="lg-surface-alt px-2.5 py-1.5" style="border-color:${borderCol}">
            <div class="text-[10px] lg-muted truncate">${esc(it.label || it.bind || "")}</div>
            <div class="text-xs font-semibold mono truncate" style="color:${valCol}">${val}</div>
          </div>`;
      }).join("") || '<div class="text-xs lg-muted">No spec fields</div>';
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2 h-full flex flex-col">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</span>
            <span class="lg-pill text-[10px]">${items.length}</span>
          </div>
          <div class="grid ${gridCls} gap-1.5">${cells}</div>
        </div>`;
    },


    markrhex(f, ctx) {
      const m = toneMeta(f, ctx);
      const src = String(f.default_value ?? f.widget?.src ?? "");
      const hideImages = Boolean(ctx?.imageConsent && !ctx.imageConsent.allowed);
      const html = global.MarkRhex
        ? global.MarkRhex.render(src, { scope: ctx?.currentScope || "", hideImages, blobQuery: ctx?.blobQuery || "" })
        : `<pre class="text-xs mono whitespace-pre-wrap">${esc(src)}</pre>`;
      return `
        <div class="lg-tone-box ${m.toneCls} p-3 space-y-2 h-full flex flex-col">
          ${f.label ? `<div class="text-xs font-medium">${m.icon}${esc(f.label)}${m.badge}</div>` : ""}
          <div class="text-xs leading-relaxed">${html}</div>
        </div>`;
    },

    textarea(f, ctx) {
      const m = toneMeta(f, ctx);
      const k = f.kind || "text";
      let val = f.default_value ?? "";
      if (k === "json") {
        val = typeof val === "string" ? val : JSON.stringify(val, null, 2);
      } else if (k === "pubkey_list") {
        val = Array.isArray(val) ? val.join(", ") : String(val);
      }
      const rows = k === "json" ? 5 : 2;
      return `
        <div class="${m.toneCls}">
          <label class="block text-xs mb-1">${m.icon}${esc(f.label)}${m.badge}</label>
          <textarea rows="${rows}" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" ${m.roAttr}
            style="${m.tone === "normal" ? "" : "border-color:var(--t-color)"}" class="lg-input mono">${esc(val)}</textarea>
        </div>`;
    },
  };

  function hydrate(container, ctx = {}) {
    container.querySelectorAll("[data-widget-tabs]").forEach((root) => {
      const btns = root.querySelectorAll("[data-tab-idx]");
      const panes = root.querySelectorAll("[data-tab-pane]");
      btns.forEach((btn) => {
        btn.addEventListener("click", () => {
          const idx = btn.dataset.tabIdx;
          if (ctx?.tabState && root.dataset.tabsKey) ctx.tabState[root.dataset.tabsKey] = Number(idx);
          btns.forEach((b) => {
            b.className = `lg-pill inline-flex items-center gap-1.5 ${b.dataset.tabIdx === idx ? "lg-pill-on" : ""}`;
          });
          panes.forEach((pane) => {
            pane.classList.toggle("hidden", pane.dataset.tabPane !== idx);
          });
        });
      });
    });

    if (global.MarkRhex?.hydrate) global.MarkRhex.hydrate(container);
    container.querySelectorAll("[data-widget-nav-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (typeof global.__lgNavHandler === "function") {
          global.__lgNavHandler({
            action: btn.dataset.navAction,
            scope: btn.dataset.navScope,
            rt: btn.dataset.navRt,
            schema: btn.dataset.navSchema,
            pinCurrent: btn.dataset.navPin === "1",
          });
        }
      });
    });
    container.querySelectorAll("[data-widget-gallery]").forEach((gal) => {
      const mainImg = gal.querySelector("[data-gal-main]");
      const counter = gal.querySelector("[data-gal-counter]");
      const wrap = gal.querySelector("[data-gal-urls]");
      if (!mainImg || !wrap) return;
      let urls = [];
      try { urls = JSON.parse(wrap.dataset.galUrls || "[]"); } catch (_) {}
      gal.querySelectorAll("[data-gal-thumb]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const idx = Number(btn.dataset.galThumb);
          if (urls[idx]) mainImg.src = urls[idx];
          if (counter) counter.textContent = `${idx + 1} / ${urls.length}`;
          gal.querySelectorAll("[data-gal-thumb]").forEach((b, j) => {
            b.style.borderColor = j === idx ? "var(--t-color)" : "var(--lg-border)";
            b.classList.toggle("opacity-100", j === idx);
            b.classList.toggle("opacity-60", j !== idx);
          });
        });
      });
    });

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
        const safeNext = Number.isFinite(next) ? next : min;
        const clamped = Math.min(max, Math.max(min, Math.round(safeNext * 1e6) / 1e6));
        hidden.value = clamped;
        if (readout) readout.textContent = clamped;
        const pct = max > min ? Math.min(1, Math.max(0, (clamped - min) / (max - min))) : 0;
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
        if (!chips.length && isRo) {
          list.innerHTML = '<span class="text-xs lg-muted">No tags</span>';
          return;
        }
        chips.forEach((c, idx) => {
          const pill = document.createElement("span");
          pill.className = "lg-pill lg-pill-on mono inline-flex items-center gap-1 px-2 py-0.5 text-[11px]";
          pill.innerHTML = isRo ? esc(c) : `${esc(c)} <button type="button" class="hover:opacity-75">&times;</button>`;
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

    container.querySelectorAll("[data-img-allow-item]").forEach((btn) => {
      btn.addEventListener("click", () => ctx?.imageConsent?.onAllowItem?.());
    });
    container.querySelectorAll("[data-img-allow-scope]").forEach((btn) => {
      btn.addEventListener("click", () => ctx?.imageConsent?.onAllowScope?.());
    });

    container.querySelectorAll("[data-file-input]").forEach((fileInput) => {
      const target = container.querySelector(`[data-tpl-field="${fileInput.dataset.fileInput}"]`);
      const wrap = fileInput.closest("[data-widget-file]");
      fileInput._pendingFile = null;
      fileInput.addEventListener("change", async () => {
        const file = fileInput.files?.[0];
        if (!file) {
          fileInput._pendingFile = null;
          return;
        }
        if (file.size > 512 * 1024) {
          fileInput._pendingFile = file;
          target.value = "";
        } else {
          fileInput._pendingFile = null;
          const bytes = new Uint8Array(await file.arrayBuffer());
          target.value = toBase64Url(bytes);
        }
        if (file.type) {
          const mimeField = container.querySelector('[data-tpl-field="mime"]');
          if (mimeField && !mimeField.readOnly) mimeField.value = file.type;
        }
        const sizeField = container.querySelector('[data-tpl-field="size"]');
        if (sizeField && !sizeField.readOnly) sizeField.value = String(file.size);
        if (wrap) {
          let prev = wrap.querySelector("[data-file-preview]");
          if (file.type && file.type.startsWith("image/") && file.size <= 16 * 1024 * 1024) {
            if (!prev) {
              prev = document.createElement("div");
              prev.setAttribute("data-file-preview", "1");
              prev.className = "lg-surface-alt rounded-lg p-2 flex items-center justify-center bg-black/20";
              prev.style.maxHeight = "140px";
              wrap.appendChild(prev);
            }
            const reader = new FileReader();
            reader.onload = () => {
              prev.innerHTML = `<img src="${esc(reader.result)}" alt="preview" class="max-h-28 max-w-full object-contain rounded" />`;
            };
            reader.readAsDataURL(file);
          } else {
            if (!prev) {
              prev = document.createElement("div");
              prev.setAttribute("data-file-preview", "1");
              wrap.appendChild(prev);
            }
            prev.className = "lg-surface-alt rounded-lg p-2 text-xs mono lg-muted flex items-center justify-between gap-2";
            const status = fileInput._pendingFile ? "Ready to stream on Submit" : "Inline base64url ready";
            prev.innerHTML = `<span class="truncate">${esc(file.name)}</span><span class="shrink-0">${file.size.toLocaleString()} B · ${esc(file.type || "application/octet-stream")} · ${status}</span>`;
          }
        }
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

      const isRo = wrap.dataset.dtRo === "1";
      const isUnixMs = wrap.dataset.dtUnit === "ms";
      const rawVal = Number(target.value);
      const genesisMs = global.LGatewayTime ? global.LGatewayTime.getGenesisMs() : 0;

      if (isRo) {
        return;
      }

      const initialMs = isUnixMs
        ? (Number.isFinite(rawVal) && rawVal > 0 ? rawVal : Date.now())
        : (Number.isFinite(rawVal) && rawVal > 0 && rawVal < 100000000000000 && genesisMs > 0
            ? global.LGatewayTime.micromarksToMs(rawVal)
            : Date.now());
      let selected = new Date(initialMs);
      if (Number.isNaN(selected.getTime())) selected = new Date();
      let viewYear = selected.getFullYear(), viewMonth = selected.getMonth();

      const syncOutputs = () => {
        if (isUnixMs) {
          target.value = selected.getTime();
          if (epochEl) epochEl.textContent = `${selected.getTime()} ms`;
        } else {
          const gt = global.LGatewayTime ? global.LGatewayTime.msToMicromarks(selected.getTime()) : selected.getTime();
          target.value = gt;
          if (epochEl) epochEl.textContent = global.LGatewayTime ? global.LGatewayTime.formatGTShort(gt) : gt;
        }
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
    if (item?.type === "tabs" && Array.isArray(item.entries)) {
      const iconFn = typeof global.drawIcon === "function" ? global.drawIcon : () => "";
      const tabs = item.entries;
      const tabKey = item.id || item.label || "tabs_0";
      const activeIdx = Math.min(Math.max(0, Number(ctx?.tabState?.[tabKey] ?? 0)), Math.max(0, tabs.length - 1));
      const navHtml = tabs.map((t, i) => {
        const ic = t.icon ? iconFn(t.icon, { size: 13 }) : "";
        return `<button type="button" data-tab-idx="${i}" class="lg-pill inline-flex items-center gap-1.5 ${i === activeIdx ? "lg-pill-on" : ""}">${ic}<span>${esc(t.label || "Tab " + (i + 1))}</span></button>`;
      }).join("");
      const panesHtml = tabs.map((t, i) => {
        const children = Array.isArray(t.entries) ? t.entries.map((c) => renderItem(c, ctx)).join("") : renderItem(t, ctx);
        return `<div data-tab-pane="${i}" class="${i === activeIdx ? "" : "hidden"} grid grid-cols-1 md:grid-cols-12 gap-3 items-stretch">${children}</div>`;
      }).join("");
      return `
        <div class="col-span-12 lg-panel p-3.5 space-y-3" data-widget-tabs data-tabs-key="${esc(tabKey)}">
          <div class="flex flex-wrap items-center gap-1.5 pb-2.5" style="border-bottom:var(--lg-bw) solid var(--lg-border)">${navHtml}</div>
          ${panesHtml}
        </div>`;
    }
    if (Array.isArray(item?.entries) || item?.type === "panel" || item?.type === "block") {
      const m = toneMeta(item, ctx);
      return drawPanel({
        label: item.label || "Panel",
        icon: item.icon || "",
        tone: m.tone,
        badge: m.badge,
        collapsible: item.collapsible,
        collapsed: item.collapsed,
        dense: Boolean(item.dense),
        body: (item.entries || []).map((child) => renderItem(child, ctx)).join(""),
      });
    }
    const wType = item?.widget?.type || "default";
    const fn = renderers[wType] || renderers.default;
    const w = item?.width || item?.widget?.width || "full";
    const spanCls = w === "sixth" ? "col-span-6 md:col-span-2" : w === "quarter" ? "col-span-12 md:col-span-3" : w === "third" ? "col-span-12 md:col-span-4" : w === "half" ? "col-span-12 md:col-span-6" : "col-span-12";
    return `<div class="${spanCls} flex flex-col">${fn(item, ctx)}</div>`;
  }

  function renderFields(container, fields, ctx = {}) {
    container.classList.add("grid", "grid-cols-1", "md:grid-cols-12", "gap-3", "items-stretch");
    container.classList.remove("space-y-3");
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
    hydrate(container, ctx);
  }

  function collectValues(container) {
    const obj = {};
    container.querySelectorAll("[data-tpl-field]").forEach((el) => {
      const key = el.dataset.tplField, kind = el.dataset.tplKind || "text";
      if (el.type === "checkbox" || kind === "boolean") obj[key] = el.checked;
      else if (kind === "number" || kind === "int" || kind === "integer") {
        obj[key] = el.value === "" ? null : Math.trunc(Number(el.value));
      } else if (kind === "float" || kind === "decimal" || kind === "double") {
        obj[key] = el.value === "" ? null : Number(el.value);
      }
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
              <span class="truncate cursor-help" title="${esc(s.key?.key || "")}"><span style="color:${color}">├─</span> ${esc(s.key?.sigil || (s.key?.key ? s.key.key.slice(0, 14) + "…" : role))}</span>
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
    drawIcon: (name, opts) => (typeof global.drawIcon === "function" ? global.drawIcon(name, opts) : ""),
    drawSigTree,
    renderers: Object.assign(renderers, { history: renderers.timeseries, image: renderers.image_gallery, video: renderers.video_player, tree: renderers.scope_list, kv_grid: renderers.spec_sheet }),
    registerWidget(typeName, fn) { renderers[typeName] = fn; },
    renderFields,
    collectValues,
    async uploadPendingFiles(container, { scope = "", rt = "record:data", asKey = "", onProgress } = {}) {
      const inputs = Array.from(container.querySelectorAll("[data-file-input]"));
      for (const fileInput of inputs) {
        const file = fileInput._pendingFile;
        if (!file) continue;
        const target = container.querySelector(`[data-tpl-field="${fileInput.dataset.fileInput}"]`);
        const qs = new URLSearchParams({ scope, rt });
        if (file.type) qs.set("mime", file.type);
        if (asKey) qs.set("as_key", asKey);
        if (onProgress) onProgress(`Streaming ${file.name} (${file.size.toLocaleString()} B) to usher...`);
        const blobUrl = `/blob?${qs.toString()}`;
        const tracked = global.LGateway?.Shell?.trackedFetch;
        const resp = tracked
          ? await tracked("POST", blobUrl, { method: "POST", body: file }, { rawResponse: true })
          : await fetch(blobUrl, { method: "POST", body: file });
        if (!resp.ok) throw new Error(await resp.text());
        const res = await resp.json();
        if (target) target.value = res.hash;
        const sizeField = container.querySelector('[data-tpl-field="size"]');
        if (sizeField && !sizeField.readOnly) sizeField.value = String(res.size);
        fileInput._pendingFile = null;
      }
    },
  };
  global.LGatewayWidgets = global.LGatewayUI;
})(window);
