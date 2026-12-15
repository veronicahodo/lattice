#!/usr/bin/env bash
set -euo pipefail

# Revised Super Bootstrap (Current Lattice + Falcon-512 + Pure `rhex-craft` + `usher-iroh`)
# Usage: ./super_bootstrap.bash [WORK_DIR] [KEY_1] [KEY_2] [KEY_3] [KEY_4] [KEY_5]
#
# 1. Prepares 5 Falcon-512 + derived Iroh keys in ${WORK_DIR}/keys/ (normalizing <sigil>.key names).
# 2. Writes ${WORK_DIR}/config.json (with baseline `rate_limits`) and ${WORK_DIR}/lgateway.json.
# 3. Starts `usher-iroh` on 127.0.0.1 with `--unsafe-dev-auto-approve`.
# 4. Bootstraps root ("") with 5 Falcon-512 keys, policy, and manifesto.
# 5. Creates:
#    - `motor.<sigil>` + `.nameplate` (history of `value:set` records) + `.electrical` (data-heavy chain + `@rewind-YYYYMMDD` aliases)
#    - `schema` + `schema.policy.set`, `schema.key.grant`, `schema.key.revoke`, `schema.usher.assign`, `schema.usher.dismiss` (`schema:set` + `@0` alias)
#    - `swarm.<genesis-tag>` (key-independent swarm name anchored to genesis hash)
#    - `lens` + key-gated `lens.<sigil>.motor`

WORK_DIR="${1:-./lattice-super}"
shift || true
PROVIDED_KEYS=("$@")

BIN_DIR="${BIN_DIR:-./target/debug}"
KEYTOOL="${BIN_DIR}/keytool"
USHER_IROH="${BIN_DIR}/usher-iroh"
RHEX_CRAFT="${BIN_DIR}/rhex-craft"
LGATEWAY="${BIN_DIR}/lgateway"

mkdir -p "${WORK_DIR}/keys" "${WORK_DIR}/scopes" "${WORK_DIR}/trans" "${WORK_DIR}/bootstrap" "${WORK_DIR}/tmp"

echo "=== 1. Preparing 5 Falcon-512 + Iroh keys with keytool ==="
KEYS=()
PQ_KEYS=()
SIGILS=()
BARE_SIGILS=()

parse_key_output() {
  local OUT="$1"
  local IDX="$2"
  local PK PQ_PK SIGIL BARE
  PK=$(echo "${OUT}" | sed -n 's/.*Iroh EndpointId.*BASE64(\([^)]*\)).*/\1/p' | head -n 1)
  PQ_PK=$(echo "${OUT}" | sed -n 's/.*Falcon-512 PK: BASE64(\([^)]*\)).*/\1/p' | head -n 1)
  SIGIL=$(echo "${OUT}" | sed -n 's/.*SigilID: //p' | head -n 1 | tr -d '[:space:]')
  BARE=$(echo "${SIGIL#💠}" | tr '[:upper:]' '[:lower:]')
  if [[ -z "${PK}" || -z "${PQ_PK}" || -z "${BARE}" ]]; then
    echo "Failed to parse Iroh, Falcon-512, or SigilID for Key #${IDX}" >&2
    echo "${OUT}" >&2
    exit 1
  fi
  KEYS+=("${PK}")
  PQ_KEYS+=("${PQ_PK}")
  SIGILS+=("${SIGIL}")
  BARE_SIGILS+=("${BARE}")
}

for idx in 0 1 2 3 4; do
  NUM=$((idx + 1))
  ARG="${PROVIDED_KEYS[$idx]:-}"
  if [[ -n "${ARG}" && "${ARG}" != "-" ]]; then
    if [[ ! -f "${ARG}" ]]; then
      echo "Provided key #${NUM} not found: ${ARG}" >&2
      exit 1
    fi
    DEST_KEY="${WORK_DIR}/keys/$(basename "${ARG}")"
    cp "${ARG}" "${DEST_KEY}"
    OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" view "${DEST_KEY}")
    parse_key_output "${OUT}" "${NUM}"
    echo "  Key ${NUM} (provided): ${SIGILS[$idx]} (${KEYS[$idx]})"
  else
    OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" generate --name "node-${NUM}")
    parse_key_output "${OUT}" "${NUM}"
    echo "  Key ${NUM} (generated): ${SIGILS[$idx]} (${KEYS[$idx]})"
  fi
