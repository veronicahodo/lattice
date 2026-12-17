#!/usr/bin/env bash
set -euo pipefail

# Isolated Swarm Bootstrap (`keytool` + `rhex-craft` + `usher-iroh` + `lgateway`)
# Usage:
#   ./bootstrap_swarm.bash [WORK_DIR] [KEY_1]
#
# Optional environment overrides:
#   BIN_DIR=./target/debug          Path to compiled Lattice binaries
#   SWARM_SCOPE=swarm               Swarm scope name (default: swarm)
#   BIND_ADDR=127.0.0.1             Usher bind IP (use 0.0.0.0 for cross-internet)
#   USHER_PORT=1984                 Usher QUIC/iroh listen port
#   LGATEWAY_BIND=127.0.0.1:1978    LGateway HTTP bind address
#   AUTO_APPROVE=false              Set true for loopback dev auto-approval

WORK_DIR="${1:-./lattice-swarm}"
KEY_1="${2:-}"

BIN_DIR="${BIN_DIR:-./target/debug}"
KEYTOOL="${BIN_DIR}/keytool"
USHER_IROH="${BIN_DIR}/usher-iroh"
RHEX_CRAFT="${BIN_DIR}/rhex-craft"
LGATEWAY="${BIN_DIR}/lgateway"

SWARM_SCOPE="${SWARM_SCOPE:-swarm}"
BIND_ADDR="${BIND_ADDR:-127.0.0.1}"
USHER_PORT="${USHER_PORT:-1984}"
LGATEWAY_BIND="${LGATEWAY_BIND:-127.0.0.1:1978}"
AUTO_APPROVE="${AUTO_APPROVE:-false}"

mkdir -p "${WORK_DIR}/keys" "${WORK_DIR}/scopes" "${WORK_DIR}/trans" "${WORK_DIR}/bootstrap" "${WORK_DIR}/tmp"

echo "=== 1. Preparing seed Falcon-512 + Iroh key with keytool ==="
if [[ -n "${KEY_1}" && "${KEY_1}" != "-" ]]; then
  if [[ ! -f "${KEY_1}" ]]; then
    echo "Provided key not found: ${KEY_1}" >&2
    exit 1
  fi
  DEST_KEY="${WORK_DIR}/keys/$(basename "${KEY_1}")"
  cp "${KEY_1}" "${DEST_KEY}"
  KEY_OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" view "${DEST_KEY}")
  KEY_MODE="provided"
else
  KEY_OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" generate --name "swarm-seed")
  KEY_MODE="generated"
fi

K1=$(echo "${KEY_OUT}" | sed -n 's/.*Iroh EndpointId.*BASE64(\([^)]*\)).*/\1/p' | head -n 1)
PQ1=$(echo "${KEY_OUT}" | sed -n 's/.*Falcon-512 PK: BASE64(\([^)]*\)).*/\1/p' | head -n 1)
S1=$(echo "${KEY_OUT}" | sed -n 's/.*SigilID: //p' | head -n 1 | tr -d '[:space:]')
S1_BARE=$(echo "${S1#💠}" | tr '[:upper:]' '[:lower:]')

if [[ -z "${K1}" || -z "${PQ1}" || -z "${S1_BARE}" ]]; then
  echo "Failed to parse Iroh EndpointId, Falcon-512 PK, or SigilID" >&2
  echo "${KEY_OUT}" >&2
  exit 1
fi

# Normalize key filename to lowercase `<sigil>.key`
"${KEYTOOL}" -e "${WORK_DIR}/keys" view --rename >/dev/null
echo "  Seed Key (${KEY_MODE}): ${S1} (${K1})"

echo "=== 2. Writing config.json and lgateway.json ==="
cat > "${WORK_DIR}/config.json" <<JSON
{
  "config": "${WORK_DIR}/config.json",
  "bind": "${BIND_ADDR}",
  "port": ${USHER_PORT},
  "root": "${WORK_DIR}/",
  "enclave": "${WORK_DIR}/keys/",
  "usher_key": "${S1_BARE}",
  "i_am": "${WORK_DIR}/iam.cbor",
  "scopes": "${WORK_DIR}/scopes/",
  "usher_map": "${WORK_DIR}/ushers.cbor",
  "trans_registry": "${WORK_DIR}/trans.cbor",
  "trans_store": "${WORK_DIR}/trans/",
  "bootstrap": "${WORK_DIR}/bootstrap/",
  "auto_approve": ${AUTO_APPROVE},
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
  "bind_addr": "${LGATEWAY_BIND}",
  "enclave": "${WORK_DIR}/keys",
  "usher": "${K1}",
  "verbose": false
}
JSON

echo "=== 3. Starting seed usher-iroh (${S1_BARE} on ${BIND_ADDR}:${USHER_PORT}) ==="
if [[ "${AUTO_APPROVE}" == "true" ]]; then
  "${USHER_IROH}" -v --enclave "${WORK_DIR}/keys" listen --config "${WORK_DIR}/config.json" --unsafe-dev-auto-approve \
    > "${WORK_DIR}/usher.log" 2>&1 &
