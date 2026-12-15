/**
 * LGateway Integrated Lens Builder (`static/lens_builder.js`)
 *
 * Mountable visual drag-and-drop Lens designer (`window.LGatewayLensBuilder`).
 * Depends only on `static/icons.js` (`drawIcon`) and `static/ui_kit.js` (`LGatewayUI`).
 */
(function (global) {
  const iconFn = (name, opts) => (typeof global.drawIcon === "function" ? global.drawIcon(name, opts) : "");

  let nextUid = 1;
  const uid = () => `blk_${nextUid++}`;

  function normalizeLensBind(raw) {
    const s = (raw || "").trim();
    if (!s) return "";
    if (s.includes("::")) return s;
    return `::${s}`;
  }

  const PALETTE = [
    { group: "Containers", type: "panel", label: "Panel", icon: "layout", defaults: { kind: "panel", label: "New Panel", icon: "layers", dense: false, collapsible: true, collapsed: false, children: [] } },
    { group: "Containers", type: "tabs", label: "Tabs Group", icon: "columns", defaults: { kind: "tabs", label: "Tabs", children: [{ uid: uid(), kind: "panel", label: "Tab 1", icon: "rhex", children: [] }] } },
    { group: "Inputs & Gauges", type: "default", label: "Text / Number", icon: "edit", defaults: { kind: "control", widgetType: "default", label: "Field", bind: "key.name", width: "quarter", default_value: "value" } },
    { group: "Inputs & Gauges", type: "textarea", label: "Textarea", icon: "file_text", defaults: { kind: "control", widgetType: "textarea", label: "Notes", bind: "notes", width: "full", default_value: "" } },
    { group: "Inputs & Gauges", type: "dial", label: "Dial Gauge", icon: "gauge", defaults: { kind: "control", widgetType: "dial", label: "Temperature", bind: "sensor.temp_c", icon: "thermometer", width: "quarter", default_value: 72, min: 0, max: 140, step: 1, unit: "°C", warn_above: 85, critical_above: 105 } },
    { group: "Inputs & Gauges", type: "slider", label: "Slider", icon: "sliders", defaults: { kind: "control", widgetType: "slider", label: "Speed", bind: "motor.rpm", width: "quarter", default_value: 1800, min: 0, max: 6000, step: 50 } },
    { group: "Inputs & Gauges", type: "toggle", label: "Toggle", icon: "toggle_right", defaults: { kind: "control", widgetType: "toggle", label: "Active", bind: "flag.active", width: "quarter", default_value: false, critical_when: true } },
    { group: "Inputs & Gauges", type: "select", label: "Select", icon: "list", defaults: { kind: "control", widgetType: "select", label: "Status", bind: "status", width: "quarter", default_value: "READY", options: ["READY", "RUNNING", "FAULT"] } },
    { group: "Inputs & Gauges", type: "multi_select", label: "Multi Select", icon: "list_checks", defaults: { kind: "control", widgetType: "multi_select", label: "Subsystems", bind: "subsystems", width: "half", default_value: ["fan_a"], options: ["fan_a", "fan_b", "brake"] } },
    { group: "Inputs & Gauges", type: "tag_chips", label: "Tag Chips", icon: "tag", defaults: { kind: "control", widgetType: "tag_chips", label: "Tags", bind: "tags", width: "quarter", default_value: ["cell-1"] } },
    { group: "Inputs & Gauges", type: "datetime", label: "Datetime", icon: "calendar", defaults: { kind: "control", widgetType: "datetime", label: "Timestamp", bind: "updated_at", width: "quarter", default_value: 0 } },
    { group: "Inputs & Gauges", type: "key_picker", label: "Key Picker", icon: "key", defaults: { kind: "control", widgetType: "key_picker", label: "Controller Key", bind: "controller_pk", width: "quarter", default_value: "" } },
    { group: "Inputs & Gauges", type: "file_base64", label: "File Base64", icon: "upload", defaults: { kind: "control", widgetType: "file_base64", label: "Firmware Blob", bind: "fw_blob", width: "quarter", default_value: "" } },
    { group: "Data & Actions", type: "spec_sheet", label: "Spec Sheet", icon: "grid", defaults: { kind: "control", widgetType: "spec_sheet", label: "Spec Sheet", icon: "file_text", width: "full", cols: 4, specItems: [{ bind: "spec.a", label: "Spec A", default_value: "100" }, { bind: "spec.b", label: "Spec B", default_value: "OK" }] } },
    { group: "Data & Actions", type: "table", label: "Table", icon: "table", defaults: { kind: "control", widgetType: "table", label: "Records Table", width: "full", columns: [{ key: "col1", label: "Col 1" }, { key: "col2", label: "Col 2" }], default_value: [{ col1: "Row 1", col2: "123" }] } },
    { group: "Data & Actions", type: "timeseries", label: "Time Series", icon: "activity", defaults: { kind: "control", widgetType: "timeseries", label: "History", bind: "sensor.temp_c", width: "half", unit: "°C" } },
    { group: "Data & Actions", type: "image_gallery", label: "Image Gallery", icon: "camera", defaults: { kind: "control", widgetType: "image_gallery", label: "Photos", bind: "images", width: "half", default_value: [] } },
    { group: "Data & Actions", type: "markrhex", label: "MarkRhex Doc", icon: "book_open", defaults: { kind: "control", widgetType: "markrhex", label: "MarkRhex Notes", bind: "doc.markrhex", width: "full", default_value: "# Scope Notes\nSee [@latest] or [Feed]({scope}.feed)" } },
    { group: "Data & Actions", type: "qr_code", label: "QR Tag", icon: "qr_code", defaults: { kind: "control", widgetType: "qr_code", label: "Scope QR", bind: "qr_uri", width: "quarter", default_value: "lattice://example.scope" } },
    { group: "Data & Actions", type: "scope_list", label: "Scope List", icon: "folder_open", defaults: { kind: "control", widgetType: "scope_list", label: "Child Scopes", bind: "children", width: "half", action: "pin_and_scope", default_value: [{ scope: "child.a", label: "Child A", meta: "active", tone: "normal" }] } },
    { group: "Data & Actions", type: "button", label: "Nav Button", icon: "external_link", defaults: { kind: "control", widgetType: "button", label: "Open Sub-Scope", width: "quarter", action: "pin_and_scope", target_scope: "{scope}.sub", tone: "normal" } },
    { group: "Data & Actions", type: "toolbar", label: "Toolbar", icon: "wrench", defaults: { kind: "control", widgetType: "toolbar", label: "Actions", width: "half", toolbarItems: [{ icon: "edit", label: "Update", action: "append", target_scope: "{scope}", rt: "value:set", variant: "primary" }, { icon: "pin", label: "Feed", action: "pin_and_scope", target_scope: "{scope}.feed" }] } },
  ];

  const builderState = {
    mountEl: null,
    lensName: "My Custom Lens",
    linkedScopes: "",
    tree: [],
    activeTabByUid: {},
    dragPayload: null,
    editingUid: null,
    paletteFilter: "",
  };

  function lensEntryToNode(entry) {
    if (!entry || typeof entry !== "object") return null;
    if (entry.type === "tabs" && Array.isArray(entry.entries)) {
      return {
        uid: uid(),
        kind: "tabs",
        label: entry.label || "Tabs",
        children: entry.entries.map((t) => {
          if (t.type === "panel" || Array.isArray(t.entries)) return lensEntryToNode({ ...t, type: "panel" });
          return { uid: uid(), kind: "panel", label: t.label || "Tab", icon: t.icon || "", children: [lensEntryToNode(t)].filter(Boolean) };
        }),
      };
    }
    if (entry.type === "panel" || entry.type === "block" || Array.isArray(entry.entries)) {
      return {
        uid: uid(),
        kind: "panel",
        label: entry.label || "Panel",
        icon: entry.icon || "",
        dense: Boolean(entry.dense),
        collapsible: entry.collapsible !== false,
        collapsed: Boolean(entry.collapsed),
        children: (entry.entries || []).map(lensEntryToNode).filter(Boolean),
      };
    }
    const w = entry.widget || {};
    const wType = w.type || "default";
    return {
      uid: uid(),
      kind: "control",
      widgetType: wType,
      label: entry.label || entry.bind || "Control",
      icon: entry.icon || w.icon || "",
      bind: entry.bind ? (entry.scope && !String(entry.bind).includes("::") ? `${entry.scope}::${entry.bind}` : normalizeLensBind(entry.bind)) : (entry.scope ? `${entry.scope}::` : ""),
      width: entry.width || w.width || "quarter",
      default_value: entry.default_value,
      tone: entry.tone || w.tone || "normal",
      disabled: Boolean(entry.disabled || w.disabled),
      warn_above: entry.warn_above,
      critical_above: entry.critical_above,
      warn_when: entry.warn_when,
      critical_when: entry.critical_when,
      min: w.min,
      max: w.max,
      step: w.step,
      unit: w.unit,
      options: w.options,
      action: w.action,
      target_scope: w.target_scope,
      rt: w.rt,
      schema: w.schema,
      toolbarItems: w.items,
      cols: w.cols,
      specItems: entry.items,
      columns: w.columns,
    };
  }

  function setLens(lensJson) {
    const lens = lensJson && typeof lensJson === "object" ? lensJson : { name: "Custom Lens", entries: [] };
    builderState.lensName = lens.name || "Custom Lens";
    builderState.linkedScopes = Array.isArray(lens.linked_scopes) ? lens.linked_scopes.join(", ") : "";
    builderState.tree = (lens.entries || []).map(lensEntryToNode).filter(Boolean);
    builderState.activeTabByUid = {};
    render();
  }

  function cloneDefaults(type) {
    const def = PALETTE.find((p) => p.type === type);
    const copy = JSON.parse(JSON.stringify(def.defaults));
    copy.uid = uid();
    if (copy.kind === "tabs" && Array.isArray(copy.children)) {
      copy.children = copy.children.map((c) => ({ ...c, uid: uid(), children: [] }));
    }
    return copy;
  }

  function findNodeAndParent(nodes, targetUid, parent = null) {
    for (let i = 0; i < nodes.length; i++) {
      if (nodes[i].uid === targetUid) return { node: nodes[i], parent, list: nodes, index: i };
      if (Array.isArray(nodes[i].children)) {
        const res = findNodeAndParent(nodes[i].children, targetUid, nodes[i]);
        if (res) return res;
      }
    }
    return null;
  }

  function isDescendant(possibleParent, targetUid) {
    if (!possibleParent || !Array.isArray(possibleParent.children)) return false;
    for (const ch of possibleParent.children) {
      if (ch.uid === targetUid || isDescendant(ch, targetUid)) return true;
    }
    return false;
  }

  function handleDropInto(targetContainerUid) {
    const payload = builderState.dragPayload;
    builderState.dragPayload = null;
    if (!payload) return;

    let itemToInsert = null;
    if (payload.source === "palette") {
      itemToInsert = cloneDefaults(payload.type);
    } else if (payload.source === "node") {
      if (payload.uid === targetContainerUid) return;
      const found = findNodeAndParent(builderState.tree, payload.uid);
      if (!found) return;
      if (targetContainerUid && isDescendant(found.node, targetContainerUid)) return;
      itemToInsert = found.list.splice(found.index, 1)[0];
    }
    if (!itemToInsert) return;

    if (!targetContainerUid) {
      builderState.tree.push(itemToInsert);
    } else {
      const target = findNodeAndParent(builderState.tree, targetContainerUid);
      if (target && Array.isArray(target.node.children)) {
        if (target.node.kind === "tabs" && itemToInsert.kind !== "panel") {
          const activeTabIdx = builderState.activeTabByUid[target.node.uid] ?? 0;
          const tabPanel = target.node.children[activeTabIdx];
          if (tabPanel) tabPanel.children.push(itemToInsert);
        } else {
          target.node.children.push(itemToInsert);
        }
      }
    }
    render();
  }

  function handleDropRelativeTo(targetNodeUid, side) {
    const payload = builderState.dragPayload;
    builderState.dragPayload = null;
    if (!payload || !targetNodeUid) return;

    const targetInfo = findNodeAndParent(builderState.tree, targetNodeUid);
    if (!targetInfo) return;

    let itemToInsert = null;
    if (payload.source === "palette") {
      itemToInsert = cloneDefaults(payload.type);
    } else if (payload.source === "node") {
      if (payload.uid === targetNodeUid) return;
      const srcInfo = findNodeAndParent(builderState.tree, payload.uid);
      if (!srcInfo) return;
      if (isDescendant(srcInfo.node, targetNodeUid)) return;
      itemToInsert = srcInfo.list.splice(srcInfo.index, 1)[0];
    }
    if (!itemToInsert) return;

    const updatedTarget = findNodeAndParent(builderState.tree, targetNodeUid);
    if (!updatedTarget) return;
    const insertIdx = side === "after" ? updatedTarget.index + 1 : updatedTarget.index;
    updatedTarget.list.splice(insertIdx, 0, itemToInsert);
    render();
  }

  function nodeToLensJson(node) {
    if (node.kind === "panel") {
      return {
        type: "panel",
        label: node.label || "Panel",
        ...(node.icon ? { icon: node.icon } : {}),
        ...(node.dense ? { dense: true } : {}),
        ...(node.collapsible === false ? { collapsible: false } : {}),
        ...(node.collapsed ? { collapsed: true } : {}),
        entries: (node.children || []).map(nodeToLensJson),
      };
    }
    if (node.kind === "tabs") {
      return {
        type: "tabs",
        ...(node.label ? { label: node.label } : {}),
        entries: (node.children || []).map(nodeToLensJson),
      };
    }

    const widget = { type: node.widgetType || "default" };
    if (node.widgetType === "dial" || node.widgetType === "slider") {
      if (node.min !== undefined && node.min !== "") widget.min = Number(node.min);
      if (node.max !== undefined && node.max !== "") widget.max = Number(node.max);
      if (node.step !== undefined && node.step !== "") widget.step = Number(node.step);
      if (node.unit) widget.unit = node.unit;
    } else if (node.widgetType === "select" || node.widgetType === "multi_select") {
      widget.options = Array.isArray(node.options) ? node.options : [];
    } else if (node.widgetType === "button") {
      widget.action = node.action || "scope";
      if (node.target_scope) widget.target_scope = node.target_scope;
      if (node.rt) widget.rt = node.rt;
      if (node.schema) widget.schema = node.schema;
    } else if (node.widgetType === "toolbar") {
      widget.items = Array.isArray(node.toolbarItems) ? node.toolbarItems : [];
    } else if (node.widgetType === "spec_sheet") {
      widget.cols = Number(node.cols || 4);
    } else if (node.widgetType === "table") {
      if (Array.isArray(node.columns) && node.columns.length) widget.columns = node.columns;
    } else if (node.widgetType === "timeseries") {
      if (node.unit) widget.unit = node.unit;
    } else if (node.widgetType === "scope_list") {
      widget.action = node.action || "pin_and_scope";
    }

    return {
      ...(node.bind ? { bind: normalizeLensBind(node.bind) } : {}),
      label: node.label || "Control",
      ...(node.icon ? { icon: node.icon } : {}),
      width: node.width || "quarter",
      ...(node.default_value !== undefined && node.default_value !== "" ? { default_value: node.default_value } : {}),
      ...(node.tone && node.tone !== "normal" ? { tone: node.tone } : {}),
      ...(node.disabled ? { disabled: true } : {}),
      ...(node.warn_above !== undefined && node.warn_above !== "" ? { warn_above: Number(node.warn_above) } : {}),
      ...(node.critical_above !== undefined && node.critical_above !== "" ? { critical_above: Number(node.critical_above) } : {}),
      ...(node.warn_when !== undefined && node.warn_when !== "" ? { warn_when: node.warn_when } : {}),
      ...(node.critical_when !== undefined && node.critical_when !== "" ? { critical_when: node.critical_when } : {}),
      ...(node.widgetType === "spec_sheet" ? { items: node.specItems || [] } : {}),
      widget,
    };
  }

  function getLens() {
    const linked = builderState.linkedScopes
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      name: builderState.lensName || "Custom Lens",
      ...(linked.length ? { linked_scopes: linked } : {}),
      entries: builderState.tree.map(nodeToLensJson),
    };
  }

  function renderPaletteHtml() {
    const q = builderState.paletteFilter.trim().toLowerCase();
    const filtered = q
      ? PALETTE.filter((p) => p.label.toLowerCase().includes(q) || p.type.toLowerCase().includes(q) || p.group.toLowerCase().includes(q))
      : PALETTE;
    return filtered
      .map(
        (p) => `
      <div draggable="true" data-palette-type="${p.type}" title="${p.group}: ${p.label}"
        class="lg-surface-alt px-2 py-1.5 flex items-center justify-between gap-1.5 cursor-grab active:cursor-grabbing hover:border-[var(--lg-accent)] transition-colors select-none">
        <div class="flex items-center gap-1.5 min-w-0">
          <span class="lg-accent-text shrink-0">${iconFn(p.icon, { size: 13 })}</span>
          <span class="text-[11px] font-medium truncate">${p.label}</span>
        </div>
        <button type="button" data-quick-add="${p.type}" class="lg-pill text-[10px] px-1.5 py-0 leading-tight shrink-0" title="Add ${p.label}">+</button>
      </div>`
      )
      .join("") || '<div class="col-span-full py-2 text-center text-xs lg-muted">No matching components</div>';
  }

  function renderDesignNode(node) {
    const wCls =
      node.kind === "panel" || node.kind === "tabs" || node.width === "full"
        ? "col-span-12"
        : node.width === "half"
        ? "col-span-12 md:col-span-6"
        : node.width === "sixth"
        ? "col-span-6 md:col-span-2"
        : "col-span-12 md:col-span-3";

    const headerActions = `
      <div class="flex items-center gap-1 shrink-0">
        <button type="button" data-node-cfg="${node.uid}" class="lg-btn lg-btn-secondary p-1" title="Configure block">${iconFn("settings", { size: 13 })}</button>
        <button type="button" data-node-up="${node.uid}" class="lg-btn lg-btn-secondary p-1" title="Move up">${iconFn("chevron_up", { size: 13 })}</button>
        <button type="button" data-node-del="${node.uid}" class="lg-btn lg-btn-secondary p-1" title="Delete block">${iconFn("x", { size: 13 })}</button>
      </div>`;

    if (node.kind === "panel") {
      const inner = (node.children || []).map(renderDesignNode).join("") ||
        `<div class="col-span-12 py-5 text-center text-xs lg-muted border border-dashed rounded-lg" style="border-color:var(--lg-border)">Drop controls or nested panels here</div>`;
      return `
        <div class="${wCls} lg-panel" draggable="true" data-node-drag="${node.uid}">
          <div class="lg-panel-hdr px-3 py-2 flex items-center justify-between gap-2 cursor-grab">
            <div class="flex items-center gap-2 min-w-0">
              <span class="lg-muted">${iconFn("grip_vertical", { size: 14 })}</span>
              ${node.icon ? `<span class="lg-accent-text">${iconFn(node.icon, { size: 14 })}</span>` : ""}
              <span class="text-xs font-semibold truncate">${node.label || "Panel"}</span>
              <span class="lg-pill text-[10px]">panel${node.dense ? " · dense" : ""}</span>
            </div>
            ${headerActions}
          </div>
          <div class="p-3 grid grid-cols-1 md:grid-cols-12 gap-2.5 min-h-[70px]" data-drop-zone="${node.uid}">${inner}</div>
        </div>`;
    }

    if (node.kind === "tabs") {
      const tabs = node.children || [];
      const activeIdx = Math.min(Math.max(0, builderState.activeTabByUid[node.uid] ?? 0), Math.max(0, tabs.length - 1));
      const activeTab = tabs[activeIdx];
      const tabBar = tabs
        .map(
          (t, i) => `
        <button type="button" data-builder-tab="${node.uid}:${i}" class="lg-pill inline-flex items-center gap-1 ${i === activeIdx ? "lg-pill-on" : ""}">
          ${t.icon ? iconFn(t.icon, { size: 12 }) : ""}<span>${t.label || "Tab " + (i + 1)}</span>
        </button>`
        )
        .join("");
      const activeBody = activeTab
        ? renderDesignNode(activeTab)
        : `<div class="col-span-12 py-4 text-center text-xs lg-muted">Click + Tab to add a tab panel</div>`;
      return `
        <div class="${wCls} lg-panel p-3 space-y-2.5" draggable="true" data-node-drag="${node.uid}">
          <div class="flex flex-wrap items-center justify-between gap-2 pb-2" style="border-bottom:var(--lg-bw) solid var(--lg-border)">
            <div class="flex flex-wrap items-center gap-1.5">
              <span class="lg-muted cursor-grab">${iconFn("grip_vertical", { size: 14 })}</span>
              ${tabBar}
              <button type="button" data-add-tab="${node.uid}" class="lg-pill text-[10px]">+ Tab</button>
            </div>
            ${headerActions}
          </div>
          <div class="grid grid-cols-1 md:grid-cols-12 gap-2.5">${activeBody}</div>
        </div>`;
    }

    return `
      <div class="${wCls} lg-tone-box p-2.5 flex flex-col justify-between gap-2 cursor-grab" draggable="true" data-node-drag="${node.uid}">
        <div class="flex items-start justify-between gap-1.5">
          <div class="flex items-center gap-1.5 min-w-0">
            <span class="lg-muted shrink-0">${iconFn("grip_vertical", { size: 13 })}</span>
            ${node.icon ? `<span class="lg-accent-text shrink-0">${iconFn(node.icon, { size: 13 })}</span>` : ""}
            <span class="text-xs font-semibold truncate">${node.label || "Control"}</span>
          </div>
          ${headerActions}
        </div>
        <div class="flex flex-wrap items-center gap-1 text-[10px] mono lg-muted">
          <span class="lg-pill">${node.widgetType}</span>
          <span class="lg-pill">${node.width || "quarter"}</span>
          ${node.bind ? `<span class="truncate max-w-[140px]" title="${node.bind}">${node.bind}</span>` : ""}
        </div>
      </div>`;
  }

  function openBlockConfig(targetUid) {
    const found = findNodeAndParent(builderState.tree, targetUid);
    if (!found) return;
    builderState.editingUid = targetUid;
    const n = found.node;
    const body = document.getElementById("cfgModalBody");
    if (!body) return;
    const isContainer = n.kind === "panel" || n.kind === "tabs";

    let extraHtml = "";
    if (n.kind === "panel") {
      extraHtml = `
        <div class="flex flex-wrap gap-4 pt-1">
          <label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgDense" type="checkbox" ${n.dense ? "checked" : ""}/> Dense padding</label>
          <label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgCollapsed" type="checkbox" ${n.collapsed ? "checked" : ""}/> Collapsed by default</label>
        </div>`;
    } else if (!isContainer) {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          <div><label class="block text-xs lg-muted mb-1">Bind (::var, .sub::var, scope::var, scope/id::var)</label><input id="cfgBind" class="lg-input mono" value="${n.bind || ""}"/></div>
          <div><label class="block text-xs lg-muted mb-1">Width</label>
            <select id="cfgWidth" class="lg-input mono">
              ${["sixth", "quarter", "half", "full"].map((w) => `<option value="${w}" ${n.width === w ? "selected" : ""}>${w}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Default Value (JSON or string)</label><input id="cfgDefault" class="lg-input mono" value="${typeof n.default_value === "object" ? JSON.stringify(n.default_value) : (n.default_value ?? "")}"/></div>
          <div><label class="block text-xs lg-muted mb-1">Base Tone</label>
            <select id="cfgTone" class="lg-input mono">
              ${["normal", "warn", "critical", "disabled"].map((t) => `<option value="${t}" ${(n.tone || "normal") === t ? "selected" : ""}>${t}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Warn Above</label><input id="cfgWarnAbove" type="number" class="lg-input mono" value="${n.warn_above ?? ""}"/></div>
          <div><label class="block text-xs lg-muted mb-1">Critical Above</label><input id="cfgCritAbove" type="number" class="lg-input mono" value="${n.critical_above ?? ""}"/></div>
        </div>`;
      if (n.widgetType === "dial" || n.widgetType === "slider") {
        extraHtml += `
          <div class="grid grid-cols-4 gap-2 pt-1">
            <div><label class="block text-[11px] lg-muted mb-1">Min</label><input id="cfgMin" type="number" class="lg-input mono" value="${n.min ?? 0}"/></div>
            <div><label class="block text-[11px] lg-muted mb-1">Max</label><input id="cfgMax" type="number" class="lg-input mono" value="${n.max ?? 100}"/></div>
            <div><label class="block text-[11px] lg-muted mb-1">Step</label><input id="cfgStep" type="number" class="lg-input mono" value="${n.step ?? 1}"/></div>
            <div><label class="block text-[11px] lg-muted mb-1">Unit</label><input id="cfgUnit" class="lg-input mono" value="${n.unit ?? ""}"/></div>
          </div>`;
      } else if (n.widgetType === "button") {
        extraHtml += `
          <div class="grid grid-cols-3 gap-2 pt-1">
            <div><label class="block text-[11px] lg-muted mb-1">Action</label>
              <select id="cfgBtnAction" class="lg-input mono">
                ${["scope", "pin_and_scope", "append"].map((a) => `<option value="${a}" ${n.action === a ? "selected" : ""}>${a}</option>`).join("")}
              </select>
            </div>
            <div><label class="block text-[11px] lg-muted mb-1">Target Scope</label><input id="cfgTargetScope" class="lg-input mono" value="${n.target_scope ?? ""}"/></div>
            <div><label class="block text-[11px] lg-muted mb-1">Record Type (rt)</label><input id="cfgRt" class="lg-input mono" value="${n.rt ?? ""}"/></div>
          </div>`;
      } else if (n.widgetType === "select" || n.widgetType === "multi_select") {
        extraHtml += `<div><label class="block text-xs lg-muted mb-1">Options (comma-separated)</label><input id="cfgOptions" class="lg-input mono" value="${(n.options || []).join(", ")}"/></div>`;
      }
    }

    body.innerHTML = `
      <div class="grid grid-cols-2 gap-3">
        <div><label class="block text-xs lg-muted mb-1">Label</label><input id="cfgLabel" class="lg-input" value="${n.label || ""}"/></div>
        <div><label class="block text-xs lg-muted mb-1">Icon Name (from icons.js)</label><input id="cfgIcon" class="lg-input mono" placeholder="e.g. thermometer, zap, pin" value="${n.icon || ""}"/></div>
      </div>
      ${extraHtml}
    `;
    document.getElementById("cfgModal")?.classList.remove("hidden");
  }

  function saveBlockConfig() {
    const found = findNodeAndParent(builderState.tree, builderState.editingUid);
    if (!found) return;
    const n = found.node;
    n.label = document.getElementById("cfgLabel")?.value ?? n.label;
    n.icon = document.getElementById("cfgIcon")?.value.trim() ?? n.icon;

    if (n.kind === "panel") {
      n.dense = Boolean(document.getElementById("cfgDense")?.checked);
      n.collapsed = Boolean(document.getElementById("cfgCollapsed")?.checked);
    } else if (n.kind === "control") {
      n.bind = normalizeLensBind(document.getElementById("cfgBind")?.value ?? n.bind);
      n.width = document.getElementById("cfgWidth")?.value ?? n.width;
      const rawDef = document.getElementById("cfgDefault")?.value ?? "";
      try {
        n.default_value = rawDef === "" ? "" : JSON.parse(rawDef);
      } catch (_) {
        n.default_value = rawDef;
      }
      n.tone = document.getElementById("cfgTone")?.value ?? "normal";
      n.disabled = n.tone === "disabled";
      n.warn_above = document.getElementById("cfgWarnAbove")?.value ?? "";
      n.critical_above = document.getElementById("cfgCritAbove")?.value ?? "";

      if (n.widgetType === "dial" || n.widgetType === "slider") {
        n.min = document.getElementById("cfgMin")?.value;
        n.max = document.getElementById("cfgMax")?.value;
        n.step = document.getElementById("cfgStep")?.value;
        n.unit = document.getElementById("cfgUnit")?.value.trim();
      } else if (n.widgetType === "button") {
        n.action = document.getElementById("cfgBtnAction")?.value;
        n.target_scope = document.getElementById("cfgTargetScope")?.value.trim();
        n.rt = document.getElementById("cfgRt")?.value.trim();
      } else if (n.widgetType === "select" || n.widgetType === "multi_select") {
        n.options = (document.getElementById("cfgOptions")?.value || "").split(",").map((s) => s.trim()).filter(Boolean);
      }
    }

    document.getElementById("cfgModal")?.classList.add("hidden");
    render();
  }

  function render() {
    const el = builderState.mountEl;
    if (!el) return;
    const body = builderState.tree.map(renderDesignNode).join("") ||
      `<div class="col-span-12 py-10 text-center text-xs lg-muted border border-dashed rounded-xl" style="border-color:var(--lg-border)">Drag a Panel, Tabs Group, or Control here</div>`;

    el.innerHTML = `
      <div class="space-y-3">
        <div class="lg-surface-alt p-3 space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-xs font-semibold">Blocks Palette</span>
            <input id="lbPaletteSearch" type="text" value="${builderState.paletteFilter}" placeholder="Filter components (dial, table, tab...)"
              class="lg-input mono w-full sm:w-64" />
          </div>
          <div id="lbPaletteGrid" class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-6 gap-1.5 max-h-32 overflow-y-auto">${renderPaletteHtml()}</div>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <input id="lbLensName" type="text" value="${builderState.lensName}" placeholder="Lens Name" class="lg-input" />
          <input id="lbLinkedScopes" type="text" value="${builderState.linkedScopes}" placeholder="Linked Scopes (e.g. {scope}.feed)" class="lg-input mono" />
        </div>
        <div id="lbCanvasDrop" class="grid grid-cols-1 md:grid-cols-12 gap-2.5 min-h-[220px]" data-drop-zone="">${body}</div>
      </div>`;

    el.querySelector("#lbLensName")?.addEventListener("input", (e) => { builderState.lensName = e.target.value; });
    el.querySelector("#lbLinkedScopes")?.addEventListener("input", (e) => { builderState.linkedScopes = e.target.value; });
    el.querySelector("#lbPaletteSearch")?.addEventListener("input", (e) => {
      builderState.paletteFilter = e.target.value;
      const grid = el.querySelector("#lbPaletteGrid");
      if (grid) {
        grid.innerHTML = renderPaletteHtml();
        wirePalette(el);
      }
    });
    wirePalette(el);
    wireCanvas(el);
  }

  function wirePalette(el) {
    el.querySelectorAll("[data-palette-type]").forEach((card) => {
      card.addEventListener("dragstart", (e) => {
        builderState.dragPayload = { source: "palette", type: card.dataset.paletteType };
        e.dataTransfer.effectAllowed = "copy";
      });
    });
    el.querySelectorAll("[data-quick-add]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        builderState.dragPayload = { source: "palette", type: btn.dataset.quickAdd };
        const firstPanel = builderState.tree.find((n) => n.kind === "panel");
        handleDropInto(firstPanel ? firstPanel.uid : null);
      });
    });
  }

  function wireCanvas(el) {
    el.querySelectorAll("[data-node-drag]").forEach((nodeEl) => {
      nodeEl.addEventListener("dragstart", (e) => {
        e.stopPropagation();
        builderState.dragPayload = { source: "node", uid: nodeEl.dataset.nodeDrag };
        e.dataTransfer.effectAllowed = "move";
      });
      nodeEl.addEventListener("dragover", (e) => {
        const p = builderState.dragPayload;
        if (!p || (p.source === "node" && p.uid === nodeEl.dataset.nodeDrag)) return;
        e.preventDefault();
        e.stopPropagation();
        const rect = nodeEl.getBoundingClientRect();
        const isFullRow = rect.width > 520;
        const before = isFullRow ? e.clientY < rect.top + rect.height / 2 : e.clientX < rect.left + rect.width / 2;
        nodeEl.dataset.dropSide = before ? "before" : "after";
        nodeEl.style.boxShadow = isFullRow
          ? (before ? "0 -3px 0 0 var(--lg-accent)" : "0 3px 0 0 var(--lg-accent)")
          : (before ? "-3px 0 0 0 var(--lg-accent)" : "3px 0 0 0 var(--lg-accent)");
      });
      nodeEl.addEventListener("dragleave", () => {
        nodeEl.style.boxShadow = "";
        delete nodeEl.dataset.dropSide;
      });
      nodeEl.addEventListener("drop", (e) => {
        const p = builderState.dragPayload;
        if (!p || (p.source === "node" && p.uid === nodeEl.dataset.nodeDrag)) return;
        e.preventDefault();
        e.stopPropagation();
        const side = nodeEl.dataset.dropSide || "before";
        nodeEl.style.boxShadow = "";
        delete nodeEl.dataset.dropSide;
        handleDropRelativeTo(nodeEl.dataset.nodeDrag, side);
      });
    });

    el.querySelectorAll("[data-drop-zone]").forEach((zone) => {
      zone.addEventListener("dragover", (e) => {
        e.preventDefault();
        e.stopPropagation();
        zone.style.outline = "2px dashed var(--lg-accent)";
      });
      zone.addEventListener("dragleave", () => { zone.style.outline = ""; });
      zone.addEventListener("drop", (e) => {
        e.preventDefault();
        e.stopPropagation();
        zone.style.outline = "";
        handleDropInto(zone.dataset.dropZone || null);
      });
    });

    el.querySelectorAll("[data-node-cfg]").forEach((btn) => {
      btn.addEventListener("click", (e) => { e.stopPropagation(); openBlockConfig(btn.dataset.nodeCfg); });
    });
    el.querySelectorAll("[data-node-del]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const found = findNodeAndParent(builderState.tree, btn.dataset.nodeDel);
        if (found) { found.list.splice(found.index, 1); render(); }
      });
    });
    el.querySelectorAll("[data-node-up]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const found = findNodeAndParent(builderState.tree, btn.dataset.nodeUp);
        if (found && found.index > 0) {
          const [item] = found.list.splice(found.index, 1);
          found.list.splice(found.index - 1, 0, item);
          render();
        }
      });
    });
    el.querySelectorAll("[data-builder-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const [tUid, idx] = btn.dataset.builderTab.split(":");
        builderState.activeTabByUid[tUid] = Number(idx);
        render();
      });
    });
    el.querySelectorAll("[data-add-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const found = findNodeAndParent(builderState.tree, btn.dataset.addTab);
        if (found) {
          const n = found.node.children.length + 1;
          found.node.children.push({ uid: uid(), kind: "panel", label: `Tab ${n}`, icon: "layers", children: [] });
          builderState.activeTabByUid[found.node.uid] = n - 1;
          render();
        }
      });
    });
  }

  function mount(containerEl, initialLens) {
    builderState.mountEl = containerEl;
    setLens(initialLens);
  }

  document.addEventListener("DOMContentLoaded", () => {
    document.getElementById("saveCfgBtn")?.addEventListener("click", saveBlockConfig);
    document.getElementById("closeCfgModalBtn")?.addEventListener("click", () => {
      document.getElementById("cfgModal")?.classList.add("hidden");
    });
  });

  global.LGatewayLensBuilder = { mount, setLens, getLens };
})(window);
