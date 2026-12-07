/**
 * LGateway Settings (`static/settings.js`)
 * Owns Enclave Key Store display/refresh, Comms History log, and Project Info modals.
 */
(function (global) {
  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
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
                  <td class="px-3 py-1.5 mono lg-muted whitespace-nowrap">${esc(r.time)}</td>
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

    global.addEventListener("lg:keys-updated", (e) => renderSettingsKeys(e.detail));
    renderSettingsKeys(Shell.state.keys);

    global.addEventListener("lg:comms-updated", (e) => renderCommsHistory(e.detail));
    renderCommsHistory(Shell.state.commsLog);

    document.getElementById("refreshKeysBtn").addEventListener("click", () => Shell.loadKeysFromStore());
    document.getElementById("clearCommsBtn")?.addEventListener("click", () => {
      Shell.state.commsLog = [];
      renderCommsHistory([]);
    });

    const infoModal = document.getElementById("infoModal");
    const openInfo = (title, html) => {
      document.getElementById("infoModalTitle").textContent = title;
      document.getElementById("infoModalBody").innerHTML = html;
      infoModal.classList.remove("hidden");
    };
    document.getElementById("openAboutBtn").addEventListener("click", () =>
      openInfo(
        "About LGateway",
        "<p>LGateway is a key-native web interface for browsing scopes, viewing Lenses, and submitting R⬢ records to the Iroh-backed Lattice DAG.</p>"
      )
    );
    document.getElementById("openVeronicaBtn").addEventListener("click", () =>
      openInfo(
        "A note from Veronica",
        "<p>Welcome to the mesh! Remember: keys are identity, scopes are truth, and if something breaks in consensus, check your quorum lights before panicking.</p>"
      )
    );
    document.getElementById("closeInfoModalBtn").addEventListener("click", () => infoModal.classList.add("hidden"));
    document.getElementById("okInfoModalBtn").addEventListener("click", () => infoModal.classList.add("hidden"));
  }

  global.LGateway = global.LGateway || {};
  global.LGateway.Settings = { renderSettingsKeys, renderCommsHistory };

  document.addEventListener("DOMContentLoaded", initSettings);
})(window);
