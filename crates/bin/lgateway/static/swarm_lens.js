/**
 * LGateway Swarm Control (`static/swarm_lens.js`)
 * Inspects any swarm scope, checks scope existence & active-key append access,
 * lists/approves fleet nodes, and mints PQ-encrypted R⬢ invites.
 */
(function (global) {
  const swarmState = {
    scope: "swarm",
    scopeExists: false,
    canAppend: false,
    statusMessage: "",
    nodes: [],
    records: [],
    initialized: false,
  };

  function fmtBytes(b) {
    const n = Number(b || 0);
    if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(2)} GiB`;
    if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} MiB`;
    if (n >= 1024) return `${(n / 1024).toFixed(1)} KiB`;
    return `${n} B`;
  }

  function esc(s) {
    return String(s ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function activeKeyInfo() {
    const Shell = global.LGateway?.Shell;
    const keys = Shell?.state?.keys || [];
    const pubkey = Shell?.state?.activeAuthorKey || Shell?.state?.browsingKey || keys[0]?.pubkey || "";
    const found = keys.find((k) => k.pubkey === pubkey);
    return {
      pubkey,
      sigil: found?.sigil || "",
    };
  }

  function computeCanAppendRecordData(items, keyInfo) {
    const groups = new Set();
    let latestPolicy = null;
    for (const item of items) {
      const rt = item.intent?.rt || "";
      const val = item.data?.value?.Json || item.data?.value || item.data || {};
      if (rt === "lattice:genesis") {
        const gk = val.genesis_key;
        if (gk && gk === keyInfo.pubkey) groups.add("world_line_zero");
      } else if (rt === "scope:genesis") {
        const aSigil = item.intent?.author_sigil || item.intent?.author || "";
        if (keyInfo.sigil && aSigil === keyInfo.sigil) groups.add("creator");
      } else if (rt === "key:grant") {
        const ks = Array.isArray(val.keys) ? val.keys : [];
        if (ks.includes(keyInfo.pubkey) || (keyInfo.sigil && ks.includes(keyInfo.sigil))) {
          for (const g of val.groups || []) groups.add(g);
        }
      } else if (rt === "key:revoke") {
        const ks = Array.isArray(val.keys) ? val.keys : [];
        if (ks.includes(keyInfo.pubkey) || (keyInfo.sigil && ks.includes(keyInfo.sigil))) {
          for (const g of val.groups || []) groups.delete(g);
        }
      } else if (rt === "policy:set") {
        latestPolicy = val;
      }
    }
    if (!latestPolicy || !Array.isArray(latestPolicy.rules)) {
      return { canAppend: false, groups: [...groups], reason: "No active policy:set on scope" };
    }
    for (const rule of latestPolicy.rules) {
      const rts = Array.isArray(rule.rt) ? rule.rt : [];
      const matchesRt = rts.some((pat) => pat === "record:data" || pat === "record:*" || pat === "*");
      if (!matchesRt) continue;
      const app = Array.isArray(rule.append) ? rule.append : [];
      if (app.includes("*") || app.some((g) => groups.has(g))) {
        return { canAppend: true, groups: [...groups], reason: "" };
      }
    }
    return {
      canAppend: false,
      groups: [...groups],
      reason: `Key ${keyInfo.sigil || "(none)"} is not in a group allowed to append record:data`,
    };
  }

  function renderScopeStatus() {
    const el = document.getElementById("swarmScopeStatus");
    const submitBtn = document.getElementById("swarmInviteSubmitBtn");
    if (submitBtn) {
      submitBtn.disabled = !swarmState.scopeExists || !swarmState.canAppend;
      submitBtn.style.opacity = submitBtn.disabled ? "0.5" : "1";
      submitBtn.style.cursor = submitBtn.disabled ? "not-allowed" : "pointer";
    }
    if (!el) return;
    const scLabel = swarmState.scope || "-root-";
    if (!swarmState.scopeExists) {
      el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-warn)">
        <span style="color:var(--lg-warn)" class="font-semibold">Scope not found: <span class="mono">${esc(scLabel)}</span></span>
        <span class="lg-muted">${esc(swarmState.statusMessage || "Create this scope via scope:request first.")}</span>
      </div>`;
      return;
    }
    if (!swarmState.canAppend) {
      el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-warn)">
        <span style="color:var(--lg-warn)" class="font-semibold">Scope <span class="mono">${esc(scLabel)}</span> is read-only for active key</span>
        <span class="lg-muted">${esc(swarmState.statusMessage)}</span>
      </div>`;
      return;
    }
    el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-accent)">
      <span class="lg-accent-text font-semibold">✓ Scope <span class="mono">${esc(scLabel)}</span> ready · Append allowed</span>
      <span class="lg-muted mono">${esc(swarmState.statusMessage)}</span>
    </div>`;
  }

  function renderSwarmSummary(container) {
    if (!container) return;
    const totalNodes = swarmState.nodes.length;
    const approvedNodes = swarmState.nodes.filter((n) => n.approved).length;
    const totalQuota = swarmState.nodes.reduce((acc, n) => acc + Number(n.status?.shared_quota_bytes || 0), 0);
    const totalUsed = swarmState.nodes.reduce((acc, n) => acc + Number(n.status?.used_bytes || 0), 0);
    const encCount = swarmState.records.filter((r) => r.encrypted).length;

    container.innerHTML = `
      <div class="grid grid-cols-1 sm:grid-cols-4 gap-3">
        <div class="lg-surface-alt p-3 space-y-1">
          <div class="text-[11px] lg-muted">Swarm Nodes (Approved)</div>
          <div class="text-sm font-semibold mono lg-accent-text">${approvedNodes} / ${totalNodes}</div>
        </div>
        <div class="lg-surface-alt p-3 space-y-1">
          <div class="text-[11px] lg-muted">Shared Pool Quota</div>
          <div class="text-sm font-semibold mono">${fmtBytes(totalQuota)}</div>
        </div>
        <div class="lg-surface-alt p-3 space-y-1">
          <div class="text-[11px] lg-muted">Pool Used</div>
          <div class="text-sm font-semibold mono">${fmtBytes(totalUsed)}</div>
        </div>
        <div class="lg-surface-alt p-3 space-y-1">
          <div class="text-[11px] lg-muted">Swarm Records</div>
          <div class="text-sm font-semibold mono">${swarmState.records.length} (${encCount} encrypted)</div>
        </div>
      </div>
    `;
  }

  function renderNodesList(container) {
    if (!container) return;
    if (!swarmState.nodes.length) {
      container.innerHTML = '<div class="lg-surface-alt p-4 text-xs lg-muted">No swarm nodes discovered yet. Start <span class="mono">usher-iroh</span> and click <strong>Inspect Scope</strong>.</div>';
      return;
    }
    container.innerHTML = swarmState.nodes
      .map((entry) => {
        const st = entry.status || {};
        const mediumLabel = st.diskless ? "RAM (Diskless)" : "Disk";
        const allocLabel =
          st.allocation?.mode === "fixed_bytes"
            ? fmtBytes(st.allocation.bytes)
            : `${Number(st.allocation?.percent ?? 0).toFixed(0)}%`;
        const badge = entry.approved
          ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">In Fold</span>'
          : '<span class="lg-pill" style="border-color:var(--lg-warn);color:var(--lg-warn)">Pending Approval</span>';
        const approveBtn = entry.approved
          ? ""
          : `<button type="button" data-approve-node="${esc(st.node_id)}" class="lg-btn lg-btn-primary px-2.5 py-1 text-[11px]">Approve &amp; Add</button>`;

        return `
          <div class="lg-surface-alt p-3 flex flex-wrap items-center justify-between gap-3 text-xs">
            <div class="space-y-0.5 min-w-0">
              <div class="flex items-center gap-2 mono">
                <span class="font-semibold lg-accent-text">${esc(st.sigil || "node")}</span>
                <span class="lg-pill">${esc(st.role || "node")}</span>
                ${badge}
              </div>
              <div class="text-[11px] lg-muted mono truncate">${esc(st.node_id || "")}</div>
            </div>
            <div class="flex flex-wrap items-center gap-3 mono text-[11px]">
              <span>${mediumLabel} · ${allocLabel}</span>
              <span>${fmtBytes(st.used_bytes)} / ${fmtBytes(st.shared_quota_bytes)}</span>
              ${approveBtn}
            </div>
          </div>
        `;
      })
      .join("");

    container.querySelectorAll("[data-approve-node]").forEach((btn) => {
      btn.addEventListener("click", () => approveNode(btn.dataset.approveNode));
    });
  }

  function renderRecordsList(container) {
    if (!container) return;
    if (!swarmState.scopeExists) {
      container.innerHTML = '<div class="lg-surface-alt p-4 text-xs lg-muted">Scope does not exist on this usher.</div>';
      return;
    }
    if (!swarmState.records.length) {
      container.innerHTML = '<div class="lg-surface-alt p-4 text-xs lg-muted">No <span class="mono">record:data</span> entries in this scope yet.</div>';
      return;
    }
    container.innerHTML = swarmState.records
      .map((rec, idx) => {
        const badge = rec.encrypted
          ? rec.decrypted
            ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">Encrypted · Unlocked</span>'
            : '<span class="lg-pill" style="border-color:var(--lg-warn);color:var(--lg-warn)">One-Time Encrypted</span>'
          : rec.isClaim
            ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">Join Claim</span>'
            : '<span class="lg-pill">Plaintext</span>';
        return `
          <div class="lg-surface-alt p-3 space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div class="flex items-center gap-2 mono">
                <span class="font-semibold lg-accent-text">#${idx + 1} ${esc(rec.rt)}</span>
                <span class="lg-muted">${esc(rec.author)}</span>
              </div>
              ${badge}
            </div>
            <pre class="text-[11px] mono overflow-x-auto p-2 rounded" style="background:var(--lg-bg)">${esc(JSON.stringify(rec.payload ?? {}, null, 2))}</pre>
          </div>
        `;
      })
      .join("");
  }

  async function refreshNodes() {
    const Shell = global.LGateway.Shell;
    const keyInfo = activeKeyInfo();
    try {
      const res = await Shell.apiPost("/scope/swarm", {
        scope: "swarm",
        identifiers: [],
        include_data: true,
        as_key: keyInfo.sigil || keyInfo.pubkey || null,
      });
      const items = res.rhex || res.payload || [];
      const nodeMap = new Map();
      for (const r of items) {
        if (r.intent?.rt === "usher:assign") {
          const j = r.data_view?.json || r.data?.value?.Json || r.data?.value || {};
          const role = j.role || "usher";
          const assignedKeys = Array.isArray(j.keys) && j.keys.length
            ? j.keys
            : [r.intent?.usher_sigil || r.intent?.usher || r.intent?.author_sigil || "node"];
          for (const k of assignedKeys) {
            const id = typeof k === "string" ? k : (k?.sigil || k?.key || "node");
            nodeMap.set(id, {
              approved: true,
              status: {
                node_id: id,
                sigil: id.startsWith("💠") ? id : (r.intent?.usher_sigil || r.intent?.author_sigil || id),
                role,
                diskless: false,
                allocation: { percent: 0 },
                used_bytes: 0,
                shared_quota_bytes: 0,
              },
            });
          }
        } else if (r.intent?.rt === "usher:dismiss") {
          const j = r.data_view?.json || r.data?.value?.Json || r.data?.value || {};
          const dismissed = Array.isArray(j.keys) ? j.keys : [];
          for (const k of dismissed) {
            const id = typeof k === "string" ? k : (k?.sigil || k?.key || "");
            if (id) nodeMap.delete(id);
          }
        }
      }
      swarmState.nodes = Array.from(nodeMap.values());
      renderSwarmSummary(document.getElementById("swarmSummaryCards"));
      renderNodesList(document.getElementById("swarmNodesList"));
    } catch (err) {
      Shell.showToast(`Swarm scope read failed: ${err.message}`, "info");
    }
  }

  async function approveNode(nodeId) {
    const Shell = global.LGateway.Shell;
    Shell.showToast(`Approve ${nodeId} by appending key:grant / usher:assign to the swarm scope via Append`, "info");
  }

  async function inspectBootstrapScope() {
    const Shell = global.LGateway.Shell;
    const raw = (document.getElementById("swarmScopeInput")?.value || "swarm").trim().toLowerCase();
    swarmState.scope = raw === "-root-" ? "" : raw;
    const keyInfo = activeKeyInfo();

    try {
      const slug = encodeURIComponent(swarmState.scope || "-root-");
      const res = await Shell.apiPost(`/scope/${slug}`, {
        scope: swarmState.scope,
        identifiers: [],
        include_data: true,
        as_key: keyInfo.pubkey || null,
      });
      const allItems = res.rhex || res.payload || [];
      if (res.status && res.status !== 0 && !allItems.length) {
        swarmState.scopeExists = false;
        swarmState.canAppend = false;
        swarmState.statusMessage = res.response || "Scope not found or query rejected";
        swarmState.records = [];
      } else {
        swarmState.scopeExists = true;
        const perm = computeCanAppendRecordData(allItems, keyInfo);
        swarmState.canAppend = perm.canAppend;
        swarmState.statusMessage = perm.canAppend
          ? `${keyInfo.sigil || "key"} (${perm.groups.join(", ") || "policy"})`
          : perm.reason;

        const items = allItems.filter((r) => r.intent?.rt === "record:data");
        const records = [];
        for (const r of items) {
          const j = r.data_view?.json || r.data?.value?.Json || r.data?.value;
          const enc = Boolean(j?.mode === "encrypted" || j?.kind === "encrypted" || j?.envelope);
          let dec = null;
          if (enc && j?.envelope) {
            try {
              const d = await Shell.apiPost("/record/decrypt", { scope: swarmState.scope, envelope: j.envelope });
              dec = d.payload;
            } catch (_) {}
          } else if (j?.payload) {
            dec = j.payload;
          }
          const isClaim = r.intent?.schema === "lattice://schema.swarm.join_claim/@0" || dec?.kind === "swarm:join_claim";
          records.push({
            rt: r.intent?.rt || "record:data",
            author: r.intent?.author_sigil || r.intent?.author || "",
            encrypted: enc,
            decrypted: Boolean(dec),
            isClaim,
            payload: dec || j || null,
          });
        }
        swarmState.records = records;
      }
    } catch (err) {
      swarmState.scopeExists = false;
      swarmState.canAppend = false;
      swarmState.statusMessage = err?.message || "Scope unavailable on usher";
      swarmState.records = [];
    }
    renderScopeStatus();
    renderSwarmSummary(document.getElementById("swarmSummaryCards"));
    renderRecordsList(document.getElementById("swarmRecordsList"));
  }

  async function refreshAll() {
    await Promise.all([refreshNodes(), inspectBootstrapScope()]);
  }

  async function mintInvite(e) {
    e.preventDefault();
    if (!swarmState.scopeExists || !swarmState.canAppend) {
      global.LGateway.Shell.showToast(swarmState.statusMessage || "Scope not ready for append", "error");
      return;
    }
    const Shell = global.LGateway.Shell;
    const raw = (document.getElementById("swarmScopeInput")?.value || "swarm").trim().toLowerCase();
    const scope = raw === "-root-" ? "" : raw;
    const alias = (document.getElementById("swarmInviteAliasInput")?.value || "").trim() || null;
    const ttl = Math.max(30, Number(document.getElementById("swarmInviteTtlInput")?.value || 600));
    const role = (document.getElementById("swarmRoleInput")?.value || "usher").trim();
    const linkedRaw = (document.getElementById("swarmLinkedScopesInput")?.value || "").trim();
    const linked_scopes = linkedRaw ? linkedRaw.split(",").map((s) => s.trim().toLowerCase()).filter(Boolean) : [];

    try {
      const enc = await Shell.apiPost("/record/encrypt", {
        scope,
        author: activeKeyInfo().sigil || activeKeyInfo().pubkey || null,
        payload: { kind: "swarm:invite", ttl, role, linked_scopes, alias },
      });
      const res = await Shell.apiPost("/append", {
        input: {
          prev: "",
          scope,
          author: activeKeyInfo().sigil || activeKeyInfo().pubkey || "",
          usher: Shell.state.activeUsherKey || activeKeyInfo().pubkey || "",
          schema: "lattice://schema.record.data/@0",
          rt: "record:data",
          data_hash: "",
        },
        data_json: enc.record_data,
      });
      Shell.showToast(res.status === 0 ? "Invite record appended to scope" : "Invite append submitted", "success");
      return;
      const box = document.getElementById("swarmInviteResult");
      if (box) {
        box.innerHTML = `
          <div><span class="lg-muted">URI:</span> <span class="lg-accent-text break-all">${esc(res.uri)}</span></div>
          <div><span class="lg-muted">Usher:</span> <span class="break-all">${esc(res.usher)}</span></div>
          <div><span class="lg-muted">Key:</span> <span class="break-all">${esc(res.key)}</span></div>
          <div class="pt-1 border-t border-white/10 flex items-center justify-between gap-2">
            <span class="lg-muted">Join command:</span>
            <button id="swarmCopyCmdBtn" type="button" class="lg-btn lg-btn-secondary px-2 py-0.5 text-[10px]">Copy</button>
          </div>
          <div class="p-2 rounded break-all" style="background:var(--lg-bg)">${esc(res.command)}</div>
        `;
        box.classList.remove("hidden");
        document.getElementById("swarmCopyCmdBtn")?.addEventListener("click", async () => {
          try {
            await navigator.clipboard.writeText(res.command);
            Shell.showToast("Copied join command", "success");
          } catch (_) {}
        });
      }
      Shell.showToast(`Minted invite on ${scope || "-root-"}`, "success");
      await inspectBootstrapScope();
    } catch (err) {
      Shell.showToast(`Invite failed: ${err.message}`, "error");
    }
  }

  function initSwarmLens() {
    if (swarmState.initialized) return;
    swarmState.initialized = true;
    document.getElementById("swarmInspectBtn")?.addEventListener("click", refreshAll);
    document.getElementById("swarmScopeInput")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        refreshAll();
      }
    });
    document.getElementById("swarmScopeInput")?.addEventListener("change", inspectBootstrapScope);
    document.getElementById("swarmOpenInBrowserBtn")?.addEventListener("click", () => {
      const raw = (document.getElementById("swarmScopeInput")?.value || "swarm").trim().toLowerCase();
      global.__lgNavHandler?.({ action: "scope", scope: raw === "-root-" ? "" : raw });
    });
    document.getElementById("swarmInviteForm")?.addEventListener("submit", mintInvite);
    document.getElementById("swarmToggleLensJsonBtn")?.addEventListener("click", () => {
      const el = document.getElementById("swarmLensPresetMount");
      if (!el) return;
      el.innerHTML = `<div class="text-xs lg-muted">Swarm controls work on any scope you have append access to (<span class="mono">lattice://&lt;sigil&gt;:&lt;scope&gt;/@alias</span>).</div>`;
      el.classList.toggle("hidden");
    });
    global.addEventListener("lg:browsing-key-changed", inspectBootstrapScope);
    refreshAll();
  }

  global.LGateway = global.LGateway || {};
  global.LGateway.SwarmLens = {
    init: initSwarmLens,
    refresh: refreshAll,
    refreshAll,
  };
  document.addEventListener("DOMContentLoaded", initSwarmLens);
})(window);
