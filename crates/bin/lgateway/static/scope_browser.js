/**
 * LGateway Scope Browser (`static/scope_browser.js`)
 *
 * - Defaults to Chain view unless a `lens:default` record is present
 *   (supports inline `RhexData::Json` or an Iroh-blobs ticket).
 * - Compact icon-only Pin / Tack & Open Above controls.
 * - Cross-scope value pulling in Lenses with auto-fetching of linked scopes
 *   using the requesting browsing key (`as_key`), surfaced via a hover icon.
 * - Compact timeline scrubber for data-changing steps + strong historical banner
 *   when not viewing the latest record, plus `timeseries`/`history` widget hydration.
 */
(function (global) {
  const UI = global.LGatewayUI;

  const sbState = {
    active: {
      scope: "",
      browsingKey: "",
      items: [],
      summary: "Enter a scope above to browse.",
      viewMode: "chain",
      hasDefaultLens: false,
      loadError: null,
      editingLens: false,
      editMode: "visual",
      lensOverride: false,
      keepLensOverride: false,
      rtFilterTerms: [],
      expandedIndices: new Set(),
      lens: null,
      linkedStatus: {},
      timeSteps: [], // sorted array of { at, tick, label, rt }
      selectedStepIdx: -1, // -1 or last index = latest
      tabState: {},
    },
    pinnedViews: [],
    scopeCache: new Map(),
    blobCache: new Map(),
    imageConsent: {
      scopes: new Set(),
      items: new Set(),
    },
    nextPinId: 1,
    recentScopes: [],
  };


  function loadRecentScopes() {
    try {
      const raw = JSON.parse(localStorage.getItem("lg_recent_scopes") || "[]");
      if (Array.isArray(raw)) sbState.recentScopes = raw.slice(0, 12);
    } catch (_) {}
  }

  function recordRecentScope(scope) {
    const clean = (scope || "").trim();
    const label = clean || "-root-";
    sbState.recentScopes = [label, ...sbState.recentScopes.filter((s) => s !== label)].slice(0, 12);
    try { localStorage.setItem("lg_recent_scopes", JSON.stringify(sbState.recentScopes)); } catch (_) {}
  }

  function renderScopeHistoryMenu() {
    const menu = document.getElementById("scopeHistoryMenu");
    if (!menu) return;
    if (!sbState.recentScopes.length) {
      menu.innerHTML = '<div class="p-2 lg-muted">No recent scopes yet.</div>';
      return;
    }
    menu.innerHTML = `<div class="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider lg-muted">Recent Scopes</div>` +
      sbState.recentScopes.map((sc) => `
        <button type="button" data-recent-scope="${sc === "-root-" ? "" : sc}"
          class="w-full text-left px-2.5 py-1.5 rounded-lg mono hover:bg-white/5 truncate cursor-pointer flex items-center justify-between gap-2">
          <span class="truncate">lattice://${sc}</span>
        </button>`).join("");
    menu.querySelectorAll("[data-recent-scope]").forEach((btn) => {
      btn.addEventListener("click", () => {
        menu.classList.add("hidden");
        openScope(btn.dataset.recentScope);
      });
    });
  }


  function setScopeLoading(isLoading, scopeName = "") {
    const btn = document.getElementById("scopeBrowseBtn");
    const pill = document.getElementById("scopeLoadingPill");
    if (btn) {
      btn.disabled = isLoading;
      btn.innerHTML = isLoading
        ? '<svg class="w-3.5 h-3.5 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg><span>Browsing…</span>'
        : "Browse";
    }
    if (pill) pill.classList.toggle("hidden", !isLoading);
    if (isLoading) {
      const meta = document.getElementById("scopeResponseMeta");
      if (meta) meta.textContent = `Awaiting lattice://${scopeName || "-root-"}…`;
    }
  }


  function renderScopeErrorCard(errMsg, scopeName) {
    return `
      <div class="lg-tone-box lg-tone-critical p-5 flex flex-wrap items-center justify-between gap-3">
        <div class="space-y-1">
          <div class="text-sm font-semibold" style="color:var(--lg-critical)">Scope failed to load</div>
          <div class="text-xs lg-muted mono">lattice://${scopeName || "-root-"} — ${errMsg}</div>
        </div>
        <button type="button" data-retry-scope="${scopeName || ""}" class="lg-btn lg-btn-secondary px-3 py-1.5 text-xs">Retry</button>
      </div>`;
  }

  function getRtIcon(rt) {
    const lower = (rt || "").toLowerCase();
    if (lower.includes("genesis")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><polygon points="12 2 20 7 20 17 12 22 4 17 4 7 12 2"/><circle cx="12" cy="12" r="3"/></svg>`;
    if (lower === "scope:create") return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>`;
    if (lower === "usher:assign" || lower === "usher:dismiss" || lower.startsWith("usher:")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>`;
    if (lower.includes("membership") || lower.includes("key") || lower.includes("grant")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/></svg>`;
    if (lower.includes("policy") || lower.includes("vote") || lower.includes("quorum")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="m8 12 3 3 5-6"/></svg>`;
    if (lower.startsWith("lens:") || lower.includes("lens")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>`;
    if (lower.startsWith("comms:")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M22 12h-4l-3 9L9 3l-3 9H2"/></svg>`;
    if (lower.includes("value")) return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/></svg>`;
    return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>`;
  }

  const compactHash = (h) => (!h ? "none" : h.length <= 14 ? h : `${h.slice(0, 6)}…${h.slice(-6)}`);
  const esc = (v) => String(v ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const formatGT = (at) => (global.LGatewayTime ? global.LGatewayTime.formatGTShort(at) : `GT[${at}]`);
  const formatGTHover = (at) => (global.LGatewayTime ? global.LGatewayTime.formatGTHover(at) : `GT[${at}]`);
  const formatMicroMark = (ctx) => (!ctx ? "—" : formatGT(ctx.at));

  function renderDataView(item) {
    const dv = item.data_view;
    if (!dv || dv.kind === "None") return `<div class="lg-surface-alt p-2.5 text-xs lg-muted mono">RhexData::None</div>`;
    if (dv.kind === "Json") return `<div class="space-y-1"><div class="text-[11px] lg-muted mono">RhexData::Json</div><pre class="lg-surface-alt p-2.5 text-xs lg-accent-text overflow-x-auto">${JSON.stringify(dv.json, null, 2)}</pre></div>`;
    if (dv.kind === "Mixed") return `<div class="space-y-2"><div class="text-[11px] lg-muted mono">RhexData::Mixed</div><pre class="lg-surface-alt p-2.5 text-xs lg-accent-text overflow-x-auto">${JSON.stringify(dv.meta, null, 2)}</pre><div class="lg-surface-alt p-2 text-[11px] mono break-all"><span class="lg-muted">binary (base64url):</span> ${dv.base64url}</div></div>`;
    if (dv.kind === "BlobRef") return `<div class="lg-surface-alt p-2.5 text-xs mono flex flex-wrap items-center justify-between gap-2"><span>RhexData::BlobRef <span class="lg-accent-text">${dv.mime || "application/octet-stream"}</span> · ${Number(dv.size || 0).toLocaleString()} B</span><span class="lg-muted truncate">${dv.hash}</span></div>`;
    return `<div class="lg-surface-alt p-2.5 text-xs mono break-all"><span class="lg-muted">RhexData::${dv.kind}:</span> ${dv.base64url || dv.reason}</div>`;
  }

  const matchesRtFilter = (rt, terms) =>
    !terms || !terms.length || terms.some((t) => (rt || "").toLowerCase().includes(t));

  function buildTimeSteps(items, rtFilterTerms = []) {
    const ordered = [...(items || [])].sort((a, b) => (a.context?.at || 0) - (b.context?.at || 0));
    const hasFilter = Array.isArray(rtFilterTerms) && rtFilterTerms.length > 0;
    const isKeyRt = (rt) =>
      rt === "value:set" || rt === "lattice:genesis" || rt === "scope:genesis" || rt === "record:data" || rt === "comms:request" || rt === "comms:error";
    return ordered.map((item) => ({
      curr: item.curr || "",
      at: item.context?.at || 0,
      tick: Array.isArray(item.context?.s) && item.context.s.length >= 2 ? item.context.s[1] : undefined,
      rt: item.intent?.rt || "record",
      keyframe: hasFilter ? matchesRtFilter(item.intent?.rt, rtFilterTerms) : isKeyRt(item.intent?.rt),
    }));
  }

  function getActiveCutoff(viewObj) {
    const steps = viewObj.timeSteps || [];
    if (!steps.length || viewObj.selectedStepIdx < 0 || viewObj.selectedStepIdx >= steps.length - 1) {
      return null; // null = viewing latest
    }
    return steps[viewObj.selectedStepIdx].at;
  }

  function scrapeValueSetMap(items, cutoffAt = null) {
    const ordered = [...(items || [])]
      .filter((i) => cutoffAt === null || (i.context?.at || 0) <= cutoffAt)
      .sort((a, b) => (a.context?.at || 0) - (b.context?.at || 0));
    const map = {};
    ordered.forEach((item) => {
      if (item.intent?.rt === "value:set" && item.data_view?.kind === "Json" && item.data_view.json && typeof item.data_view.json === "object") {
        Object.assign(map, item.data_view.json);
      }
    });
    return map;
  }

  function scrapeValueHistory(items, cutoffAt = null) {
    const ordered = [...(items || [])]
      .filter((i) => cutoffAt === null || (i.context?.at || 0) <= cutoffAt)
      .sort((a, b) => (a.context?.at || 0) - (b.context?.at || 0));
    const hist = {};
    ordered.forEach((item) => {
      if (item.intent?.rt === "value:set" && item.data_view?.kind === "Json" && item.data_view.json && typeof item.data_view.json === "object") {
        const at = item.context?.at || 0;
        const tick = Array.isArray(item.context?.s) && item.context.s.length >= 2 ? item.context.s[1] : undefined;
        Object.entries(item.data_view.json).forEach(([k, v]) => {
          (hist[k] = hist[k] || []).push({ at, tick, value: v });
        });
      }
    });
    return hist;
  }

  async function resolveDefaultLens(items) {
    const candidates = [...(items || [])]
      .filter((item) => item.intent?.rt === "lens:default")
      .sort((a, b) => (a.context?.at || 0) - (b.context?.at || 0));
    if (!candidates.length) return null;

    const latest = candidates[candidates.length - 1];
    const dv = latest.data_view;
    if (!dv) return null;

    if (dv.kind === "Json" && dv.json) {
      if (Array.isArray(dv.json.entries)) return dv.json;
      if (dv.json.src && typeof dv.json.src === "object" && Array.isArray(dv.json.src.entries)) return dv.json.src;
      if (typeof dv.json.ticket === "string") return await fetchLensBlobTicket(dv.json.ticket);
    }
    if (dv.kind === "Mixed" && dv.meta && typeof dv.meta.ticket === "string") {
      return await fetchLensBlobTicket(dv.meta.ticket);
    }
    if (dv.kind === "Binary" && dv.base64url) {
      try {
        const decoded = atob(dv.base64url.replace(/-/g, "+").replace(/_/g, "/"));
        if (decoded.startsWith("blob")) return await fetchLensBlobTicket(decoded);
        return JSON.parse(decoded);
      } catch (_) {
        return null;
      }
    }
    return null;
  }

  async function fetchLensBlobTicket(ticket) {
    if (sbState.blobCache.has(ticket)) return sbState.blobCache.get(ticket);
    try {
      const data = await global.LGateway.Shell.apiGet(`/blob/${encodeURIComponent(ticket)}`);
      sbState.blobCache.set(ticket, data);
      return data;
    } catch (_) {
      return null;
    }
  }


  function resolveScopePattern(rawScope, currentScope) {
    const raw = (rawScope || "").trim();
    if (!raw) return "";
    const cur = (currentScope || "").trim();
    if (raw.startsWith(".")) return cur ? `${cur}${raw}` : raw.slice(1);
    let out = raw.replace(/\{scope\}|\$scope|@this/g, cur);
    if (out.startsWith(".")) out = out.slice(1);
    return out;
  }

  function parseBindRef(entry, currentScope = "") {
    let rawBind = (entry?.bind || "").trim();
    const cur = (currentScope || "").trim();
    if (/^rhex:\/\//i.test(rawBind)) {
      return { scope: null, fetchScope: cur, pinId: null, key: "" };
    }
    if (/^lattice:\/\//i.test(rawBind)) {
      rawBind = rawBind.slice(10);
    }
    if (entry?.scope && !rawBind.includes("::")) {
      const resolved = resolveScopePattern(entry.scope, cur);
      return {
        scope: resolved === cur ? null : resolved,
        fetchScope: resolved || cur,
        pinId: null,
        key: rawBind,
      };
    }
    const dblColon = rawBind.indexOf("::");
    if (dblColon !== -1) {
      const targetPart = rawBind.slice(0, dblColon).trim();
      const key = rawBind.slice(dblColon + 2).trim();
      if (!targetPart) {
        return { scope: null, fetchScope: cur, pinId: null, key };
      }
      const slashIdx = targetPart.indexOf("/");
      const scopeRaw = slashIdx === -1 ? targetPart : targetPart.slice(0, slashIdx);
      const pinId = slashIdx === -1 ? null : (targetPart.slice(slashIdx + 1).trim() || null);
      const resolved = scopeRaw ? resolveScopePattern(scopeRaw, cur) : cur;
      return {
        scope: resolved === cur ? null : resolved,
        fetchScope: resolved || cur,
        pinId,
        key,
      };
    }
    return { scope: null, fetchScope: cur, pinId: null, key: rawBind };
  }

  function resolvePinnedCutoff(items, pinId) {
    if (!pinId || !Array.isArray(items) || !items.length) return null;
    const clean = pinId.trim();
    if (clean.startsWith("@")) {
      const aliasName = clean.slice(1).toLowerCase();
      let aliasTarget = null;
      for (const it of items) {
        if (it.intent?.rt === "alias:set") {
          const dv = it.data_view?.json || {};
          let lbl = String(dv.label || "").replace(/^@/, "").toLowerCase();
          let addr = dv.address ? String(dv.address) : "";
          if ((!lbl || !addr) && Array.isArray(it.display)) {
            const flat = [];
            const walkDisp = (arr) => arr.forEach((x) => (Array.isArray(x?.entries) ? walkDisp(x.entries) : flat.push(x)));
            walkDisp(it.display);
            const lf = flat.find((f) => f?.name === "label");
            const af = flat.find((f) => f?.name === "address");
            if (lf?.default_value) lbl = String(lf.default_value).replace(/^@/, "").toLowerCase();
            if (Array.isArray(af?.default_value) && af.default_value.length === 32) {
              const b64 = btoa(String.fromCharCode(...af.default_value)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
              addr = b64;
            } else if (af?.default_value) {
              addr = String(af.default_value);
            }
          }
          if (lbl === aliasName && addr) aliasTarget = addr.toLowerCase();
        }
      }
      if (aliasTarget) {
        const hit = items.find((it) => String(it.curr || "").toLowerCase() === aliasTarget);
        if (hit) return hit.context?.at ?? null;
      }
      if (aliasName === "latest") {
        return items[items.length - 1]?.context?.at ?? null;
      }
      return null;
    }
    const norm = clean.replace(/^hex:/i, "").toLowerCase();
    const hit = items.find((it) => String(it.curr || "").toLowerCase() === norm || String(it.curr || "").toLowerCase().startsWith(norm));
    return hit ? (hit.context?.at ?? null) : null;
  }

  function extractLinkedScopes(lens, currentScope) {
    const set = new Set();
    (lens?.linked_scopes || []).forEach((s) => {
      const res = resolveScopePattern(s, currentScope);
      if (res && res !== currentScope) set.add(res);
    });
    const walk = (entries) => {
      (entries || []).forEach((e) => {
        if (Array.isArray(e.entries)) walk(e.entries);
        if (Array.isArray(e.items)) walk(e.items);
        const ref = parseBindRef(e, currentScope);
        if (ref.scope && ref.scope !== currentScope) set.add(ref.scope);
        if (e.widget?.type === "button" && (e.widget?.action === "scope" || e.widget?.action === "pin_and_scope") && e.widget?.target_scope) {
          const res = resolveScopePattern(e.widget.target_scope, currentScope);
          if (res && res !== currentScope) set.add(res);
        }
        if (e.widget?.type === "toolbar" && Array.isArray(e.widget.items)) {
          e.widget.items.forEach((it) => {
            if ((it.action === "scope" || it.action === "pin_and_scope") && it.target_scope) {
              const res = resolveScopePattern(it.target_scope, currentScope);
              if (res && res !== currentScope) set.add(res);
            }
          });
        }
      });
    };
    walk(lens?.entries || []);
    return Array.from(set);
  }

  function evaluateTone(rule, val) {
    if (rule.disabled || rule.widget?.disabled || rule.tone === "disabled" || rule.widget?.tone === "disabled") return "disabled";
    if (rule.disabled_when !== undefined && val === rule.disabled_when) return "disabled";
    if (rule.critical_when !== undefined && val === rule.critical_when) return "critical";
    if (rule.warn_when !== undefined && val === rule.warn_when) return "warn";
    const numVal = typeof val === "number"
      ? val
      : (typeof val === "boolean"
          ? (val ? 1 : 0)
          : (typeof val === "string" && val.trim() !== "" && Number.isFinite(parseFloat(val))
              ? parseFloat(val)
              : NaN));
    if (Number.isFinite(numVal)) {
      if (rule.disabled_above !== undefined && numVal > rule.disabled_above) return "disabled";
      if (rule.disabled_below !== undefined && numVal < rule.disabled_below) return "disabled";
      if (rule.critical_above !== undefined && numVal > rule.critical_above) return "critical";
      if (rule.critical_below !== undefined && numVal < rule.critical_below) return "critical";
      if (rule.warn_above !== undefined && numVal > rule.warn_above) return "warn";
      if (rule.warn_below !== undefined && numVal < rule.warn_below) return "warn";
    }
    return rule.tone || "normal";
  }

  function hydrateLensEntries(entries, localValues, linkedValuesByScope, localHistory = {}, linkedHistoryByScope = {}, currentScope = "") {
    return (entries || []).map((item) => {
      if (Array.isArray(item.entries)) {
        return { ...item, entries: hydrateLensEntries(item.entries, localValues, linkedValuesByScope, localHistory, linkedHistoryByScope, currentScope) };
      }
      const ref = parseBindRef(item, currentScope);
      let sourceMap = ref.scope ? linkedValuesByScope[ref.scope] || {} : localValues;
      let histMap = ref.scope ? linkedHistoryByScope[ref.scope] || {} : localHistory;
      if (ref.pinId) {
        const targetItems = ref.scope
          ? (sbState.active.linkedStatus?.[ref.scope]?.items || [])
          : (sbState.active.items || []);
        const pinCutoff = resolvePinnedCutoff(targetItems, ref.pinId);
        if (pinCutoff !== null) {
          sourceMap = scrapeValueSetMap(targetItems, pinCutoff);
          histMap = scrapeValueHistory(targetItems, pinCutoff);
        } else {
          sourceMap = {};
          histMap = {};
        }
      }
      const val = ref.key && sourceMap[ref.key] !== undefined ? sourceMap[ref.key] : item.default_value;
      const history = ref.key && histMap[ref.key] ? histMap[ref.key] : [];
      let resolvedWidget = item.widget;
      if (resolvedWidget?.target_scope) {
        resolvedWidget = { ...resolvedWidget, target_scope: resolveScopePattern(resolvedWidget.target_scope, currentScope) };
      }
      if (resolvedWidget?.type === "toolbar" && Array.isArray(resolvedWidget.items)) {
        resolvedWidget = {
          ...resolvedWidget,
          items: resolvedWidget.items.map((it) =>
            it.target_scope ? { ...it, target_scope: resolveScopePattern(it.target_scope, currentScope) } : it
          ),
        };
      }
      const tone = evaluateTone(item, val);
      const hydratedItems = Array.isArray(item.items)
        ? hydrateLensEntries(item.items, localValues, linkedValuesByScope, localHistory, linkedHistoryByScope, currentScope)
        : undefined;
      return {
        ...item,
        ...(hydratedItems ? { items: hydratedItems } : {}),
        ...(resolvedWidget ? { widget: resolvedWidget } : {}),
        name: item.name || ref.key || "field",
        sourceScope: ref.scope || null,
        default_value: val,
        history,
        tone,
        disabled: tone === "disabled" || Boolean(item.disabled || item.widget?.disabled),
        readOnly: true,
        showBadge: true,
      };
    });
  }

  async function fetchScopeData(scope, asKey, { useCache = true } = {}) {
    const cacheKey = `${scope || "-root-"}::${asKey || ""}`;
    if (useCache && sbState.scopeCache.has(cacheKey)) {
      return sbState.scopeCache.get(cacheKey);
    }
    const Shell = global.LGateway.Shell;
    const data = await Shell.apiPost(`/scope/${encodeURIComponent(scope || "-root-")}`, {
      scope: scope || "",
      identifiers: [],
      as_key: asKey || null,
    });
    const items = data.rhex || [];
    const record = {
      items,
      summary: data.response || `lattice://${scope || "-root-"}`,
      valuesMap: scrapeValueSetMap(items),
      historyMap: scrapeValueHistory(items),
      fetchedAt: Date.now(),
    };
    sbState.scopeCache.set(cacheKey, record);
    return record;
  }

  async function autoFetchLinkedScopesForView(viewObj, onUpdate) {
    if (!viewObj.lens) {
      viewObj.linkedStatus = {};
      onUpdate();
      return;
    }
    const linked = extractLinkedScopes(viewObj.lens, viewObj.scope);
    if (!linked.length) {
      viewObj.linkedStatus = {};
      onUpdate();
      return;
    }
    const asKey = viewObj.browsingKey || global.LGateway.Shell.state.browsingKey || "";
    linked.forEach((s) => {
      viewObj.linkedStatus[s] = {
        ...(viewObj.linkedStatus[s] || {}),
        status: "loading",
        count: 0,
        valuesMap: viewObj.linkedStatus[s]?.valuesMap || {},
        historyMap: viewObj.linkedStatus[s]?.historyMap || {},
      };
    });
    onUpdate();

    await Promise.all(
      linked.map(async (targetScope) => {
        try {
          const rec = await fetchScopeData(targetScope, asKey, { useCache: true });
          viewObj.linkedStatus[targetScope] = {
            status: "synced",
            count: rec.items.length,
            items: rec.items,
            valuesMap: rec.valuesMap,
            historyMap: rec.historyMap,
          };
        } catch (err) {
          viewObj.linkedStatus[targetScope] = { status: "error", count: 0, error: err.message, valuesMap: {}, historyMap: {} };
        }
        onUpdate();
      })
    );
  }

  function getScopeImageKey(scopeName) {
    return (scopeName || "").trim() || "-root-";
  }

  function getItemImageKey(scopeName, item, idx) {
    return item?.curr ? `${getScopeImageKey(scopeName)}::${item.curr}` : `${getScopeImageKey(scopeName)}::idx:${idx}`;
  }

  function renderRhexGrid(container, items, { rtFilterTerms, expandedIndices, cutoffAt = null, scopeName = "", onToggleIdx, onImageConsentChange }) {
    container.innerHTML = "";
    if (!items.length) {
      container.innerHTML = '<div class="lg-surface-alt p-6 text-center text-sm lg-muted">No R⬢ records returned.</div>';
      return;
    }
    const matchesFilter = (rt) => !rtFilterTerms.length || rtFilterTerms.some((t) => (rt || "").toLowerCase().includes(t));
    const grid = document.createElement("div");
    grid.className = "grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5";

    items.forEach((item, idx) => {
      const isMatch = matchesFilter(item.intent?.rt);
      const isFuture = cutoffAt !== null && (item.context?.at || 0) > cutoffAt;
      const dimCls = isFuture || !isMatch ? "opacity-30" : "";

      if (expandedIndices.has(idx)) {
        const card = document.createElement("article");
        card.className = `lg-surface-alt col-span-full p-4 space-y-3 rhex-explode ${dimCls}`;
        card.style.borderColor = isFuture ? "var(--lg-border)" : "var(--lg-accent)";
        const sigHtml = UI.drawSigTree(item.sigs);
        if (item.intent?.rt === "lattice:genesis") {
          const gAt = item.data_view?.json?.at ?? item.display?.find?.((f) => f.name === "at")?.default_value;
          if (gAt) global.LGatewayTime?.setGenesisMs?.(gAt);
        }
        const ctxHover = item.context ? formatGTHover(item.context.at) : "";
        const ctxText = item.context ? `${formatGT(item.context.at)}${item.context.s ? ` · ${item.context.s[0]}=${item.context.s[1]}` : ""}` : "no context";
        card.innerHTML = `
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2.5">
              <div class="lg-surface-alt w-9 h-9 flex items-center justify-center shrink-0">${getRtIcon(item.intent.rt)}</div>
              <div><span class="lg-pill lg-pill-on mono">${item.intent.rt}</span> <span class="ml-1.5 text-xs lg-muted mono">${item.intent.schema || "no-schema"}</span>${isFuture ? ' <span class="ml-1.5 lg-pill text-[10px]">after cutoff</span>' : ""}</div>
            </div>
            <div class="flex items-center gap-2"><span class="text-xs lg-muted mono">${ctxText}</span><button type="button" data-collapse-idx="${idx}" class="lg-btn lg-btn-secondary">Collapse</button></div>
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs mono lg-muted">
            <div class="truncate">prev: ${item.intent.prev || "genesis"}</div>
            <div class="truncate">data_hash: ${item.intent.data_hash}</div>
            <div class="truncate">author: <span class="cursor-help underline decoration-dotted" title="${esc(item.intent.author || "")}">${esc(item.intent.author_sigil || compactHash(item.intent.author || ""))}</span></div>
            <div class="truncate">usher: <span class="cursor-help underline decoration-dotted" title="${esc(item.intent.usher || "")}">${esc(item.intent.usher_sigil || compactHash(item.intent.usher || ""))}</span></div>
          </div>
          <div class="lg-surface-alt p-3">${sigHtml}</div>
          ${Array.isArray(item.display) && item.display.length ? `<div data-rhex-display="${idx}" class="space-y-2"></div>` : ""}
          ${renderDataView(item)}
        `;
        card.querySelector(`[data-collapse-idx="${idx}"]`).addEventListener("click", () => onToggleIdx(idx, false));
        const dispEl = card.querySelector(`[data-rhex-display="${idx}"]`);
        if (dispEl && Array.isArray(item.display)) {
          const scKey = getScopeImageKey(scopeName || item.intent?.scope || "");
          const itKey = getItemImageKey(scopeName || item.intent?.scope || "", item, idx);
          const allowed = sbState.imageConsent.scopes.has(scKey) || sbState.imageConsent.items.has(itKey);
          UI.renderFields(dispEl, item.display, {
            keys: global.LGateway.Shell.state.keys,
            readOnly: true,
            showBadges: true,
            currentScope: item.intent?.scope || "",
            blobQuery: `scope=${encodeURIComponent(scopeName || item.intent?.scope || "")}&as_key=${encodeURIComponent(global.LGateway.Shell.state.browsingKey || "")}`,
            imageConsent: {
              allowed,
              onAllowItem: () => {
                sbState.imageConsent.items.add(itKey);
                onImageConsentChange?.();
              },
              onAllowScope: () => {
                sbState.imageConsent.scopes.add(scKey);
                onImageConsentChange?.();
              },
            },
          });
        }
        grid.appendChild(card);
      } else if (!isMatch || isFuture) {
        const mini = document.createElement("button");
        mini.type = "button";
        mini.className = `lg-tile p-2 flex items-center gap-2 opacity-30 hover:opacity-75 cursor-pointer`;
        mini.innerHTML = `<div class="shrink-0">${getRtIcon(item.intent.rt)}</div><span class="text-[11px] mono truncate">${item.intent.rt}</span>`;
        mini.addEventListener("click", () => onToggleIdx(idx, true));
        grid.appendChild(mini);
      } else {
        const tile = document.createElement("button");
        tile.type = "button";
        tile.className = "lg-tile flex flex-col gap-2 cursor-pointer";
        tile.innerHTML = `
          <div class="flex items-center justify-between gap-1.5">
            <div class="lg-surface-alt w-8 h-8 flex items-center justify-center shrink-0">${getRtIcon(item.intent.rt)}</div>
            <div class="flex items-center gap-1 text-[10px] mono">
              <span class="lg-pill">${(item.sigs || []).length}s</span>
              <span class="lg-pill lg-accent-text">${formatMicroMark(item.context)}</span>
            </div>
          </div>
          <div class="text-xs font-semibold lg-accent-text mono truncate">${item.intent.rt}</div>
          <div class="text-[11px] lg-muted mono truncate" title="${item.intent.data_hash}">#${compactHash(item.intent.data_hash)}</div>
        `;
        tile.addEventListener("click", () => onToggleIdx(idx, true));
        grid.appendChild(tile);
      }
    });
    container.appendChild(grid);
  }

  function renderLinkedHover(wrapEl, countEl, popEl, viewObj) {
    if (!wrapEl || !popEl) return;
    const entries = Object.entries(viewObj.linkedStatus || {});
    if (!entries.length) {
      wrapEl.classList.add("hidden");
      popEl.innerHTML = "";
      return;
    }
    wrapEl.classList.remove("hidden");
    if (countEl) countEl.textContent = String(entries.length);
    popEl.innerHTML = `
      <div class="font-semibold text-[11px] lg-muted uppercase tracking-wider">Referenced Scopes</div>
      <div class="space-y-1.5">
        ${entries
          .map(([sc, info]) => {
            const dotColor =
              info.status === "synced"
                ? "var(--lg-accent)"
                : info.status === "loading"
                ? "var(--lg-warn)"
                : "var(--lg-critical)";
            const meta = info.status === "synced" ? `${info.count} rec` : info.status === "loading" ? "fetching…" : "error";
            return `
              <button type="button" data-open-linked="${sc}"
                class="w-full lg-surface-alt px-2.5 py-1.5 flex items-center justify-between gap-2 hover:opacity-90 cursor-pointer text-left">
                <span class="inline-flex items-center gap-1.5 mono truncate">
                  <span class="w-2 h-2 rounded-full shrink-0" style="background:${dotColor}"></span>
                  <span class="truncate">${sc}</span>
                </span>
                <span class="lg-muted mono text-[10px] shrink-0">${meta}</span>
              </button>`;
          })
          .join("")}
      </div>`;
    popEl.querySelectorAll("[data-open-linked]").forEach((btn) => {
      btn.addEventListener("click", () => openScope(btn.dataset.openLinked));
    });
  }

  function drawTimelineBar() {
    const a = sbState.active;
    const bar = document.getElementById("scopeTimelineBar");
    const banner = document.getElementById("historicalBanner");
    const bannerText = document.getElementById("historicalBannerText");
    const card = document.getElementById("scopeViewCard");
    const dotsEl = document.getElementById("tlDotsList");
    const stepLabel = document.getElementById("tlStepLabel");
    const latestBtn = document.getElementById("tlLatestBtn");
    if (!bar || !dotsEl) return;

    const steps = a.timeSteps || [];
    if (steps.length <= 1) {
      bar.classList.add("hidden");
      banner?.classList.add("hidden");
      if (card) card.style.borderColor = "";
      return;
    }

    bar.classList.remove("hidden");
    const idx = a.selectedStepIdx < 0 ? steps.length - 1 : a.selectedStepIdx;
    const isLatest = idx === steps.length - 1;
    const cur = steps[idx];
    const timeStr = formatGT(cur.at);

    const hasFilter = (a.rtFilterTerms || []).length > 0;
    const keyCount = steps.filter((s) => s.keyframe).length;
    const windowed = steps.length > 20;
    const winSize = 10;
    let winStart = 0;
    let winEnd = steps.length;
    if (windowed) {
      winStart = Math.floor(idx / winSize) * winSize;
      winEnd = Math.min(steps.length, winStart + winSize);
      if (winEnd - winStart < winSize) {
        winStart = Math.max(0, winEnd - winSize);
      }
    }

    const prev10Btn = document.getElementById("tlPrev10Btn");
    const next10Btn = document.getElementById("tlNext10Btn");
    const prevBtn = document.getElementById("tlPrevBtn");
    const nextBtn = document.getElementById("tlNextBtn");
    if (prev10Btn) {
      prev10Btn.classList.toggle("hidden", !windowed);
      prev10Btn.disabled = idx <= 0;
    }
    if (next10Btn) {
      next10Btn.classList.toggle("hidden", !windowed);
      next10Btn.disabled = idx >= steps.length - 1;
    }
    if (prevBtn) prevBtn.disabled = idx <= 0;
    if (nextBtn) nextBtn.disabled = idx >= steps.length - 1;

    dotsEl.innerHTML = steps
      .slice(winStart, winEnd)
      .map((st, offset) => {
        const i = winStart + offset;
        const active = i === idx;
        const past = i < idx;
        const kf = st.keyframe !== false;
        const bg = active
          ? (isLatest ? "var(--lg-accent)" : "var(--lg-warn)")
          : kf
            ? (past ? "var(--lg-accent)" : "var(--lg-text)")
            : "var(--lg-surface-hover)";
        const sizeCls = kf ? "w-3.5 h-3.5" : "w-1.5 h-1.5 opacity-35";
        const ringStyle = kf
          ? `background:${bg};border:2px solid ${active ? "var(--lg-text)" : "var(--lg-accent)"};box-shadow:0 0 6px rgba(46,242,184,0.35)`
          : `background:${bg};border:1px solid var(--lg-border)`;
        const title = `#${i + 1} ${st.rt}${kf && hasFilter ? " ★ keyframe" : hasFilter ? " (skipped)" : ""} · ${formatGTHover(st.at)}`;
        return `<button type="button" data-tl-step="${i}" title="${esc(title)}" class="${sizeCls} rounded-full transition-transform cursor-pointer ${active ? "scale-125" : "hover:scale-110"}" style="${ringStyle}"></button>`;
      })
      .join("");

    dotsEl.querySelectorAll("[data-tl-step]").forEach((btn) => {
      btn.addEventListener("click", () => setTimeStep(Number(btn.dataset.tlStep)));
    });

    if (stepLabel) {
      const kfTag = hasFilter ? `Keyframes ${keyCount}/${steps.length} · ` : "";
      const winTag = windowed ? `[${winStart + 1}–${winEnd}] · ` : "";
      stepLabel.textContent = `${kfTag}${winTag}Step ${idx + 1}/${steps.length} · ${timeStr}`;
      stepLabel.title = formatGTHover(cur.at);
    }
    if (latestBtn) latestBtn.className = `lg-pill text-[10px] ${isLatest ? "lg-pill-on" : ""}`;

    if (isLatest) {
      banner?.classList.add("hidden");
      if (card) card.style.borderColor = "";
    } else {
      banner?.classList.remove("hidden");
      if (bannerText) bannerText.textContent = `⏳ HISTORICAL VIEW — Step ${idx + 1} of ${steps.length} (${timeStr}) · Not the latest record`;
      if (card) card.style.borderColor = "var(--lg-warn)";
    }
  }

  function setTimeStep(idx) {
    const a = sbState.active;
    const max = Math.max(0, (a.timeSteps || []).length - 1);
    a.selectedStepIdx = Math.min(max, Math.max(0, idx));
    drawTimelineBar();
    drawActiveChain();
    drawActiveData();
    drawActiveLens();
  }

  function drawActiveChain() {
    const a = sbState.active;
    document.getElementById("scopeResponseMeta").textContent = a.summary;
    document.getElementById("rhexCountBadge").textContent = `${a.items.length}`;

    const listEl = document.getElementById("rhexListContainer");
    if (a.loadError) {
      listEl.innerHTML = renderScopeErrorCard(a.loadError, a.scope);
      listEl.querySelector("[data-retry-scope]")?.addEventListener("click", () => openScope(a.scope));
      return;
    }
    renderRhexGrid(listEl, a.items, {
      rtFilterTerms: a.rtFilterTerms,
      expandedIndices: a.expandedIndices,
      cutoffAt: getActiveCutoff(a),
      scopeName: a.scope,
      onImageConsentChange: drawActiveChain,
      onToggleIdx: (idx, open) => {
        if (open) a.expandedIndices.add(idx);
        else a.expandedIndices.delete(idx);
        drawActiveChain();
      },
    });
  }

  function drawActiveLens() {
    const a = sbState.active;
    const container = document.getElementById("lensOutputContainer");
    if (!container) return;
    renderLinkedHover(
      document.getElementById("linkedScopesHoverWrap"),
      document.getElementById("linkedScopesCount"),
      document.getElementById("linkedScopesPopover"),
      a
    );
    if (a.loadError) {
      container.innerHTML = renderScopeErrorCard(a.loadError, a.scope);
      container.querySelector("[data-retry-scope]")?.addEventListener("click", () => openScope(a.scope));
      return;
    }
    if (!a.lens) {
      container.innerHTML = '<div class="lg-surface-alt p-6 text-center text-xs lg-muted">No <span class="mono">lens:default</span> record in this scope. Use the Lens icon above to build or attach a Lens.</div>';
      return;
    }
    const cutoff = getActiveCutoff(a);
    const localValues = scrapeValueSetMap(a.items, cutoff);
    const localHistory = scrapeValueHistory(a.items, cutoff);
    const linkedValuesByScope = {};
    const linkedHistoryByScope = {};
    Object.entries(a.linkedStatus).forEach(([sc, info]) => {
      linkedValuesByScope[sc] = info.valuesMap || {};
      linkedHistoryByScope[sc] = info.historyMap || {};
    });
    const hydrated = hydrateLensEntries(a.lens.entries || [], localValues, linkedValuesByScope, localHistory, linkedHistoryByScope, a.scope);
    UI.renderFields(container, hydrated, {
      keys: global.LGateway.Shell.state.keys,
      readOnly: true,
      showBadges: true,
      tabState: a.tabState,
      currentScope: a.scope,
      blobQuery: `scope=${encodeURIComponent(a.scope || "")}&as_key=${encodeURIComponent(a.browsingKey || global.LGateway.Shell.state.browsingKey || "")}`,
    });
  }


  function buildDataTree(valuesMap) {
    const root = { name: "", path: "", children: {}, hasValue: false, value: undefined };
    const keys = Object.keys(valuesMap || {}).sort();
    for (const fullKey of keys) {
      const val = valuesMap[fullKey];
      const parts = fullKey.split(".").filter((seg) => seg.length > 0);
      const segments = parts.length ? parts : [fullKey];
      let cur = root;
      let accPath = "";
      for (let i = 0; i < segments.length; i++) {
        const seg = segments[i];
        accPath = accPath ? `${accPath}.${seg}` : seg;
        if (!cur.children[seg]) {
          cur.children[seg] = { name: seg, path: accPath, children: {}, hasValue: false, value: undefined };
        }
        cur = cur.children[seg];
      }
      cur.hasValue = true;
      cur.value = val;
      cur.fullKey = fullKey;
    }
    return root;
  }

  function formatDataLeaf(val) {
    if (val === null) return { type: "null", text: "null", full: "null", cls: "lg-muted italic" };
    if (val === undefined) return { type: "undefined", text: "undefined", full: "undefined", cls: "lg-muted italic" };
    if (typeof val === "boolean") return { type: "bool", text: String(val), full: String(val), cls: "lg-accent-text font-semibold" };
    if (typeof val === "number") return { type: "num", text: String(val), full: String(val), cls: "font-semibold", style: "color:var(--lg-accent)" };
    if (typeof val === "string") {
      const full = val;
      const shown = val.length > 140 ? val.slice(0, 140) + "…" : val;
      return { type: "str", text: `"${shown}"`, full, cls: "" };
    }
    if (Array.isArray(val)) {
      const raw = JSON.stringify(val);
      const pretty = JSON.stringify(val, null, 2);
      const shown = raw.length > 140 ? raw.slice(0, 140) + "…" : raw;
      return { type: `arr(${val.length})`, text: shown, full: pretty, cls: "lg-muted" };
    }
    if (typeof val === "object") {
      const raw = JSON.stringify(val);
      const pretty = JSON.stringify(val, null, 2);
      const shown = raw.length > 140 ? raw.slice(0, 140) + "…" : raw;
      return { type: "obj", text: shown, full: pretty, cls: "lg-muted" };
    }
    return { type: typeof val, text: String(val), full: String(val), cls: "" };
  }

  function renderDataTree(container, items, cutoffAt = null) {
    if (!container) return;
    const valuesMap = scrapeValueSetMap(items, cutoffAt);
    const totalKeys = Object.keys(valuesMap).length;
    if (!totalKeys) {
      container.innerHTML = '<div class="lg-surface-alt p-6 text-center text-xs lg-muted">No <span class="mono">value:set</span> records up to this point in the timeline.</div>';
      return;
    }

    const root = buildDataTree(valuesMap);
    const collapsedPaths = new Set();
    let filterText = "";

    const nodeMatchesFilter = (node, q) => {
      if (!q) return true;
      if ((node.path || "").toLowerCase().includes(q) || (node.fullKey || "").toLowerCase().includes(q)) return true;
      if (node.hasValue && String(node.value ?? "").toLowerCase().includes(q)) return true;
      return Object.values(node.children).some((child) => nodeMatchesFilter(child, q));
    };

    const countLeaves = (node) => {
      let n = node.hasValue ? 1 : 0;
      for (const ch of Object.values(node.children)) n += countLeaves(ch);
      return n;
    };

    const collectBranchPaths = (node, out = []) => {
      const kids = Object.values(node.children);
      if (kids.length && node.path) out.push(node.path);
      for (const ch of kids) collectBranchPaths(ch, out);
      return out;
    };

    const renderNode = (node, depth) => {
      const q = filterText.trim().toLowerCase();
      if (!nodeMatchesFilter(node, q)) return "";
      const childKeys = Object.keys(node.children).sort();
      const hasChildren = childKeys.length > 0;
      const isCollapsed = !q && collapsedPaths.has(node.path);
      const indentPx = depth * 16;

      let html = "";
      if (hasChildren) {
        const leafCount = countLeaves(node);
        const caret = isCollapsed ? "▸" : "▾";
        const bindKey = node.fullKey || node.path;
        const inlineVal = node.hasValue ? formatDataLeaf(node.value) : null;
        html += `
          <div class="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded hover:bg-black/10 dark:hover:bg-white/5 transition-colors" style="padding-left:${indentPx + 10}px">
            <button type="button" data-tree-toggle="${esc(node.path)}" class="flex items-center gap-1.5 min-w-0 text-left flex-1 cursor-pointer">
              <span class="mono text-xs lg-muted w-3 shrink-0">${caret}</span>
              <span class="mono text-xs font-semibold lg-accent-text truncate">${esc(node.name)}</span>
              <span class="lg-pill text-[10px] py-0 px-1.5">${leafCount}</span>
              ${inlineVal ? `<span class="mono text-xs ${inlineVal.cls} truncate ml-1" title="${esc(inlineVal.full)}">${esc(inlineVal.text)}</span>` : ""}
            </button>
            ${node.hasValue ? `<button type="button" data-copy-bind="::${esc(bindKey)}" class="lg-pill text-[10px] mono shrink-0 cursor-pointer hover:opacity-80" title="Copy Lens bind reference ::${esc(bindKey)}">::${esc(bindKey)}</button>` : ""}
          </div>
        `;
        if (!isCollapsed) {
          html += `<div class="border-l border-white/10" style="margin-left:${indentPx + 16}px">`;
          for (const ck of childKeys) {
            html += renderNode(node.children[ck], 0);
          }
          html += `</div>`;
        }
      } else {
        const fmt = formatDataLeaf(node.value);
        const bindKey = node.fullKey || node.path;
        html += `
          <div class="flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 px-2.5 py-1.5 rounded hover:bg-black/10 dark:hover:bg-white/5 transition-colors" style="padding-left:${indentPx + 10}px">
            <div class="flex items-baseline gap-2 min-w-0 flex-1">
              <span class="mono text-xs font-medium shrink-0">${esc(node.name)}</span>
              <span class="lg-pill text-[10px] mono py-0 px-1 shrink-0">${esc(fmt.type)}</span>
              <span class="mono text-xs ${fmt.cls} break-all" ${fmt.style ? `style="${fmt.style}"` : ""} title="${esc(fmt.full)}">${esc(fmt.text)}</span>
            </div>
            <button type="button" data-copy-bind="::${esc(bindKey)}" class="lg-pill text-[10px] mono shrink-0 cursor-pointer hover:opacity-80" title="Copy Lens bind reference ::${esc(bindKey)}">::${esc(bindKey)}</button>
          </div>
        `;
      }
      return html;
    };

    container.innerHTML = `
      <div class="lg-surface-alt p-3 space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-2 pb-2" style="border-bottom:var(--lg-bw) solid var(--lg-border)">
          <div class="flex items-center gap-2 text-xs">
            <span class="font-semibold">Scope State</span>
            <span class="lg-pill mono">${totalKeys} key${totalKeys === 1 ? "" : "s"}</span>
            <span class="lg-muted">${cutoffAt !== null ? "at selected timeline step" : "at latest"}</span>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <input type="text" data-data-filter placeholder="Filter keys or values..." class="lg-input mono w-44 py-1 text-[11px]" />
            <button type="button" data-tree-expand-all class="lg-btn lg-btn-secondary px-2 py-1 text-[11px]">Expand All</button>
            <button type="button" data-tree-collapse-all class="lg-btn lg-btn-secondary px-2 py-1 text-[11px]">Collapse All</button>
          </div>
        </div>
        <div data-tree-body class="space-y-0.5 max-h-[65vh] overflow-y-auto pr-1"></div>
      </div>
    `;

    const bodyEl = container.querySelector("[data-tree-body]");
    const filterEl = container.querySelector("[data-data-filter]");

    const paintTree = () => {
      const topKeys = Object.keys(root.children).sort();
      const rendered = topKeys.map((k) => renderNode(root.children[k], 0)).join("");
      bodyEl.innerHTML = rendered || '<div class="py-4 text-center text-xs lg-muted">No matching keys.</div>';
      bodyEl.querySelectorAll("[data-tree-toggle]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const path = btn.dataset.treeToggle;
          if (collapsedPaths.has(path)) collapsedPaths.delete(path);
          else collapsedPaths.add(path);
          paintTree();
        });
      });
      bodyEl.querySelectorAll("[data-copy-bind]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ref = btn.dataset.copyBind;
          try {
            await navigator.clipboard.writeText(ref);
            global.LGateway?.Shell?.showToast?.(`Copied ${ref}`, "success");
          } catch (_) {
            global.LGateway?.Shell?.showToast?.(ref, "info");
          }
        });
      });
    };

    filterEl?.addEventListener("input", () => {
      filterText = filterEl.value || "";
      paintTree();
    });
    container.querySelector("[data-tree-expand-all]")?.addEventListener("click", () => {
      collapsedPaths.clear();
      paintTree();
    });
    container.querySelector("[data-tree-collapse-all]")?.addEventListener("click", () => {
      collectBranchPaths(root).forEach((bp) => collapsedPaths.add(bp));
      paintTree();
    });

    paintTree();
  }

  function drawActiveData() {
    const a = sbState.active;
    const container = document.getElementById("dataTreeContainer");
    if (!container) return;
    if (a.loadError) {
      container.innerHTML = renderScopeErrorCard(a.loadError, a.scope);
      container.querySelector("[data-retry-scope]")?.addEventListener("click", () => openScope(a.scope));
      return;
    }
    renderDataTree(container, a.items, getActiveCutoff(a));
  }

  function drawPinnedViews() {
    const wrap = document.getElementById("pinnedSectionWrap");
    const stack = document.getElementById("pinnedViewsStack");
    const countEl = document.getElementById("pinnedCountBadge");
    if (!wrap || !stack) return;

    if (!sbState.pinnedViews.length) {
      wrap.classList.add("hidden");
      stack.innerHTML = "";
      return;
    }
    wrap.classList.remove("hidden");
    if (countEl) countEl.textContent = `${sbState.pinnedViews.length}`;
    stack.innerHTML = "";

    sbState.pinnedViews.forEach((pin) => {
      const card = document.createElement("section");
      card.className = "lg-card p-4 space-y-3";
      card.style.borderStyle = "dashed";
      const keyObj = global.LGateway.Shell.state.keys.find((k) => k.pubkey === pin.browsingKey);
      const keyBadge = keyObj ? `${keyObj.sigil} ${keyObj.label}` : "Default";
      const scopeLabel = pin.scope || "-root-";
      const hasLens = Boolean(pin.lens);

      card.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-2 pb-2" style="border-bottom:var(--lg-bw) solid var(--lg-border)">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <span class="lg-pill lg-pill-on mono">${scopeLabel}</span>
            <span class="text-xs lg-muted mono">${keyBadge}</span>
            <span class="lg-pill">${pin.items.length}</span>
            <div data-pin-linked-wrap class="hidden relative group">
              <button type="button" class="lg-pill inline-flex items-center gap-1 cursor-pointer" title="Linked scopes">
                <svg class="w-3 h-3 lg-accent-text" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>
                <span data-pin-linked-count class="mono text-[10px]">0</span>
              </button>
              <div data-pin-linked-pop class="hidden group-hover:block absolute left-0 top-full mt-1.5 w-64 lg-card p-2.5 shadow-2xl z-30 space-y-1.5 text-xs"></div>
            </div>
          </div>
          <div class="flex items-center gap-1.5">
            <button type="button" data-pin-mode="chain" class="lg-pill ${pin.viewMode === "chain" ? "lg-pill-on" : ""}">Chain</button>
            <button type="button" data-pin-mode="data" class="lg-pill ${pin.viewMode === "data" ? "lg-pill-on" : ""}">Data</button>
            ${hasLens ? `<button type="button" data-pin-mode="lens" class="lg-pill ${pin.viewMode === "lens" ? "lg-pill-on" : ""}">Lens</button>` : ""}
            <button type="button" data-pin-focus class="lg-btn lg-btn-secondary p-1.5" title="Focus above">
              <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="18 15 12 9 6 15"/></svg>
            </button>
            <button type="button" data-pin-collapse class="lg-btn lg-btn-secondary p-1.5" title="${pin.collapsed ? "Expand" : "Collapse"}">
              <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">${pin.collapsed ? '<polyline points="6 9 12 15 18 9"/>' : '<line x1="5" y1="12" x2="19" y2="12"/>'}</svg>
            </button>
            <button type="button" data-pin-remove class="lg-btn lg-btn-secondary p-1.5" title="Unpin">
              <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
            </button>
          </div>
        </div>
        <div data-pin-body class="${pin.collapsed ? "hidden" : ""} space-y-3">
          <div data-pin-content></div>
        </div>
      `;

      renderLinkedHover(
        card.querySelector("[data-pin-linked-wrap]"),
        card.querySelector("[data-pin-linked-count]"),
        card.querySelector("[data-pin-linked-pop]"),
        pin
      );

      card.querySelector('[data-pin-mode="chain"]')?.addEventListener("click", () => {
        pin.viewMode = "chain";
        drawPinnedViews();
      });
      card.querySelector('[data-pin-mode="data"]')?.addEventListener("click", () => {
        pin.viewMode = "data";
        drawPinnedViews();
      });
      card.querySelector('[data-pin-mode="lens"]')?.addEventListener("click", () => {
        pin.viewMode = "lens";
        drawPinnedViews();
      });
      card.querySelector("[data-pin-collapse]").addEventListener("click", () => {
        pin.collapsed = !pin.collapsed;
        drawPinnedViews();
      });
      card.querySelector("[data-pin-remove]").addEventListener("click", () => {
        sbState.pinnedViews = sbState.pinnedViews.filter((p) => p.id !== pin.id);
        drawPinnedViews();
      });
      card.querySelector("[data-pin-focus]").addEventListener("click", () => {
        sbState.active = {
          scope: pin.scope,
          browsingKey: pin.browsingKey,
          items: pin.items,
          summary: pin.summary,
          viewMode: pin.viewMode,
          hasDefaultLens: pin.hasDefaultLens,
          rtFilterTerms: [...pin.rtFilterTerms],
          expandedIndices: new Set(pin.expandedIndices),
          lens: pin.lens ? JSON.parse(JSON.stringify(pin.lens)) : null,
          linkedStatus: { ...pin.linkedStatus },
          timeSteps: [...(pin.timeSteps || [])],
          selectedStepIdx: pin.selectedStepIdx ?? -1,
        };
        sbState.pinnedViews = sbState.pinnedViews.filter((p) => p.id !== pin.id);
        syncActiveControlsFromState();
        drawTimelineBar();
        drawActiveChain();
        drawActiveData();
        drawActiveLens();
        drawPinnedViews();
      });

      if (!pin.collapsed) {
        const contentEl = card.querySelector("[data-pin-content]");
        const cutoff = getActiveCutoff(pin);
        if (pin.viewMode === "data") {
          renderDataTree(contentEl, pin.items, cutoff);
        } else if (pin.viewMode === "chain" || !pin.lens) {
          renderRhexGrid(contentEl, pin.items, {
            rtFilterTerms: pin.rtFilterTerms,
            expandedIndices: pin.expandedIndices,
            cutoffAt: cutoff,
            scopeName: pin.scope,
            onImageConsentChange: drawPinnedViews,
            onToggleIdx: (idx, open) => {
              if (open) pin.expandedIndices.add(idx);
              else pin.expandedIndices.delete(idx);
              drawPinnedViews();
            },
          });
        } else {
          const localValues = scrapeValueSetMap(pin.items, cutoff);
          const localHistory = scrapeValueHistory(pin.items, cutoff);
          const linkedValuesByScope = {};
          const linkedHistoryByScope = {};
          Object.entries(pin.linkedStatus || {}).forEach(([sc, info]) => {
            linkedValuesByScope[sc] = info.valuesMap || {};
            linkedHistoryByScope[sc] = info.historyMap || {};
          });
          const hydrated = hydrateLensEntries(pin.lens.entries || [], localValues, linkedValuesByScope, localHistory, linkedHistoryByScope, pin.scope);
          UI.renderFields(contentEl, hydrated, { keys: global.LGateway.Shell.state.keys, readOnly: true, showBadges: true });
        }
      }

      stack.appendChild(card);
    });
  }

  function syncActiveControlsFromState() {
    const a = sbState.active;
    if (global.LGateway?.Shell?.state?.activeTab === "scope") global.LGateway.Shell.setAddressBar?.(a.scope);
    const hasLens = Boolean(a.lens);
    const hasScopeOrItems = Boolean(a.scope) || (a.items || []).length > 0 || hasLens;
    document.getElementById("viewModeSwitchWrap")?.classList.toggle("hidden", !hasScopeOrItems);
    document.getElementById("viewModeLensBtn")?.classList.toggle("hidden", !hasLens);
    const mode = (a.viewMode === "lens" && hasLens) ? "lens" : (a.viewMode === "data" ? "data" : "chain");
    document.getElementById("scopeChainView")?.classList.toggle("hidden", mode !== "chain");
    document.getElementById("scopeDataView")?.classList.toggle("hidden", mode !== "data");
    document.getElementById("scopeLensView")?.classList.toggle("hidden", mode !== "lens");
    document.getElementById("viewModeChainBtn").className = `lg-pill ${mode === "chain" ? "lg-pill-on" : ""}`;
    const dataBtn = document.getElementById("viewModeDataBtn");
    if (dataBtn) dataBtn.className = `lg-pill ${mode === "data" ? "lg-pill-on" : ""}`;
    document.getElementById("viewModeLensBtn").className = `lg-pill ${mode === "lens" ? "lg-pill-on" : ""} ${hasLens ? "" : "hidden"}`;
  }

  function tackCurrentView({ openNewAbove = false } = {}) {
    const a = sbState.active;
    if (!a.items.length && !a.scope) {
      global.LGateway.Shell.showToast("Load a scope first before tacking.", "info");
      return;
    }
    sbState.pinnedViews = sbState.pinnedViews.filter((p) => (p.scope || "") !== (a.scope || ""));
    sbState.pinnedViews.unshift({
      id: sbState.nextPinId++,
      scope: a.scope,
      browsingKey: a.browsingKey || global.LGateway.Shell.state.browsingKey,
      items: [...a.items],
      summary: a.summary,
      viewMode: a.viewMode,
      hasDefaultLens: a.hasDefaultLens,
      rtFilterTerms: [...a.rtFilterTerms],
      expandedIndices: new Set(a.expandedIndices),
      lens: a.lens ? JSON.parse(JSON.stringify(a.lens)) : null,
      linkedStatus: { ...a.linkedStatus },
      timeSteps: [...(a.timeSteps || [])],
      selectedStepIdx: a.selectedStepIdx,
      collapsed: false,
    });

    if (openNewAbove) {
      sbState.active = {
        scope: "",
        browsingKey: global.LGateway.Shell.state.browsingKey,
        items: [],
        summary: "Tacked previous view below. Enter a new scope above.",
        viewMode: "chain",
        hasDefaultLens: false,
        rtFilterTerms: [],
        expandedIndices: new Set(),
        lens: null,
        linkedStatus: {},
        timeSteps: [],
        selectedStepIdx: -1,
      };
      syncActiveControlsFromState();
      drawTimelineBar();
      drawActiveChain();
      drawActiveData();
      drawActiveLens();
      drawScopeActionBar();
      document.getElementById("globalAddressInput")?.focus();
      global.LGateway.Shell.showToast("Tacked below — ready for new scope above.", "success");
    } else {
      global.LGateway.Shell.showToast(`Pinned ${a.scope || "-root-"} below.`, "success");
    }
    drawPinnedViews();
  }

  function normalizeScopeChain(items) {
    if (!Array.isArray(items) || !items.length) return [];
    let startIdx = 0;
    for (let i = 0; i < items.length; i++) {
      const rt = items[i]?.intent?.rt;
      if (rt === "lattice:genesis" || rt === "scope:genesis") {
        startIdx = i;
      }
    }
    const sliced = items.slice(startIdx);
    const seen = new Set();
    const out = [];
    for (const item of sliced) {
      const curr = item?.curr;
      if (curr) {
        if (seen.has(curr)) continue;
        seen.add(curr);
      }
      out.push(item);
    }
    return out;
  }

  function clearAllScopeCaches() {
    sbState.scopeCache.clear();
    global.LGateway?.Shell?.clearLocalLogChain?.();
    try {
      const toRemove = [];
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (k && (k.startsWith("lg_scope_cache::") || k.startsWith("lg_lineage_") || k === "lg_local_log_scope")) {
          toRemove.push(k);
        }
      }
      toRemove.forEach((k) => localStorage.removeItem(k));
    } catch (_) {}
  }

  async function openScope(scope, identifiers = [], opts = {}) {
    const Shell = global.LGateway.Shell;
    const cleanScope = (scope || "").trim();
    if (Shell.state.activeTab === "scope") Shell.setAddressBar?.(cleanScope);
    const idInp = document.getElementById("fetchIdentifiers");
    if (idInp) idInp.value = (identifiers || []).join(", ");
    recordRecentScope(cleanScope);

    // If this scope is already pinned below, unpin it and bring it to focus above
    const pinIdx = sbState.pinnedViews.findIndex((p) => (p.scope || "") === cleanScope);
    if (pinIdx !== -1 && (!identifiers || !identifiers.length)) {
      const [pin] = sbState.pinnedViews.splice(pinIdx, 1);
      sbState.active = {
        scope: pin.scope,
        browsingKey: pin.browsingKey,
        items: pin.items,
        summary: pin.summary,
        viewMode: pin.viewMode,
        hasDefaultLens: pin.hasDefaultLens,
        rtFilterTerms: [...pin.rtFilterTerms],
        expandedIndices: new Set(pin.expandedIndices),
        lens: pin.lens ? JSON.parse(JSON.stringify(pin.lens)) : null,
        linkedStatus: { ...pin.linkedStatus },
        timeSteps: [...(pin.timeSteps || [])],
        selectedStepIdx: pin.selectedStepIdx ?? -1,
        tabState: { ...(pin.tabState || {}) },
      };
      syncActiveControlsFromState();
      drawTimelineBar();
      drawActiveChain();
      drawActiveData();
      drawActiveLens();
      drawScopeActionBar();
      drawPinnedViews();
      Shell.showToast(`Focused pinned view: lattice://${cleanScope || "-root-"}`, "info");
      return;
    }

  function readPersistedScopeCache(cacheKey) {
    if (sbState.scopeCache.has(cacheKey)) return sbState.scopeCache.get(cacheKey);
    try {
      const raw = localStorage.getItem(`lg_scope_cache::${cacheKey}`);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (parsed && Array.isArray(parsed.items)) {
          sbState.scopeCache.set(cacheKey, parsed);
          return parsed;
        }
      }
    } catch (_) {}
    return null;
  }

  function writePersistedScopeCache(cacheKey, entry) {
    sbState.scopeCache.set(cacheKey, entry);
    try {
      localStorage.setItem(`lg_scope_cache::${cacheKey}`, JSON.stringify(entry));
    } catch (_) {}
  }

    setScopeLoading(true, cleanScope);
    try {
      if (cleanScope === "-log-") {
        const items = Shell.getLocalLogChain ? Shell.getLocalLogChain() : [];
        const steps = buildTimeSteps(items);
        sbState.active.loadError = null;
        sbState.active.editingLens = false;
        document.getElementById("lensInlineEditor")?.classList.add("hidden");
        sbState.active.scope = "-log-";
        sbState.active.browsingKey = Shell.state.browsingKey || "";
        sbState.active.items = items;
        sbState.active.summary = `Local comms log (${items.length} request${items.length === 1 ? "" : "s"})`;
        sbState.active.expandedIndices.clear();
        sbState.active.linkedStatus = {};
        sbState.active.lens = null;
        sbState.active.hasDefaultLens = false;
        sbState.active.lensOverride = false;
        sbState.active.viewMode = "chain";
        sbState.active.lineage = null;
        sbState.active.timeSteps = steps;
        sbState.active.selectedStepIdx = steps.length ? steps.length - 1 : -1;
        sbState.active.tabState = {};
        syncActiveControlsFromState();
        drawTimelineBar();
        drawActiveChain();
        drawActiveData();
        drawActiveLens();
        drawScopeActionBar();
        return;
      }
      const asKey = Shell.state.browsingKey || null;
      const scopeSlug = encodeURIComponent(cleanScope || "-root-");
      const cacheKey = `${cleanScope || "-root-"}::${asKey || ""}`;
      const forceRefresh = Boolean(opts && opts.forceRefresh);
      const aliasId =
        identifiers.length === 1 && String(identifiers[0] || "").trim().startsWith("@")
          ? String(identifiers[0]).trim()
          : null;
      const effectiveIdentifiers = aliasId ? [] : identifiers;
      let aliasTargetCurr = null;
      if (aliasId) {
        const aliasResp = await Shell.apiPost(`/scope/${scopeSlug}`, {
          scope: cleanScope,
          identifiers: [aliasId],
          as_key: asKey,
        });
        aliasTargetCurr = aliasResp?.rhex?.[0]?.curr || null;
        if (!aliasTargetCurr) {
          throw new Error(`Alias '${aliasId}' did not resolve to any record in '${cleanScope || "-root-"}'`);
        }
      }
      const cached = !effectiveIdentifiers.length && !forceRefresh ? readPersistedScopeCache(cacheKey) : null;

      let items = [];
      let responseSummary = "";
      let resolvedHead = null;

      if (cached && cached.head) {
        let headResp = null;
        try {
          headResp = await Shell.apiPost(`/scope/${scopeSlug}/head`, { scope: cleanScope, as_key: asKey });
        } catch (_) {}

        const normalizedCached = normalizeScopeChain(cached.items);
        if (headResp && headResp.status === 0 && headResp.head === cached.head && normalizedCached.length === cached.items.length) {
          items = normalizedCached;
          resolvedHead = cached.head;
          responseSummary = `Scope '${cleanScope}': ${items.length} record(s) (cached @ head)`;
        } else if (headResp && headResp.status === 0 && !headResp.head) {
          const full = await Shell.apiPost(`/scope/${scopeSlug}`, { scope: cleanScope, identifiers: [], as_key: asKey });
          items = full.rhex || [];
          responseSummary = full.response || `lattice://${cleanScope || "-root-"}`;
          resolvedHead = items[items.length - 1]?.curr || null;
        } else {
          const delta = await Shell.apiPost(`/scope/${scopeSlug}`, {
            scope: cleanScope,
            identifiers: [`after:${cached.head}`],
            as_key: asKey,
          });
          const newItems = delta.rhex || [];
          const hasGenesisInDelta = newItems.some((r) => r?.intent?.rt === "lattice:genesis" || r?.intent?.rt === "scope:genesis");
          const validDelta =
            newItems.length > 0 &&
            !hasGenesisInDelta &&
            newItems[0]?.intent?.prev === cached.head;
          if (!validDelta && (newItems.length > 0 || (headResp && headResp.status === 0 && headResp.head && headResp.head !== cached.head))) {
            const full = await Shell.apiPost(`/scope/${scopeSlug}`, { scope: cleanScope, identifiers: [], as_key: asKey });
            items = normalizeScopeChain(full.rhex || []);
            responseSummary = full.response || `lattice://${cleanScope || "-root-"}`;
          } else {
            items = normalizeScopeChain([...cached.items, ...newItems]);
            responseSummary = `Scope '${cleanScope}': ${items.length} record(s) (+${newItems.length} new)`;
          }
          resolvedHead = headResp?.head || items[items.length - 1]?.curr || null;
        }
      } else {
        const data = await Shell.apiPost(`/scope/${scopeSlug}`, {
          scope: cleanScope,
          identifiers: effectiveIdentifiers,
          as_key: asKey,
        });
        items = normalizeScopeChain(data.rhex || []);
        responseSummary = data.response || `lattice://${cleanScope || "-root-"}`;
        resolvedHead = items[items.length - 1]?.curr || null;
      }
      const defaultLens = await resolveDefaultLens(items);
      const steps = buildTimeSteps(items);

      sbState.active.loadError = null;
      sbState.active.editingLens = false;
      document.getElementById("lensInlineEditor")?.classList.add("hidden");
      sbState.active.scope = cleanScope;
      sbState.active.browsingKey = asKey || "";
      sbState.active.items = items;
      sbState.active.summary = responseSummary || `lattice://${cleanScope || "-root-"}`;
      sbState.active.expandedIndices.clear();
      sbState.active.linkedStatus = {};
      const keepOvr = sbState.active.keepLensOverride && sbState.active.lensOverride && sbState.active.lens;
      sbState.active.lens = keepOvr ? sbState.active.lens : defaultLens;
      sbState.active.hasDefaultLens = Boolean(defaultLens);
      sbState.active.lensOverride = Boolean(keepOvr);
      sbState.active.viewMode = sbState.active.lens ? "lens" : "chain";
      const linKey = `lg_lineage_${cleanScope || "-root-"}`;
      let cachedLin = null;
      try {
        const rawLin = localStorage.getItem(linKey);
        if (rawLin) cachedLin = JSON.parse(rawLin);
      } catch (_) {}
      sbState.active.lineage = cachedLin && cachedLin.verified ? cachedLin : null;
      if (!sbState.active.lineage) {
        Shell.apiPost(`/scope/${scopeSlug}/lineage`, { scope: cleanScope, as_key: asKey })
          .then((lin) => {
            if (lin && lin.verified) {
              try { localStorage.setItem(linKey, JSON.stringify(lin)); } catch (_) {}
            }
            if (sbState.active.scope === cleanScope) {
              sbState.active.lineage = lin;
              drawScopeActionBar();
            }
          })
          .catch(() => {});
      }
      let targetStepIdx = steps.length ? steps.length - 1 : -1;
      if (aliasId && aliasTargetCurr) {
        const foundIdx = steps.findIndex((s) => s.curr === aliasTargetCurr);
        if (foundIdx !== -1) {
          targetStepIdx = foundIdx;
          sbState.active.summary = `Scope '${cleanScope || "-root-"}' ${aliasId} (step ${foundIdx + 1}/${steps.length})`;
          if (Shell.state.activeTab === "scope") {
            Shell.setAddressBar?.(`${cleanScope || "-root-"}/${aliasId}`);
          }
        }
      }
      sbState.active.timeSteps = steps;
      sbState.active.selectedStepIdx = targetStepIdx;
      sbState.active.tabState = {};

      if (!effectiveIdentifiers.length) {
        writePersistedScopeCache(cacheKey, {
          head: resolvedHead,
          items,
          summary: sbState.active.summary,
          valuesMap: scrapeValueSetMap(items),
          historyMap: scrapeValueHistory(items),
          fetchedAt: Date.now(),
        });
      }

      syncActiveControlsFromState();
      drawTimelineBar();
      drawActiveChain();
      drawActiveData();
      drawActiveLens();
      drawScopeActionBar();
      if (defaultLens) autoFetchLinkedScopesForView(sbState.active, drawActiveLens);
    } catch (err) {
      sbState.active.scope = cleanScope;
      sbState.active.items = [];
      sbState.active.loadError = err.message || "Request failed";
      sbState.active.summary = `Scope failed to load: ${sbState.active.loadError}`;
      sbState.active.timeSteps = [];
      sbState.active.selectedStepIdx = -1;
      syncActiveControlsFromState();
      drawTimelineBar();
      drawActiveChain();
      drawActiveData();
      drawActiveLens();
      clearScopeActionBar();
      Shell.showToast(`Scope fetch failed: ${err.message}`, "error");
    } finally {
      setScopeLoading(false, cleanScope);
    }
  }

  function computeKeyPermissions(items, keyPubkey) {
    if (!Array.isArray(items) || !items.length || !keyPubkey) return [];
    const ordered = [...items].sort((a, b) => (a.context?.at || 0) - (b.context?.at || 0));
    const groups = new Set();
    let latestRules = [];

    const findInDisplay = (nodes, name) => {
      if (!Array.isArray(nodes)) return undefined;
      for (const n of nodes) {
        if (!n || typeof n !== "object") continue;
        if (n.name === name) return n.default_value;
        const children = Array.isArray(n.entries) ? n.entries : Array.isArray(n.items) ? n.items : null;
        if (children) {
          const found = findInDisplay(children, name);
          if (found !== undefined) return found;
        }
      }
      return undefined;
    };
    const fieldVal = (item, name) => {
      const v = findInDisplay(item.display, name);
      if (v !== undefined) return v;
      return item.data_view?.json?.[name];
    };

    for (const item of ordered) {
      const rt = item.intent?.rt || "";
      if (rt === "lattice:genesis") {
        const gk = fieldVal(item, "genesis_key");
        if (gk === keyPubkey) groups.add("genesis");
      } else if (rt === "key:grant") {
        const keys = fieldVal(item, "keys") || [];
        const gs = fieldVal(item, "groups") || [];
        if (Array.isArray(keys) && keys.includes(keyPubkey)) {
          gs.forEach((g) => groups.add(g));
        }
      } else if (rt === "key:revoke") {
        const keys = fieldVal(item, "keys") || [];
        const gs = fieldVal(item, "groups") || [];
        if (Array.isArray(keys) && keys.includes(keyPubkey)) {
          gs.forEach((g) => groups.delete(g));
        }
      } else if (rt === "policy:set") {
        const rules = fieldVal(item, "rules");
        if (Array.isArray(rules)) latestRules = rules;
      }
    }

    const canSubmitRt = (rt) => {
      for (const rule of latestRules) {
        const app = Array.isArray(rule.append) ? rule.append : [];
        const groupMatch = app.includes("*") || app.some((g) => groups.has(g));
        if (!groupMatch) continue;
        const rts = Array.isArray(rule.rt) ? rule.rt : [];
        for (const pat of rts) {
          if (pat === "*" || pat === rt) return true;
          if (pat.endsWith(":*") && rt.startsWith(pat.slice(0, -1))) return true;
        }
      }
      return false;
    };

    const actions = [
      { rt: "record:data", label: "Add R⬢", primary: true },
      { rt: "policy:set", label: "Update Policy" },
      { rt: "key:grant", label: "Grant Access" },
      { rt: "key:revoke", label: "Revoke Access" },
      { rt: "usher:assign", label: "Assign Usher" },
      { rt: "usher:mirror", label: "Assign Mirror" },
      { rt: "alias:set", label: "Set Alias" },
      { rt: "scope:request", label: "Request Scope" },
    ];
    return actions.filter((a) => canSubmitRt(a.rt));
  }

  function clearScopeActionBar() {
    const bar = document.getElementById("scopeActionBar");
    if (!bar) return;
    bar.innerHTML = "";
    bar.classList.add("hidden");
  }

  function drawScopeActionBar() {
    const bar = document.getElementById("scopeActionBar");
    if (!bar) return;
    const Shell = global.LGateway.Shell;
    const viewKey = sbState.active.browsingKey || Shell.state.keys?.[0]?.pubkey || "";
    const actions = computeKeyPermissions(sbState.active.items, viewKey);
    const lin = sbState.active.lineage;
    const linBadge = lin
      ? lin.verified
        ? `<span class="lg-pill lg-pill-on inline-flex items-center gap-1 text-[11px] cursor-help mr-2" title="Verified to lattice:genesis (${esc((lin.root_genesis_hash || "").slice(0, 14))}…) across ${lin.hops?.length || 1} hop(s)">${typeof global.drawIcon === "function" ? global.drawIcon("check", { size: 12 }) + global.drawIcon("sunrise", { size: 13 }) : "✓"}</span>`
        : `<span class="lg-pill text-[11px] cursor-help mr-2" style="color:var(--lg-warn)" title="${esc(lin.error || "Lineage unverified")}">⚠ Unverified</span>`
      : "";
    if (!actions.length && !linBadge) {
      clearScopeActionBar();
      return;
    }
    bar.innerHTML = linBadge + (actions.length ? `<span class="text-[11px] lg-muted mr-1">Actions:</span>` : "") + actions
      .map((a) => `<button type="button" data-scope-action-rt="${a.rt}" class="lg-btn ${a.primary ? "lg-btn-primary" : "lg-btn-secondary"} px-2.5 py-1 text-xs">${a.label}</button>`)
      .join("");
    bar.classList.remove("hidden");
    bar.querySelectorAll("[data-scope-action-rt]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const rt = btn.dataset.scopeActionRt;
        if (viewKey && Shell.state.keys?.some((k) => k.pubkey === viewKey)) {
          Shell.state.activeAuthorKey = viewKey;
          Shell.state.browsingKey = viewKey;
          Shell.updateActiveKeyBadge?.();
        }
        global.LGateway?.Append?.prefill?.({ scope: sbState.active.scope, rt });
        Shell.switchTab("append");
      });
    });
  }

  function initScopeBrowser() {
    const Shell = global.LGateway.Shell;
    global.addEventListener("lg:browsing-key-changed", clearScopeActionBar);
    loadRecentScopes();
    const shBtn = document.getElementById("scopeHistoryBtn");
    const shMenu = document.getElementById("scopeHistoryMenu");
    shBtn?.addEventListener("click", (e) => {
      e.stopPropagation();
      renderScopeHistoryMenu();
      shMenu?.classList.toggle("hidden");
    });
    document.addEventListener("click", (e) => {
      if (shMenu && !shMenu.contains(e.target) && e.target !== shBtn) shMenu.classList.add("hidden");
    });

    document.getElementById("toggleIdsBtn").addEventListener("click", () => {
      document.getElementById("idsCollapseBox").classList.toggle("hidden");
    });

    document.getElementById("toggleFilterBarBtn")?.addEventListener("click", () => {
      document.getElementById("rtFilterBar")?.classList.toggle("hidden");
    });

    document.getElementById("tackAndNewBtn")?.addEventListener("click", () => tackCurrentView({ openNewAbove: true }));
    document.getElementById("pinOnlyBtn")?.addEventListener("click", () => tackCurrentView({ openNewAbove: false }));

    function stepTimelineBy(delta) {
      const steps = sbState.active.timeSteps || [];
      if (!steps.length) return;
      const cur = sbState.active.selectedStepIdx < 0 ? steps.length - 1 : sbState.active.selectedStepIdx;
      const hasFilter = (sbState.active.rtFilterTerms || []).length > 0;
      if (!hasFilter) {
        setTimeStep(Math.min(steps.length - 1, Math.max(0, cur + delta)));
        return;
      }
      const dir = delta < 0 ? -1 : 1;
      let remaining = Math.abs(delta);
      let target = cur;
      while (remaining > 0) {
        let next = target + dir;
        while (next > 0 && next < steps.length - 1 && steps[next] && !steps[next].keyframe) {
          next += dir;
        }
        if (next < 0 || next >= steps.length) break;
        target = next;
        remaining--;
      }
      setTimeStep(Math.min(steps.length - 1, Math.max(0, target)));
    }

    document.getElementById("tlPrev10Btn")?.addEventListener("click", () => stepTimelineBy(-10));
    document.getElementById("tlPrevBtn")?.addEventListener("click", () => stepTimelineBy(-1));
    document.getElementById("tlNextBtn")?.addEventListener("click", () => stepTimelineBy(1));
    document.getElementById("tlNext10Btn")?.addEventListener("click", () => stepTimelineBy(10));
    document.getElementById("tlLatestBtn")?.addEventListener("click", () => setTimeStep(sbState.active.timeSteps.length - 1));
    document.getElementById("jumpLatestBannerBtn")?.addEventListener("click", () => setTimeStep(sbState.active.timeSteps.length - 1));

    document.getElementById("viewModeChainBtn").addEventListener("click", () => {
      sbState.active.viewMode = "chain";
      syncActiveControlsFromState();
    });
    document.getElementById("viewModeDataBtn")?.addEventListener("click", () => {
      sbState.active.viewMode = "data";
      syncActiveControlsFromState();
      drawActiveData();
    });
    document.getElementById("viewModeLensBtn").addEventListener("click", () => {
      sbState.active.viewMode = "lens";
      syncActiveControlsFromState();
      drawActiveLens();
      autoFetchLinkedScopesForView(sbState.active, drawActiveLens);
    });

    const inlineEd = document.getElementById("lensInlineEditor");
    const builderMount = document.getElementById("lensBuilderMount");
    const previewMount = document.getElementById("lensPreviewMount");
    const jsonBox = document.getElementById("lensInlineJsonBox");

    const setInlineMode = (mode) => {
      const prevMode = sbState.active.editMode;
      if (prevMode === "visual" && global.LGatewayLensBuilder && jsonBox) {
        jsonBox.value = JSON.stringify(global.LGatewayLensBuilder.getLens(), null, 2);
      } else if (prevMode === "json" && global.LGatewayLensBuilder && jsonBox) {
        try { global.LGatewayLensBuilder.setLens(JSON.parse(jsonBox.value)); } catch (_) {}
      }
      sbState.active.editMode = mode;
      document.getElementById("leModeVisualBtn").className = `lg-pill ${mode === "visual" ? "lg-pill-on" : ""}`;
      document.getElementById("leModePreviewBtn").className = `lg-pill ${mode === "preview" ? "lg-pill-on" : ""}`;
      document.getElementById("leModeJsonBtn").className = `lg-pill ${mode === "json" ? "lg-pill-on" : ""}`;
      builderMount?.classList.toggle("hidden", mode !== "visual");
      previewMount?.classList.toggle("hidden", mode !== "preview");
      jsonBox?.classList.toggle("hidden", mode !== "json");

      if (mode === "preview" && previewMount) {
        const draftLens = global.LGatewayLensBuilder ? global.LGatewayLensBuilder.getLens() : JSON.parse(jsonBox.value);
        const cutoff = getActiveCutoff(sbState.active);
        const localValues = scrapeValueSetMap(sbState.active.items, cutoff);
        const localHistory = scrapeValueHistory(sbState.active.items, cutoff);
        const linkedV = {}, linkedH = {};
        Object.entries(sbState.active.linkedStatus).forEach(([sc, info]) => { linkedV[sc] = info.valuesMap || {}; linkedH[sc] = info.historyMap || {}; });
        const hydrated = hydrateLensEntries(draftLens.entries || [], localValues, linkedV, localHistory, linkedH, sbState.active.scope);
        UI.renderFields(previewMount, hydrated, { keys: Shell.state.keys, readOnly: true, showBadges: true, tabState: {} });
      }
    };

    document.getElementById("openLensEditorBtn").addEventListener("click", () => {
      const a = sbState.active;
      a.editingLens = !a.editingLens;
      if (!a.editingLens) {
        inlineEd?.classList.add("hidden");
        return;
      }
      a.viewMode = "lens";
      document.getElementById("scopeChainView").classList.add("hidden");
      document.getElementById("scopeDataView")?.classList.add("hidden");
      document.getElementById("scopeLensView").classList.remove("hidden");
      inlineEd?.classList.remove("hidden");
      const seed = a.lens || { name: "Custom Lens", entries: [] };
      if (jsonBox) jsonBox.value = JSON.stringify(seed, null, 2);
      if (global.LGatewayLensBuilder && builderMount) global.LGatewayLensBuilder.mount(builderMount, seed);
      const chk = document.getElementById("leKeepOverrideChk");
      if (chk) chk.checked = Boolean(a.keepLensOverride);
      setInlineMode("visual");
    });

    document.getElementById("leModeVisualBtn")?.addEventListener("click", () => setInlineMode("visual"));
    document.getElementById("leModePreviewBtn")?.addEventListener("click", () => setInlineMode("preview"));
    document.getElementById("leModeJsonBtn")?.addEventListener("click", () => setInlineMode("json"));
    document.getElementById("leCancelBtn")?.addEventListener("click", () => {
      sbState.active.editingLens = false;
      inlineEd?.classList.add("hidden");
      syncActiveControlsFromState();
    });
    document.getElementById("leLoadScopeBtn")?.addEventListener("click", async () => {
      const srcScope = document.getElementById("leOverrideScopeInput")?.value.trim();
      if (!srcScope) return;
      try {
        const rec = await fetchScopeData(srcScope, Shell.state.browsingKey || null, { useCache: false });
        const found = await resolveDefaultLens(rec.items);
        if (!found) { Shell.showToast(`No lens:default found in ${srcScope}`, "info"); return; }
        if (jsonBox) jsonBox.value = JSON.stringify(found, null, 2);
        if (global.LGatewayLensBuilder) global.LGatewayLensBuilder.setLens(found);
        Shell.showToast(`Loaded lens from ${srcScope}`, "success");
      } catch (err) {
        Shell.showToast(`Failed to load lens: ${err.message}`, "error");
      }
    });
    document.getElementById("leResetDefaultBtn")?.addEventListener("click", async () => {
      sbState.active.lensOverride = false;
      sbState.active.keepLensOverride = false;
      sbState.active.editingLens = false;
      inlineEd?.classList.add("hidden");
      const def = await resolveDefaultLens(sbState.active.items);
      sbState.active.lens = def;
      sbState.active.viewMode = def ? "lens" : "chain";
      sbState.active.linkedStatus = {};
      syncActiveControlsFromState();
      drawActiveLens();
      if (def) autoFetchLinkedScopesForView(sbState.active, drawActiveLens);
      Shell.showToast("Reset to scope default lens", "info");
    });
    document.getElementById("leApplyBtn")?.addEventListener("click", () => {
      try {
        const nextLens = sbState.active.editMode === "json"
          ? JSON.parse(jsonBox.value)
          : (global.LGatewayLensBuilder ? global.LGatewayLensBuilder.getLens() : JSON.parse(jsonBox.value));
        sbState.active.lens = nextLens;
        sbState.active.lensOverride = true;
        sbState.active.keepLensOverride = Boolean(document.getElementById("leKeepOverrideChk")?.checked);
        sbState.active.editingLens = false;
        sbState.active.viewMode = "lens";
        sbState.active.linkedStatus = {};
        inlineEd?.classList.add("hidden");
        syncActiveControlsFromState();
        drawActiveLens();
        autoFetchLinkedScopesForView(sbState.active, drawActiveLens);
        Shell.showToast("Lens activated", "success");
      } catch (err) {
        Shell.showToast(`Invalid Lens JSON: ${err.message}`, "error");
      }
    });

    document.getElementById("toggleAllRhexBtn").addEventListener("click", () => {
      const a = sbState.active;
      if (a.expandedIndices.size === a.items.length) a.expandedIndices.clear();
      else a.items.forEach((_, i) => a.expandedIndices.add(i));
      drawActiveChain();
    });

    const applyRtFilter = (rawVal) => {
      sbState.active.rtFilterTerms = (rawVal || "").split(",").map((s) => s.trim().toLowerCase()).filter(Boolean);
      sbState.active.timeSteps = buildTimeSteps(sbState.active.items, sbState.active.rtFilterTerms);
      sbState.active.selectedStepIdx = sbState.active.timeSteps.length - 1;
      drawTimelineBar();
      drawActiveChain();
      drawActiveData();
      drawActiveLens();
    };
    const rtFilterEl = document.getElementById("rtFilterInput");
    rtFilterEl?.addEventListener("input", () => applyRtFilter(rtFilterEl.value));
    document.querySelectorAll(".rt-preset-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        const val = btn.dataset.rtPreset || "";
        if (rtFilterEl) rtFilterEl.value = val;
        document.querySelectorAll(".rt-preset-btn").forEach((b) => {
          b.className = `rt-preset-btn lg-pill ${b === btn ? "lg-pill-on" : ""}`;
        });
        applyRtFilter(val);
      });
    });



    global.addEventListener("lg:browsing-key-changed", () => {
      clearScopeActionBar();
      if (sbState.active.scope || sbState.active.items.length) {
        openScope(sbState.active.scope);
      }
    });

    const pathMatch = (window.location.pathname || "").match(/^\/browse\/(.+)$/);
    if (pathMatch && pathMatch[1]) {
      openScope(decodeURIComponent(pathMatch[1]));
    }
    syncActiveControlsFromState();
    drawTimelineBar();
    drawActiveChain();
    drawPinnedViews();
  }

  global.LGateway = global.LGateway || {};
  global.LGateway.ScopeBrowser = {
    openScope,
    clearCache: clearAllScopeCaches,
    getCurrentScope: () => sbState.active.scope,
    tackCurrentView,
    setTimeStep,
    parseBindRef,
    extractLinkedScopes,
  };

  document.addEventListener("DOMContentLoaded", initScopeBrowser);
})(window);