done

# Normalize any legacy hex-named key files to lowercase `<sigil>.key`
"${KEYTOOL}" -e "${WORK_DIR}/keys" view --rename >/dev/null

K1="${KEYS[0]}"
K2="${KEYS[1]}"
K3="${KEYS[2]}"
K4="${KEYS[3]}"
K5="${KEYS[4]}"
S1="${SIGILS[0]}"
S1_BARE="${BARE_SIGILS[0]}"

ALL_KEYS_JSON=$(printf '["%s","%s","%s","%s","%s"]' "${K1}" "${K2}" "${K3}" "${K4}" "${K5}")

cat > "${WORK_DIR}/config.json" <<JSON
{
  "config": "${WORK_DIR}/config.json",
  "bind": "127.0.0.1",
  "port": 1984,
  "root": "${WORK_DIR}/",
  "enclave": "${WORK_DIR}/keys/",
  "usher_key": "${S1_BARE}",
  "i_am": "${WORK_DIR}/iam.cbor",
  "scopes": "${WORK_DIR}/scopes/",
  "usher_map": "${WORK_DIR}/ushers.cbor",
  "trans_registry": "${WORK_DIR}/trans.cbor",
  "trans_store": "${WORK_DIR}/trans/",
  "bootstrap": "${WORK_DIR}/bootstrap/",
  "auto_approve": true,
  "rate_limits": {
    "enabled": true,
    "min_delta_micromarks": 1161,
    "sample_window": 8,
    "max_records_per_sync": 64,
    "cooldown_micromarks": 348173,
    "cooldown_backoff_multiplier": 2,
    "max_cooldown_micromarks": 3481728,
    "exempt_scopes": [""],
    "per_scope": {}
  }
}
JSON

cat > "${WORK_DIR}/lgateway.json" <<JSON
{
  "bind_addr": "127.0.0.1:1978",
  "enclave": "${WORK_DIR}/keys",
  "usher": "${K1}",
  "verbose": false
}
JSON

echo "=== 2. Starting usher-iroh (${S1_BARE}) ==="
"${USHER_IROH}" -v --enclave "${WORK_DIR}/keys" listen --config "${WORK_DIR}/config.json" --unsafe-dev-auto-approve \
  > "${WORK_DIR}/usher.log" 2>&1 &
echo $! > "${WORK_DIR}/usher.pid"
sleep 2

STEP=0
LAST_HASH=""
craft_and_submit() {
  local SCOPE="$1"
  local RT="$2"
  local DATA_JSON="$3"
  local AUTHOR="${4:-$S1}"
  STEP=$((STEP + 1))
  local JSON_FILE="${WORK_DIR}/tmp/step_${STEP}.json"
  local RHEX_FILE="${WORK_DIR}/tmp/step_${STEP}.rhex"
  printf '%s' "${DATA_JSON}" > "${JSON_FILE}"

  "${RHEX_CRAFT}" build \
    --scope "${SCOPE}" \
    --author "${AUTHOR}" \
    --usher "${K1}" \
    --rt "${RT}" \
    --json "${JSON_FILE}" \
    --get-head \
    --enclave "${WORK_DIR}/keys" \
    "${RHEX_FILE}" > /dev/null

  local OUT
  OUT=$("${RHEX_CRAFT}" submit \
    --rhex "${RHEX_FILE}" \
    --address "${K1}" \
    --enclave "${WORK_DIR}/keys" \
    --request all)
  echo "${OUT}"
  LAST_HASH=$(echo "${OUT}" | sed -n 's/^Final Hash: //p' | tail -n 1)
}

