#!/usr/bin/env bash
set -euo pipefail

# Target-system node installer & bootstrapper.
# Supports two modes:
#   1) Generate a new key with `keytool` and request `sigil.<SigilID>` via `rhex-craft`
#   2) Provide an existing key (base64url secret key or enclave dir) and target scope
# Then verifies the node's spot in the scope, rehydrates the local scope cache,
# writes `config.json`, and launches `usher-iroh` (and optionally `lgateway`).

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${SCRIPT_DIR}/bin"

KEYTOOL="${BIN_DIR}/keytool"
RHEX_CRAFT="${BIN_DIR}/rhex-craft"
USHER_IROH="${BIN_DIR}/usher-iroh"
LGATEWAY="${BIN_DIR}/lgateway"

INSTALL_DIR="./lattice-node"
SEED_USHER=""
KEY_MODE=""
EXISTING_SECRET=""
TARGET_SCOPE=""
PARENT_SCOPE=""
SHARE_MEDIUM="disk"
SHARE_PERCENT="15"
START_GATEWAY="no"

usage() {
  cat <<EOF
Usage: $0 [options]
  --dir <path>             Installation directory (default: ./lattice-node)
  --seed <base64url_pk>    Seed/bootstrap Usher PublicKey (required for network join/request)
  --generate-key           Generate a new key and request sigil.<SigilID>
  --secret-key <b64_sk>    Import an existing base64url SecretKey instead of generating
  --scope <name>           Target scope (default: sigil.<SigilID> when generating)
  --parent-scope <name>    Parent scope for scope:request (default: "" root)
  --medium <disk|ram>      Storage sharing medium (default: disk)
  --percent <1-100>        Storage/RAM share percentage (default: 15)
  --with-gateway           Also start lgateway on 127.0.0.1:1978
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir) INSTALL_DIR="$2"; shift 2 ;;
    --seed) SEED_USHER="$2"; shift 2 ;;
    --generate-key) KEY_MODE="generate"; shift ;;
    --secret-key) KEY_MODE="import"; EXISTING_SECRET="$2"; shift 2 ;;
    --scope) TARGET_SCOPE="$2"; shift 2 ;;
    --parent-scope) PARENT_SCOPE="$2"; shift 2 ;;
    --medium) SHARE_MEDIUM="$2"; shift 2 ;;
    --percent) SHARE_PERCENT="$2"; shift 2 ;;
    --with-gateway) START_GATEWAY="yes"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

# Interactive prompts when flags are omitted
if [[ -z "${SEED_USHER}" ]]; then
  read -r -p "Seed Usher PublicKey (base64url): " SEED_USHER
fi
if [[ -z "${KEY_MODE}" ]]; then
  read -r -p "Key setup — [1] Generate new key & request sigil.<SigilID>, [2] Provide existing secret key: " CHOICE
  if [[ "${CHOICE}" == "2" ]]; then
    KEY_MODE="import"
    read -r -p "Secret Key (base64url): " EXISTING_SECRET
  else
    KEY_MODE="generate"
  fi
fi

mkdir -p "${INSTALL_DIR}/keys" "${INSTALL_DIR}/scopes" "${INSTALL_DIR}/trans" "${INSTALL_DIR}/bootstrap" "${INSTALL_DIR}/tmp"

if [[ "${KEY_MODE}" == "import" ]]; then
  KOUT=$("${KEYTOOL}" --enclave-path "${INSTALL_DIR}/keys" -k "${EXISTING_SECRET}" import --name "node")
else
  KOUT=$("${KEYTOOL}" --enclave-path "${INSTALL_DIR}/keys" generate --name "node")
fi

echo "${KOUT}"
NODE_PUBKEY=$(echo "${KOUT}" | sed -n 's/.*Public Key: BASE64(\([^)]*\)).*/\1/p')
SIGIL_ID=$(echo "${KOUT}" | sed -n 's/.*SigilID: 💠\([A-Za-z0-9-]*\).*/\1/p')

if [[ -z "${NODE_PUBKEY}" || -z "${SIGIL_ID}" ]]; then
  echo "Failed to parse PublicKey / SigilID from keytool output." >&2
  exit 1
