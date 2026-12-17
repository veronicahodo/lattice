/**
 * LGateway Shell (`static/shell.js`)
 * Owns collapsible left sidebar (tabs, signing keys, theme), unified top address bar,
 * modals, toasts, and API helpers.
 */
(function (global) {
  const UI = global.LGatewayUI;

  const LOCAL_LOG_STORAGE_KEY = "lg_local_log_scope";
  const LOCAL_LOG_MAX = 200;

  function sanitizeLocalLogChain(chain) {
    const gTime = global.LGatewayTime;
    const genesisMs = gTime?.getGenesisMs?.() || 0;
    let changed = false;
    const out = (chain || []).slice(-LOCAL_LOG_MAX).map((r) => {
      const at = r?.context?.at;
      const unixMs = r?.data_view?.json?.unix_ms;
      if (typeof at === "number" && at >= 1700000000000 && at <= 2500000000000) {
        changed = true;
        const gtAt = genesisMs > 0 ? gTime.msToMicromarks(at) : 0;
        return {
          ...r,
          context: { ...(r.context || {}), at: gtAt },
          data_view: r.data_view?.json
            ? { ...r.data_view, json: { ...r.data_view.json, unix_ms: unixMs || at, gt_at: gtAt } }
            : r.data_view,
        };
      }
      if (genesisMs > 0 && (!at || at === 0) && typeof unixMs === "number" && unixMs > 0) {
        changed = true;
        const gtAt = gTime.msToMicromarks(unixMs);
        return {
          ...r,
          context: { ...(r.context || {}), at: gtAt },
          data_view: r.data_view?.json
            ? { ...r.data_view, json: { ...r.data_view.json, gt_at: gtAt } }
            : r.data_view,
        };
      }
      return r;
    });
    if (changed) persistLocalLogChain(out);
    return out;
  }

  function loadLocalLogChain() {
    try {
      const raw = JSON.parse(localStorage.getItem(LOCAL_LOG_STORAGE_KEY) || "[]");
      if (!Array.isArray(raw)) return [];
      return sanitizeLocalLogChain(raw);
    } catch (_) {
      return [];
    }
  }

  function persistLocalLogChain(chain) {
    try {
      localStorage.setItem(LOCAL_LOG_STORAGE_KEY, JSON.stringify(chain.slice(-LOCAL_LOG_MAX)));
    } catch (_) {}
  }

  const initialLocalLog = loadLocalLogChain();

  const state = {
    activeTab: "scope",
    sidebarExpanded: false,
    keys: [],
    ushers: [],
    activeAuthorKey: (function () { try { return localStorage.getItem("lg_author_key") || localStorage.getItem("lg_browsing_key") || ""; } catch (_) { return ""; } })(),
    activeUsherKey: (function () { try { return localStorage.getItem("lg_usher_key") || ""; } catch (_) { return ""; } })(),
    browsingKey: (function () { try { return localStorage.getItem("lg_browsing_key") || localStorage.getItem("lg_author_key") || ""; } catch (_) { return ""; } })(),
    localLogChain: initialLocalLog,
    commsLog: initialLocalLog
      .slice()
      .reverse()
      .slice(0, 100)
      .map((r) => r?.data_view?.json)
      .filter(Boolean),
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

  const FRIENDLY_ERROR_MAP = [
    [/RtNotAllowed/i, "Record type is not allowed by this scope's policy."],
    [/AccessDenied/i, "Permission denied: your active key is not authorized for this action."],
    [/NotUsherForThisScope/i, "The selected usher does not manage this scope."],
    [/InvalidUsher/i, "Invalid usher endpoint selected."],
    [/ScopeRevoked/i, "This scope has been revoked."],
    [/PrevHashMismatch/i, "Scope head changed before submission — refresh and try again."],
    [/CurrentHashMismatch|CurrentHashNotSet/i, "Record hash verification failed."],
    [/QuorumCountUnder/i, "Not enough quorum ushers signed this record."],
    [/ObserverCountUnder/i, "Not enough observer ushers signed this record."],
    [/SignatureInvalid|SignatureNotInWindow/i, "Signature verification failed or expired."],
    [/DelayNotMet/i, "Submission cooldown delay has not elapsed yet."],
    [/DataBloated|RhexBloated/i, "Record payload exceeds the maximum allowed size."],
    [/DataIncorrectType|DataFailedCborDecode/i, "Record data format does not match what this record type expects."],
    [/SchemaFailed/i, "Record data failed schema validation."],
    [/SchemaNotFound/i, "Referenced schema could not be found."],
    [/AliasNotResolved/i, "Alias could not be resolved on this scope."],
    [/InvalidAliasTarget/i, "Alias must point to an existing record in the same scope."],
    [/TimeReversal/i, "Record timestamp is earlier than the previous record."],
    [/NonceReused/i, "Duplicate submission detected (nonce already used)."],
    [/InvalidScope/i, "Invalid scope name."],
    [/InvalidRt/i, "Invalid record type format."],
    [/Failed to fetch|NetworkError/i, "Could not reach the LGateway server."],
  ];

  function unwrapErrorText(raw) {
    let text = String(raw ?? "").trim();
    const jsonMatch = text.match(/\{\s*"error"\s*:\s*"([^"]+)"\s*\}/);
    if (jsonMatch) {
      text = text.replace(jsonMatch[0], jsonMatch[1]);
    }
    return text;
  }

  function humanizeError(raw) {
    let text = unwrapErrorText(raw);
    for (const [pattern, friendly] of FRIENDLY_ERROR_MAP) {
      if (pattern.test(text)) {
        const prefixMatch = text.match(/^([^:]{3,40}:)\s*/);
        const prefix = prefixMatch && !/rejected|error/i.test(prefixMatch[1]) ? `${prefixMatch[1]} ` : "";
        return `${prefix}${friendly}`;
      }
    }
    return text
      .replace(/(?:AuthorSign|UsherSign|QuorumSign|ObserverSign|Submit) rejected:\s*/gi, "")
      .replace(/\s+/g, " ")
      .trim();
  }

  function showToast(message, type = "info") {
    const container = document.getElementById("toastContainer");
    if (!container) return;
    const el = document.createElement("div");
    el.className = "lg-card px-4 py-2.5 text-xs font-medium shadow-xl";
    el.style.borderColor = type === "error" ? "var(--lg-critical)" : "var(--lg-accent)";
    el.style.cursor = "pointer";
    el.title = "Click to dismiss";
    el.textContent = type === "error" ? humanizeError(message) : String(message ?? "");
    el.addEventListener("click", () => el.remove());
    container.appendChild(el);
    const durationMs = type === "error" ? 7000 : 6000;
    setTimeout(() => el.remove(), durationMs);
  }

  function countResponseRecords(data) {
    if (!data || typeof data !== "object") return "—";
    if (Array.isArray(data.rhex)) return data.rhex.length;
    if (Array.isArray(data.payload)) return data.payload.length;
    if (Array.isArray(data.keys)) return data.keys.length;
    if (Array.isArray(data.fields)) return data.fields.length;
    if (data.action !== undefined || data.hash !== undefined || data.status !== undefined) return 1;
    return "—";
  }

  function pushCommsEntry(entry) {
    state.commsLog.unshift(entry);
    if (state.commsLog.length > 100) state.commsLog.length = 100;
    global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
  }

  function currentGenesisMicromarks() {
    const gTime = global.LGatewayTime;
    const genesisMs = gTime?.getGenesisMs?.() || 0;
    return genesisMs > 0 ? gTime.msToMicromarks(Date.now()) : 0;
  }

  function appendLocalLogRecord(entry) {
    const chain = state.localLogChain;
    const prev = chain.length ? (chain[chain.length - 1].curr || "") : "";
    const curr = `local:${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
    const seq = chain.length + 1;
    const gtAt = currentGenesisMicromarks();
    entry.unix_ms = Date.now();
    entry.gt_at = gtAt;
    const rhex = {
      curr,
      intent: {
        scope: "-log-",
        prev,
        rt: entry.ok ? "comms:request" : "comms:error",
        schema: "local:comms",
        author: state.activeAuthorKey || state.browsingKey || "local",
        usher: state.activeUsherKey || "lgateway-ui",
        data_hash: curr,
      },
      context: {
        at: gtAt,
        s: ["seq", seq],
      },
      sigs: [],
      data_view: {
        kind: "Json",
        json: { ...entry },
      },
    };
    chain.push(rhex);
    if (chain.length > LOCAL_LOG_MAX) {
      chain.splice(0, chain.length - LOCAL_LOG_MAX);
    }
    persistLocalLogChain(chain);
    global.dispatchEvent(new CustomEvent("lg:local-log-updated", { detail: chain }));
  }

  function finalizeCommsEntry(entry) {
    appendLocalLogRecord(entry);
    global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
  }

  function getLocalLogChain() {
    state.localLogChain = sanitizeLocalLogChain(state.localLogChain);
    return state.localLogChain.slice();
  }

  function clearLocalLogChain() {
    state.localLogChain = [];
    state.commsLog = [];
    persistLocalLogChain([]);
    global.dispatchEvent(new CustomEvent("lg:local-log-updated", { detail: state.localLogChain }));
    global.dispatchEvent(new CustomEvent("lg:comms-updated", { detail: state.commsLog }));
  }

  async function trackedFetch(method, path, fetchOpts, opts = {}) {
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
      if (opts && opts.rawResponse) {
        if (!res.ok) {
          entry.records = 0;
        } else {
          try {
            const cloned = await res.clone().json();
            entry.records = countResponseRecords(cloned);
          } catch (_) {
            entry.records = "—";
          }
        }
        finalizeCommsEntry(entry);
        return res;
      }
      if (!res.ok) {
        entry.records = 0;
        finalizeCommsEntry(entry);
        throw new Error(unwrapErrorText(await res.text()) || `HTTP ${res.status}`);
      }
      const data = res.status === 204 ? null : await res.json();
      if (data && data.genesis_ms) {
        global.LGatewayTime?.setGenesisMs?.(data.genesis_ms);
      }
      entry.records = countResponseRecords(data);
      finalizeCommsEntry(entry);
      return data;
    } catch (err) {
      if (entry.status === "pending") {
        entry.status = err?.name === "AbortError" ? "TIMEOUT" : "ERR";
        entry.ok = false;
        entry.records = 0;
        entry.durationMs = Math.round(performance.now() - t0);
        finalizeCommsEntry(entry);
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
              <polygon points="12 1.5 21 6.5 21 17.5 12 22.5 3 17.5 3 6.5" fill="#7e22ce"/>
              <polygon points="12 1.5 21 6.5 16.5 9 12 6.5" fill="#a855f7"/>
              <polygon points="12 1.5 12 6.5 7.5 9 3 6.5" fill="#c084fc"/>
              <polygon points="3 6.5 7.5 9 7.5 15 3 17.5" fill="#9333ea"/>
              <polygon points="21 6.5 21 17.5 16.5 15 16.5 9" fill="#6b21a8"/>
              <polygon points="3 17.5 7.5 15 12 17.5 12 22.5" fill="#6b21a8"/>
              <polygon points="21 17.5 12 22.5 12 17.5 16.5 15" fill="#581c87"/>
              <polygon points="12 6.5 16.5 9 16.5 15 12 17.5 7.5 15 7.5 9" fill="#a855f7" stroke="#f3e8ff" stroke-width="0.9" stroke-linejoin="round"/>
              <line x1="12" y1="1.5" x2="12" y2="6.5" stroke="#f3e8ff" stroke-width="0.9"/>
              <line x1="21" y1="6.5" x2="16.5" y2="9" stroke="#f3e8ff" stroke-width="0.9"/>
              <line x1="21" y1="17.5" x2="16.5" y2="15" stroke="#e9d5ff" stroke-width="0.9"/>
              <line x1="12" y1="22.5" x2="12" y2="17.5" stroke="#e9d5ff" stroke-width="0.9"/>
              <line x1="3" y1="17.5" x2="7.5" y2="15" stroke="#f3e8ff" stroke-width="0.9"/>
              <line x1="3" y1="6.5" x2="7.5" y2="9" stroke="#f3e8ff" stroke-width="0.9"/>
              <polygon points="12 1.5 21 6.5 21 17.5 12 22.5 3 17.5 3 6.5" fill="none" stroke="#e9d5ff" stroke-width="1.4" stroke-linejoin="round"/>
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
    aside.querySelector("#themeToggleBtn")?.addEventListener("click", () => {
      const order = ["darkPurple", "business", "highContrast"];
      const next = order[(order.indexOf(UI.getTheme().id) + 1) % order.length];
      UI.setTheme(next);
      saveThemeOverride(next);
      renderSidebar();
    });
  }

  function formatAppendAddress(scope, rt, schema) {
    const sc = (scope || "").trim() || "-root-";
    const r = (rt || "").trim();
    const s = (schema || "").trim();
    if (!r) return sc === "-root-" ? "" : sc;
    return `${sc}/!${r}${s ? `&${s}` : ""}`;
  }

  function setAddressBar(value) {
    const inp = document.getElementById("globalAddressInput");
    if (inp) inp.value = value ?? "";
  }

  function syncAppendAddressBar() {
    if (state.activeTab !== "append") return;
    const scope = document.getElementById("appendScope")?.value || "";
    const rt = document.getElementById("appendRt")?.value || "";
    const schema = document.getElementById("appendSchema")?.value || "";
    setAddressBar(formatAppendAddress(scope, rt, schema));
  }

  function parseLatticeUri(rawInput, activeTab) {
    let raw = String(rawInput || "").trim();
    if (/^lattice:\/\//i.test(raw)) raw = raw.slice(10);
    raw = raw.replace(/^\/+/, "");

    const appendIdx = raw.indexOf("/!");
    if (appendIdx !== -1 || raw.startsWith("!")) {
      let scopePart = appendIdx !== -1 ? raw.slice(0, appendIdx).trim() : "";
      let rest = appendIdx !== -1 ? raw.slice(appendIdx + 2).trim() : raw.slice(1).trim();
      if (scopePart === "-root-") scopePart = "";
      let rt = rest;
      let schema = "";
      const ampIdx = rest.indexOf("&");
      if (ampIdx !== -1) {
        rt = rest.slice(0, ampIdx).trim();
        schema = rest.slice(ampIdx + 1).trim();
      } else {
        rt = rt.replace(/\/@\d+$/, "").trim();
      }
      return { target: "append", scope: scopePart, rt, schema };
    }

    if (raw === "$" || raw.endsWith("/$")) {
      let scopePart = raw === "$" ? "" : raw.slice(0, -2).trim();
      if (scopePart === "-root-") scopePart = "";
      return { target: "swarm", scope: scopePart || "swarm" };
    }

    if (activeTab === "swarm") {
      let scopePart = raw.replace(/\/+$/, "").trim();
      if (scopePart === "-root-") scopePart = "";
      return { target: "swarm", scope: scopePart || "swarm" };
    }

    if (activeTab === "append") {
      let scopePart = raw.replace(/\/+$/, "").trim();
      if (scopePart === "-root-") scopePart = "";
      return { target: "append", scope: scopePart };
    }

    let scopePart = raw;
    let inlineIds = [];
    const slashIdx = raw.indexOf("/");
    if (slashIdx !== -1) {
      scopePart = raw.slice(0, slashIdx).trim();
      const tail = raw.slice(slashIdx + 1).trim();
      if (tail) inlineIds = tail.split(",").map((s) => s.trim()).filter(Boolean);
    }
    if (scopePart === "-root-") scopePart = "";
    return { target: "scope", scope: scopePart, identifiers: inlineIds };
  }

  function updateTopBarForTab(tabName) {
    const titleEl = document.getElementById("globalPageTitle");
    const subEl = document.getElementById("globalPageSubtitle");
    const addrForm = document.getElementById("globalAddressForm");
    const addrInput = document.getElementById("globalAddressInput");
    const settingsActions = document.getElementById("globalSettingsActions");
    const idsBox = document.getElementById("idsCollapseBox");

    ["scope", "append", "swarm"].forEach((t) => {
      document.getElementById(`navActions-${t}`)?.classList.toggle("hidden", t !== tabName);
    });

    if (tabName === "settings") {
      if (titleEl) titleEl.textContent = "Settings";
      if (subEl) {
        subEl.textContent = "Enclave keys, system health & gateway diagnostics";
        subEl.classList.remove("hidden");
      }
      addrForm?.classList.add("hidden");
      settingsActions?.classList.remove("hidden");
      idsBox?.classList.add("hidden");
      return;
    }

    addrForm?.classList.remove("hidden");
    settingsActions?.classList.add("hidden");
    subEl?.classList.add("hidden");
    if (tabName !== "scope") idsBox?.classList.add("hidden");

    if (tabName === "scope") {
      if (titleEl) titleEl.textContent = "Scope Browser";
      if (addrInput) {
        addrInput.placeholder = "scope.name (blank = root)";
        addrInput.value = global.LGateway?.ScopeBrowser?.getCurrentScope?.() ?? "";
      }
    } else if (tabName === "append") {
      if (titleEl) titleEl.textContent = "Append R⬢";
      if (addrInput) {
        addrInput.placeholder = "scope.name/!record:type&uri.to.schema/@0";
        syncAppendAddressBar();
      }
    } else if (tabName === "swarm") {
      if (titleEl) titleEl.textContent = "Swarm Control";
      const swScope = (document.getElementById("swarmScopeInput")?.value || "swarm").trim() || "swarm";
      if (addrInput) {
        addrInput.placeholder = "scope.name/$";
        addrInput.value = `${swScope}/$`;
      }
    }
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
              <label class="block text-xs lg-muted mb-1">Target Usher (Endpoint ID)</label>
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
            <p class="text-xs lg-muted">Use <span class="mono">::var.name</span>, <span class="mono">.subscope::var.name</span>, or <span class="mono">scope.name/@alias::var.name</span> (<span class="mono">lattice://</span> optional) to bind values across any scope or time.</p>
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
    updateTopBarForTab(tabName);
    if (tabName === "swarm") global.LGateway?.SwarmLens?.refreshAll?.();
    if (tabName === "settings") global.LGateway?.Settings?.refreshSystemHealth?.();
  }

  function updateActiveKeyBadge() {
    const authorKey = state.keys.find((k) => k.pubkey === (state.activeAuthorKey || state.browsingKey)) || state.keys[0];
    const usherKey = state.ushers.find((u) => u.pubkey === (state.activeUsherKey || state.defaultUsher)) || state.ushers[0];
    const authEl = document.getElementById("globalAuthorSigil");
    const ushEl = document.getElementById("globalUsherSigil");
    if (authEl) authEl.textContent = authorKey ? authorKey.sigil : "💠—";
    if (ushEl) ushEl.textContent = usherKey ? usherKey.sigil : "ep:—";
  }

  function populateKeyDropdowns(keys, ushers) {
    state.keys = keys || [];
    state.ushers = Array.isArray(ushers) && ushers.length
      ? ushers
      : (state.defaultUsher
          ? [{ label: "Default Usher", pubkey: state.defaultUsher, sigil: `ep:${state.defaultUsher.slice(0, 8)}`, role: "default" }]
          : []);
    const fill = (id, list, incDef) => {
      const sel = document.getElementById(id);
      if (!sel) return;
      sel.innerHTML = incDef ? '<option value="">Default (scope usher)</option>' : "";
      list.forEach((k) => {
        const opt = document.createElement("option");
        opt.value = k.pubkey;
        opt.textContent = `${k.sigil} ${k.label} (${k.role})`;
        sel.appendChild(opt);
      });
    };
    fill("browsingKeySelect", state.keys, true);
    const bkSel = document.getElementById("browsingKeySelect");
    if (bkSel) bkSel.value = state.browsingKey || "";
    const bkFound = state.keys.find((k) => k.pubkey === state.browsingKey);
    const bkLbl = document.getElementById("activeBrowsingKeyLabel");
    if (bkLbl) bkLbl.textContent = bkFound ? bkFound.sigil : "Key";
    fill("modalAuthorSelect", state.keys, false);
    fill("modalUsherSelect", state.ushers, false);
    const validPubs = new Set(state.keys.map((k) => k.pubkey));
    const validUsherPubs = new Set(state.ushers.map((u) => u.pubkey));
    if ((!state.activeAuthorKey || !validPubs.has(state.activeAuthorKey)) && state.keys[0]) {
      state.activeAuthorKey = state.keys[0].pubkey;
    }
    if (!state.browsingKey || !validPubs.has(state.browsingKey)) {
      state.browsingKey = state.activeAuthorKey || state.keys[0]?.pubkey || "";
    }
    if (!state.activeUsherKey || !validUsherPubs.has(state.activeUsherKey)) {
      state.activeUsherKey = (state.defaultUsher && validUsherPubs.has(state.defaultUsher))
        ? state.defaultUsher
        : (state.ushers[0]?.pubkey || state.defaultUsher || "");
      try { localStorage.setItem("lg_usher_key", state.activeUsherKey); } catch (_) {}
    }
    updateActiveKeyBadge();
    global.dispatchEvent(new CustomEvent("lg:keys-updated", { detail: state.keys }));
  }

  async function loadKeysFromStore() {
    try {
      const data = await apiGet("/keys");
      if (data.genesis_ms) global.LGatewayTime?.setGenesisMs?.(data.genesis_ms);
      if (data.default_usher) {
        state.defaultUsher = data.default_usher;
      }
      populateKeyDropdowns(data.keys || [], data.ushers || []);
    } catch (err) {
      showToast(`Failed to load keys: ${err.message}`, "error");
    }
  }

  function initShell() {
    applyInitialTheme();
    mountShell();
    updateTopBarForTab(state.activeTab);
    loadKeysFromStore();

    document.getElementById("globalAddressForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const raw = document.getElementById("globalAddressInput")?.value || "";
      const parsed = parseLatticeUri(raw, state.activeTab);
      if (parsed.target === "append") {
        if (state.activeTab !== "append") switchTab("append");
        global.LGateway?.Append?.prefill?.({
          scope: parsed.scope,
          rt: parsed.rt,
          schema: parsed.schema,
        });
      } else if (parsed.target === "swarm") {
        const swInput = document.getElementById("swarmScopeInput");
        if (swInput) swInput.value = parsed.scope;
        if (state.activeTab !== "swarm") switchTab("swarm");
        else {
          setAddressBar(`${parsed.scope}/$`);
          global.LGateway?.SwarmLens?.refreshAll?.();
        }
      } else {
        if (state.activeTab !== "scope") switchTab("scope");
        const boxIds = (document.getElementById("fetchIdentifiers")?.value || "")
          .split(/[\n,]+/)
          .map((s) => s.trim())
          .filter(Boolean);
        const ids = parsed.identifiers?.length ? parsed.identifiers : boxIds;
        global.LGateway?.ScopeBrowser?.openScope?.(parsed.scope, ids);
      }
    });

    const keysModal = document.getElementById("keysModal");
    const openUnifiedKeysModal = () => {
      const aSel = document.getElementById("modalAuthorSelect");
      const uSel = document.getElementById("modalUsherSelect");
      if (aSel) aSel.value = state.activeAuthorKey || state.browsingKey || "";
      if (uSel) uSel.value = state.activeUsherKey || state.defaultUsher || "";
      keysModal?.classList.remove("hidden");
    };
    document.getElementById("globalActiveKeysBtn")?.addEventListener("click", openUnifiedKeysModal);
    document.getElementById("closeKeysModalBtn").addEventListener("click", () => keysModal.classList.add("hidden"));
    document.getElementById("applyKeysModalBtn").addEventListener("click", () => {
      state.activeAuthorKey = document.getElementById("modalAuthorSelect").value;
      state.activeUsherKey = document.getElementById("modalUsherSelect").value;
      state.browsingKey = state.activeAuthorKey;
      try {
        localStorage.setItem("lg_author_key", state.activeAuthorKey);
        localStorage.setItem("lg_browsing_key", state.browsingKey);
        localStorage.setItem("lg_usher_key", state.activeUsherKey);
      } catch (_) {}
      updateActiveKeyBadge();
      keysModal.classList.add("hidden");
      global.dispatchEvent(new CustomEvent("lg:browsing-key-changed", { detail: state.browsingKey }));
      global.dispatchEvent(new CustomEvent("lg:keys-changed", {
        detail: { author: state.activeAuthorKey, usher: state.activeUsherKey },
      }));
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
      if (state.browsingKey) state.activeAuthorKey = state.browsingKey;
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
    } else if (action === "swarm") {
      const swInput = document.getElementById("swarmScopeInput");
      if (swInput) swInput.value = scope || "swarm";
      switchTab("swarm");
    }
  };

  global.LGateway = global.LGateway || {};
  global.LGateway.Shell = {
    state,
    showToast,
    humanizeError,
    trackedFetch,
    getLocalLogChain,
    clearLocalLogChain,
    apiGet,
    apiPost,
    switchTab,
    loadKeysFromStore,
    updateActiveKeyBadge,
    setAddressBar,
    syncAppendAddressBar,
  };

  document.addEventListener("DOMContentLoaded", initShell);
})(window);