enroll_5_keys() {
  local SCOPE="$1"
  local ALLOW_SUBSCOPES="${2:-false}"
  local EXTRA_RTS=""
  if [[ "${ALLOW_SUBSCOPES}" == "true" ]]; then
    EXTRA_RTS='"scope:request","scope:create",'
  fi
  craft_and_submit "${SCOPE}" "policy:set" "{
    \"desc\": \"${SCOPE} 5-Key Policy\",
    \"eff\": 0,
    \"exp\": 1000000000000000,
    \"issued\": 0,
    \"tags\": [],
    \"rules\": [
      {
        \"rt\": [${EXTRA_RTS}\"schema:set\",\"value:set\",\"alias:set\",\"lens:default\",\"record:data\",\"key:*\",\"usher:*\",\"policy:set\"],
        \"append\": [\"creator\",\"authors\"],
        \"quorum\": [\"creator\",\"authors\"],
        \"k\": 1, \"o\": 1, \"delay\": 0, \"window\": 25000
      },
      {
        \"rt\": [\"query:*\"],
        \"append\": [\"creator\",\"authors\"],
        \"quorum\": [\"creator\",\"authors\"],
        \"k\": 1, \"o\": 1, \"delay\": 0, \"window\": 25000
      }
    ]
  }"
  for idx in 0 1 2 3 4; do
    Ki="${KEYS[$idx]}"
    Si="${SIGILS[$idx]}"
    PQi="${PQ_KEYS[$idx]}"
    craft_and_submit "${SCOPE}" "key:grant" "{\"groups\":[\"creator\",\"authors\"],\"keys\":[\"${Si}\"],\"pq_keys\":[[\"${Si}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
    craft_and_submit "${SCOPE}" "usher:assign" "{\"roles\":[\"actor\",\"quorum\"],\"keys\":[\"${Ki}\"],\"pq_keys\":[[\"${Ki}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
  done
}

create_subscope() {
  local PARENT="$1"
  local CHILD="$2"
  local ALLOW_SUBSCOPES="${3:-false}"
  echo "--- Sub-scope: ${CHILD} (parent: ${PARENT:-<root>}) ---"
  craft_and_submit "${PARENT}" "scope:request" "{\"scope\":\"${CHILD}\",\"token\":\"\",\"ushers\":${ALL_KEYS_JSON}}"
  enroll_5_keys "${CHILD}" "${ALLOW_SUBSCOPES}"
}

echo "=== 3. Building out root scope (\"\") for 5 Falcon-512 keys ==="
NOW_MS=$(python3 -c 'import time; print(int(time.time() * 1000))')
craft_and_submit "" "lattice:genesis" "{\"at\":${NOW_MS},\"genesis_key\":\"${K1}\"}"

craft_and_submit "" "policy:set" '{
  "desc": "Root 5-Key Policy",
  "eff": 0,
  "exp": 1000000000000000,
  "issued": 0,
  "tags": ["bootstrap"],
  "rules": [
    {
      "rt": ["scope:request","scope:create","key:*","usher:*","policy:set","value:set","alias:set","lens:default","record:data","schema:set"],
      "append": ["world_line_zero","creator","authors"],
      "quorum": ["world_line_zero","creator","authors"],
      "k": 1, "o": 1, "delay": 0, "window": 25000
    },
    {
      "rt": ["query:*"],
      "append": ["world_line_zero","creator","authors"],
      "quorum": ["world_line_zero","creator","authors"],
      "k": 1, "o": 1, "delay": 0, "window": 25000
    }
  ]
}'
for idx in 0 1 2 3 4; do
  Ki="${KEYS[$idx]}"
  Si="${SIGILS[$idx]}"
  PQi="${PQ_KEYS[$idx]}"
  craft_and_submit "" "key:grant" "{\"groups\":[\"world_line_zero\",\"creator\",\"authors\"],\"keys\":[\"${Si}\"],\"pq_keys\":[[\"${Si}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
  craft_and_submit "" "usher:assign" "{\"roles\":[\"actor\",\"quorum\"],\"keys\":[\"${Ki}\"],\"pq_keys\":[[\"${Ki}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
done

craft_and_submit "" "lens:default" '{
  "name": "Manifesto",
  "entries": [
    {
      "type": "panel",
      "label": "Lattice Manifesto",
      "icon": "book_open",
      "collapsible": false,
      "entries": [
        {
          "bind": "manifesto",
          "label": "",
          "width": "full",
          "widget": { "type": "markrhex" }
        }
      ]
    }
  ]
}'

