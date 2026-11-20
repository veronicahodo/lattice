/**
 * LGateway Modular Widget Library (`static/widgets.js`)
 *
 * Dark purple (#110a1f / #19102d / #2f204f) + tone accents:
 *   - normal   (default): sharp mint (#2ef2b8 / #5cf7c9)
 *   - warn:               amber (#f59e0b / #fbbf24)
 *   - critical:           red-magenta (#f43f5e / #fb7185)
 *
 * Patch or extend at runtime:
 *   LGatewayWidgets.register("my_widget", (field, ctx) => { ... });
 */
(function (global) {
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

  const TONES = {
    normal: {
      name: "normal",
      hex: "#2ef2b8",
      text: "text-[#5cf7c9]",
      label: "text-slate-300",
      border: "border-[#2f204f]",
      focusBorder: "focus:border-[#2ef2b8]",
      hoverBorder: "hover:border-[#2ef2b8]/60",
      pillActive: "bg-[#2ef2b8]/20 text-[#5cf7c9] border-[#2ef2b8]/50",
      btnSolid: "bg-[#2ef2b8] hover:bg-[#5cf7c9] text-[#090412]",
      toggleOn: "peer-checked:bg-[#2ef2b8]",
      accent: "accent-[#2ef2b8]",
      popoverBorder: "border-[#2ef2b8]/50",
      fileBtn: "file:bg-[#261942] file:text-[#5cf7c9] file:border-[#3f2c69]",
      badge: "",
    },
    warn: {
      name: "warn",
      hex: "#f59e0b",
      text: "text-amber-300",
      label: "text-amber-200",
      border: "border-amber-500/45",
      focusBorder: "focus:border-amber-400",
      hoverBorder: "hover:border-amber-400/75",
      pillActive: "bg-amber-500/20 text-amber-300 border-amber-500/50",
      btnSolid: "bg-amber-400 hover:bg-amber-300 text-[#090412]",
      toggleOn: "peer-checked:bg-amber-400",
      accent: "accent-amber-400",
      popoverBorder: "border-amber-500/60",
      fileBtn: "file:bg-amber-500/15 file:text-amber-300 file:border-amber-500/40",
      badge: '<span class="ml-1.5 px-1.5 py-0.5 rounded text-[10px] font-semibold bg-amber-500/15 text-amber-300 border border-amber-500/40">WARN</span>',
    },
    critical: {
      name: "critical",
      hex: "#ff2e7e",
      text: "text-[#ff6ea6]",
      label: "text-[#ffc2da]",
      border: "border-[#ff2e7e]/50",
      focusBorder: "focus:border-[#e843f5]",
      hoverBorder: "hover:border-[#ff5c9d]/80",
      pillActive: "bg-[#ff2e7e]/20 text-[#ff85b5] border-[#ff2e7e]/55",
      btnSolid: "bg-gradient-to-r from-[#ff2e7e] to-[#d946ef] hover:from-[#ff4d91] hover:to-[#e879f9] text-white",
      toggleOn: "peer-checked:bg-[#ff2e7e]",
      accent: "accent-[#ff2e7e]",
      popoverBorder: "border-[#ff2e7e]/60",
      fileBtn: "file:bg-[#ff2e7e]/15 file:text-[#ff85b5] file:border-[#ff2e7e]/45",
      badge: '<span class="ml-1.5 px-1.5 py-0.5 rounded text-[10px] font-semibold bg-[#ff2e7e]/15 text-[#ff85b5] border border-[#ff2e7e]/45">CRITICAL</span>',
    },
  };

  function getTone(f, ctx) {
    const key = f.tone || f.widget?.tone || "normal";
    const base = TONES[key] || TONES.normal;
    const show = Boolean(f.showBadge ?? f.widget?.showBadge ?? ctx?.showBadges);
    const ro = Boolean(f.readOnly ?? f.widget?.readOnly ?? ctx?.readOnly);
    const lockBadge = ro ? '<span class="ml-1.5 text-[10px] text-slate-400" title="Read-only">🔒</span>' : "";
    return {
      ...base,
      badge: (show ? base.badge : "") + lockBadge,
      ro,
      roAttr: ro ? "disabled" : "",
      roCls: ro ? "opacity-75 cursor-not-allowed" : "",
    };
  }

  const renderers = {
    default(f, ctx) {
      const k = f.kind || "text";
      if (k === "boolean") return renderers.toggle(f, ctx);
      const t = getTone(f, ctx);
      if (k === "json" || k === "pubkey_list") {
        const val =
          k === "json"
            ? JSON.stringify(f.default_value ?? [], null, 2)
            : Array.isArray(f.default_value)
              ? f.default_value.join(", ")
              : String(f.default_value ?? "");
        return `
          <div>
            <label class="block text-xs ${t.label} mb-1">${esc(f.label)}${t.badge} <span class="text-slate-500 mono">(${esc(k)})</span></label>
            <textarea rows="2" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" ${t.roAttr}
              class="w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs text-slate-100 mono focus:outline-none ${t.focusBorder} ${t.roCls}">${esc(val)}</textarea>
          </div>`;
      }
      const inputType = k === "number" ? "number" : "text";
      return `
        <div>
          <label class="block text-xs ${t.label} mb-1">${esc(f.label)}${t.badge} <span class="text-slate-500 mono">(${esc(k)})</span></label>
          <input type="${inputType}" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(k)}" value="${esc(f.default_value ?? "")}" ${t.roAttr}
            class="w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs text-slate-100 mono focus:outline-none ${t.focusBorder} ${t.roCls}" />
        </div>`;
    },

    slider(f, ctx) {
      const t = getTone(f, ctx);
      const min = f.widget?.min ?? 0;
      const max = f.widget?.max ?? 100;
      const step = f.widget?.step ?? 1;
      const val = f.default_value ?? min;
      return `
        <div class="space-y-1.5 p-2.5 rounded-xl bg-[#19102d] border ${t.border}">
          <div class="flex items-center justify-between text-xs">
            <span class="${t.label}">${esc(f.label)}${t.badge}</span>
            <span class="mono ${t.text} font-semibold" data-slider-readout="${esc(f.name)}">${esc(val)}</span>
          </div>
          <input type="range" min="${min}" max="${max}" step="${step}" value="${esc(val)}"
            data-tpl-field="${esc(f.name)}" data-tpl-kind="number" data-widget-slider="${esc(f.name)}" ${t.roAttr}
            class="w-full ${t.accent} ${t.ro ? "opacity-60 cursor-not-allowed" : "cursor-pointer"}" />
          <div class="flex justify-between text-[10px] text-slate-500 mono">
            <span>${min}</span><span>${max}</span>
          </div>
        </div>`;
    },

    dial(f, ctx) {
      const t = getTone(f, ctx);
      const min = Number(f.widget?.min ?? 0);
      const max = Number(f.widget?.max ?? 100);
      const step = Number(f.widget?.step ?? 1);
      const unit = f.widget?.unit ? ` ${esc(f.widget.unit)}` : "";
      const val = Number(f.default_value ?? min);
      const pct = max > min ? (val - min) / (max - min) : 0;
      const angle = -135 + pct * 270;
      return `
        <div class="flex items-center justify-between gap-4 p-3 rounded-xl bg-[#19102d] border ${t.border}" data-widget-dial-root="${esc(f.name)}" data-min="${min}" data-max="${max}" data-step="${step}">
          <div>
            <div class="text-xs font-medium ${t.label}">${esc(f.label)}${t.badge}</div>
            <div class="text-sm font-semibold ${t.text} mono mt-0.5"><span data-dial-readout="${esc(f.name)}">${val}</span>${unit}</div>
            <div class="flex items-center gap-1.5 mt-2 ${t.ro ? "hidden" : ""}">
              <button type="button" data-dial-dec="${esc(f.name)}" class="px-2 py-0.5 rounded bg-[#261942] hover:bg-[#332257] text-slate-200 text-xs border border-[#3f2c69]">−</button>
              <button type="button" data-dial-inc="${esc(f.name)}" class="px-2 py-0.5 rounded bg-[#261942] hover:bg-[#332257] text-slate-200 text-xs border border-[#3f2c69]">+</button>
            </div>
          </div>
          <svg class="w-14 h-14 shrink-0 cursor-pointer" viewBox="0 0 64 64" data-dial-svg="${esc(f.name)}">
            <circle cx="32" cy="32" r="24" fill="#110a1f" stroke="#3b2763" stroke-width="4" />
            <g data-dial-needle="${esc(f.name)}" transform="rotate(${angle} 32 32)">
              <line x1="32" y1="32" x2="32" y2="11" stroke="${t.hex}" stroke-width="3" stroke-linecap="round" />
              <circle cx="32" cy="32" r="4" fill="${t.hex}" />
            </g>
          </svg>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="number" value="${val}" />
        </div>`;
    },

    toggle(f, ctx) {
      const t = getTone(f, ctx);
      const checked = Boolean(f.default_value);
      return `
        <label class="flex items-center justify-between gap-3 p-2.5 rounded-xl bg-[#19102d] border ${t.border} ${t.ro ? "opacity-75 cursor-not-allowed" : "cursor-pointer"}">
          <span class="text-xs ${t.label}">${esc(f.label)}${t.badge}</span>
          <span class="relative inline-flex items-center">
            <input type="checkbox" data-tpl-field="${esc(f.name)}" data-tpl-kind="boolean" ${checked ? "checked" : ""} ${t.roAttr} class="sr-only peer" />
            <span class="w-9 h-5 rounded-full bg-[#261942] border border-[#3f2c69] ${t.toggleOn} transition"></span>
            <span class="absolute left-0.5 top-0.5 w-4 h-4 rounded-full bg-slate-200 peer-checked:bg-[#090412] peer-checked:translate-x-4 transition"></span>
          </span>
        </label>`;
    },

    select(f, ctx) {
      const t = getTone(f, ctx);
      const opts = (f.widget?.options || []).map((o) => {
        const [val, label] = Array.isArray(o) ? o : [o, o];
        const sel = String(f.default_value ?? "") === String(val) ? "selected" : "";
        return `<option value="${esc(val)}" ${sel}>${esc(label)}</option>`;
      }).join("");
      return `
        <div>
          <label class="block text-xs ${t.label} mb-1">${esc(f.label)}${t.badge}</label>
          <select data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(f.kind || "text")}" ${t.roAttr}
            class="w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs ${t.text} mono focus:outline-none ${t.focusBorder} ${t.roCls}">
            ${opts}
          </select>
        </div>`;
    },

    multi_select(f, ctx) {
      const t = getTone(f, ctx);
      const initial = Array.isArray(f.default_value) ? f.default_value : [];
      const opts = (f.widget?.options || []).map((o) => {
        const [val, label] = Array.isArray(o) ? o : [o, o];
        const active = initial.includes(val);
        return `<button type="button" ${t.roAttr} data-ms-item="${esc(val)}" data-ms-active="${active ? "1" : "0"}"
          class="px-2.5 py-1 rounded-lg text-[11px] font-medium border transition ${active ? t.pillActive : "bg-[#261942] text-slate-300 border-[#3f2c69]"}">${esc(label)}</button>`;
      }).join("");
      return `
        <div class="space-y-1.5 p-2.5 rounded-xl bg-[#19102d] border ${t.border}" data-widget-multiselect="${esc(f.name)}" data-tone="${esc(t.name)}">
          <div class="text-xs ${t.label}">${esc(f.label)}${t.badge}</div>
          <div class="flex flex-wrap gap-1.5">${opts}</div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="json" value="${esc(JSON.stringify(initial))}" />
        </div>`;
    },

    tag_chips(f, ctx) {
      const t = getTone(f, ctx);
      const initial = Array.isArray(f.default_value) ? f.default_value : [];
      return `
        <div class="space-y-1.5" data-widget-chips="${esc(f.name)}" data-tone="${esc(t.name)}" data-ro="${t.ro ? "1" : "0"}">
          <label class="block text-xs ${t.label}">${esc(f.label)}${t.badge}</label>
          <div class="flex flex-wrap gap-1.5 p-2 rounded-lg bg-[#19102d] border ${t.border}">
            <div class="flex flex-wrap gap-1.5" data-chips-list="${esc(f.name)}"></div>
            <input type="text" data-chips-input="${esc(f.name)}" placeholder="Add & press Enter..." ${t.roAttr} class="${t.ro ? "hidden" : ""} flex-1 min-w-[110px] bg-transparent text-xs text-slate-100 mono focus:outline-none" />
          </div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="json" value="${esc(JSON.stringify(initial))}" />
        </div>`;
    },

    key_picker(f, ctx) {
      const t = getTone(f, ctx);
      const keys = ctx?.keys || [];
      const opts = keys.map((k) => {
        const sel = String(f.default_value ?? "") === k.pubkey ? "selected" : "";
        return `<option value="${esc(k.pubkey)}" ${sel}>${esc(k.sigil)} ${esc(k.label)}</option>`;
      }).join("");
      return `
        <div class="space-y-1.5">
          <label class="block text-xs ${t.label}">${esc(f.label)}${t.badge}</label>
          <select data-widget-keypicker="${esc(f.name)}" ${t.roAttr}
            class="w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs ${t.text} mono focus:outline-none ${t.focusBorder}">
            ${opts}
            <option value="__custom__">Custom pubkey...</option>
          </select>
          <input type="text" data-tpl-field="${esc(f.name)}" data-tpl-kind="pubkey" value="${esc(f.default_value || (keys[0]?.pubkey ?? ""))}"
            placeholder="Paste base64url pubkey"
            class="hidden w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs text-slate-100 mono focus:outline-none ${t.focusBorder}" />
        </div>`;
    },

    file_base64(f, ctx) {
      const t = getTone(f, ctx);
      return `
        <div class="space-y-1.5 p-2.5 rounded-xl bg-[#19102d] border ${t.border}" data-widget-file="${esc(f.name)}">
          <label class="block text-xs ${t.label}">${esc(f.label)}${t.badge} <span class="text-slate-500 mono">(base64url)</span></label>
          <input type="file" data-file-input="${esc(f.name)}" ${t.roAttr} class="${t.ro ? "hidden" : ""} text-xs text-slate-400 file:mr-2 file:py-1 file:px-2.5 file:rounded-lg file:border ${t.fileBtn}" />
          <input type="text" data-tpl-field="${esc(f.name)}" data-tpl-kind="binary" ${t.roAttr} value="${esc(f.default_value ?? "")}" placeholder="Or paste base64url bytes"
            class="w-full px-3 py-1.5 rounded-lg bg-[#110a1f] border ${t.border} text-xs text-slate-100 mono focus:outline-none ${t.focusBorder}" />
        </div>`;
    },

    datetime(f, ctx) {
      const t = getTone(f, ctx);
      const ms = Number(f.default_value || Date.now());
      const d = new Date(ms);
      const display = Number.isNaN(d.getTime()) ? "Select date & time..." : d.toLocaleString();
      return `
        <div class="space-y-1.5 relative" data-widget-datetime="${esc(f.name)}" data-tone="${esc(t.name)}">
          <div class="flex items-center justify-between">
            <label class="block text-xs ${t.label}">${esc(f.label)}${t.badge}</label>
            <span class="text-[10px] ${t.text} mono" data-dt-epoch="${esc(f.name)}">${ms}</span>
          </div>
          <div class="flex items-center gap-1.5">
            <button type="button" ${t.roAttr} data-dt-toggle="${esc(f.name)}"
              class="flex-1 text-left px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} ${t.hoverBorder} text-xs text-slate-100 mono flex items-center justify-between gap-2 transition">
              <span data-dt-display="${esc(f.name)}">${esc(display)}</span>
              <span class="${t.text}">📅</span>
            </button>
            <button type="button" ${t.roAttr} data-dt-quick="now" class="px-2 py-1.5 rounded-lg bg-[#261942] hover:bg-[#332257] text-[10px] ${t.text} border border-[#3f2c69]">Now</button>
            <button type="button" ${t.roAttr} data-dt-quick="86400000" class="px-2 py-1.5 rounded-lg bg-[#261942] hover:bg-[#332257] text-[10px] text-slate-300 border border-[#3f2c69]">+24h</button>
          </div>
          <div data-dt-popover="${esc(f.name)}" class="hidden z-30 mt-1 p-3 rounded-xl bg-[#19102d] border ${t.popoverBorder} shadow-2xl space-y-2.5">
            <div class="flex items-center justify-between">
              <button type="button" data-dt-prev-month class="px-2 py-0.5 rounded bg-[#261942] hover:bg-[#332257] text-xs text-slate-200">&lsaquo;</button>
              <span data-dt-month-label class="text-xs font-semibold ${t.text}"></span>
              <button type="button" data-dt-next-month class="px-2 py-0.5 rounded bg-[#261942] hover:bg-[#332257] text-xs text-slate-200">&rsaquo;</button>
            </div>
            <div class="grid grid-cols-7 gap-1 text-center text-[10px] text-slate-500 mono">
              <span>Su</span><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span>
            </div>
            <div data-dt-days class="grid grid-cols-7 gap-1 text-center text-xs"></div>
            <div class="flex items-center justify-between gap-2 pt-2 border-t border-[#2f204f]">
              <div class="flex items-center gap-1 text-xs mono">
                <input type="number" min="0" max="23" data-dt-hour class="w-12 px-1.5 py-1 rounded bg-[#110a1f] border border-[#2f204f] text-center text-slate-100" />
                <span class="text-slate-400">:</span>
                <input type="number" min="0" max="59" data-dt-min class="w-12 px-1.5 py-1 rounded bg-[#110a1f] border border-[#2f204f] text-center text-slate-100" />
              </div>
              <button type="button" data-dt-done class="px-3 py-1 rounded-lg ${t.btnSolid} font-semibold text-xs">Done</button>
            </div>
          </div>
          <input type="hidden" data-tpl-field="${esc(f.name)}" data-tpl-kind="number" value="${ms}" />
        </div>`;
    },

    textarea(f, ctx) {
      const t = getTone(f, ctx);
      return `
        <div>
          <label class="block text-xs ${t.label} mb-1">${esc(f.label)}${t.badge}</label>
          <textarea rows="2" data-tpl-field="${esc(f.name)}" data-tpl-kind="${esc(f.kind || "text")}" ${t.roAttr}
            class="w-full px-3 py-1.5 rounded-lg bg-[#19102d] border ${t.border} text-xs text-slate-100 mono focus:outline-none ${t.focusBorder} ${t.roCls}">${esc(f.default_value ?? "")}</textarea>
        </div>`;
    },
  };

  function hydrate(container) {
    container.querySelectorAll("[data-widget-slider]").forEach((el) => {
      const name = el.dataset.widgetSlider;
      el.addEventListener("input", () => {
        const out = container.querySelector(`[data-slider-readout="${name}"]`);
        if (out) out.textContent = el.value;
      });
    });

    container.querySelectorAll("[data-widget-dial-root]").forEach((root) => {
      const name = root.dataset.widgetDialRoot;
      const min = Number(root.dataset.min);
      const max = Number(root.dataset.max);
      const step = Number(root.dataset.step);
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
      const name = wrap.dataset.widgetMultiselect;
      const t = TONES[wrap.dataset.tone || "normal"] || TONES.normal;
      const hidden = wrap.querySelector(`[data-tpl-field="${name}"]`);
      wrap.querySelectorAll("[data-ms-item]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const active = btn.dataset.msActive === "1";
          btn.dataset.msActive = active ? "0" : "1";
          btn.className = !active
            ? `px-2.5 py-1 rounded-lg text-[11px] font-medium border transition ${t.pillActive}`
            : "px-2.5 py-1 rounded-lg text-[11px] font-medium border transition bg-[#261942] text-slate-300 border-[#3f2c69]";
          const vals = Array.from(wrap.querySelectorAll('[data-ms-active="1"]')).map((b) => b.dataset.msItem);
          hidden.value = JSON.stringify(vals);
        });
      });
    });

    container.querySelectorAll("[data-widget-chips]").forEach((wrap) => {
      const name = wrap.dataset.widgetChips;
      const t = TONES[wrap.dataset.tone || "normal"] || TONES.normal;
      const hidden = wrap.querySelector(`[data-tpl-field="${name}"]`);
      const list = wrap.querySelector(`[data-chips-list="${name}"]`);
      const input = wrap.querySelector(`[data-chips-input="${name}"]`);
      let chips = [];
      try { chips = JSON.parse(hidden.value || "[]"); } catch (_) { chips = []; }
      const redraw = () => {
        hidden.value = JSON.stringify(chips);
        list.innerHTML = "";
        chips.forEach((c, idx) => {
          const isRo = wrap.dataset.ro === "1";
          const pill = document.createElement("span");
          pill.className = `inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] border mono ${t.pillActive}`;
          pill.innerHTML = isRo ? esc(c) : `${esc(c)} <button type="button" class="hover:text-white">&times;</button>`;
          if (!isRo) pill.querySelector("button").addEventListener("click", () => {
            chips.splice(idx, 1);
            redraw();
          });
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
      const name = sel.dataset.widgetKeypicker;
      const inp = container.querySelector(`[data-tpl-field="${name}"]`);
      sel.addEventListener("change", () => {
        if (sel.value === "__custom__") inp.classList.remove("hidden");
        else { inp.classList.add("hidden"); inp.value = sel.value; }
      });
    });

    container.querySelectorAll("[data-file-input]").forEach((fileInput) => {
      const name = fileInput.dataset.fileInput;
      const target = container.querySelector(`[data-tpl-field="${name}"]`);
      fileInput.addEventListener("change", async () => {
        const file = fileInput.files?.[0];
        if (!file) return;
        const buf = new Uint8Array(await file.arrayBuffer());
        target.value = toBase64Url(buf);
      });
    });

    container.querySelectorAll("[data-widget-datetime]").forEach((wrap) => {
      const name = wrap.dataset.widgetDatetime;
      const t = TONES[wrap.dataset.tone || "normal"] || TONES.normal;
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
      let viewYear = selected.getFullYear();
      let viewMonth = selected.getMonth();

      const syncOutputs = () => {
        const ms = selected.getTime();
        target.value = ms;
        if (epochEl) epochEl.textContent = ms;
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
          btn.className = isSel ? `py-1 rounded-md font-semibold mono ${t.btnSolid}` : "py-1 rounded-md hover:bg-[#261942] text-slate-200 mono";
          btn.textContent = d;
          btn.addEventListener("click", () => {
            selected.setFullYear(viewYear, viewMonth, d);
            syncOutputs();
            renderCal();
          });
          daysGrid.appendChild(btn);
        }
      };

      wrap.querySelector(`[data-dt-toggle="${name}"]`).addEventListener("click", () => {
        popover.classList.toggle("hidden");
        renderCal();
      });
      wrap.querySelector("[data-dt-done]").addEventListener("click", () => popover.classList.add("hidden"));
      wrap.querySelector("[data-dt-prev-month]").addEventListener("click", () => {
        viewMonth -= 1;
        if (viewMonth < 0) { viewMonth = 11; viewYear -= 1; }
        renderCal();
      });
      wrap.querySelector("[data-dt-next-month]").addEventListener("click", () => {
        viewMonth += 1;
        if (viewMonth > 11) { viewMonth = 0; viewYear += 1; }
        renderCal();
      });
      hourInput.addEventListener("input", () => {
        selected.setHours(Math.min(23, Math.max(0, Number(hourInput.value || 0))));
        syncOutputs();
      });
      minInput.addEventListener("input", () => {
        selected.setMinutes(Math.min(59, Math.max(0, Number(minInput.value || 0))));
        syncOutputs();
      });
      wrap.querySelectorAll("[data-dt-quick]").forEach((q) => {
        q.addEventListener("click", () => {
          const mode = q.dataset.dtQuick;
          selected = mode === "now" ? new Date() : new Date(Date.now() + Number(mode));
          viewYear = selected.getFullYear();
          viewMonth = selected.getMonth();
          syncOutputs();
          renderCal();
        });
      });

      syncOutputs();
    });
  }

  function renderItem(item, ctx) {
    if (Array.isArray(item?.entries) || item?.type === "panel" || item?.type === "block") {
      const t = getTone(item, ctx);
      const collapsed = Boolean(item.collapsed);
      const collapsible = item.collapsible !== false;
      const bodyHtml = (item.entries || []).map((child) => renderItem(child, ctx)).join("");
      return `
        <section class="rounded-xl bg-[#140c24] border ${t.border} overflow-hidden" data-widget-panel>
          <div class="px-3.5 py-2.5 bg-[#19102d] border-b ${t.border} flex items-center justify-between gap-2 ${collapsible ? "cursor-pointer" : ""}" ${collapsible ? "data-panel-toggle" : ""}>
            <div class="text-xs font-semibold ${t.text} tracking-wide">${esc(item.label || "Panel")}${t.badge}</div>
            ${collapsible ? `<span class="text-xs text-slate-400 mono" data-panel-arrow>${collapsed ? "+" : "−"}</span>` : ""}
          </div>
          <div class="p-3.5 space-y-3 ${collapsed ? "hidden" : ""}" data-panel-body>
            ${bodyHtml}
          </div>
        </section>`;
    }
    const wType = item?.widget?.type || "default";
    const fn = renderers[wType] || renderers.default;
    return fn(item, ctx);
  }

  function renderFields(container, fields, ctx = {}) {
    container.innerHTML = (fields || []).map((item) => renderItem(item, ctx)).join("");
    container.querySelectorAll("[data-panel-toggle]").forEach((hdr) => {
      hdr.addEventListener("click", () => {
        const panel = hdr.closest("[data-widget-panel]");
        const body = panel?.querySelector("[data-panel-body]");
        const arrow = hdr.querySelector("[data-panel-arrow]");
        if (!body) return;
        const isHidden = body.classList.toggle("hidden");
        if (arrow) arrow.textContent = isHidden ? "+" : "−";
      });
    });
    hydrate(container);
  }

  function collectValues(container) {
    const obj = {};
    container.querySelectorAll("[data-tpl-field]").forEach((el) => {
      const key = el.dataset.tplField;
      const kind = el.dataset.tplKind || "text";
      if (el.type === "checkbox" || kind === "boolean") obj[key] = el.checked;
      else if (kind === "number") obj[key] = Number(el.value);
      else if (kind === "json") {
        try { obj[key] = JSON.parse(el.value || "null"); } catch (_) { obj[key] = el.value; }
      } else if (kind === "pubkey_list") {
        obj[key] = el.value.split(/[\n,]+/).map((s) => s.trim()).filter(Boolean);
      } else obj[key] = el.value;
    });
    return obj;
  }

  global.LGatewayWidgets = {
    TONES,
    renderers,
    register(typeName, fn) { renderers[typeName] = fn; },
    renderFields,
    collectValues,
  };
})(window);