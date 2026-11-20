const state = {
    activeTab: "scope",
    keys: [],
    browsingKey: "",
    autoInferKey: false,
    collectedPrev: "",
    attachedPayload: null,
};

const UI = window.LGatewayUI;

function showToast(message, type = "info") {
    const container = document.getElementById("toastContainer");
    const el = document.createElement("div");
    el.className = "lg-card px-4 py-2.5 text-xs font-medium shadow-xl";
    el.style.borderColor =
        type === "error" ? "var(--lg-critical)" : "var(--lg-accent)";
    el.textContent = message;
    container.appendChild(el);
    setTimeout(() => el.remove(), 3500);
}

function mountShell() {
    document.getElementById("appHeader").innerHTML = UI.drawHeader({
        title: "LGateway",
        subtitle: "Key-Native R⬢ DAG Console",
        actionsHtml: UI.drawButton({
            id: "themeToggleBtn",
            label: `Theme: ${UI.getTheme().label}`,
            variant: "secondary",
        }),
    });

    document.getElementById("appTabs").innerHTML = UI.drawTabs(
        [
            { id: "scope", label: "Scope Browser" },
            { id: "append", label: "Append R⬢" },
            { id: "settings", label: "Settings" },
        ],
        state.activeTab,
    );

    document.getElementById("appModals").innerHTML =
        UI.drawModal({
            id: "browsingKeyModal",
            title: "Select Browsing Key",
            closeId: "closeBrowsingKeyModalBtn",
            bodyHtml: `
        <select id="browsingKeySelect" class="lg-input mono"><option value="">Default (scope usher)</option></select>
        <label class="flex items-center gap-2 text-xs">
          <input id="autoInferKeyCheckbox" type="checkbox" style="accent-color:var(--lg-accent)" />
          <span>Auto-select signing key from scope data (when available)</span>
        </label>
        <div class="flex justify-end pt-2">${UI.drawButton({ id: "applyBrowsingKeyBtn", label: "Apply" })}</div>
      `,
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
    document
        .querySelectorAll(".tab-panel")
        .forEach((p) => p.classList.add("hidden"));
    document.getElementById(`tab-${tabName}`).classList.remove("hidden");
    document.querySelectorAll(".tab-btn").forEach((btn) => {
        const active = btn.dataset.tab === tabName;
        btn.className = `tab-btn lg-btn ${active ? "lg-tab-active" : "lg-tab-idle"}`;
    });
}

function populateKeyDropdowns(keys) {
    state.keys = keys || [];
    const fill = (selectId, includeDefault, preferRole) => {
        const sel = document.getElementById(selectId);
        if (!sel) return;
        sel.innerHTML = "";
        if (includeDefault) {
            const opt = document.createElement("option");
            opt.value = "";
            opt.textContent = "Default (scope usher)";
            sel.appendChild(opt);
        }
        state.keys.forEach((k) => {
            const opt = document.createElement("option");
            opt.value = k.pubkey;
            opt.textContent = `${k.sigil} ${k.label} (${k.role})`;
            sel.appendChild(opt);
        });
        if (!includeDefault) {
            const custom = document.createElement("option");
            custom.value = "__custom__";
            custom.textContent = "Custom pubkey...";
            sel.appendChild(custom);
            const preferred =
                state.keys.find((k) => k.role === preferRole) || state.keys[0];
            if (preferred) sel.value = preferred.pubkey;
        }
    };
    fill("browsingKeySelect", true);
    fill("appendAuthorSelect", false, "author");
    fill("appendUsherSelect", false, "usher");
    syncCustomKeyInput("appendAuthorSelect", "appendAuthorCustom");
    syncCustomKeyInput("appendUsherSelect", "appendUsherCustom");
    renderSettingsKeys();
}

function renderSettingsKeys() {
    const list = document.getElementById("settingsKeysList");
    if (!list) return;
    if (!state.keys.length) {
        list.innerHTML =
            '<div class="lg-muted">No keys loaded from Enclave.</div>';
        return;
    }
    list.innerHTML = state.keys
        .map(
            (k) => `
      <div class="lg-surface-alt p-3 flex items-center justify-between gap-2">
        <div class="min-w-0">
          <div class="font-medium">${k.sigil} ${k.label}</div>
          <div class="mono text-[11px] lg-muted truncate">${k.pubkey}</div>
        </div>
        <span class="lg-pill shrink-0">${k.role}</span>
      </div>`,
        )
        .join("");
}

function syncCustomKeyInput(selectId, inputId) {
    const sel = document.getElementById(selectId),
        inp = document.getElementById(inputId);
    if (sel && inp) inp.classList.toggle("hidden", sel.value !== "__custom__");
}

function resolveSelectKey(selectId, customInputId) {
    const sel = document.getElementById(selectId);
    if (!sel) return "";
    return sel.value === "__custom__"
        ? document.getElementById(customInputId).value.trim()
        : sel.value.trim();
}

async function loadKeysFromStore() {
    try {
        const res = await fetch("/keys");
        if (!res.ok) throw new Error(await res.text());
        const data = await res.json();
        populateKeyDropdowns(data.keys || []);
        showToast(
            `Loaded ${(data.keys || []).length} key(s) from Enclave`,
            "success",
        );
    } catch (err) {
        showToast(`Failed to load keys: ${err.message}`, "error");
    }
}

function setStageLights(activeStage, stage3Pending = false) {
    document.querySelectorAll("#stageLightsList .lg-light").forEach((dot) => {
        const s = Number(dot.dataset.stage);
        dot.className = "lg-light cursor-help";
        if (s < activeStage) dot.classList.add("lg-light-green");
        else if (s === activeStage)
            dot.classList.add(
                s === 3 && stage3Pending ? "lg-light-yellow" : "lg-light-green",
            );
    });
}

function getRtIcon(rt) {
    const lower = (rt || "").toLowerCase();
    if (lower.includes("genesis"))
        return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><polygon points="12 2 20 7 20 17 12 22 4 17 4 7 12 2"/><circle cx="12" cy="12" r="3"/></svg>`;
    if (
        lower.includes("membership") ||
        lower.includes("key") ||
        lower.includes("grant")
    )
        return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/></svg>`;
    if (
        lower.includes("policy") ||
        lower.includes("vote") ||
        lower.includes("quorum")
    )
        return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="m8 12 3 3 5-6"/></svg>`;
    if (lower.includes("eject"))
        return `<svg class="w-5 h-5" style="color:var(--lg-critical)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 9v4m0 4h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/></svg>`;
    return `<svg class="w-5 h-5" style="color:var(--lg-accent)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>`;
}

const compactHash = (h) =>
    !h ? "none" : h.length <= 14 ? h : `${h.slice(0, 6)}…${h.slice(-6)}`;
const formatMicroMark = (ctx) =>
    !ctx
        ? "—"
        : Array.isArray(ctx.s) && ctx.s.length >= 2
          ? `⏱ ${ctx.s[1]}`
          : `⏱ ${ctx.at}`;

function renderDataView(item) {
    const dv = item.data_view;
    if (!dv)
        return `<pre class="lg-surface-alt p-2.5 text-xs lg-accent-text overflow-x-auto">${new TextDecoder().decode(new Uint8Array(item.data || []))}</pre>`;
    if (dv.kind === "None")
        return `<div class="lg-surface-alt p-2.5 text-xs lg-muted mono">RhexData::None</div>`;
    if (dv.kind === "Json")
        return `<div class="space-y-1"><div class="text-[11px] lg-muted mono">RhexData::Json</div><pre class="lg-surface-alt p-2.5 text-xs lg-accent-text overflow-x-auto">${JSON.stringify(dv.json, null, 2)}</pre></div>`;
    if (dv.kind === "Mixed")
        return `<div class="space-y-2"><div class="text-[11px] lg-muted mono">RhexData::Mixed</div><pre class="lg-surface-alt p-2.5 text-xs lg-accent-text overflow-x-auto">${JSON.stringify(dv.meta, null, 2)}</pre><div class="lg-surface-alt p-2 text-[11px] mono break-all"><span class="lg-muted">binary (base64url):</span> ${dv.base64url}</div></div>`;
    if (dv.kind === "Ejected")
        return `<div class="lg-surface-alt p-2.5 text-xs mono" style="border-color:var(--lg-critical);color:var(--lg-critical)">RhexData::Ejected — ${dv.reason}</div>`;
    return `<div class="lg-surface-alt p-2.5 text-xs mono break-all"><span class="lg-muted">RhexData::${dv.kind} (base64url):</span> ${dv.base64url}</div>`;
}

let currentRhexItems = [],
    currentRhexSummary = "",
    expandedRhexIndices = new Set(),
    rtFilterTerms = [];
const matchesRtFilter = (rt) =>
    !rtFilterTerms.length ||
    rtFilterTerms.some((t) => (rt || "").toLowerCase().includes(t));

function renderRhexList(items, summary) {
    currentRhexItems = items || [];
    currentRhexSummary = summary || "";
    expandedRhexIndices.clear();
    drawRhexView();
}

function drawRhexView() {
    const container = document.getElementById("rhexListContainer");
    document.getElementById("scopeResponseMeta").textContent =
        currentRhexSummary;
    document.getElementById("rhexCountBadge").textContent =
        `${currentRhexItems.length} record${currentRhexItems.length === 1 ? "" : "s"}`;
    const toggleBtn = document.getElementById("toggleAllRhexBtn");
    if (toggleBtn)
        toggleBtn.textContent =
            currentRhexItems.length > 0 &&
            expandedRhexIndices.size === currentRhexItems.length
                ? "Collapse All"
                : "Expand All";
    container.innerHTML = "";
    if (!currentRhexItems.length) {
        container.innerHTML =
            '<div class="lg-surface-alt p-6 text-center text-sm lg-muted">No R⬢ records returned.</div>';
        return;
    }
    const grid = document.createElement("div");
    grid.className =
        "grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-2.5";

    currentRhexItems.forEach((item, idx) => {
        const dim = matchesRtFilter(item.intent.rt)
            ? ""
            : "opacity-25 hover:opacity-65";
        if (expandedRhexIndices.has(idx)) {
            const card = document.createElement("article");
            card.className = `lg-surface-alt sm:col-span-2 lg:col-span-3 xl:col-span-4 p-4 space-y-3 rhex-explode ${dim}`;
            card.style.borderColor = "var(--lg-accent)";
            const sigHtml = UI.drawSigTree(item.sigs);
            const ctxText = item.context
                ? `at: ${item.context.at}${item.context.s ? ` · ${item.context.s[0]}=${item.context.s[1]}` : ""}`
                : "no context";
            card.innerHTML = `
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2.5">
            <div class="lg-surface-alt w-9 h-9 flex items-center justify-center shrink-0">${getRtIcon(item.intent.rt)}</div>
            <div><span class="lg-pill lg-pill-on mono">${item.intent.rt}</span> <span class="ml-1.5 text-xs lg-muted mono">${item.intent.schema || "no-schema"}</span></div>
          </div>
          <div class="flex items-center gap-2"><span class="text-xs lg-muted mono">${ctxText}</span><button type="button" data-collapse-idx="${idx}" class="lg-btn lg-btn-secondary">Collapse</button></div>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs mono lg-muted">
          <div class="truncate">prev: ${item.intent.prev || "genesis"}</div>
          <div class="truncate">data_hash: ${item.intent.data_hash}</div>
          <div class="truncate">author: ${item.intent.author}</div>
          <div class="truncate">usher: ${item.intent.usher}</div>
        </div>
        <div class="lg-surface-alt p-3">${sigHtml}</div>
        ${renderDataView(item)}
      `;
            card.querySelector(`[data-collapse-idx="${idx}"]`).addEventListener(
                "click",
                () => {
                    expandedRhexIndices.delete(idx);
                    drawRhexView();
                },
            );
            grid.appendChild(card);
        } else {
            const tile = document.createElement("button");
            tile.type = "button";
            tile.className = `lg-tile flex flex-col gap-2 cursor-pointer ${dim}`;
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
            tile.addEventListener("click", () => {
                expandedRhexIndices.add(idx);
                drawRhexView();
            });
            grid.appendChild(tile);
        }
    });
    container.appendChild(grid);
}

async function apiPost(path, body) {
    const res = await fetch(path, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error((await res.text()) || `HTTP ${res.status}`);
    return res.status === 204 ? null : res.json();
}

document.addEventListener("DOMContentLoaded", () => {
    mountShell();
    loadKeysFromStore();
    UI.renderFields(
        document.getElementById("tplFieldsContainer"),
        [
            {
                name: "key",
                label: "Key",
                kind: "text",
                default_value: "example",
            },
            {
                name: "value",
                label: "Value",
                kind: "text",
                default_value: "hello",
            },
            {
                name: "count",
                label: "Count",
                kind: "number",
                default_value: 1,
                widget: { type: "slider", min: 0, max: 20, step: 1 },
            },
            {
                name: "active",
                label: "Active",
                kind: "boolean",
                default_value: true,
                widget: { type: "toggle" },
            },
        ],
        { keys: state.keys },
    );

    document.getElementById("themeToggleBtn").addEventListener("click", () => {
        const order = ["darkPurple", "business", "highContrast"];
        const next =
            order[(order.indexOf(UI.getTheme().id) + 1) % order.length];
        const applied = UI.setTheme(next);
        document.getElementById("themeToggleBtn").textContent =
            `Theme: ${applied.label}`;
    });

    document
        .querySelectorAll(".tab-btn")
        .forEach((btn) =>
            btn.addEventListener("click", () => switchTab(btn.dataset.tab)),
        );
    document
        .getElementById("refreshKeysBtn")
        .addEventListener("click", loadKeysFromStore);
    document
        .getElementById("toggleAllRhexBtn")
        .addEventListener("click", () => {
            if (expandedRhexIndices.size === currentRhexItems.length)
                expandedRhexIndices.clear();
            else currentRhexItems.forEach((_, i) => expandedRhexIndices.add(i));
            drawRhexView();
        });

    const rtFilterEl = document.getElementById("rtFilterInput");
    rtFilterEl?.addEventListener("input", () => {
        rtFilterTerms = rtFilterEl.value
            .split(",")
            .map((s) => s.trim().toLowerCase())
            .filter(Boolean);
        drawRhexView();
    });
    document.querySelectorAll(".rt-preset-btn").forEach((btn) => {
        btn.addEventListener("click", () => {
            const val = btn.dataset.rtPreset || "";
            if (rtFilterEl) rtFilterEl.value = val;
            rtFilterTerms = val
                .split(",")
                .map((s) => s.trim().toLowerCase())
                .filter(Boolean);
            document
                .querySelectorAll(".rt-preset-btn")
                .forEach(
                    (b) =>
                        (b.className = `rt-preset-btn lg-pill ${b === btn ? "lg-pill-on" : ""}`),
                );
            drawRhexView();
        });
    });

    document
        .getElementById("appendAuthorSelect")
        .addEventListener("change", () =>
            syncCustomKeyInput("appendAuthorSelect", "appendAuthorCustom"),
        );
    document
        .getElementById("appendUsherSelect")
        .addEventListener("change", () =>
            syncCustomKeyInput("appendUsherSelect", "appendUsherCustom"),
        );

    const bkModal = document.getElementById("browsingKeyModal");
    document
        .getElementById("openBrowsingKeyModalBtn")
        .addEventListener("click", () => bkModal.classList.remove("hidden"));
    document
        .getElementById("closeBrowsingKeyModalBtn")
        .addEventListener("click", () => bkModal.classList.add("hidden"));
    document
        .getElementById("applyBrowsingKeyBtn")
        .addEventListener("click", () => {
            state.browsingKey =
                document.getElementById("browsingKeySelect").value;
            state.autoInferKey = document.getElementById(
                "autoInferKeyCheckbox",
            ).checked;
            const found = state.keys.find(
                (k) => k.pubkey === state.browsingKey,
            );
            document.getElementById("activeBrowsingKeyLabel").textContent =
                found ? found.sigil : "Default (Usher)";
            bkModal.classList.add("hidden");
        });

    document
        .getElementById("scopeFetchForm")
        .addEventListener("submit", async (e) => {
            e.preventDefault();
            const scope = document
                .getElementById("fetchScopeName")
                .value.trim();
            const pathScope = scope || "-root-";
            const identifiers = document
                .getElementById("fetchIdentifiers")
                .value.split(/[\n,]+/)
                .map((s) => s.trim())
                .filter(Boolean);
            try {
                const data = await apiPost(
                    `/scope/${encodeURIComponent(pathScope)}`,
                    { scope, identifiers, as_key: state.browsingKey || null },
                );
                renderRhexList(
                    data.rhex || [],
                    data.response || `rhex://${scope}`,
                );
            } catch (err) {
                showToast(`Scope fetch failed: ${err.message}`, "error");
            }
        });

    document
        .getElementById("collectHeadBtn")
        .addEventListener("click", async () => {
            const scope = document.getElementById("appendScope").value.trim();
            try {
                const data = await apiPost(
                    `/scope/${encodeURIComponent(scope || "-root-")}/head`,
                    { scope, as_key: state.browsingKey || null },
                );
                state.collectedPrev = data.head || "";
                document.getElementById("collectedPrevText").textContent =
                    state.collectedPrev || "genesis (None)";
                showToast(
                    data.status === 0
                        ? "Head collected for prev"
                        : `Head status: ${data.status}`,
                    data.status === 0 ? "success" : "info",
                );
            } catch (err) {
                showToast(`Head lookup failed: ${err.message}`, "error");
            }
        });

    document
        .getElementById("loadRtTemplateBtn")
        .addEventListener("click", async () => {
            const scope = document.getElementById("appendScope").value.trim();
            const record_type = document
                .getElementById("appendRt")
                .value.trim();
            const version = Number(
                document.getElementById("tplVersion").value || 1,
            );
            try {
                const data = await apiPost("/template", {
                    scope,
                    record_type,
                    version,
                });
                //document.getElementById("tplFieldsContainer").innerHTML = data.html;
                UI.renderFields(
                    document.getElementById("tplFieldsContainer"),
                    data.fields,
                    { keys: state.keys },
                );
                showToast(
                    `Loaded template for ${record_type} v${version}`,
                    "success",
                );
            } catch (err) {
                showToast(`Template load failed: ${err.message}`, "info");
            }
        });

    document
        .getElementById("attachTemplateDataBtn")
        .addEventListener("click", async () => {
            const obj = UI.collectValues(
                document.getElementById("tplFieldsContainer"),
            );
            const jsonStr = JSON.stringify(obj, null, 2);
            state.attachedPayload = jsonStr;
            document.getElementById("serializedPreview").textContent = jsonStr;
            const bytes = new TextEncoder().encode(jsonStr);
            const digest = await crypto.subtle.digest("SHA-256", bytes);
            document.getElementById("appendDataHash").value = btoa(
                String.fromCharCode(...new Uint8Array(digest)),
            )
                .replace(/\+/g, "-")
                .replace(/\//g, "_")
                .replace(/=+$/, "");
            document.getElementById("attachedStatusBadge").textContent =
                `Attached (${bytes.length} B)`;
            showToast("Template data serialized & attached", "success");
        });

    document
        .getElementById("togglePipelineDetailsBtn")
        .addEventListener("click", () =>
            document
                .getElementById("pipelineDetailsBox")
                .classList.toggle("hidden"),
        );
    document.getElementById("resetLightsBtn").addEventListener("click", () => {
        setStageLights(-1);
        document.getElementById("appendResponseBox").textContent = "Ready.";
    });

    document
        .getElementById("appendForm")
        .addEventListener("submit", async (e) => {
            e.preventDefault();
            const request_type = Number(
                document.getElementById("appendRequestType").value,
            );
            const token =
                document.getElementById("appendToken").value.trim() || null;
            const input = {
                prev: state.collectedPrev,
                scope: document.getElementById("appendScope").value.trim(),
                author: resolveSelectKey(
                    "appendAuthorSelect",
                    "appendAuthorCustom",
                ),
                usher: resolveSelectKey(
                    "appendUsherSelect",
                    "appendUsherCustom",
                ),
                schema: document.getElementById("appendSchema").value.trim(),
                rt: document.getElementById("appendRt").value.trim(),
                data_hash: document
                    .getElementById("appendDataHash")
                    .value.trim(),
            };
            try {
                const res = await apiPost("/append", {
                    input,
                    request_type,
                    token,
                });
                setStageLights(
                    res.action,
                    res.action === 3 && res.status !== 0,
                );
                document.getElementById("appendResponseBox").textContent =
                    JSON.stringify(res);
            } catch (err) {
                showToast(`Append failed: ${err.message}`, "error");
            }
        });

    const infoModal = document.getElementById("infoModal");
    const openInfo = (title, html) => {
        document.getElementById("infoModalTitle").textContent = title;
        document.getElementById("infoModalBody").innerHTML = html;
        infoModal.classList.remove("hidden");
    };
    document
        .getElementById("openAboutBtn")
        .addEventListener("click", () =>
            openInfo(
                "About LGateway",
                "<p>LGateway is a key-native web interface for browsing scopes, assembling R⬢ records, and submitting intents to the Iroh-backed Lattice DAG.</p>",
            ),
        );
    document
        .getElementById("openVeronicaBtn")
        .addEventListener("click", () =>
            openInfo(
                "A note from Veronica",
                "<p>Welcome to the mesh! Remember: keys are identity, scopes are truth, and if something breaks in consensus, check your quorum lights before panicking.</p>",
            ),
        );
    document
        .getElementById("closeInfoModalBtn")
        .addEventListener("click", () => infoModal.classList.add("hidden"));
    document
        .getElementById("okInfoModalBtn")
        .addEventListener("click", () => infoModal.classList.add("hidden"));
});