MANIFESTO_JSON=$(python3 - << 'PYEOF'
import json
text = """# A Beginning

I made this for you—for everyone who starts here at the beginning.

This is not the next coin, and we are not here to build the same silos all over again. When history can be quietly rewritten, edited out of convenience, or used to gaslight us about what actually happened, we spend our lives arguing over yesterday's shadows. When it cannot, we can finally start moving forward with the truth.

There is a reason we each offer up a piece of our own storage to mirror what matters. Through our shared observance of time—and honest agreement about who cares about what—we weave a mesh of trust that belongs to everyone and no one at once.

From here on, our world lines speak for us, not someone else's obscure perspective over our work. Together we hold the permanent backup for a real meritocracy: a record of effort and authorship that no one can steal, alter, or obfuscate. You hold your sigil, and as long as you guard your key, no one can take that from you.

Every record from here on is signed, ordered, and permanent. Build honestly."""
print(json.dumps({"manifesto": text}))
PYEOF
)
craft_and_submit "" "value:set" "${MANIFESTO_JSON}"

echo "=== 4. Showcase Asset: lattice://motor.${S1_BARE} ==="
MOTOR_ROOT="motor.${S1_BARE}"
MOTOR_NAMEPLATE="${MOTOR_ROOT}.nameplate"
MOTOR_ELECTRICAL="${MOTOR_ROOT}.electrical"

create_subscope "" "motor" true
create_subscope "motor" "${MOTOR_ROOT}" true
craft_and_submit "${MOTOR_ROOT}" "lens:default" '{
  "name": "Motor Asset Overview",
  "entries": [
    {
      "type": "panel",
      "label": "Asset Overview",
      "icon": "cpu",
      "entries": [
        { "bind": "asset_summary", "label": "Summary", "width": "full", "widget": { "type": "markrhex" } },
        { "bind": "site", "label": "Site", "width": "half", "widget": { "type": "badge" } },
        { "bind": "status", "label": "Status", "width": "half", "widget": { "type": "badge" } }
      ]
    }
  ]
}'
craft_and_submit "${MOTOR_ROOT}" "value:set" "{\"asset_summary\":\"# Industrial Induction Motor (${S1})\\n\\n- **Nameplate History:** \`lattice://${MOTOR_NAMEPLATE}\`\\n- **Electrical & Rewind Log:** \`lattice://${MOTOR_ELECTRICAL}\`\\n- **Latest Rewind Alias:** \`lattice://${MOTOR_ELECTRICAL}/@rewind-20261214\`\",\"site\":\"ASU-Lab-Bay-3\",\"status\":\"nominal\"}"
craft_and_submit "${MOTOR_ROOT}" "alias:set" "{\"label\":\"@readme\",\"address\":\"${LAST_HASH}\"}"

# 4a. .nameplate: history of value:set records
create_subscope "${MOTOR_ROOT}" "${MOTOR_NAMEPLATE}" false
craft_and_submit "${MOTOR_NAMEPLATE}" "lens:default" '{
  "name": "Motor Nameplate",
  "entries": [
    {
      "type": "panel",
      "label": "Nameplate Specification",
      "icon": "tag",
      "entries": [
        { "bind": "manufacturer", "label": "Manufacturer", "width": "half", "widget": { "type": "input" } },
        { "bind": "frame", "label": "NEMA Frame", "width": "half", "widget": { "type": "input" } },
        { "bind": "hp", "label": "Horsepower", "width": "third", "widget": { "type": "input" } },
        { "bind": "volts", "label": "Voltage", "width": "third", "widget": { "type": "input" } },
        { "bind": "rpm", "label": "RPM", "width": "third", "widget": { "type": "input" } },
        { "bind": "note", "label": "Revision Note", "width": "full", "widget": { "type": "markrhex" } }
      ]
    }
  ]
}'
craft_and_submit "${MOTOR_NAMEPLATE}" "value:set" '{"manufacturer":"Baldor-Reliance","frame":"326T","hp":"50","volts":"480V 3-Ph","rpm":"1775","note":"Factory commissioning plate"}'
craft_and_submit "${MOTOR_NAMEPLATE}" "alias:set" "{\"label\":\"@factory\",\"address\":\"${LAST_HASH}\"}"
craft_and_submit "${MOTOR_NAMEPLATE}" "value:set" '{"manufacturer":"Baldor-Reliance","frame":"326T","hp":"50","volts":"480V 3-Ph","rpm":"1775","note":"Installed at ASU Lab Bay 3, coupled to dynamometer"}'
craft_and_submit "${MOTOR_NAMEPLATE}" "value:set" '{"manufacturer":"Baldor-Reliance","frame":"326T","hp":"50","volts":"480V 3-Ph","rpm":"1775","note":"Drive-end bearing upgraded to SKF 6312-2Z ceramic hybrid"}'
craft_and_submit "${MOTOR_NAMEPLATE}" "value:set" '{"manufacturer":"Baldor-Reliance","frame":"326T","hp":"45","volts":"460V 3-Ph","rpm":"1765","note":"Derated to 45 HP continuous for high-ambient Phoenix summer duty"}'
craft_and_submit "${MOTOR_NAMEPLATE}" "value:set" '{"manufacturer":"Baldor-Reliance","frame":"326T","hp":"45","volts":"460V 3-Ph","rpm":"1765","note":"Post-rewind Class H insulation upgrade verified"}'
craft_and_submit "${MOTOR_NAMEPLATE}" "alias:set" "{\"label\":\"@current\",\"address\":\"${LAST_HASH}\"}"

