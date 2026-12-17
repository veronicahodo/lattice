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

  const esc = (v) =>
    String(v ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");

  const PALETTE = [
    { group: "Containers", type: "panel", label: "Panel", icon: "layout", defaults: { kind: "panel", label: "New Panel", icon: "layers", dense: false, collapsible: true, collapsed: false, children: [] } },
    { group: "Containers", type: "tabs", label: "Tabs Group", icon: "columns", defaults: { kind: "tabs", label: "Tabs", children: [{ uid: uid(), kind: "panel", label: "Tab 1", icon: "rhex", children: [] }] } },
    { group: "Inputs & Gauges", type: "input", label: "Text / Number", icon: "edit", defaults: { kind: "control", widgetType: "input", dataType: "string", label: "Field", bind: "::key.name", width: "quarter", default_value: "value" } },
    { group: "Inputs & Gauges", type: "textarea", label: "Textarea", icon: "file_text", defaults: { kind: "control", widgetType: "textarea", label: "Notes", bind: "notes", width: "full", default_value: "" } },
    { group: "Inputs & Gauges", type: "dial", label: "Dial Gauge", icon: "gauge", defaults: { kind: "control", widgetType: "dial", dataType: "number", label: "Temperature", bind: "::sensor.temp_c", icon: "thermometer", width: "quarter", default_value: 72, min: 0, max: 140, step: 1, unit: "°C", warn_above: 85, critical_above: 105 } },
    { group: "Inputs & Gauges", type: "slider", label: "Slider", icon: "sliders", defaults: { kind: "control", widgetType: "slider", dataType: "number", label: "Speed", bind: "::motor.rpm", width: "quarter", default_value: 1800, min: 0, max: 6000, step: 50 } },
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
    const wType = w.type || "input";
    const inferredType =
      entry.kind ||
      entry.data_type ||
      w.data_type ||
      (typeof entry.default_value === "number"
        ? (Number.isInteger(entry.default_value) ? "number" : "float")
        : typeof entry.default_value === "boolean"
        ? "boolean"
        : entry.default_value !== null && typeof entry.default_value === "object"
        ? "json"
        : (wType === "dial" || wType === "slider" ? "number" : "string"));
    return {
      uid: uid(),
      kind: "control",
      widgetType: wType,
      dataType: inferredType === "text" ? "string" : inferredType,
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
      rows: w.rows,
      single: Boolean(w.single),
      blob_prefix: w.blob_prefix,
      variant: w.variant,
      cols: w.cols,
      specItems: entry.items || w.items,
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

    const widget = { type: node.widgetType || "input" };
    if (node.widgetType === "dial" || node.widgetType === "slider") {
      if (node.min !== undefined && node.min !== "") widget.min = Number(node.min);
      if (node.max !== undefined && node.max !== "") widget.max = Number(node.max);
      if (node.step !== undefined && node.step !== "") widget.step = Number(node.step);
      if (node.unit) widget.unit = node.unit;
    } else if (node.widgetType === "textarea") {
      if (node.rows !== undefined && node.rows !== "") widget.rows = Number(node.rows);
    } else if (node.widgetType === "datetime") {
      if (node.unit) widget.unit = node.unit;
    } else if (node.widgetType === "select" || node.widgetType === "multi_select") {
      widget.options = Array.isArray(node.options) ? node.options : [];
    } else if (node.widgetType === "button") {
      widget.action = node.action || "scope";
      if (node.variant) widget.variant = node.variant;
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
    } else if (node.widgetType === "image_gallery" || node.widgetType === "video_player") {
      if (node.single) widget.single = true;
      if (node.blob_prefix) widget.blob_prefix = node.blob_prefix;
    } else if (node.widgetType === "scope_list") {
      widget.action = node.action || "pin_and_scope";
    }

    return {
      ...(node.bind ? { bind: normalizeLensBind(node.bind) } : {}),
      label: node.label || "Control",
      ...(node.dataType ? { kind: node.dataType } : {}),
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
        : node.width === "third"
        ? "col-span-12 md:col-span-4"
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
          ${node.dataType ? `<span class="lg-pill">${node.dataType}</span>` : ""}
          <span class="lg-pill">${node.width || "quarter"}</span>
          ${node.bind ? `<span class="truncate max-w-[140px]" title="${node.bind}">${node.bind}</span>` : ""}
        </div>
      </div>`;
  }

  function renderSpecItemRow(it = {}) {
    return `
      <div class="lg-surface-alt p-2 grid grid-cols-12 gap-1.5 items-center" data-spec-row>
        <input data-spec-label placeholder="Label" class="lg-input col-span-3 text-xs" value="${esc(it.label || "")}" />
        <input data-spec-bind placeholder="::var" class="lg-input mono col-span-3 text-xs" value="${esc(it.bind || "")}" />
        <input data-spec-val placeholder="Value" class="lg-input mono col-span-2 text-xs" value="${esc(it.default_value ?? "")}" />
        <input data-spec-unit placeholder="Unit" class="lg-input mono col-span-1 text-xs" value="${esc(it.unit || "")}" />
        <select data-spec-tone class="lg-input mono col-span-2 text-xs">
          ${["normal", "warn", "critical"].map((t) => `<option value="${t}" ${(it.tone || "normal") === t ? "selected" : ""}>${t}</option>`).join("")}
        </select>
        <button type="button" data-row-remove class="lg-btn lg-btn-secondary px-2 py-1 text-xs col-span-1">&times;</button>
      </div>`;
  }

  function renderToolbarItemRow(it = {}) {
    return `
      <div class="lg-surface-alt p-2 grid grid-cols-12 gap-1.5 items-center" data-tb-row>
        <input data-tb-label placeholder="Label" class="lg-input col-span-2 text-xs" value="${esc(it.label || "")}" />
        <input data-tb-icon placeholder="Icon" class="lg-input mono col-span-2 text-xs" value="${esc(it.icon || "")}" />
        <select data-tb-action class="lg-input mono col-span-2 text-xs">
          ${["scope", "pin_and_scope", "append"].map((a) => `<option value="${a}" ${(it.action || "scope") === a ? "selected" : ""}>${a}</option>`).join("")}
        </select>
        <input data-tb-scope placeholder="Target scope" class="lg-input mono col-span-3 text-xs" value="${esc(it.target_scope || "")}" />
        <input data-tb-rt placeholder="rt" class="lg-input mono col-span-1 text-xs" value="${esc(it.rt || "")}" />
        <select data-tb-variant class="lg-input mono col-span-1 text-xs">
          ${["secondary", "primary"].map((v) => `<option value="${v}" ${(it.variant || "secondary") === v ? "selected" : ""}>${v === "primary" ? "pri" : "sec"}</option>`).join("")}
        </select>
        <button type="button" data-row-remove class="lg-btn lg-btn-secondary px-2 py-1 text-xs col-span-1">&times;</button>
      </div>`;
  }

  function openBlockConfig(targetUid) {
    const found = findNodeAndParent(builderState.tree, targetUid);
    if (!found) return;
    builderState.editingUid = targetUid;
    const n = found.node;
    const body = document.getElementById("cfgModalBody");
    if (!body) return;
    const wt = n.widgetType || "input";

    const widthSelect = `
      <div><label class="block text-xs lg-muted mb-1">Width</label>
        <select id="cfgWidth" class="lg-input mono">
          ${["sixth", "quarter", "third", "half", "full"].map((w) => `<option value="${w}" ${n.width === w ? "selected" : ""}>${w}</option>`).join("")}
        </select>
      </div>`;

    const toneSelect = `
      <div><label class="block text-xs lg-muted mb-1">Base Tone</label>
        <select id="cfgTone" class="lg-input mono">
          ${["normal", "warn", "critical", "disabled"].map((t) => `<option value="${t}" ${(n.tone || "normal") === t ? "selected" : ""}>${t}</option>`).join("")}
        </select>
      </div>`;

    const bindInput = `
      <div><label class="block text-xs lg-muted mb-1">Bind (::var, .sub::var, scope::var)</label>
        <input id="cfgBind" class="lg-input mono" value="${esc(n.bind || "")}" />
      </div>`;

    const thresholdsHtml = `
      <div class="grid grid-cols-2 gap-3">
        <div><label class="block text-xs lg-muted mb-1">Warn Above</label><input id="cfgWarnAbove" type="number" step="any" class="lg-input mono" value="${esc(n.warn_above ?? "")}" /></div>
        <div><label class="block text-xs lg-muted mb-1">Critical Above</label><input id="cfgCritAbove" type="number" step="any" class="lg-input mono" value="${esc(n.critical_above ?? "")}" /></div>
      </div>`;

    let extraHtml = "";
    if (n.kind === "panel") {
      extraHtml = `
        <div class="flex flex-wrap gap-4 pt-1">
          <label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgDense" type="checkbox" ${n.dense ? "checked" : ""}/> Dense padding</label>
          <label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgCollapsible" type="checkbox" ${n.collapsible !== false ? "checked" : ""}/> Collapsible</label>
          <label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgCollapsed" type="checkbox" ${n.collapsed ? "checked" : ""}/> Collapsed by default</label>
        </div>`;
    } else if (n.kind === "tabs") {
      extraHtml = `<div class="text-xs lg-muted">Use the <span class="mono">+ Tab</span> button on the canvas to add tab panels.</div>`;
    } else if (wt === "input" || wt === "default") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Data Type</label>
            <select id="cfgDataType" class="lg-input mono">
              ${[
                ["string", "string"],
                ["number", "number (int)"],
                ["float", "float"],
                ["boolean", "boolean"],
                ["json", "json"],
                ["pubkey", "pubkey"],
                ["pubkey_list", "pubkey_list"],
              ].map(([val, lbl]) => `<option value="${val}" ${(n.dataType || "string") === val ? "selected" : ""}>${lbl}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Default Value</label><input id="cfgDefault" class="lg-input mono" value="${esc(typeof n.default_value === "object" ? JSON.stringify(n.default_value) : (n.default_value ?? ""))}" /></div>
          ${toneSelect}
        </div>
        ${thresholdsHtml}`;
    } else if (wt === "textarea") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Data Type</label>
            <select id="cfgDataType" class="lg-input mono">
              ${[["string", "string"], ["json", "json"], ["pubkey_list", "pubkey_list"]].map(([val, lbl]) => `<option value="${val}" ${(n.dataType || "string") === val ? "selected" : ""}>${lbl}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Rows</label><input id="cfgRows" type="number" min="2" max="20" class="lg-input mono" value="${esc(n.rows ?? 3)}" /></div>
          ${toneSelect}
        </div>
        <div><label class="block text-xs lg-muted mb-1">Default Content</label><textarea id="cfgDefault" rows="3" class="lg-input mono text-xs">${esc(typeof n.default_value === "object" ? JSON.stringify(n.default_value, null, 2) : (n.default_value ?? ""))}</textarea></div>`;
    } else if (wt === "dial" || wt === "slider") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Numeric Type</label>
            <select id="cfgDataType" class="lg-input mono">
              ${[["number", "number (int)"], ["float", "float"]].map(([val, lbl]) => `<option value="${val}" ${(n.dataType || "number") === val ? "selected" : ""}>${lbl}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Default Value</label><input id="cfgDefault" type="number" step="any" class="lg-input mono" value="${esc(n.default_value ?? 0)}" /></div>
          ${toneSelect}
        </div>
        <div class="grid grid-cols-4 gap-2">
          <div><label class="block text-[11px] lg-muted mb-1">Min</label><input id="cfgMin" type="number" step="any" class="lg-input mono" value="${esc(n.min ?? 0)}" /></div>
          <div><label class="block text-[11px] lg-muted mb-1">Max</label><input id="cfgMax" type="number" step="any" class="lg-input mono" value="${esc(n.max ?? 100)}" /></div>
          <div><label class="block text-[11px] lg-muted mb-1">Step</label><input id="cfgStep" type="number" step="any" class="lg-input mono" value="${esc(n.step ?? 1)}" /></div>
          <div><label class="block text-[11px] lg-muted mb-1">Unit</label><input id="cfgUnit" class="lg-input mono" value="${esc(n.unit ?? "")}" /></div>
        </div>
        ${thresholdsHtml}`;
    } else if (wt === "toggle") {
      const defBool = Boolean(n.default_value);
      const ww = n.warn_when === true ? "true" : n.warn_when === false ? "false" : "";
      const cw = n.critical_when === true ? "true" : n.critical_when === false ? "false" : "";
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Default State</label>
            <select id="cfgDefault" class="lg-input mono">
              <option value="false" ${!defBool ? "selected" : ""}>false (Off)</option>
              <option value="true" ${defBool ? "selected" : ""}>true (On)</option>
            </select>
          </div>
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">Warn When</label>
            <select id="cfgWarnWhen" class="lg-input mono">
              <option value="" ${ww === "" ? "selected" : ""}>None</option>
              <option value="true" ${ww === "true" ? "selected" : ""}>true</option>
              <option value="false" ${ww === "false" ? "selected" : ""}>false</option>
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Critical When</label>
            <select id="cfgCritWhen" class="lg-input mono">
              <option value="" ${cw === "" ? "selected" : ""}>None</option>
              <option value="true" ${cw === "true" ? "selected" : ""}>true</option>
              <option value="false" ${cw === "false" ? "selected" : ""}>false</option>
            </select>
          </div>
        </div>`;
    } else if (wt === "select" || wt === "multi_select") {
      const defStr = Array.isArray(n.default_value) ? n.default_value.join(", ") : (n.default_value ?? "");
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">${wt === "multi_select" ? "Default Selected (comma-separated)" : "Default Option"}</label><input id="cfgDefault" class="lg-input mono" value="${esc(defStr)}" /></div>
        </div>
        <div><label class="block text-xs lg-muted mb-1">Options (comma-separated)</label><input id="cfgOptions" class="lg-input mono" value="${esc((n.options || []).join(", "))}" /></div>`;
    } else if (wt === "tag_chips") {
      const tagsStr = Array.isArray(n.default_value) ? n.default_value.join(", ") : (n.default_value ?? "");
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">Default Tags (comma-separated)</label><input id="cfgDefault" class="lg-input mono" placeholder="tag-a, tag-b" value="${esc(tagsStr)}" /></div>
        </div>`;
    } else if (wt === "datetime") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Time Unit</label>
            <select id="cfgUnit" class="lg-input mono">
              <option value="gt" ${(n.unit || "gt") !== "ms" ? "selected" : ""}>Genesis Time (micromarks)</option>
              <option value="ms" ${n.unit === "ms" ? "selected" : ""}>Unix Epoch (ms)</option>
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Default Timestamp</label><input id="cfgDefault" type="number" class="lg-input mono" value="${esc(n.default_value ?? 0)}" /></div>
          ${toneSelect}
        </div>`;
    } else if (wt === "key_picker" || wt === "file_base64") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">${wt === "key_picker" ? "Default Pubkey (base64url)" : "Default Blob / Base64url"}</label><input id="cfgDefault" class="lg-input mono" value="${esc(n.default_value ?? "")}" /></div>
        </div>`;
    } else if (wt === "spec_sheet") {
      const rowsHtml = (n.specItems || []).map(renderSpecItemRow).join("") || renderSpecItemRow({});
      extraHtml = `
        <div class="grid grid-cols-3 gap-3">
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Grid Columns</label>
            <select id="cfgCols" class="lg-input mono">
              ${[2, 3, 4, 6].map((c) => `<option value="${c}" ${Number(n.cols || 4) === c ? "selected" : ""}>${c} columns</option>`).join("")}
            </select>
          </div>
          ${toneSelect}
        </div>
        <div class="space-y-2 pt-1">
          <div class="flex items-center justify-between">
            <span class="text-xs font-semibold">Spec Items</span>
            <button type="button" id="addSpecRowBtn" class="lg-pill text-[11px]">+ Add Spec Item</button>
          </div>
          <div id="specRowsWrap" class="space-y-1.5">${rowsHtml}</div>
        </div>`;
    } else if (wt === "table") {
      const colsStr = (n.columns || []).map((c) => (typeof c === "string" ? c : `${c.key}:${c.label}`)).join(", ");
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">Columns (key:Label, comma-separated)</label><input id="cfgTableCols" class="lg-input mono" value="${esc(colsStr)}" /></div>
        </div>
        <div><label class="block text-xs lg-muted mb-1">Default Rows (JSON array)</label><textarea id="cfgDefault" rows="4" class="lg-input mono text-xs">${esc(JSON.stringify(Array.isArray(n.default_value) ? n.default_value : [], null, 2))}</textarea></div>`;
    } else if (wt === "timeseries") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Unit</label><input id="cfgUnit" class="lg-input mono" value="${esc(n.unit ?? "")}" /></div>
          ${toneSelect}
        </div>
        ${thresholdsHtml}`;
    } else if (wt === "image_gallery" || wt === "video_player") {
      const defMedia = Array.isArray(n.default_value) ? n.default_value.join(", ") : (n.default_value ?? "");
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Blob Prefix</label><input id="cfgBlobPrefix" class="lg-input mono" value="${esc(n.blob_prefix || "/blob/")}" /></div>
          ${toneSelect}
        </div>
        ${wt === "image_gallery" ? `<label class="inline-flex items-center gap-1.5 text-xs"><input id="cfgSingleMedia" type="checkbox" ${n.single ? "checked" : ""}/> Single image mode</label>` : ""}
        <div><label class="block text-xs lg-muted mb-1">Default Tickets / URLs (comma-separated)</label><input id="cfgDefault" class="lg-input mono" value="${esc(defMedia)}" /></div>`;
    } else if (wt === "markrhex") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
        </div>
        <div><label class="block text-xs lg-muted mb-1">MarkRhex / Markdown Content</label><textarea id="cfgDefault" rows="5" class="lg-input mono text-xs">${esc(n.default_value ?? "")}</textarea></div>`;
    } else if (wt === "qr_code") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">QR Payload / URI</label><input id="cfgDefault" class="lg-input mono" value="${esc(n.default_value ?? "")}" /></div>
        </div>`;
    } else if (wt === "scope_list") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${bindInput}
          ${widthSelect}
          <div><label class="block text-xs lg-muted mb-1">Click Action</label>
            <select id="cfgBtnAction" class="lg-input mono">
              ${["pin_and_scope", "scope"].map((a) => `<option value="${a}" ${(n.action || "pin_and_scope") === a ? "selected" : ""}>${a}</option>`).join("")}
            </select>
          </div>
          ${toneSelect}
        </div>
        <div><label class="block text-xs lg-muted mb-1">Default Scopes (JSON array)</label><textarea id="cfgDefault" rows="4" class="lg-input mono text-xs">${esc(JSON.stringify(Array.isArray(n.default_value) ? n.default_value : [], null, 2))}</textarea></div>`;
    } else if (wt === "button") {
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${widthSelect}
          ${toneSelect}
          <div><label class="block text-xs lg-muted mb-1">Action</label>
            <select id="cfgBtnAction" class="lg-input mono">
              ${["scope", "pin_and_scope", "append"].map((a) => `<option value="${a}" ${(n.action || "scope") === a ? "selected" : ""}>${a}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Variant</label>
            <select id="cfgBtnVariant" class="lg-input mono">
              ${["primary", "secondary"].map((v) => `<option value="${v}" ${(n.variant || "primary") === v ? "selected" : ""}>${v}</option>`).join("")}
            </select>
          </div>
          <div><label class="block text-xs lg-muted mb-1">Target Scope</label><input id="cfgTargetScope" class="lg-input mono" value="${esc(n.target_scope ?? "")}" /></div>
          <div><label class="block text-xs lg-muted mb-1">Record Type (rt)</label><input id="cfgRt" class="lg-input mono" value="${esc(n.rt ?? "")}" /></div>
          <div class="col-span-2"><label class="block text-xs lg-muted mb-1">Schema (optional)</label><input id="cfgSchema" class="lg-input mono" value="${esc(n.schema ?? "")}" /></div>
        </div>`;
    } else if (wt === "toolbar") {
      const rowsHtml = (n.toolbarItems || []).map(renderToolbarItemRow).join("") || renderToolbarItemRow({});
      extraHtml = `
        <div class="grid grid-cols-2 gap-3">
          ${widthSelect}
          ${toneSelect}
        </div>
        <div class="space-y-2 pt-1">
          <div class="flex items-center justify-between">
            <span class="text-xs font-semibold">Toolbar Buttons</span>
            <button type="button" id="addTbRowBtn" class="lg-pill text-[11px]">+ Add Button</button>
          </div>
          <div id="tbRowsWrap" class="space-y-1.5">${rowsHtml}</div>
        </div>`;
    }

    body.innerHTML = `
      <div class="grid grid-cols-2 gap-3">
        <div><label class="block text-xs lg-muted mb-1">Label</label><input id="cfgLabel" class="lg-input" value="${esc(n.label || "")}" /></div>
        <div><label class="block text-xs lg-muted mb-1">Icon Name (from icons.js)</label><input id="cfgIcon" class="lg-input mono" placeholder="e.g. thermometer, zap, pin" value="${esc(n.icon || "")}" /></div>
      </div>
      ${extraHtml}
    `;

    body.querySelectorAll("[data-row-remove]").forEach((btn) => {
      btn.addEventListener("click", () => btn.closest("[data-spec-row], [data-tb-row]")?.remove());
    });
    document.getElementById("addSpecRowBtn")?.addEventListener("click", () => {
      const wrap = document.getElementById("specRowsWrap");
      if (!wrap) return;
      wrap.insertAdjacentHTML("beforeend", renderSpecItemRow({}));
      wrap.lastElementChild?.querySelector("[data-row-remove]")?.addEventListener("click", (e) => {
        e.currentTarget.closest("[data-spec-row]")?.remove();
      });
    });
    document.getElementById("addTbRowBtn")?.addEventListener("click", () => {
      const wrap = document.getElementById("tbRowsWrap");
      if (!wrap) return;
      wrap.insertAdjacentHTML("beforeend", renderToolbarItemRow({}));
      wrap.lastElementChild?.querySelector("[data-row-remove]")?.addEventListener("click", (e) => {
        e.currentTarget.closest("[data-tb-row]")?.remove();
      });
    });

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
      n.collapsible = Boolean(document.getElementById("cfgCollapsible")?.checked);
      n.collapsed = Boolean(document.getElementById("cfgCollapsed")?.checked);
    } else if (n.kind === "control") {
      const wt = n.widgetType || "input";
      const bindEl = document.getElementById("cfgBind");
      if (bindEl) n.bind = normalizeLensBind(bindEl.value);
      n.width = document.getElementById("cfgWidth")?.value ?? n.width;
      n.tone = document.getElementById("cfgTone")?.value ?? "normal";
      n.disabled = n.tone === "disabled";

      const warnEl = document.getElementById("cfgWarnAbove");
      if (warnEl) n.warn_above = warnEl.value;
      const critEl = document.getElementById("cfgCritAbove");
      if (critEl) n.critical_above = critEl.value;

      const dtEl = document.getElementById("cfgDataType");
      if (dtEl) n.dataType = dtEl.value;

      const defEl = document.getElementById("cfgDefault");
      const rawDef = defEl ? defEl.value : "";

      if (wt === "input" || wt === "default") {
        if (n.dataType === "string" || n.dataType === "pubkey") {
          n.default_value = rawDef;
        } else if (n.dataType === "number") {
          const num = Number(rawDef);
          n.default_value = rawDef !== "" && Number.isFinite(num) ? Math.trunc(num) : "";
        } else if (n.dataType === "float") {
          const num = Number(rawDef);
          n.default_value = rawDef !== "" && Number.isFinite(num) ? num : "";
        } else if (n.dataType === "boolean") {
          const low = rawDef.trim().toLowerCase();
          n.default_value = low === "true" || low === "1" ? true : (low === "false" || low === "0" ? false : Boolean(rawDef));
        } else {
          try { n.default_value = rawDef === "" ? "" : JSON.parse(rawDef); } catch (_) { n.default_value = rawDef; }
        }
      } else if (wt === "textarea") {
        n.rows = Number(document.getElementById("cfgRows")?.value || 3);
        if (n.dataType === "json" || n.dataType === "pubkey_list") {
          try { n.default_value = rawDef === "" ? "" : JSON.parse(rawDef); } catch (_) { n.default_value = rawDef; }
        } else {
          n.default_value = rawDef;
        }
      } else if (wt === "dial" || wt === "slider") {
        n.min = document.getElementById("cfgMin")?.value;
        n.max = document.getElementById("cfgMax")?.value;
        n.step = document.getElementById("cfgStep")?.value;
        n.unit = document.getElementById("cfgUnit")?.value.trim();
        const num = Number(rawDef);
        if (rawDef !== "" && Number.isFinite(num)) {
          n.default_value = n.dataType === "number" ? Math.trunc(num) : num;
        }
      } else if (wt === "toggle") {
        n.dataType = "boolean";
        n.default_value = rawDef === "true";
        const ww = document.getElementById("cfgWarnWhen")?.value;
        const cw = document.getElementById("cfgCritWhen")?.value;
        n.warn_when = ww === "true" ? true : ww === "false" ? false : undefined;
        n.critical_when = cw === "true" ? true : cw === "false" ? false : undefined;
      } else if (wt === "select" || wt === "multi_select") {
        n.options = (document.getElementById("cfgOptions")?.value || "").split(",").map((s) => s.trim()).filter(Boolean);
        if (wt === "multi_select") {
          n.default_value = rawDef.split(",").map((s) => s.trim()).filter(Boolean);
        } else {
          n.default_value = rawDef.trim();
        }
      } else if (wt === "tag_chips") {
        n.dataType = "json";
        n.default_value = rawDef.split(",").map((s) => s.trim()).filter(Boolean);
      } else if (wt === "datetime") {
        n.dataType = "number";
        n.unit = document.getElementById("cfgUnit")?.value || "gt";
        n.default_value = rawDef === "" ? 0 : Number(rawDef);
      } else if (wt === "key_picker" || wt === "file_base64" || wt === "markrhex" || wt === "qr_code") {
        n.default_value = rawDef;
      } else if (wt === "spec_sheet") {
        n.cols = Number(document.getElementById("cfgCols")?.value || 4);
        n.specItems = Array.from(document.querySelectorAll("#specRowsWrap [data-spec-row]"))
          .map((row) => {
            const label = row.querySelector("[data-spec-label]")?.value.trim() || "";
            const bind = normalizeLensBind(row.querySelector("[data-spec-bind]")?.value || "");
            const rawVal = row.querySelector("[data-spec-val]")?.value ?? "";
            const unit = row.querySelector("[data-spec-unit]")?.value.trim() || "";
            const tone = row.querySelector("[data-spec-tone]")?.value || "normal";
            if (!label && !bind && rawVal === "") return null;
            return {
              ...(bind ? { bind } : {}),
              label: label || bind || "Spec",
              ...(rawVal !== "" ? { default_value: rawVal } : {}),
              ...(unit ? { unit } : {}),
              ...(tone !== "normal" ? { tone } : {}),
            };
          })
          .filter(Boolean);
      } else if (wt === "table") {
        n.columns = (document.getElementById("cfgTableCols")?.value || "")
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean)
          .map((pair) => {
            const [k, ...rest] = pair.split(":");
            const key = k.trim();
            const label = rest.join(":").trim() || key;
            return { key, label };
          });
        try {
          const parsed = JSON.parse(rawDef || "[]");
          n.default_value = Array.isArray(parsed) ? parsed : [];
        } catch (_) {}
      } else if (wt === "timeseries") {
        n.unit = document.getElementById("cfgUnit")?.value.trim();
      } else if (wt === "image_gallery" || wt === "video_player") {
        n.blob_prefix = document.getElementById("cfgBlobPrefix")?.value.trim() || "/blob/";
        n.single = Boolean(document.getElementById("cfgSingleMedia")?.checked);
        if (wt === "image_gallery") {
          n.default_value = rawDef.split(",").map((s) => s.trim()).filter(Boolean);
        } else {
          n.default_value = rawDef.trim();
        }
      } else if (wt === "scope_list") {
        n.action = document.getElementById("cfgBtnAction")?.value || "pin_and_scope";
        try {
          const parsed = JSON.parse(rawDef || "[]");
          n.default_value = Array.isArray(parsed) ? parsed : [];
        } catch (_) {}
      } else if (wt === "button") {
        n.action = document.getElementById("cfgBtnAction")?.value || "scope";
        n.variant = document.getElementById("cfgBtnVariant")?.value || "primary";
        n.target_scope = document.getElementById("cfgTargetScope")?.value.trim();
        n.rt = document.getElementById("cfgRt")?.value.trim();
        n.schema = document.getElementById("cfgSchema")?.value.trim();
      } else if (wt === "toolbar") {
        n.toolbarItems = Array.from(document.querySelectorAll("#tbRowsWrap [data-tb-row]"))
          .map((row) => {
            const label = row.querySelector("[data-tb-label]")?.value.trim() || "";
            const icon = row.querySelector("[data-tb-icon]")?.value.trim() || "";
            const action = row.querySelector("[data-tb-action]")?.value || "scope";
            const target_scope = row.querySelector("[data-tb-scope]")?.value.trim() || "";
            const rt = row.querySelector("[data-tb-rt]")?.value.trim() || "";
            const variant = row.querySelector("[data-tb-variant]")?.value || "secondary";
            if (!label && !icon && !target_scope && !rt) return null;
            return {
              ...(icon ? { icon } : {}),
              ...(label ? { label } : {}),
              action,
              ...(target_scope ? { target_scope } : {}),
              ...(rt ? { rt } : {}),
              variant,
            };
          })
          .filter(Boolean);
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
