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
    canClaimSwarm: false,
    hasSwarmInit: false,
    statusMessage: "",
    nodes: [],
    records: [],
    selectedNodeId: null,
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
    const pubkey = Shell?.state?.browsingKey || Shell?.state?.activeAuthorKey || keys[0]?.pubkey || "";
    const found = keys.find((k) => k.pubkey === pubkey) || keys[0];
    return {
      pubkey: found?.pubkey || pubkey,
      sigil: found?.sigil || "",
    };
  }

  function extractWebFields(item) {
    const out = {};
    if (item?.data_view?.json && typeof item.data_view.json === "object") {
      Object.assign(out, item.data_view.json);
    } else if (item?.data?.value?.Json && typeof item.data.value.Json === "object") {
      Object.assign(out, item.data.value.Json);
    }
    const walk = (nodes) => {
      if (!Array.isArray(nodes)) return;
      for (const n of nodes) {
        if (!n || typeof n !== "object") continue;
        const fv = n.default_value !== undefined ? n.default_value : n.value;
        if (n.bind && fv !== undefined) out[n.bind] = fv;
        if (n.name && fv !== undefined && out[n.name] === undefined) out[n.name] = fv;
        if (Array.isArray(n.entries)) walk(n.entries);
      }
    };
    walk(item?.display);
    return out;
  }

  function computeCanAppendRecordData(items, keyInfo) {
    const groups = new Set();
    let latestPolicy = null;
    const norm = (s) => String(s || "").trim().toLowerCase();
    const myPub = norm(keyInfo.pubkey);
    const mySig = norm(keyInfo.sigil);
    const matchesKey = (ks) =>
      ks.some((k) => {
        const nk = norm(typeof k === "string" ? k : (k?.sigil || k?.key || ""));
        return (myPub && nk === myPub) || (mySig && nk === mySig);
      });

    for (const item of items) {
      const rt = item.intent?.rt || "";
      const val = extractWebFields(item);
      if (rt === "lattice:genesis") {
        const gk = norm(val.genesis_key);
        if (gk && (gk === myPub || gk === mySig)) groups.add("world_line_zero");
      } else if (rt === "scope:genesis") {
        const aSigil = norm(item.intent?.author_sigil || item.intent?.author || "");
        if (mySig && aSigil === mySig) groups.add("creator");
      } else if (rt === "key:grant") {
        const ks = Array.isArray(val.keys) ? val.keys : [];
        if (matchesKey(ks)) {
          for (const g of val.groups || []) groups.add(g);
        }
      } else if (rt === "key:revoke") {
        const ks = Array.isArray(val.keys) ? val.keys : [];
        if (matchesKey(ks)) {
          for (const g of val.groups || []) groups.delete(g);
        }
      } else if (rt === "policy:set") {
        latestPolicy = val;
      }
    }
    if (!latestPolicy || !Array.isArray(latestPolicy.rules)) {
      return { canAppend: false, canClaimSwarm: false, groups: [...groups], reason: "No active policy:set on scope" };
    }
    const matchesPattern = (pat, targetRt) => {
      if (pat === "*" || pat === targetRt) return true;
      if (typeof pat === "string" && pat.endsWith(":*")) {
        return targetRt.startsWith(pat.slice(0, -1));
      }
      return false;
    };
    const allowsRt = (targetRt) => {
      for (const rule of latestPolicy.rules) {
        const rts = Array.isArray(rule.rt) ? rule.rt : (rule.rt ? [rule.rt] : []);
        if (!rts.some((pat) => matchesPattern(pat, targetRt))) continue;
        const app = Array.isArray(rule.append) ? rule.append : (rule.append ? [rule.append] : []);
        if (app.includes("*") || app.some((g) => groups.has(g))) return true;
      }
      return false;
    };
    const canAppend = allowsRt("record:data");
    const canClaimSwarm = allowsRt("swarm:init");
    return {
      canAppend,
      canClaimSwarm,
      groups: [...groups],
      reason: canAppend ? "" : `Key ${keyInfo.sigil || "(none)"} is not in a group allowed to append record:data`,
    };
  }

  function renderScopeStatus() {
    const el = document.getElementById("swarmScopeStatus");
    const submitBtn = document.getElementById("swarmInviteSubmitBtn");
    if (submitBtn) {
      submitBtn.disabled = !swarmState.scopeExists || !swarmState.canAppend || (!swarmState.hasSwarmInit && !swarmState.canClaimSwarm);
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
    if (!swarmState.hasSwarmInit && !swarmState.canClaimSwarm) {
      el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-warn)">
        <span style="color:var(--lg-warn)" class="font-semibold">Scope <span class="mono">${esc(scLabel)}</span> cannot be claimed as a swarm</span>
        <span class="lg-muted">Update <span class="mono">policy:set</span> on this scope to allow <span class="mono">swarm:init</span> or <span class="mono">swarm:*</span> for <span class="mono">${esc(swarmState.statusMessage || "your active key")}</span>.</span>
      </div>`;
      return;
    }
    if (!swarmState.hasSwarmInit && swarmState.canClaimSwarm) {
      el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-accent)">
        <span class="lg-accent-text font-semibold">Scope <span class="mono">${esc(scLabel)}</span> is unclaimed · Ready to initialize</span>
        <div class="flex items-center gap-2">
          <span class="lg-muted mono">${esc(swarmState.statusMessage)}</span>
          <button id="swarmClaimBtn" type="button" class="lg-btn lg-btn-primary px-2.5 py-1 text-[11px]" title="Drop a swarm:init record to claim this scope as a swarm">Claim Swarm</button>
        </div>
      </div>`;
      document.getElementById("swarmClaimBtn")?.addEventListener("click", claimSwarm);
      return;
    }
    if (!swarmState.canAppend) {
      el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-warn)">
        <span style="color:var(--lg-warn)" class="font-semibold">Swarm <span class="mono">${esc(scLabel)}</span> is read-only for active key</span>
        <span class="lg-muted">${esc(swarmState.statusMessage)} · Switch to an authorized key or update <span class="mono">policy:set</span>.</span>
      </div>`;
      return;
    }
    el.innerHTML = `<div class="lg-surface-alt px-3 py-2 rounded flex flex-wrap items-center justify-between gap-2" style="border:1px solid var(--lg-accent)">
      <span class="lg-accent-text font-semibold">✓ Swarm <span class="mono">${esc(scLabel)}</span> active · Invites &amp; management enabled</span>
      <span class="lg-muted mono">${esc(swarmState.statusMessage)}</span>
    </div>`;
  }

  function renderSwarmSummary(container) {
    if (!container) return;
    const totalNodes = swarmState.nodes.length;
    const onlineNodes = swarmState.nodes.filter((n) => n.status?.probeState === "online").length;
    const pendingNodes = swarmState.nodes.filter((n) => n.status?.probeState === "pending").length;
    const totalQuota = swarmState.nodes.reduce((acc, n) => acc + Number(n.status?.shared_quota_bytes || 0), 0);
    const totalUsed = swarmState.nodes.reduce((acc, n) => acc + Number(n.status?.used_bytes || 0), 0);
    const totalAvail = Math.max(0, totalQuota - totalUsed);
    const poolPct = totalQuota > 0 ? Math.min(100, Math.round((totalUsed / totalQuota) * 100)) : 0;

    container.innerHTML = `
      <div class="grid grid-cols-1 sm:grid-cols-4 gap-3 items-stretch">
        <div class="lg-surface-alt p-3.5 space-y-1 flex flex-col justify-center">
          <div class="text-[11px] lg-muted">Swarm Nodes (${pendingNodes > 0 ? `${pendingNodes} waiting` : "Live / Pool"})</div>
          <div class="text-lg font-semibold mono lg-accent-text">${onlineNodes} / ${totalNodes}</div>
        </div>
        <div class="lg-surface-alt p-3.5 space-y-2 sm:col-span-3 flex flex-col justify-center">
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs mono">
            <span class="font-semibold">Shared Swarm Pool</span>
            <span class="lg-muted">${fmtBytes(totalUsed)} used · ${fmtBytes(totalAvail)} free · ${fmtBytes(totalQuota)} total (${poolPct}%)</span>
          </div>
          <div class="h-3 w-full lg-progress-track">
            <div class="lg-progress-fill" style="width:${poolPct}%"></div>
          </div>
        </div>
      </div>
    `;
  }

  function renderNodesList(container) {
    if (!container) return;
    if (!swarmState.nodes.length) {
      container.innerHTML = '<div class="lg-surface-alt p-4 text-xs lg-muted">No swarm nodes discovered yet. Start <span class="mono">usher-iroh</span> or click <strong>Claim Swarm</strong> above.</div>';
      return;
    }
    const defaultUsher = global.LGateway?.Shell?.state?.activeUsherKey || global.LGateway?.Shell?.state?.defaultUsher || "";
    container.innerHTML = swarmState.nodes
      .map((entry) => {
        const st = entry.status || {};
        const isSelf = Boolean(defaultUsher && st.node_id === defaultUsher);
        const isSelected = Boolean(st.node_id && swarmState.selectedNodeId === st.node_id);
        const mediumLabel = st.diskless ? "RAM (Diskless)" : "Disk";
        const allocLabel =
          st.allocation?.mode === "fixed_bytes"
            ? fmtBytes(st.allocation.bytes)
            : `${Number(st.allocation?.percent ?? 0).toFixed(0)}%`;
        const badge = entry.approved
          ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">In Fold</span>'
          : '<span class="lg-pill" style="border-color:var(--lg-warn);color:var(--lg-warn)">Pending Approval</span>';
        const probeBadge =
          st.probeState === "pending"
            ? '<span class="lg-pill animate-pulse" style="border-color:var(--lg-warn);color:var(--lg-warn)">Waiting for response…</span>'
            : st.probeState === "online"
              ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">Online</span>'
              : st.probeState === "offline"
                ? '<span class="lg-pill" style="border-color:#ef4444;color:#ef4444">Offline</span>'
                : "";
        const approveBtn = entry.approved
          ? ""
          : `<button type="button" data-approve-node="${esc(st.node_id)}" class="lg-btn lg-btn-primary px-2.5 py-1 text-[11px]">Approve &amp; Add</button>`;

        const usedBytes = Number(st.used_bytes || 0);
        const quotaBytes = Number(st.shared_quota_bytes || 0);
        const availBytes = Math.max(0, quotaBytes - usedBytes);
        const usedPct = quotaBytes > 0 ? Math.min(100, Math.round((usedBytes / quotaBytes) * 100)) : 0;

        return `
          <div data-select-node="${esc(st.node_id)}" class="lg-surface-alt p-3 space-y-2.5 text-xs cursor-pointer transition-colors hover:bg-white/5" ${isSelected ? 'style="border:1px solid var(--lg-accent)"' : ""}>
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div class="space-y-0.5 min-w-0">
                <div class="flex flex-wrap items-center gap-2 mono">
                  <span class="font-semibold lg-accent-text">${esc(st.sigil || "node")}</span>
                  <span class="lg-pill">${esc(st.role || "node")}</span>
                  ${isSelf ? '<span class="lg-pill">Seed / Local</span>' : ""}
                  ${badge}
                  ${probeBadge}
                </div>
                <div class="text-[11px] lg-muted mono truncate">${esc(st.node_id || "")}</div>
                ${Array.isArray(st.scopes) && st.scopes.length
                  ? `<div class="flex flex-wrap gap-1 pt-1">${st.scopes
                      .map((s) => `<span class="lg-pill text-[10px] mono">${esc(s.scope || "-root-")} (${esc(s.role)})</span>`)
                      .join("")}</div>`
                  : ""}
              </div>
              <div class="flex flex-wrap items-center gap-4 mono text-[11px]">
                <span>${mediumLabel} · ${allocLabel}</span>
                <div class="w-40 space-y-1">
                  <div class="flex items-center justify-between text-[10px] lg-muted">
                    <span>${fmtBytes(usedBytes)} used</span>
                    <span>${quotaBytes > 0 ? `${fmtBytes(availBytes)} free` : "quota n/a"}</span>
                  </div>
                  <div class="h-2 w-full lg-progress-track">
                    <div class="lg-progress-fill" style="width:${usedPct}%"></div>
                  </div>
                </div>
                ${approveBtn}
              </div>
            </div>
            ${isSelected ? `
              <div class="pt-2 flex flex-wrap items-center justify-between gap-2 border-t border-white/10" data-node-drawer>
                <span class="text-[11px] lg-muted mono">Node commands for ${esc(st.sigil || st.node_id)}</span>
                <div class="flex flex-wrap items-center gap-2">
                  <button type="button" data-ping-node="${esc(st.node_id)}" class="lg-btn lg-btn-secondary px-2.5 py-1 text-[11px]">Ping Status</button>
                  <button type="button" data-copy-node="${esc(st.node_id)}" class="lg-btn lg-btn-secondary px-2.5 py-1 text-[11px]">Copy Node ID</button>
                  <button type="button" data-kick-node="${esc(st.node_id)}" class="lg-btn lg-btn-secondary px-2.5 py-1 text-[11px]" style="border-color:#ef4444;color:#ef4444" ${isSelf ? 'disabled title="Cannot kick seed/local node"' : ""}>Kick from Swarm</button>
                </div>
              </div>
            ` : ""}
          </div>
        `;
      })
      .join("");

    container.querySelectorAll("[data-select-node]").forEach((card) => {
      card.addEventListener("click", (e) => {
        if (e.target.closest("button, input, select, a")) return;
        const nid = card.dataset.selectNode;
        swarmState.selectedNodeId = swarmState.selectedNodeId === nid ? null : nid;
        renderNodesList(container);
      });
    });
    container.querySelectorAll("[data-approve-node]").forEach((btn) => {
      btn.addEventListener("click", (e) => { e.stopPropagation(); approveNode(btn.dataset.approveNode); });
    });
    container.querySelectorAll("[data-ping-node]").forEach((btn) => {
      btn.addEventListener("click", (e) => { e.stopPropagation(); pingSingleNode(btn.dataset.pingNode); });
    });
    container.querySelectorAll("[data-copy-node]").forEach((btn) => {
      btn.addEventListener("click", async (e) => {
        e.stopPropagation();
        try {
          await navigator.clipboard.writeText(btn.dataset.copyNode);
          global.LGateway?.Shell?.showToast?.("Copied Node ID", "success");
        } catch (_) {}
      });
    });
    container.querySelectorAll("[data-kick-node]").forEach((btn) => {
      btn.addEventListener("click", (e) => { e.stopPropagation(); kickNode(btn.dataset.kickNode); });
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
            : '<span class="lg-pill" style="border-color:var(--lg-warn);color:var(--lg-warn)">Encrypted</span>'
          : rec.isClaim
            ? '<span class="lg-pill" style="border-color:var(--lg-accent);color:var(--lg-accent)">Swarm Claim</span>'
            : '<span class="lg-pill">Plaintext</span>';
        return `
          <div class="lg-surface-alt rounded overflow-hidden" data-swarm-rec>
            <button type="button" data-swarm-rec-toggle class="w-full px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-xs text-left hover:bg-white/5 transition-colors">
              <div class="flex items-center gap-2 mono min-w-0">
                <span class="font-semibold lg-accent-text">#${idx + 1} ${esc(rec.rt)}</span>
                <span class="lg-muted truncate">${esc(rec.author)}</span>
              </div>
              <div class="flex items-center gap-2 shrink-0">
                ${badge}
                <span class="text-[10px] lg-muted mono" data-swarm-rec-caret>▸</span>
              </div>
            </button>
            <pre class="hidden text-[11px] mono overflow-x-auto p-2.5 border-t border-white/10" style="background:var(--lg-bg)" data-swarm-rec-body>${esc(JSON.stringify(rec.payload ?? {}, null, 2))}</pre>
          </div>
        `;
      })
      .join("");

    container.querySelectorAll("[data-swarm-rec-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const card = btn.closest("[data-swarm-rec]");
        const body = card?.querySelector("[data-swarm-rec-body]");
        const caret = btn.querySelector("[data-swarm-rec-caret]");
        if (!body) return;
        const hidden = body.classList.toggle("hidden");
        if (caret) caret.textContent = hidden ? "▸" : "▾";
      });
    });
  }

  async function probeNodeStatus(entry, keyInfo, scopeName) {
    const nid = entry?.status?.node_id;
    if (!nid || nid.length < 32) {
      entry.status.probeState = "offline";
      entry.status.online = false;
      return;
    }
    entry.status.probeState = "pending";
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), 3500);
    try {
      const tracked = global.LGateway?.Shell?.trackedFetch;
      const reqOpts = {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        signal: ctrl.signal,
        body: JSON.stringify({
          input: {
            prev: "",
            scope: scopeName,
            author: keyInfo.sigil || keyInfo.pubkey || "",
            usher: nid,
            schema: "",
            rt: "swarm:node.status",
            data_hash: "",
          },
          request_type: 0,
        }),
      };
      const resp = tracked
        ? await tracked("POST", "/append", reqOpts, { rawResponse: true })
        : await fetch("/append", reqOpts);
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const liveResp = await resp.json();
      const live = liveResp?.payload?.[0]?.data_view?.json || {};
      if (!live.sigil && !live.node_id) throw new Error("offline");
      entry.status = {
        ...entry.status,
        sigil: live.sigil || entry.status.sigil,
        diskless: Boolean(live.diskless),
        allocation: live.allocation || entry.status.allocation,
        used_bytes: Number(live.used_bytes || 0),
        shared_quota_bytes: Number(live.shared_quota_bytes || 0),
        scopes: Array.isArray(live.scopes) ? live.scopes : [],
        online: true,
        probeState: "online",
      };
    } catch (_) {
      entry.status.online = false;
      entry.status.probeState = "offline";
    } finally {
      clearTimeout(timer);
      renderSwarmSummary(document.getElementById("swarmSummaryCards"));
      renderNodesList(document.getElementById("swarmNodesList"));
    }
  }

  async function pingSingleNode(nodeId) {
    const entry = swarmState.nodes.find((n) => n.status?.node_id === nodeId);
    if (!entry) return;
    entry.status.probeState = "pending";
    renderSwarmSummary(document.getElementById("swarmSummaryCards"));
    renderNodesList(document.getElementById("swarmNodesList"));
    await probeNodeStatus(entry, activeKeyInfo(), swarmState.scope || "swarm");
  }

  async function kickNode(nodeId) {
    const Shell = global.LGateway.Shell;
    const keyInfo = activeKeyInfo();
    const scopeName = swarmState.scope || "swarm";
    const usherEp = Shell.state.activeUsherKey || Shell.state.defaultUsher || "";
    const entry = swarmState.nodes.find((n) => n.status?.node_id === nodeId);
    const label = entry?.status?.sigil || nodeId;
    try {
      const res = await Shell.apiPost("/append", {
        input: {
          prev: "",
          scope: scopeName,
          author: keyInfo.sigil || keyInfo.pubkey || "",
          usher: usherEp,
          schema: "lattice://schema.swarm.remove/@0",
          rt: "swarm:remove",
          data_hash: "",
        },
        data_json: {
          kind: "swarm:remove",
          node_id: nodeId,
          sigil: label,
          kicked_by: keyInfo.sigil || keyInfo.pubkey || "",
          kicked_at_ms: Date.now(),
        },
      });
      if (res.status !== 0) {
        Shell.showToast(`Kick rejected (status=${res.status})`, "error");
        return;
      }
      // Best-effort immediate in-memory kick on seed usher
      try {
        await Shell.apiPost("/append", {
          input: {
            prev: "",
            scope: "",
            author: keyInfo.sigil || keyInfo.pubkey || "",
            usher: usherEp,
            schema: "",
            rt: "request:swarm.kick",
            data_hash: "",
          },
          data_json: { node_id: nodeId },
        });
      } catch (_) {}
      swarmState.selectedNodeId = null;
      Shell.showToast(`Kicked ${label} from swarm`, "success");
      await refreshAll();
    } catch (err) {
      Shell.showToast(`Kick failed: ${err.message}`, "error");
    }
  }

  async function claimSwarm() {
    const Shell = global.LGateway.Shell;
    const keyInfo = activeKeyInfo();
    const scopeName = swarmState.scope;
    const usherEp = Shell.state.activeUsherKey || Shell.state.defaultUsher || "";
    if (!usherEp) {
      Shell.showToast("No default usher configured.", "error");
      return;
    }
    try {
      const res = await Shell.apiPost("/append", {
        input: {
          prev: "",
          scope: scopeName,
          author: keyInfo.sigil || keyInfo.pubkey || "",
          usher: usherEp,
          schema: "lattice://schema.swarm.init/@0",
          rt: "swarm:init",
          data_hash: "",
        },
        data_json: {
          kind: "swarm:init",
          swarm_scope: scopeName,
          node_id: usherEp,
          sigil: keyInfo.sigil || usherEp,
          creator_sigil: keyInfo.sigil || "",
          role: "usher",
          created_at_ms: Date.now(),
        },
      });
      if (res.status !== 0) {
        Shell.showToast(`Claim Swarm rejected (status=${res.status})`, "error");
        return;
      }
      Shell.showToast(`Claimed ${scopeName || "-root-"} as swarm`, "success");
      await refreshAll();
    } catch (err) {
      Shell.showToast(`Claim Swarm failed: ${err.message}`, "error");
    }
  }

  async function refreshNodes() {
    const Shell = global.LGateway.Shell;
    if ((!Shell.state.keys || !Shell.state.keys.length) && typeof Shell.loadKeysFromStore === "function") {
      try { await Shell.loadKeysFromStore(); } catch (_) {}
    }
    const keyInfo = activeKeyInfo();
    const rawScope = (document.getElementById("swarmScopeInput")?.value || "swarm").trim().toLowerCase();
    const scopeName = rawScope === "-root-" ? "" : rawScope;
    const slug = encodeURIComponent(scopeName || "-root-");
    try {
      const res = await Shell.apiPost(`/scope/${slug}`, {
        scope: scopeName,
        identifiers: [],
        include_data: true,
        as_key: keyInfo.sigil || keyInfo.pubkey || null,
      });
      const items = res.rhex || res.payload || [];
      const nodeMap = new Map();
      for (const r of items) {
        const rt = r.intent?.rt || "";
        if (rt !== "swarm:init" && rt !== "swarm:claim" && rt !== "swarm:remove" && rt !== "swarm:revoke" && rt !== "record:data") continue;
        const j = extractWebFields(r);
        const payload = j?.payload && typeof j.payload === "object" ? j.payload : j;
        const kind = payload?.kind || "";
        const isRemove = rt === "swarm:remove" || rt === "swarm:revoke" || kind === "swarm:remove" || kind === "swarm:revoke";
        if (isRemove) {
          const id = payload?.node_id || payload?.sigil;
          if (id) nodeMap.delete(id);
          continue;
        }
        const isInitOrClaim =
          rt === "swarm:init" ||
          rt === "swarm:claim" ||
          r.intent?.schema === "lattice://schema.swarm.join_claim/@0" ||
          r.intent?.schema === "lattice://schema.swarm.init/@0" ||
          kind === "swarm:init" ||
          kind === "swarm:join_claim" ||
          kind === "swarm:member" ||
          kind === "swarm:approve";
        if (isInitOrClaim) {
          const st = payload?.status || payload || {};
          const storage = payload?.storage || st.storage || {};
          const alloc = storage.allocation || st.allocation || { percent: 0 };
          const id = st.node_id || payload?.node_id || Shell.state.activeUsherKey || Shell.state.defaultUsher || r.intent?.author_sigil || r.intent?.author || "node";
          const sigil =
            st.sigil ||
            payload?.sigil ||
            r.intent?.author_sigil ||
            Shell?.state?.keys?.find((k) => k.pubkey === id)?.sigil ||
            (id.length > 20 ? `${id.slice(0, 14)}…` : id);
          nodeMap.set(id, {
            approved: true,
            status: {
              node_id: id,
              sigil,
              role: st.role || payload?.role || "usher",
              diskless: Boolean(st.diskless || storage.medium === "ram"),
              allocation: alloc,
              used_bytes: Number(st.used_bytes || payload?.used_bytes || 0),
              shared_quota_bytes: Number(st.shared_quota_bytes || payload?.quota_bytes || payload?.shared_quota_bytes || alloc.bytes || 0),
              probeState: id.length >= 32 ? "pending" : "offline",
              online: null,
            },
          });
        }
      }
      const nodes = Array.from(nodeMap.values());
      swarmState.nodes = nodes;
      renderSwarmSummary(document.getElementById("swarmSummaryCards"));
      renderNodesList(document.getElementById("swarmNodesList"));

      await Promise.allSettled(nodes.map((entry) => probeNodeStatus(entry, keyInfo, scopeName)));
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
        swarmState.canClaimSwarm = false;
        swarmState.statusMessage = res.response || "Scope not found or query rejected";
        swarmState.records = [];
      } else {
        swarmState.scopeExists = true;
        swarmState.hasSwarmInit = allItems.some((r) => r.intent?.rt === "swarm:init");
        const perm = computeCanAppendRecordData(allItems, keyInfo);
        swarmState.canAppend = perm.canAppend;
        swarmState.canClaimSwarm = perm.canClaimSwarm;
        swarmState.statusMessage = perm.canAppend
          ? `${keyInfo.sigil || "key"} (${perm.groups.join(", ") || "policy"})`
          : perm.reason;

        const items = allItems.filter((r) => r.intent?.rt === "record:data" || r.intent?.rt === "swarm:claim");
        const records = [];
        for (const r of items) {
          const disp = extractWebFields(r);
          const j = r.data_view?.json || r.data?.value?.Json || r.data?.value || disp;
          const env = j?.envelope || (disp?.ciphertext ? disp : null);
          const keyId = env?.key_id || disp?.key_id || "";
          const enc = Boolean(j?.mode === "encrypted" || j?.kind === "encrypted" || env);
          let dec = null;
          if (enc && env?.ciphertext) {
            try {
              const d = await Shell.apiPost("/record/decrypt", { scope: swarmState.scope, envelope: env });
              dec = d.payload;
            } catch (_) {}
          } else if (j?.payload) {
            dec = j.payload;
          }
          // One-time invites are encrypted with an ephemeral passkey, so skip raw `{}` noise
          if (enc && !dec && String(keyId).startsWith("invite:")) {
            continue;
          }
          const isClaim = r.intent?.rt === "swarm:claim" || r.intent?.schema === "lattice://schema.swarm.join_claim/@0" || dec?.kind === "swarm:join_claim";
          records.push({
            rt: r.intent?.rt || "record:data",
            author: r.intent?.author_sigil || r.intent?.author || "",
            encrypted: enc,
            decrypted: Boolean(dec),
            isClaim,
            payload: dec || (Object.keys(j || {}).length ? j : { key_id: keyId || "encrypted" }),
          });
        }
        swarmState.records = records;
      }
    } catch (err) {
      swarmState.scopeExists = false;
      swarmState.canAppend = false;
      swarmState.canClaimSwarm = false;
      swarmState.hasSwarmInit = false;
      swarmState.statusMessage = err?.message || "Scope unavailable on usher";
      swarmState.records = [];
    }
    renderScopeStatus();
    renderSwarmSummary(document.getElementById("swarmSummaryCards"));
    renderRecordsList(document.getElementById("swarmRecordsList"));
  }

  let recentSwarmScopes = [];
  function loadRecentSwarmScopes() {
    try {
      const raw = JSON.parse(localStorage.getItem("lg_swarm_history") || "[]");
      if (Array.isArray(raw)) recentSwarmScopes = raw.slice(0, 12);
    } catch (_) {}
  }
  function recordSwarmScope(scope) {
    const label = (scope || "").trim() || "-root-";
    recentSwarmScopes = [label, ...recentSwarmScopes.filter((s) => s !== label)].slice(0, 12);
    try { localStorage.setItem("lg_swarm_history", JSON.stringify(recentSwarmScopes)); } catch (_) {}
  }
  function renderSwarmHistoryMenu() {
    const menu = document.getElementById("swarmHistoryMenu");
    if (!menu) return;
    if (!recentSwarmScopes.length) {
      menu.innerHTML = '<div class="p-2 lg-muted">No recent swarm scopes yet.</div>';
      return;
    }
    menu.innerHTML = '<div class="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider lg-muted">Recent Swarm Scopes</div>' +
      recentSwarmScopes.map((sc) => `
        <button type="button" data-swarm-hist="${esc(sc)}"
          class="w-full text-left px-2.5 py-1.5 rounded-lg mono hover:bg-white/5 truncate cursor-pointer">
          lattice://${esc(sc)}/$
        </button>`).join("");
    menu.querySelectorAll("[data-swarm-hist]").forEach((btn) => {
      btn.addEventListener("click", () => {
        menu.classList.add("hidden");
        const sc = btn.dataset.swarmHist;
        const swInput = document.getElementById("swarmScopeInput");
        if (swInput) swInput.value = sc;
        if (global.LGateway?.Shell?.state?.activeTab === "swarm") {
          global.LGateway.Shell.setAddressBar?.(`${sc}/$`);
        }
        refreshAll();
      });
    });
  }

  async function refreshAll() {
    const raw = (document.getElementById("swarmScopeInput")?.value || "swarm").trim().toLowerCase();
    const sc = raw === "-root-" ? "" : raw;
    recordSwarmScope(sc || "swarm");
    if (global.LGateway?.Shell?.state?.activeTab === "swarm") {
      global.LGateway.Shell.setAddressBar?.(`${sc || "-root-"}/$`);
    }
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
    const targetNode = (document.getElementById("swarmTargetNodeInput")?.value || "").trim() || null;

    try {
      const nowMs = Date.now();
      const randBytes = new Uint8Array(16);
      crypto.getRandomValues(randBytes);
      const inviteIdHex = Array.from(randBytes).map((b) => b.toString(16).padStart(2, "0")).join("");
      const usherEp = Shell.state.activeUsherKey || Shell.state.defaultUsher || activeKeyInfo().pubkey || "";
      const authorSigil = activeKeyInfo().sigil || activeKeyInfo().pubkey || "";

      const enc = await Shell.apiPost("/record/encrypt", {
        scope,
        one_time: true,
        payload: {
          invite_id_hex: inviteIdHex,
          swarm_scope: scope,
          linked_scopes,
          gossip_peers: usherEp ? [usherEp] : [],
          role,
          target_node: targetNode,
          issued_at_ms: nowMs,
          expires_at_ms: nowMs + ttl * 1000,
        },
      });
      const res = await Shell.apiPost("/append", {
        input: {
          prev: "",
          scope,
          author: authorSigil,
          usher: usherEp,
          schema: "lattice://schema.record.data/@0",
          rt: "record:data",
          data_hash: "",
        },
        data_json: enc.record_data,
      });
      if (res.status !== 0 || !res.final_hash) {
        Shell.showToast(`Invite append failed (status=${res.status})`, "error");
        return;
      }

      let idPart = `base64:${res.final_hash}`;
      if (alias) {
        const cleanAlias = alias.startsWith("@") ? alias : `@${alias}`;
        const aliasRes = await Shell.apiPost("/append", {
          input: {
            prev: "",
            scope,
            author: authorSigil,
            usher: usherEp,
            schema: "lattice://schema.alias.set/@0",
            rt: "alias:set",
            data_hash: "",
          },
          data_json: { label: cleanAlias, address: res.final_hash },
        });
        if (aliasRes.status === 0) idPart = cleanAlias;
      }

      const bareSigil = String(authorSigil).replace(/^💠/, "").toLowerCase();
      const scopePart = scope || "-root-";
      const uri = `lattice://${bareSigil}:${scopePart}/${idPart}`;
      const passkey = enc.passkey || "";
      const command = `usher-iroh join "${uri}" --usher "${usherEp}" --key "${passkey}"`;

      const box = document.getElementById("swarmInviteResult");
      if (box) {
        box.innerHTML = `
          <div><span class="lg-muted">URI:</span> <span class="lg-accent-text break-all">${esc(uri)}</span></div>
          <div><span class="lg-muted">Usher:</span> <span class="break-all">${esc(usherEp)}</span></div>
          <div><span class="lg-muted">Cipher Passkey:</span> <span class="break-all">${esc(passkey)}</span></div>
          <div class="pt-1 border-t border-white/10 flex items-center justify-between gap-2">
            <span class="lg-muted">Join command:</span>
            <button id="swarmCopyCmdBtn" type="button" class="lg-btn lg-btn-secondary px-2 py-0.5 text-[10px]">Copy</button>
          </div>
          <div class="p-2 rounded break-all" style="background:var(--lg-bg)">${esc(command)}</div>
        `;
        box.classList.remove("hidden");
        document.getElementById("swarmCopyCmdBtn")?.addEventListener("click", async () => {
          try {
            await navigator.clipboard.writeText(command);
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
    loadRecentSwarmScopes();
    const shBtn = document.getElementById("swarmHistoryBtn");
    const shMenu = document.getElementById("swarmHistoryMenu");
    shBtn?.addEventListener("click", (e) => {
      e.stopPropagation();
      renderSwarmHistoryMenu();
      shMenu?.classList.toggle("hidden");
    });
    document.addEventListener("click", (e) => {
      if (shMenu && !shMenu.contains(e.target) && e.target !== shBtn) shMenu.classList.add("hidden");
    });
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
    global.addEventListener("lg:browsing-key-changed", refreshAll);
    global.addEventListener("lg:keys-changed", refreshAll);
    global.addEventListener("lg:keys-updated", inspectBootstrapScope);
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