# 4b. .electrical: data-heavy telemetry + rewind log with @rewind-YYYYMMDD aliases
create_subscope "${MOTOR_ROOT}" "${MOTOR_ELECTRICAL}" false
craft_and_submit "${MOTOR_ELECTRICAL}" "lens:default" '{
  "name": "Electrical & Rewind Log",
  "entries": [
    {
      "type": "panel",
      "label": "Winding & Insulation Telemetry",
      "icon": "zap",
      "entries": [
        { "bind": "event", "label": "Event", "width": "half", "widget": { "type": "badge" } },
        { "bind": "insulation_mohm", "label": "Megger (MΩ)", "width": "half", "widget": { "type": "input" } },
        { "bind": "phase_ab_ohm", "label": "Phase A-B (Ω)", "width": "third", "widget": { "type": "input" } },
        { "bind": "phase_bc_ohm", "label": "Phase B-C (Ω)", "width": "third", "widget": { "type": "input" } },
        { "bind": "phase_ca_ohm", "label": "Phase C-A (Ω)", "width": "third", "widget": { "type": "input" } },
        { "bind": "report", "label": "Inspection Notes", "width": "full", "widget": { "type": "markrhex" } }
      ]
    }
  ]
}'
craft_and_submit "${MOTOR_ELECTRICAL}" "value:set" '{"event":"baseline-megger","insulation_mohm":"2400","phase_ab_ohm":"0.142","phase_bc_ohm":"0.143","phase_ca_ohm":"0.141","report":"Initial 1000V DC Megger baseline: Polarization Index 3.4"}'
craft_and_submit "${MOTOR_ELECTRICAL}" "record:data" '{"sample":"vib-01","rms_mm_s":1.12,"no_load_amps":18.4,"temp_c":54.2}'
craft_and_submit "${MOTOR_ELECTRICAL}" "value:set" '{"event":"rewind-20250615","insulation_mohm":"4100","phase_ab_ohm":"0.138","phase_bc_ohm":"0.138","phase_ca_ohm":"0.139","report":"### Stator Rewind (2025-06-15)\nRewound to Class H inverter-duty magnet wire, VPI epoxy dip."}'
craft_and_submit "${MOTOR_ELECTRICAL}" "alias:set" "{\"label\":\"@rewind-20250615\",\"address\":\"${LAST_HASH}\"}"
craft_and_submit "${MOTOR_ELECTRICAL}" "record:data" '{"sample":"vib-02","rms_mm_s":0.94,"no_load_amps":17.9,"temp_c":51.8}'
craft_and_submit "${MOTOR_ELECTRICAL}" "record:data" '{"sample":"vib-03","rms_mm_s":1.05,"no_load_amps":18.1,"temp_c":56.0}'
craft_and_submit "${MOTOR_ELECTRICAL}" "record:data" '{"sample":"thermal-01","stator_c":78.4,"bearing_de_c":62.1,"bearing_nde_c":57.9}'
craft_and_submit "${MOTOR_ELECTRICAL}" "value:set" '{"event":"rewind-20261214","insulation_mohm":"4850","phase_ab_ohm":"0.136","phase_bc_ohm":"0.136","phase_ca_ohm":"0.137","report":"### Stator Rewind & Surge Test (2026-12-14)\nPassed 2.5 kV surge comparison, phase balance < 0.7%, ready for load."}'
craft_and_submit "${MOTOR_ELECTRICAL}" "alias:set" "{\"label\":\"@rewind-20261214\",\"address\":\"${LAST_HASH}\"}"

