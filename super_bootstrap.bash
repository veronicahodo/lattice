#!/usr/bin/env bash
set -euo pipefail

# Super Script (Pure `rhex-craft` + `usher-iroh` + Falcon-512, zero `curl`/`lgateway` required):
# Usage: ./super_bootstrap.bash [WORK_DIR] [GENESIS_KEY_PATH]
# 1. Creates a fresh lattice dir ($1, default ./lattice-super)
# 2. If $2 is provided, moves that generated .key file into ${WORK_DIR}/keys/ as Key 1 (genesis);
#    otherwise generates Key 1 fresh. Generates Keys 2..5 with `keytool`.
# 3. Starts `usher-iroh`
# 4. Uses `rhex-craft build --json --enclave` + `rhex-craft submit --enclave`
#    to configure root ("") for 5 keys (including `pq_keys` Falcon-512 bindings)
# 5. Creates sub-scopes: "swarm", "sigil", "schema", "lens" with all 5 keys as ushers & authors
# 6. Publishes a `lens:default` + MarkRhex "Instructions" `value:set` in each scope
# 7. Maps `@readme` -> the MarkRhex `value:set` `Final Hash` via `alias:set`

WORK_DIR="${1:-./lattice-super}"
GENESIS_KEY_ARG="${2:-}"
BIN_DIR="${BIN_DIR:-./target/debug}"

KEYTOOL="${BIN_DIR}/keytool"
USHER_IROH="${BIN_DIR}/usher-iroh"
RHEX_CRAFT="${BIN_DIR}/rhex-craft"

mkdir -p "${WORK_DIR}/keys" "${WORK_DIR}/scopes" "${WORK_DIR}/trans" "${WORK_DIR}/bootstrap" "${WORK_DIR}/tmp"

echo "=== 1. Preparing 5 Falcon-512 + Iroh keys with keytool ==="
KEYS=()
PQ_KEYS=()
SIGILS=()

if [[ -n "${GENESIS_KEY_ARG}" ]]; then
  if [[ ! -f "${GENESIS_KEY_ARG}" ]]; then
    echo "Genesis key file not found: ${GENESIS_KEY_ARG}" >&2
    exit 1
  fi
  DEST_KEY="${WORK_DIR}/keys/$(basename "${GENESIS_KEY_ARG}")"
  mv "${GENESIS_KEY_ARG}" "${DEST_KEY}"
  OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" view "${DEST_KEY}")
  PQ_PK=$(echo "${OUT}" | sed -n 's/.*Falcon-512 PK: BASE64(\([^)]*\)).*/\1/p')
  if [[ -z "${PQ_PK}" ]]; then
    echo "  Upgrading moved genesis key with Falcon-512 keypair..."
    OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" upgrade "${DEST_KEY}")
    PQ_PK=$(echo "${OUT}" | sed -n 's/.*Falcon-512 PK: BASE64(\([^)]*\)).*/\1/p')
  fi
  PK=$(echo "${OUT}" | sed -n 's/.*Iroh EndpointId: BASE64(\([^)]*\)).*/\1/p')
  SIGIL=$(echo "${OUT}" | sed -n 's/.*SigilID: //p' | head -n 1)
  if [[ -z "${PK}" || -z "${PQ_PK}" ]]; then
    echo "Moved genesis key is missing Iroh or Falcon-512 public key: ${DEST_KEY}" >&2
    echo "${OUT}" >&2
    exit 1
  fi
  KEYS+=("${PK}")
  PQ_KEYS+=("${PQ_PK}")
  SIGILS+=("${SIGIL}")
  echo "  Key 1 (moved): ${SIGIL} (${PK})"
  START_IDX=2
else
  START_IDX=1
fi

for i in $(seq "${START_IDX}" 5); do
  OUT=$("${KEYTOOL}" -e "${WORK_DIR}/keys" generate --name "node-${i}")
  PK=$(echo "${OUT}" | sed -n 's/.*Iroh EndpointId: BASE64(\([^)]*\)).*/\1/p')
  PQ_PK=$(echo "${OUT}" | sed -n 's/.*Falcon-512 PK: BASE64(\([^)]*\)).*/\1/p')
  SIGIL=$(echo "${OUT}" | sed -n 's/.*SigilID: //p' | head -n 1)
  if [[ -z "${PK}" || -z "${PQ_PK}" ]]; then
    echo "Failed to parse Iroh or Falcon-512 public key #${i}" >&2
    echo "${OUT}" >&2
    exit 1
  fi
  KEYS+=("${PK}")
  PQ_KEYS+=("${PQ_PK}")
  SIGILS+=("${SIGIL}")
  echo "  Key ${i}: ${SIGIL} (${PK})"
done