else
  "${USHER_IROH}" -v --enclave "${WORK_DIR}/keys" listen --config "${WORK_DIR}/config.json" \
    > "${WORK_DIR}/usher.log" 2>&1 &
fi
echo $! > "${WORK_DIR}/usher.pid"
sleep 2
if ! kill -0 "$(cat "${WORK_DIR}/usher.pid")" 2>/dev/null; then
  echo "usher-iroh failed to stay running. Log:" >&2
  cat "${WORK_DIR}/usher.log" >&2
  exit 1
fi

STEP=0
craft_and_submit() {
  local SCOPE="$1"
  local RT="$2"
  local DATA_JSON="$3"
  STEP=$((STEP + 1))
  local JSON_FILE="${WORK_DIR}/tmp/step_${STEP}.json"
  local RHEX_FILE="${WORK_DIR}/tmp/step_${STEP}.rhex"
  printf '%s' "${DATA_JSON}" > "${JSON_FILE}"

  "${RHEX_CRAFT}" build \
    --scope "${SCOPE}" \
    --author "${S1}" \
    --usher "${K1}" \
    --rt "${RT}" \
    --json "${JSON_FILE}" \
    --get-head \
    --enclave "${WORK_DIR}/keys" \
    "${RHEX_FILE}" > /dev/null

  "${RHEX_CRAFT}" submit \
    --rhex "${RHEX_FILE}" \
    --address "${K1}" \
    --enclave "${WORK_DIR}/keys" \
    --request all
}

echo "=== 4. Bootstrapping root scope (\"\") ==="
NOW_MS=$(python3 -c 'import time; print(int(time.time() * 1000))')
craft_and_submit "" "lattice:genesis" "{\"at\":${NOW_MS},\"genesis_key\":\"${K1}\"}"

craft_and_submit "" "policy:set" '{
  "desc": "Isolated Swarm Root Policy",
  "eff": 0,
  "exp": 1000000000000000,
  "issued": 0,
  "tags": ["bootstrap", "swarm"],
  "rules": [
    {
      "rt": ["scope:request","scope:create","key:*","usher:*","policy:set","value:set","alias:set","lens:default","record:data","schema:set","swarm:*"],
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

craft_and_submit "" "key:grant" "{\"groups\":[\"world_line_zero\",\"creator\",\"authors\"],\"keys\":[\"${S1}\"],\"pq_keys\":[[\"${S1}\",\"${PQ1}\"]],\"eff\":0,\"exp\":1000000000000000}"
craft_and_submit "" "usher:assign" "{\"roles\":[\"actor\",\"quorum\"],\"keys\":[\"${K1}\"],\"pq_keys\":[[\"${K1}\",\"${PQ1}\"]],\"eff\":0,\"exp\":1000000000000000}"

echo "=== 5. Creating swarm scope (${SWARM_SCOPE}) ready for claiming ==="
craft_and_submit "" "scope:request" "{\"scope\":\"${SWARM_SCOPE}\",\"token\":\"\",\"ushers\":[\"${K1}\"]}"

craft_and_submit "${SWARM_SCOPE}" "policy:set" "{
  \"desc\": \"${SWARM_SCOPE} Policy (allows swarm:* for first key)\",
  \"eff\": 0,
  \"exp\": 1000000000000000,
  \"issued\": 0,
  \"tags\": [\"swarm\"],
  \"rules\": [
    {
      \"rt\": [\"swarm:*\",\"record:data\",\"value:set\",\"alias:set\",\"lens:default\",\"schema:set\",\"key:*\",\"usher:*\",\"policy:set\"],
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

craft_and_submit "${SWARM_SCOPE}" "key:grant" "{\"groups\":[\"creator\",\"authors\"],\"keys\":[\"${S1}\"],\"pq_keys\":[[\"${S1}\",\"${PQ1}\"]],\"eff\":0,\"exp\":1000000000000000}"
craft_and_submit "${SWARM_SCOPE}" "usher:assign" "{\"roles\":[\"actor\",\"quorum\"],\"keys\":[\"${K1}\"],\"pq_keys\":[[\"${K1}\",\"${PQ1}\"]],\"eff\":0,\"exp\":1000000000000000}"

echo ""
echo "=== Isolated Swarm Bootstrap Complete ==="
echo "  Work Dir:       ${WORK_DIR}"
echo "  Seed Sigil:     ${S1}"
echo "  Usher Endpoint: ${K1}"
echo "  Swarm Scope:    lattice://${SWARM_SCOPE} (unclaimed — ready for ${S1} to claim)"
echo "  Usher PID:      $(cat "${WORK_DIR}/usher.pid") (log: ${WORK_DIR}/usher.log)"
echo ""
echo "Next: launch lgateway and click 'Claim Swarm' on the Swarm tab:"
echo "  ${LGATEWAY} --config ${WORK_DIR}/lgateway.json"