echo "=== 5. Schema Prototypes: lattice://schema.* ==="
create_subscope "" "schema" true
create_subscope "schema" "schema.policy" true
create_subscope "schema" "schema.key" true
create_subscope "schema" "schema.usher" true

publish_schema_proto() {
  local PARENT="$1"
  local SUB="$2"
  local TARGET_RT="$3"
  local SPEC_JSON="$4"
  create_subscope "${PARENT}" "${SUB}" false
  craft_and_submit "${SUB}" "schema:set" "${SPEC_JSON}"
  craft_and_submit "${SUB}" "alias:set" "{\"label\":\"@0\",\"address\":\"${LAST_HASH}\"}"
}

publish_schema_proto "schema.policy" "schema.policy.set" "policy:set" '{
  "version": 1,
  "rt": "policy:set",
  "encoding": "cbor",
  "panels": [
    {
      "title": "Scope Policy",
      "icon": "shield",
      "fields": [
        { "name": "desc", "label": "Description", "kind": "text", "wire_codec": "utf8", "default_value": "", "width": "full", "required": true },
        { "name": "eff", "label": "Effective At", "kind": "timestamp", "wire_codec": "auto", "default_value": 0, "width": "half" },
        { "name": "exp", "label": "Expires At", "kind": "timestamp", "wire_codec": "auto", "default_value": 1000000000000000, "width": "half" },
        { "name": "rules", "label": "Rules", "kind": "json", "wire_codec": "auto", "default_value": [], "width": "full", "widget": "code" }
      ]
    }
  ]
}'

publish_schema_proto "schema.key" "schema.key.grant" "key:grant" '{
  "version": 1,
  "rt": "key:grant",
  "encoding": "cbor",
  "panels": [
    {
      "title": "Grant Key Membership",
      "icon": "key",
      "fields": [
        { "name": "groups", "label": "Groups", "kind": "list", "wire_codec": "auto", "default_value": ["authors"], "width": "full", "required": true },
        { "name": "keys", "label": "SigilIDs", "kind": "list", "wire_codec": "auto", "default_value": [], "width": "full", "required": true },
        { "name": "eff", "label": "Effective At", "kind": "timestamp", "wire_codec": "auto", "default_value": 0, "width": "half" },
        { "name": "exp", "label": "Expires At", "kind": "timestamp", "wire_codec": "auto", "default_value": 1000000000000000, "width": "half" }
      ]
    }
  ]
}'

publish_schema_proto "schema.key" "schema.key.revoke" "key:revoke" '{
  "version": 1,
  "rt": "key:revoke",
  "encoding": "cbor",
  "panels": [
    {
      "title": "Revoke Key Membership",
      "icon": "key",
      "tone": "warn",
      "fields": [
        { "name": "groups", "label": "Groups", "kind": "list", "wire_codec": "auto", "default_value": [], "width": "full" },
        { "name": "keys", "label": "SigilIDs", "kind": "list", "wire_codec": "auto", "default_value": [], "width": "full", "required": true },
        { "name": "reason", "label": "Reason", "kind": "text", "wire_codec": "utf8", "default_value": "", "width": "full" }
      ]
    }
  ]
}'

publish_schema_proto "schema.usher" "schema.usher.assign" "usher:assign" '{
  "version": 1,
  "rt": "usher:assign",
  "encoding": "cbor",
  "panels": [
    {
      "title": "Assign Usher",
      "icon": "server",
      "fields": [
        { "name": "roles", "label": "Roles", "kind": "list", "wire_codec": "auto", "default_value": ["actor", "quorum"], "width": "full", "required": true },
        { "name": "keys", "label": "EndpointIds", "kind": "list", "wire_codec": "auto", "default_value": [], "width": "full", "required": true },
        { "name": "eff", "label": "Effective At", "kind": "timestamp", "wire_codec": "auto", "default_value": 0, "width": "half" },
        { "name": "exp", "label": "Expires At", "kind": "timestamp", "wire_codec": "auto", "default_value": 1000000000000000, "width": "half" }
      ]
    }
  ]
}'