K1="${KEYS[0]}"
K2="${KEYS[1]}"
K3="${KEYS[2]}"
K4="${KEYS[3]}"
K5="${KEYS[4]}"
S1="${SIGILS[0]}"
PQ1="${PQ_KEYS[0]}"
PQ2="${PQ_KEYS[1]}"
PQ3="${PQ_KEYS[2]}"
PQ4="${PQ_KEYS[3]}"
PQ5="${PQ_KEYS[4]}"

ALL_KEYS_JSON=$(printf '["%s","%s","%s","%s","%s"]' "${K1}" "${K2}" "${K3}" "${K4}" "${K5}")
ALL_PQ_KEYS_JSON=$(printf '[["%s","%s"],["%s","%s"],["%s","%s"],["%s","%s"],["%s","%s"]]' \
  "${K1}" "${PQ1}" "${K2}" "${PQ2}" "${K3}" "${PQ3}" "${K4}" "${PQ4}" "${K5}" "${PQ5}")

cat > "${WORK_DIR}/config.json" <<JSON
{
  "config": "${WORK_DIR}/config.json",
  "bind": "0.0.0.0",
  "port": 1984,
  "root": "${WORK_DIR}/",
  "enclave": "${WORK_DIR}/keys/",
  "usher_key": "${K1}",
  "i_am": "${WORK_DIR}/iam.cbor",
  "scopes": "${WORK_DIR}/scopes/",
  "usher_map": "${WORK_DIR}/ushers.cbor",
  "trans_registry": "${WORK_DIR}/trans.cbor",
  "trans_store": "${WORK_DIR}/trans/",
  "bootstrap": "${WORK_DIR}/bootstrap/",
  "auto_approve": true
}
JSON

echo "=== 2. Starting usher-iroh ==="
"${USHER_IROH}" -v --enclave "${WORK_DIR}/keys" listen --config "${WORK_DIR}/config.json" --auto-approve \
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
      "rt": ["scope:request","scope:create","key:*","usher:*","policy:set","value:set","alias:set","lens:default","record:data"],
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

echo "=== 4. Creating sub-scopes: swarm, sigil, schema, lens ==="
for SUB in swarm sigil schema lens; do
  echo "--- Sub-scope: ${SUB} ---"
  craft_and_submit "" "scope:request" "{\"scope\":\"${SUB}\",\"token\":\"c3dhcm0\",\"ushers\":${ALL_KEYS_JSON}}"

  craft_and_submit "${SUB}" "policy:set" "{
    \"desc\": \"${SUB} 5-Key Policy\",
    \"eff\": 0,
    \"exp\": 1000000000000000,
    \"issued\": 0,
    \"tags\": [],
    \"rules\": [
      {
        \"rt\": [\"value:set\",\"alias:set\",\"lens:default\",\"record:data\",\"key:*\",\"usher:*\",\"policy:set\"],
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
    craft_and_submit "${SUB}" "key:grant" "{\"groups\":[\"creator\",\"authors\"],\"keys\":[\"${Si}\"],\"pq_keys\":[[\"${Si}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
    craft_and_submit "${SUB}" "usher:assign" "{\"roles\":[\"actor\",\"quorum\"],\"keys\":[\"${Ki}\"],\"pq_keys\":[[\"${Ki}\",\"${PQi}\"]],\"eff\":0,\"exp\":1000000000000000}"
  done

  craft_and_submit "${SUB}" "lens:default" "{
    \"name\": \"${SUB} Instructions\",
    \"entries\": [
      {
        \"type\": \"panel\",
        \"label\": \"Instructions\",
        \"icon\": \"book_open\",
        \"entries\": [
          {
            \"bind\": \"instructions\",
            \"label\": \"README (@readme)\",
            \"width\": \"full\",
            \"widget\": { \"type\": \"markrhex\" }
          }
        ]
      }
    ]
  }"

  MD_DOC="# Instructions (${SUB})\n\nWelcome to \`rhex://${SUB}\`.\n\n- **Ushers & Authors:** 5 Falcon-512 keys enrolled\n- **Alias:** \`@readme\` points to this \`value:set\` record."
  craft_and_submit "${SUB}" "value:set" "{\"instructions\":\"${MD_DOC}\"}"

  README_HASH="${LAST_HASH}"
  echo "  ${SUB} @readme -> ${README_HASH}"
  craft_and_submit "${SUB}" "alias:set" "{\"label\":\"@readme\",\"address\":\"${README_HASH}\"}"
done

echo "=== Super Bootstrap Complete (Falcon-512 + pure rhex-craft)! ==="
echo "To inspect in browser, launch lgateway:"
echo "  LGATEWAY_ENCLAVE=${WORK_DIR}/keys LGATEWAY_USHER=${K1} ${BIN_DIR}/lgateway"