fi

if [[ -z "${TARGET_SCOPE}" ]]; then
  if [[ "${KEY_MODE}" == "generate" ]]; then
    TARGET_SCOPE="sigil.${SIGIL_ID}"
  else
    read -r -p "Target scope to verify & join (default sigil.${SIGIL_ID}): " TARGET_SCOPE
    TARGET_SCOPE="${TARGET_SCOPE:-sigil.${SIGIL_ID}}"
  fi
fi

echo "Node Pubkey : ${NODE_PUBKEY}"
echo "SigilID     : 💠${SIGIL_ID}"
echo "Target Scope: ${TARGET_SCOPE}"

# If generating a new key, request `sigil.<SigilID>` via rhex-craft
if [[ "${KEY_MODE}" == "generate" && -n "${SEED_USHER}" ]]; then
  echo "=== Requesting scope '${TARGET_SCOPE}' from seed usher ==="
  REQ_JSON="${INSTALL_DIR}/tmp/scope_req.json"
  REQ_RHEX="${INSTALL_DIR}/tmp/scope_req.rhex"
  cat > "${REQ_JSON}" <<JSON
{
  "scope": "${TARGET_SCOPE}",
  "token": "c3dhcm0",
  "ushers": ["${NODE_PUBKEY}", "${SEED_USHER}"]
}
JSON
  "${RHEX_CRAFT}" build \
    --scope "${PARENT_SCOPE}" \
    --author "${NODE_PUBKEY}" \
    --usher "${SEED_USHER}" \
    --rt "scope:request" \
    --json "${REQ_JSON}" \
    --get-head \
    "${REQ_RHEX}"

  "${RHEX_CRAFT}" submit \
    --rhex "${REQ_RHEX}" \
    --address "${SEED_USHER}" \
    --enclave "${INSTALL_DIR}/keys" \
    --request all
fi

cat > "${INSTALL_DIR}/config.json" <<JSON
{
  "config": "${INSTALL_DIR}/config.json",
  "bind": "0.0.0.0",
  "port": 1984,
  "root": "${INSTALL_DIR}/",
  "enclave": "${INSTALL_DIR}/keys/",
  "usher_key": "${NODE_PUBKEY}",
  "i_am": "${INSTALL_DIR}/iam.cbor",
  "scopes": "${INSTALL_DIR}/scopes/",
  "usher_map": "${INSTALL_DIR}/ushers.cbor",
  "trans_registry": "${INSTALL_DIR}/trans.cbor",
  "trans_store": "${INSTALL_DIR}/trans/",
  "bootstrap": "${INSTALL_DIR}/bootstrap/",
  "bootstrap_usher": "${SEED_USHER}",
  "join": "${SEED_USHER}",
  "sync_scope": "${TARGET_SCOPE}",
  "storage_share": {
    "medium": "${SHARE_MEDIUM}",
    "allocation": { "mode": "percent", "percent": ${SHARE_PERCENT} }
  }
}
JSON

echo "=== Starting usher-iroh (verifying '${TARGET_SCOPE}' & rehydrating cache) ==="
"${USHER_IROH}" -v --enclave "${INSTALL_DIR}/keys" listen \
  --config "${INSTALL_DIR}/config.json" \
  --join "${SEED_USHER}" \
  --sync-scope "${TARGET_SCOPE}" \
  --share-medium "${SHARE_MEDIUM}" \
  --share-percent "${SHARE_PERCENT}" \
  > "${INSTALL_DIR}/usher.log" 2>&1 &
echo $! > "${INSTALL_DIR}/usher.pid"

if [[ "${START_GATEWAY}" == "yes" ]]; then
  LGATEWAY_ADDR="127.0.0.1:1978" LGATEWAY_ENCLAVE="${INSTALL_DIR}/keys" LGATEWAY_USHER="${NODE_PUBKEY}" \
    "${LGATEWAY}" > "${INSTALL_DIR}/lgateway.log" 2>&1 &
  echo $! > "${INSTALL_DIR}/lgateway.pid"
  echo "LGateway listening on http://127.0.0.1:1978"
fi

echo "Node started! Tail log with: tail -f ${INSTALL_DIR}/usher.log"