publish_schema_proto "schema.usher" "schema.usher.dismiss" "usher:dismiss" '{
  "version": 1,
  "rt": "usher:dismiss",
  "encoding": "cbor",
  "panels": [
    {
      "title": "Dismiss Usher",
      "icon": "server",
      "tone": "warn",
      "fields": [
        { "name": "keys", "label": "EndpointIds", "kind": "list", "wire_codec": "auto", "default_value": [], "width": "full", "required": true },
        { "name": "reason", "label": "Reason", "kind": "text", "wire_codec": "utf8", "default_value": "", "width": "full" }
      ]
    }
  ]
}'

echo "=== 6. Key-independent Swarm Scope: lattice://swarm.<charter-hash> ==="
create_subscope "" "swarm" true
# Anchor each swarm's name to its own immutable charter/creation hash (not one-time lattice:genesis)
craft_and_submit "swarm" "record:data" "{\"kind\":\"swarm_charter\",\"created_at\":${NOW_MS}}"
SWARM_CHARTER_HASH="${LAST_HASH}"
SWARM_TAG=$(python3 - "${SWARM_CHARTER_HASH}" << 'PYEOF'
import base64, sys
raw_s = sys.argv[1].strip()
raw_bytes = bytes.fromhex(raw_s[4:]) if raw_s.startswith("hex:") else base64.urlsafe_b64decode(raw_s + "=" * (-len(raw_s) % 4))
ALPH = "0123456789abcdefghjkmnpqrstvwxyz"
val = int.from_bytes(raw_bytes[:5], "big")
print("".join(ALPH[(val >> (35 - 5 * i)) & 0x1f] for i in range(8)))
PYEOF
)
SWARM_SCOPE="swarm.${SWARM_TAG}"
craft_and_submit "swarm" "scope:request" "{\"scope\":\"${SWARM_SCOPE}\",\"token\":\"\",\"ushers\":${ALL_KEYS_JSON}}"
SWARM_REQ_HASH="${LAST_HASH}"
enroll_5_keys "${SWARM_SCOPE}" true
craft_and_submit "${SWARM_SCOPE}" "value:set" "{\"swarm_name\":\"${SWARM_SCOPE}\",\"charter_hash\":\"${SWARM_CHARTER_HASH}\",\"scope_request_hash\":\"${SWARM_REQ_HASH}\",\"note\":\"Swarm name anchored to its own immutable charter/scope-request hash, independent of rotatable node keys.\"}"
craft_and_submit "${SWARM_SCOPE}" "alias:set" "{\"label\":\"@readme\",\"address\":\"${LAST_HASH}\"}"

echo "=== 7. Key-Gated Lens Registry: lattice://lens + lens.${S1_BARE}.motor ==="
create_subscope "" "lens" true
LENS_OWNER="lens.${S1_BARE}"
create_subscope "lens" "${LENS_OWNER}" true
LENS_SUB="${LENS_OWNER}.motor"
create_subscope "${LENS_OWNER}" "${LENS_SUB}" false
craft_and_submit "${LENS_SUB}" "value:set" "{\"lens_owner\":\"${S1}\",\"subtype\":\"motor\",\"description\":\"Key-gated lens sub-scope under lattice://lens/\"}"
craft_and_submit "${LENS_SUB}" "alias:set" "{\"label\":\"@readme\",\"address\":\"${LAST_HASH}\"}"

echo "=== Super Bootstrap Complete! ==="
echo "  Motor Asset:   lattice://${MOTOR_ROOT}"
echo "  Nameplate:     lattice://${MOTOR_NAMEPLATE} (@factory, @current)"
echo "  Electrical:    lattice://${MOTOR_ELECTRICAL} (@rewind-20250615, @rewind-20261214)"
echo "  Schemas:       lattice://schema.policy.set/@0, schema.key.grant/@0, schema.usher.assign/@0"
echo "  Swarm:         lattice://${SWARM_SCOPE}"
echo "  Lens Subscope: lattice://${LENS_SUB}"
echo ""
echo "Launch lgateway:"
echo "  ${LGATEWAY} --config ${WORK_DIR}/lgateway.json"