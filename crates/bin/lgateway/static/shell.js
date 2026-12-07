/**
 * LGateway Shell (`static/shell.js`)
 * Owns collapsible left sidebar (tabs, signing keys, theme), modals, toasts, and API helpers.
 */
(function (global) {
  const UI = global.LGatewayUI;

  const state = {
    activeTab: "scope",
    sidebarExpanded: false,
    keys: [],
    activeAuthorKey: "",
    activeUsherKey: "",
    browsingKey: (function () { try { return localStorage.getItem("lg_browsing_key") || ""; } catch (_) { return ""; } })(),
    commsLog: [],
  };


  function getSavedThemeOverride() {
    try {
      const m = document.cookie.match(/(?:^|;\s*)lg_theme=([^;]+)/);
      if (m && m[1]) return decodeURIComponent(m[1]);
    } catch (_) {}
    try {
      return localStorage.getItem("lg_theme") || "";
    } catch (_) {
      return "";
    }
  }

  function saveThemeOverride(themeId) {
    try {
      document.cookie = `lg_theme=${encodeURIComponent(themeId)}; path=/; max-age=31536000; SameSite=Lax`;
    } catch (_) {}
    try {
      localStorage.setItem("lg_theme", themeId);
    } catch (_) {}
  }

  function applyInitialTheme() {
    const saved = getSavedThemeOverride();
    if (saved && UI.THEMES[saved]) {
      UI.setTheme(saved);
      return;
    }
    const prefersLight = Boolean(global.matchMedia && global.matchMedia("(prefers-color-scheme: light)").matches);
    UI.setTheme(prefersLight ? "business" : "darkPurple");
  }

  function showToast(message, type = "info") {
    const container = document.getElementById("toastContainer");
    if (!container) return;
    const el = document.createElement("div");
    el.className = "lg-card px-4 py-2.5 text-xs font-medium shadow-xl";
    el.style.borderColor = type === "error" ? "var(--lg-critical)" : "var(--lg-accent)";
    el.textContent = message;
    container.appendChild(el);
    setTimeout(() => el.remove(), 3500);
  }

  function countResponseRecords(data) {
    if (!data || typeof data !== "object") return "—";
    if (Array.isArray(data.rhex)) return data.rhex.length;
    if (Array.isArray(data.keys)) return data.keys.length;
    if (Array.isArray(data.fields)) return data.fields.length;
    if (data.action !== undefined) return 1;
    return "—";
  }

  function pushCommsEntry(entry) {
    state.commsLog.unshift(entry);
    if (state.commsLog.length > 100) state.commsLog.length = 100;
    global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
  }

  async function trackedFetch(method, path, fetchOpts) {
    const t0 = performance.now();
    const entry = {
      id: `${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      time: new Date().toLocaleTimeString(),
      method,
      path,
      status: "pending",
      ok: true,
      records: "…",
      durationMs: "…",
    };
    pushCommsEntry(entry);
    try {
      const res = await fetch(path, fetchOpts);
      entry.status = res.status;
      entry.ok = res.ok;
      entry.durationMs = Math.round(performance.now() - t0);
      if (!res.ok) {
        entry.records = 0;
        global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
        throw new Error((await res.text()) || `HTTP ${res.status}`);
      }
      const data = res.status === 204 ? null : await res.json();
      entry.records = countResponseRecords(data);
      global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
      return data;
    } catch (err) {
      if (entry.status === "pending") {
        entry.status = "ERR";
        entry.ok = false;
        entry.records = 0;
        entry.durationMs = Math.round(performance.now() - t0);
        global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
      }
      throw err;
    }
  }

  async function apiGet(path) {
    return trackedFetch("GET", path, undefined);
  }

  async function apiPost(path, body) {
    return trackedFetch("POST", path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  }

  function renderSidebar() {
    const aside = document.getElementById("appSidebar");
    if (!aside) return;
    const exp = state.sidebarExpanded;
    const iconFn = typeof global.drawIcon === "function" ? global.drawIcon : () => "";
    const navItems = [
      { id: "scope", label: "Scope Browser", icon: "compass" },
      { id: "append", label: "Append R⬢", icon: "plus_square" },
      { id: "swarm", label: "Swarm Lens", icon: "server" },
      { id: "settings", label: "Settings", icon: "settings" },
    ];

    aside.className = `shrink-0 sticky top-0 h-screen z-30 flex flex-col justify-between p-2.5 transition-all ${exp ? "w-52" : "w-14"}`;
    aside.style.background = "var(--lg-surface)";
    aside.style.borderRight = "var(--lg-bw) solid var(--lg-border)";

    aside.innerHTML = `
      <div class="space-y-3">
        <button id="toggleSidebarBtn" type="button" title="${exp ? "Collapse sidebar" : "Expand sidebar"}"
          class="w-full flex items-center ${exp ? "gap-2.5 px-1" : "justify-center"} cursor-pointer rounded-lg py-0.5 hover:opacity-90 transition-opacity text-left">
          <div class="w-9 h-9 flex items-center justify-center shrink-0">
            <svg width="32" height="32" viewBox="0 0 24 24" fill="none">
              <polygon points="12 1.5 21 6.75 21 17.25 12 22.5 3 17.25 3 6.75" fill="#9333ea" stroke="#d8b4fe" stroke-width="1.6" stroke-linejoin="round"/>
              <polygon points="12 6.5 16.75 9.25 16.75 14.75 12 17.5 7.25 14.75 7.25 9.25" fill="#7e22ce" stroke="#e9d5ff" stroke-width="1.1" stroke-linejoin="round"/>
            </svg>
          </div>
          ${exp ? `<div class="min-w-0 flex-1"><div class="text-sm font-semibold leading-tight truncate">LGateway</div><div class="text-[10px] lg-muted truncate">R⬢ DAG Console</div></div>` : ""}
        </button>

        <nav class="space-y-1.5 pt-2" style="border-top:var(--lg-bw) solid var(--lg-border)">
          ${navItems.map((t) => {
            const active = state.activeTab === t.id;
            return `
              <button type="button" data-tab="${t.id}" title="${t.label}"
                class="tab-btn w-full lg-btn ${active ? "lg-tab-active" : "lg-tab-idle"} flex items-center ${exp ? "gap-2.5 px-3 py-2 text-left" : "justify-center p-2"}">
                ${iconFn(t.icon, { size: 16, className: "shrink-0" })}
                ${exp ? `<span class="truncate">${t.label}</span>` : ""}
              </button>`;
          }).join("")}
        </nav>
      </div>

      <div class="space-y-1.5 pt-2" style="border-top:var(--lg-bw) solid var(--lg-border)">
        <button id="openKeysModalBtn" type="button" title="Signing Keys"
          class="w-full lg-btn lg-btn-secondary flex items-center ${exp ? "gap-2.5 px-3 py-2 text-left" : "justify-center p-2"}">
          ${iconFn("key", { size: 16, className: "shrink-0" })}
          ${exp ? `<span class="truncate">Signing Keys</span>` : ""}
        </button>
        <button id="themeToggleBtn" type="button" title="Theme: ${UI.getTheme().label}"
          class="w-full lg-btn lg-btn-secondary flex items-center ${exp ? "gap-2.5 px-3 py-2 text-left" : "justify-center p-2"}">
          ${iconFn("sun", { size: 16, className: "shrink-0" })}
          ${exp ? `<span class="truncate">${UI.getTheme().label}</span>` : ""}
        </button>
      </div>
    `;

    aside.querySelector("#toggleSidebarBtn")?.addEventListener("click", () => {
      state.sidebarExpanded = !state.sidebarExpanded;
      renderSidebar();
    });
    aside.querySelectorAll(".tab-btn").forEach((b) => {
      b.addEventListener("click", () => switchTab(b.dataset.tab));
    });
    aside.querySelector("#openKeysModalBtn")?.addEventListener("click", () => {
      document.getElementById("modalAuthorSelect").value = state.activeAuthorKey;
      document.getElementById("modalUsherSelect").value = state.activeUsherKey;
      document.getElementById("keysModal").classList.remove("hidden");
    });
    aside.querySelector("#themeToggleBtn")?.addEventListener("click", () => {
      const order = ["darkPurple", "business", "highContrast"];
      const next = order[(order.indexOf(UI.getTheme().id) + 1) % order.length];
      UI.setTheme(next);
      saveThemeOverride(next);
      renderSidebar();
    });
  }

  function mountShell() {
    renderSidebar();

    document.getElementById("appModals").innerHTML =
      UI.drawModal({
        id: "keysModal",
        title: "Active Signing & Usher Keys",
        closeId: "closeKeysModalBtn",
        bodyHtml: `
          <div class="space-y-3">
            <div>
              <label class="block text-xs lg-muted mb-1">Author Key (from Enclave)</label>
              <select id="modalAuthorSelect" class="lg-input mono"></select>
            </div>
            <div>
              <label class="block text-xs lg-muted mb-1">Target Usher Key</label>
              <select id="modalUsherSelect" class="lg-input mono"></select>
            </div>
            <div class="flex justify-end pt-2">${UI.drawButton({ id: "applyKeysModalBtn", label: "Save Keys" })}</div>
          </div>`,
      }) +
      UI.drawModal({
        id: "browsingKeyModal",
        title: "Select Browsing Key",
        closeId: "closeBrowsingKeyModalBtn",
        bodyHtml: `
          <p class="text-xs lg-muted mb-2">This key is used for the active scope and any linked scopes auto-fetched by Lenses.</p>
          <select id="browsingKeySelect" class="lg-input mono"><option value="">Default (scope usher)</option></select>
          <div class="flex justify-end pt-2">${UI.drawButton({ id: "applyBrowsingKeyBtn", label: "Apply" })}</div>`,
      }) +
      UI.drawModal({
        id: "lensEditorModal",
        title: "Scope Lens & Override",
        closeId: "closeLensEditorBtn",
        bodyHtml: `
          <div class="space-y-2.5">
            <div class="flex items-center gap-2">
              <input id="lensOverrideScopeInput" type="text" placeholder="Load lens from scope (e.g. lens.social.feed)" class="lg-input mono flex-1" />
              ${UI.drawButton({ id: "loadLensFromScopeBtn", label: "Load", variant: "secondary" })}
            </div>
            <p class="text-xs lg-muted">Use <span class="mono">{scope}</span> or <span class="mono">.subscope</span> wildcards (e.g. <span class="mono">lattice://{scope}.feed#posts</span>) to reuse one Lens across any scope.</p>
            <textarea id="lensJsonTextarea" rows="11" class="lg-input mono text-[11px]"></textarea>
            <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
              <label class="inline-flex items-center gap-1.5 text-xs lg-muted cursor-pointer">
                <input id="keepLensOverrideChk" type="checkbox" class="accent-[var(--lg-accent)]" />
                <span>Keep override across scopes</span>
              </label>
              <div class="flex items-center gap-2">
                ${UI.drawButton({ id: "resetDefaultLensBtn", label: "Reset Default", variant: "secondary" })}
                ${UI.drawButton({ id: "saveLensJsonBtn", label: "Apply Lens" })}
              </div>
            </div>
          </div>`,
      }) +
      UI.drawModal({
        id: "infoModal",
        titleId: "infoModalTitle",
        title: "About",
        bodyId: "infoModalBody",
        closeId: "closeInfoModalBtn",
        okId: "okInfoModalBtn",
      });
  }

  function switchTab(tabName) {
    state.activeTab = tabName;
    document.querySelectorAll(".tab-panel").forEach((p) => p.classList.add("hidden"));
    document.getElementById(`tab-${tabName}`)?.classList.remove("hidden");
    renderSidebar();
    if (tabName === "swarm") global.LGateway?.SwarmLens?.refreshAll?.();
  }

  function updateActiveKeyBadge() {
    const found = state.keys.find((k) => k.pubkey === state.activeAuthorKey);
    const el = document.getElementById("activeAppendKeyBadge");
    if (el) el.textContent = found ? `${found.sigil} ${found.label}` : "Auto";
  }

  function populateKeyDropdowns(keys) {
    state.keys = keys || [];
    const fill = (id, incDef) => {
      const sel = document.getElementById(id);
      if (!sel) return;
      sel.innerHTML = incDef ? '<option value="">Default (scope usher)</option>' : "";
      state.keys.forEach((k) => {
        const opt = document.createElement("option");
        opt.value = k.pubkey;
        opt.textContent = `${k.sigil} ${k.label} (${k.role})`;
        sel.appendChild(opt);
      });
    };
    fill("browsingKeySelect", true);
    const bkSel = document.getElementById("browsingKeySelect");
    if (bkSel) bkSel.value = state.browsingKey || "";
    const bkFound = state.keys.find((k) => k.pubkey === state.browsingKey);
    const bkLbl = document.getElementById("activeBrowsingKeyLabel");
    if (bkLbl) bkLbl.textContent = bkFound ? bkFound.sigil : "Key";
    fill("modalAuthorSelect", false);
    fill("modalUsherSelect", false);
    if (!state.activeAuthorKey && state.keys[0]) state.activeAuthorKey = state.keys[0].pubkey;
    if (!state.activeUsherKey && state.keys[0]) state.activeUsherKey = state.keys[0].pubkey;
    updateActiveKeyBadge();
    global.dispatchEvent(new CustomEvent("lg:keys-updated", { detail: state.keys }));
  }

  async function loadKeysFromStore() {
    try {
      const data = await apiGet("/keys");
      if (data.genesis_ms) global.LGatewayTime?.setGenesisMs?.(data.genesis_ms);
      populateKeyDropdowns(data.keys || []);
    } catch (err) {
      showToast(`Failed to load keys: ${err.message}`, "error");
    }
  }

  function initShell() {
    applyInitialTheme();
    mountShell();
    loadKeysFromStore();

    const keysModal = document.getElementById("keysModal");
    document.getElementById("closeKeysModalBtn").addEventListener("click", () => keysModal.classList.add("hidden"));
    document.getElementById("applyKeysModalBtn").addEventListener("click", () => {
      state.activeAuthorKey = document.getElementById("modalAuthorSelect").value;
      state.activeUsherKey = document.getElementById("modalUsherSelect").value;
      updateActiveKeyBadge();
      keysModal.classList.add("hidden");
    });

    const bkModal = document.getElementById("browsingKeyModal");
    document.getElementById("openBrowsingKeyModalBtn")?.addEventListener("click", () => {
      const sel = document.getElementById("browsingKeySelect");
      if (sel) sel.value = state.browsingKey || "";
      bkModal.classList.remove("hidden");
    });
    document.getElementById("closeBrowsingKeyModalBtn").addEventListener("click", () => bkModal.classList.add("hidden"));
    document.getElementById("applyBrowsingKeyBtn").addEventListener("click", () => {
      state.browsingKey = document.getElementById("browsingKeySelect").value;
      try { localStorage.setItem("lg_browsing_key", state.browsingKey); } catch (_) {}
      const found = state.keys.find((k) => k.pubkey === state.browsingKey);
      const lbl = document.getElementById("activeBrowsingKeyLabel");
      if (lbl) lbl.textContent = found ? found.sigil : "Key";
      bkModal.classList.add("hidden");
      global.dispatchEvent(new CustomEvent("lg:browsing-key-changed", { detail: state.browsingKey }));
    });
  }

  global.__lgNavHandler = ({ action, scope, identifiers, rt, schema, pinCurrent }) => {
    if (action === "scope" || action === "pin_and_scope") {
      switchTab("scope");
      if (pinCurrent) {
        global.LGateway?.ScopeBrowser?.tackCurrentView({ openNewAbove: true });
      }
      global.LGateway?.ScopeBrowser?.openScope(scope || "", identifiers || []);
    } else if (action === "append") {
      switchTab("append");
      global.LGateway?.Append?.prefill({ scope, rt, schema });
    }
  };

  global.LGateway = global.LGateway || {};
  global.LGateway.Shell = {
    state,
    showToast,
    apiGet,
    apiPost,
    switchTab,
    loadKeysFromStore,
    updateActiveKeyBadge,
  };

  document.addEventListener("DOMContentLoaded", initShell);
})(window);
