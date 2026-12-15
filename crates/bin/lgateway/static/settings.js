/**
 * LGateway Settings (`static/settings.js`)
 * Owns Enclave Key Store display/refresh, lightweight System Health, Comms History log, and Info modals.
 */
(function (global) {
  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function formatBytes(bytes) {
    const b = Number(bytes || 0);
    if (!Number.isFinite(b) || b <= 0) return "0 B";
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    const i = Math.min(units.length - 1, Math.floor(Math.log(b) / Math.log(1024)));
    return `${(b / Math.pow(1024, i)).toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
  }

  function collectCachedScopeStats() {
    const byScope = new Map();
    try {
      for (let i = 0; i < localStorage.length; i++) {
        const key = localStorage.key(i);
        if (!key || !key.startsWith("lg_scope_cache::")) continue;
        const raw = localStorage.getItem(key) || "";
        const scopePart = key.slice("lg_scope_cache::".length).split("::")[0] || "-root-";
        let records = 0;
        try {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed?.items)) records = parsed.items.length;
        } catch (_) {}
        const bytes = raw.length * 2;
        const prev = byScope.get(scopePart);
        if (!prev || bytes > prev.bytes) {
          byScope.set(scopePart, { scope: scopePart, records, bytes });
        }
      }
    } catch (_) {}
    const list = Array.from(byScope.values()).sort((a, b) => b.bytes - a.bytes || b.records - a.records);
    return {
      scopeCount: list.length,
      totalBytes: list.reduce((acc, s) => acc + s.bytes, 0),
      top5: list.slice(0, 5),
    };
  }

  function renderSystemHealth(nodeStatus = null, statusNote = "") {
    const wrap = document.getElementById("settingsHealthBody");
    if (!wrap) return;
    const Shell = global.LGateway?.Shell;
    const keys = Shell?.state?.keys || [];
    const comms = Shell?.state?.commsLog || [];
    const cacheStats = collectCachedScopeStats();

    const completed = comms.filter((c) => typeof c.durationMs === "number");
    const avgMs = completed.length
      ? Math.round(completed.reduce((a, c) => a + c.durationMs, 0) / completed.length)
      : 0;
    const errCount = comms.filter((c) => c.ok === false).length;

    const alloc = nodeStatus?.allocation || {};
    const usedBytes = Number(nodeStatus?.used_bytes || 0);
    const quotaBytes = Number(nodeStatus?.shared_quota_bytes || alloc.bytes || 0);
    const pct = quotaBytes > 0
      ? Math.min(100, Math.round((usedBytes / quotaBytes) * 100))
      : Number(alloc.percent || 0);
    const nodeScopeCount =
      nodeStatus?.scope_count ??
      (Array.isArray(nodeStatus?.scopes) ? nodeStatus.scopes.length : null);

    const maxScopeBytes = cacheStats.top5.length ? Math.max(1, cacheStats.top5[0].bytes) : 1;

    wrap.innerHTML = `
      <div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
        <div class="lg-surface-alt p-2.5">
          <div class="text-[10px] lg-muted uppercase tracking-wider">Scopes</div>
          <div class="text-base font-bold mono lg-accent-text">${nodeScopeCount ?? cacheStats.scopeCount}</div>
          <div class="text-[10px] lg-muted">${nodeScopeCount != null ? "on node" : "cached"}</div>
        </div>
        <div class="lg-surface-alt p-2.5">
          <div class="text-[10px] lg-muted uppercase tracking-wider">Enclave Keys</div>
          <div class="text-base font-bold mono">${keys.length}</div>
          <div class="text-[10px] lg-muted">loaded</div>
        </div>
        <div class="lg-surface-alt p-2.5">
          <div class="text-[10px] lg-muted uppercase tracking-wider">Gateway Avg</div>
          <div class="text-base font-bold mono">${avgMs ? `${avgMs} ms` : "—"}</div>
          <div class="text-[10px] lg-muted">${errCount} err(s)</div>
        </div>
        <div class="lg-surface-alt p-2.5">
          <div class="text-[10px] lg-muted uppercase tracking-wider">Node Storage</div>
          <div class="text-base font-bold mono">${nodeStatus ? `${pct}%` : "—"}</div>
          <div class="text-[10px] lg-muted">${nodeStatus ? (nodeStatus.diskless ? "RAM" : "Disk") : (statusNote || "offline")}</div>
        </div>
      </div>

      ${nodeStatus ? `
        <div class="lg-surface-alt p-3 space-y-1.5">
          <div class="flex items-center justify-between gap-2 text-[11px] mono">
            <span class="font-semibold">${esc(nodeStatus.sigil || "Usher Node")}</span>
            <span class="lg-muted">${formatBytes(usedBytes)} / ${quotaBytes ? formatBytes(quotaBytes) : "quota n/a"}</span>
          </div>
          <div class="lg-progress-track">
            <div class="lg-progress-fill" style="width:${pct}%"></div>
          </div>
        </div>
      ` : ""}

      <div class="space-y-1.5">
        <div class="flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider lg-muted">
          <span>Top ${cacheStats.top5.length || 0} Cached Scopes</span>
          <span class="mono">${formatBytes(cacheStats.totalBytes)} local</span>
        </div>
        ${cacheStats.top5.length ? cacheStats.top5.map((s) => {
          const w = Math.max(4, Math.round((s.bytes / maxScopeBytes) * 100));
          return `
            <div class="lg-surface-alt px-3 py-2 space-y-1">
              <div class="flex items-center justify-between gap-2 text-[11px] mono">
                <span class="truncate font-medium">lattice://${esc(s.scope)}</span>
                <span class="lg-muted shrink-0">${s.records} rec · ${formatBytes(s.bytes)}</span>
              </div>
              <div class="lg-progress-track">
                <div class="lg-progress-fill" style="width:${w}%"></div>
              </div>
            </div>`;
        }).join("") : '<div class="lg-surface-alt p-3 text-center lg-muted">Browse a scope to populate local cache metrics.</div>'}
      </div>
    `;
  }

  async function refreshSystemHealth() {
    renderSystemHealth(null, "checking…");
    const Shell = global.LGateway?.Shell;
    if (!Shell) return;
    const usherEp = Shell.state.activeUsherKey || Shell.state.defaultUsher || "";
    const authorKey = Shell.state.activeAuthorKey || Shell.state.browsingKey || Shell.state.keys?.[0]?.sigil || "";
    if (!usherEp) {
      renderSystemHealth(null, "no usher");
      return;
    }
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), 3000);
    try {
      const res = await Shell.trackedFetch(
        "POST",
        "/append",
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          signal: ctrl.signal,
          body: JSON.stringify({
            input: {
              prev: "",
              scope: "swarm",
              author: authorKey,
              usher: usherEp,
              schema: "",
              rt: "swarm:node.status",
              data_hash: "",
            },
            request_type: 0,
          }),
        },
        { rawResponse: true }
      );
      if (!res.ok) {
        renderSystemHealth(null, `HTTP ${res.status}`);
        return;
      }
      const data = await res.json();
      const st = data?.status_payload || data?.node_status || (data?.data_json ? JSON.parse(data.data_json) : null) || data;
      renderSystemHealth(st && typeof st === "object" ? st : null, st ? "" : "no data");
    } catch (_) {
      renderSystemHealth(null, "timeout");
    } finally {
      clearTimeout(timer);
    }
  }

  function renderSettingsKeys(keys) {
    const list = document.getElementById("settingsKeysList");
    if (!list) return;
    list.innerHTML =
      (keys || [])
        .map(
          (k) => `
      <div class="lg-surface-alt p-3 flex items-center justify-between gap-2">
        <div class="min-w-0">
          <div class="font-medium">${k.sigil} ${esc(k.label)}</div>
          <div class="mono text-[11px] lg-muted truncate">${esc(k.pubkey)}</div>
        </div>
        <span class="lg-pill shrink-0">${esc(k.role)}</span>
      </div>`
        )
        .join("") || '<div class="lg-muted">No keys loaded.</div>';
  }

  function renderCommsHistory(log) {
    const wrap = document.getElementById("commsHistoryTable");
    if (!wrap) return;
    const rows = log || [];
    if (!rows.length) {
      wrap.innerHTML = '<div class="p-4 text-center text-xs lg-muted">No requests logged yet.</div>';
      return;
    }
    wrap.innerHTML = `
      <table class="w-full border-collapse text-xs">
        <thead>
          <tr class="text-[10px] uppercase tracking-wider lg-muted text-left" style="border-bottom:var(--lg-bw) solid var(--lg-border)">
            <th class="px-3 py-2">Time</th>
            <th class="px-3 py-2">Method</th>
            <th class="px-3 py-2">Endpoint</th>
            <th class="px-3 py-2">Status</th>
            <th class="px-3 py-2 text-right">Records</th>
            <th class="px-3 py-2 text-right">Time (ms)</th>
          </tr>
        </thead>
        <tbody>
          ${rows
            .map((r) => {
              const statusColor =
                r.status === "pending"
                  ? "var(--lg-warn)"
                  : r.ok
                  ? "var(--lg-accent)"
                  : "var(--lg-critical)";
              return `
                <tr class="hover:bg-white/5" style="border-bottom:1px solid var(--lg-border)">
                  <td class="px-3 py-1.5 mono lg-muted whitespace-nowrap" title="${esc(r.time)}">${esc(r.gt_at && global.LGatewayTime ? global.LGatewayTime.formatGTShort(r.gt_at) : r.time)}</td>
                  <td class="px-3 py-1.5 mono font-semibold">${esc(r.method)}</td>
                  <td class="px-3 py-1.5 mono truncate max-w-xs" title="${esc(r.path)}">${esc(r.path)}</td>
                  <td class="px-3 py-1.5 mono font-semibold" style="color:${statusColor}">${esc(r.status)}</td>
                  <td class="px-3 py-1.5 mono text-right">${esc(r.records)}</td>
                  <td class="px-3 py-1.5 mono lg-muted text-right">${esc(r.durationMs)}</td>
                </tr>`;
            })
            .join("")}
        </tbody>
      </table>`;
  }

  function initSettings() {
    const Shell = global.LGateway.Shell;

    global.addEventListener("lg:keys-updated", (e) => {
      renderSettingsKeys(e.detail);
      if (Shell.state.activeTab === "settings") renderSystemHealth();
    });
    renderSettingsKeys(Shell.state.keys);

    global.addEventListener("lg:comms-updated", (e) => renderCommsHistory(e.detail));
    renderCommsHistory(Shell.state.commsLog);
    renderSystemHealth();

    document.getElementById("refreshKeysBtn")?.addEventListener("click", () => Shell.loadKeysFromStore());
    document.getElementById("refreshHealthBtn")?.addEventListener("click", refreshSystemHealth);
    document.getElementById("clearScopeCacheBtn")?.addEventListener("click", () => {
      if (global.LGateway?.ScopeBrowser?.clearCache) {
        global.LGateway.ScopeBrowser.clearCache();
      } else {
        try {
          const toRemove = [];
          for (let i = 0; i < localStorage.length; i++) {
            const k = localStorage.key(i);
            if (k && (k.startsWith("lg_scope_cache::") || k.startsWith("lg_lineage_") || k === "lg_local_log_scope")) toRemove.push(k);
          }
          toRemove.forEach((k) => localStorage.removeItem(k));
        } catch (_) {}
      }
      renderCommsHistory(Shell.state.commsLog);
      renderSystemHealth();
      Shell.showToast?.("Cleared browser scope cache & -log-", "info");
    });
    document.getElementById("browseLogScopeBtn")?.addEventListener("click", () => {
      Shell.switchTab("scope");
      global.LGateway?.ScopeBrowser?.openScope("-log-");
    });
    document.getElementById("clearCommsBtn")?.addEventListener("click", () => {
      if (Shell.clearLocalLogChain) {
        Shell.clearLocalLogChain();
      } else {
        Shell.state.commsLog = [];
      }
      renderCommsHistory([]);
      renderSystemHealth();
    });

    const infoModal = document.getElementById("infoModal");
    const openInfo = (title, html) => {
      document.getElementById("infoModalTitle").textContent = title;
      document.getElementById("infoModalBody").innerHTML = html;
      infoModal.classList.remove("hidden");
    };
    document.getElementById("openAboutBtn")?.addEventListener("click", () =>
      openInfo(
        "About LGateway",
        "<p>LGateway is a key-native web interface for browsing scopes, viewing Lenses, and submitting R⬢ records to the Iroh-backed Lattice DAG.</p>"
      )
    );
    document.getElementById("openVeronicaBtn")?.addEventListener("click", () =>
      openInfo(
        "A note from Veronica",
        "<p>Welcome to the mesh! Remember: keys are identity, scopes are truth, and if something breaks in consensus, check your quorum lights before panicking.</p>"
      )
    );
    document.getElementById("closeInfoModalBtn")?.addEventListener("click", () => infoModal.classList.add("hidden"));
    document.getElementById("okInfoModalBtn")?.addEventListener("click", () => infoModal.classList.add("hidden"));
  }

  global.LGateway = global.LGateway || {};
  global.LGateway.Settings = { renderSettingsKeys, renderCommsHistory, refreshSystemHealth };

  document.addEventListener("DOMContentLoaded", initSettings);
})(window);
