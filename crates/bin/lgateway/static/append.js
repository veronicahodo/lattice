/**
 * LGateway Append R⬢ (`static/append.js`)
 * Owns template loading, form submission, 5-stage consensus lights, and recent record/schema history.
 */
(function (global) {
  const UI = global.LGatewayUI;
  let recentPairs = [];
  const templateCache = new Map();

  function loadRecentPairs() {
    try {
      const raw = JSON.parse(localStorage.getItem("lg_append_history") || "[]");
      if (Array.isArray(raw)) recentPairs = raw.slice(0, 12);
    } catch (_) {}
  }

  function recordPair({ scope, rt, schema }) {
    const cleanRt = (rt || "").trim();
    if (!cleanRt) return;
    const cleanSchema = (schema || "").trim();
    const cleanScope = (scope || "").trim();
    recentPairs = [
      { scope: cleanScope, rt: cleanRt, schema: cleanSchema },
      ...recentPairs.filter((p) => !(p.rt === cleanRt && p.schema === cleanSchema && p.scope === cleanScope)),
    ].slice(0, 12);
    try { localStorage.setItem("lg_append_history", JSON.stringify(recentPairs)); } catch (_) {}
  }

  function renderAppendHistoryMenu() {
    const menu = document.getElementById("appendHistoryMenu");
    if (!menu) return;
    if (!recentPairs.length) {
      menu.innerHTML = '<div class="p-2 lg-muted">No recent record/schema pairs yet.</div>';
      return;
    }
    menu.innerHTML =
      '<div class="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider lg-muted">Recent Record / Schema Pairs</div>' +
      recentPairs
        .map(
          (p, i) => `
        <button type="button" data-append-hist="${i}"
          class="w-full text-left px-2.5 py-1.5 rounded-lg hover:bg-white/5 cursor-pointer space-y-0.5">
          <div class="flex items-center justify-between gap-2 mono text-xs">
            <span class="lg-accent-text font-semibold truncate">${p.rt}</span>
            <span class="lg-muted text-[10px] truncate">${p.schema || "default-schema"}</span>
          </div>
          ${p.scope ? `<div class="text-[10px] lg-muted mono truncate">lattice://${p.scope}</div>` : ""}
        </button>`
        )
        .join("");

    menu.querySelectorAll("[data-append-hist]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const pair = recentPairs[Number(btn.dataset.appendHist)];
        menu.classList.add("hidden");
        if (pair) prefill(pair);
      });
    });
  }

  function setStageLights(activeStage, stage3Pending = false) {
    document.querySelectorAll("#stageLightsList .lg-light").forEach((dot) => {
      const s = Number(dot.dataset.stage);
      dot.className = "lg-light cursor-help";
      if (s < activeStage) dot.classList.add("lg-light-green");
      else if (s === activeStage) dot.classList.add(s === 3 && stage3Pending ? "lg-light-yellow" : "lg-light-green");
    });
  }

  async function loadCurrentTemplate() {
    const Shell = global.LGateway.Shell;
    const scope = document.getElementById("appendScope").value.trim();
    const record_type = document.getElementById("appendRt").value.trim();
    const cacheKey = `${record_type}::v0`;
    try {
      let data = templateCache.get(cacheKey);
      if (!data) {
        data = await Shell.apiPost("/template", { scope, record_type, version: 0 });
        templateCache.set(cacheKey, data);
      }
      UI.renderFields(document.getElementById("tplFieldsContainer"), data.fields || [], { keys: Shell.state.keys });
      Shell.showToast(`Loaded template for ${record_type}`, "success");
    } catch (err) {
      Shell.showToast(`Template load failed: ${err.message}`, "info");
    }
  }

  function prefill({ scope, rt, schema } = {}) {
    if (scope !== undefined) document.getElementById("appendScope").value = scope;
    if (rt) document.getElementById("appendRt").value = rt;
    if (schema !== undefined) document.getElementById("appendSchema").value = schema;
    global.LGateway?.Shell?.syncAppendAddressBar?.();
    loadCurrentTemplate();
  }

  function initAppend() {
    const Shell = global.LGateway.Shell;
    loadRecentPairs();
    loadCurrentTemplate();

    const histBtn = document.getElementById("appendHistoryBtn");
    const histMenu = document.getElementById("appendHistoryMenu");
    histBtn?.addEventListener("click", (e) => {
      e.stopPropagation();
      renderAppendHistoryMenu();
      histMenu?.classList.toggle("hidden");
    });
    document.addEventListener("click", (e) => {
      if (histMenu && !histMenu.contains(e.target) && e.target !== histBtn) histMenu.classList.add("hidden");
    });

    document.getElementById("loadRtTemplateBtn").addEventListener("click", loadCurrentTemplate);
    document.getElementById("appendScope")?.addEventListener("input", () => Shell.syncAppendAddressBar?.());
    document.getElementById("appendRt")?.addEventListener("input", () => Shell.syncAppendAddressBar?.());
    document.getElementById("appendSchema")?.addEventListener("input", () => Shell.syncAppendAddressBar?.());
    document.getElementById("appendRt")?.addEventListener("change", loadCurrentTemplate);
    document.getElementById("togglePipelineDetailsBtn").addEventListener("click", () => {
      document.getElementById("pipelineDetailsBox").classList.toggle("hidden");
    });
    document.getElementById("resetLightsBtn").addEventListener("click", () => {
      setStageLights(-1);
      document.getElementById("appendResponseBox").textContent = "Ready.";
    });

    document.getElementById("appendForm").addEventListener("submit", async (e) => {
      e.preventDefault();
      const token = document.getElementById("appendToken").value.trim() || null;
      const scope = document.getElementById("appendScope").value.trim();
      const schema = document.getElementById("appendSchema").value.trim();
      const rt = document.getElementById("appendRt").value.trim();
      const tplBox = document.getElementById("tplFieldsContainer");
      const respBox = document.getElementById("appendResponseBox");
      try {
        if (UI.uploadPendingFiles) {
          await UI.uploadPendingFiles(tplBox, {
            scope,
            rt,
            asKey: Shell.state.activeAuthorKey || Shell.state.browsingKey || "",
            onProgress: (msg) => {
              if (respBox) respBox.textContent = msg;
              Shell.showToast(msg, "info");
            },
          });
        }
      } catch (err) {
        if (respBox) respBox.textContent = `Blob upload failed: ${err.message}`;
        Shell.showToast(`Blob upload failed: ${err.message}`, "error");
        return;
      }
      const data_json = UI.collectValues(tplBox);
      const input = {
        prev: "",
        scope,
        author: Shell.state.activeAuthorKey,
        usher: Shell.state.activeUsherKey,
        schema,
        rt,
        data_hash: "",
      };
      try {
        const res = await Shell.apiPost("/append", { input, request_type: 0, token, data_json });
        recordPair({ scope, rt, schema });
        setStageLights(res.action, res.action === 3 && res.status !== 0);
        document.getElementById("appendResponseBox").textContent = JSON.stringify(res);
      } catch (err) {
        Shell.showToast(`Append failed: ${err.message}`, "error");
      }
    });
  }

  global.LGateway = global.LGateway || {};
  global.LGateway.Append = {
    loadCurrentTemplate,
    prefill,
    setStageLights,
  };

  document.addEventListener("DOMContentLoaded", initAppend);
})(window);
