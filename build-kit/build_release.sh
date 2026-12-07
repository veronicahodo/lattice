#!/usr/bin/env bash
set -euo pipefail

# Build & package `rhex-craft`, `lgateway`, `usher-iroh`, and `keytool`
# into a portable installation tarball under ./dist/.
#
# Usage:
#   ./build_release.sh                       # build for host target
#   ./build_release.sh x86_64-unknown-linux-gnu
#   ./build_release.sh aarch64-apple-darwin

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="${REPO_ROOT:-$(cd "${SCRIPT_DIR}/.." && pwd)}"
TARGET="${1:-}"
OUT_DIR="${OUT_DIR:-${SCRIPT_DIR}/dist}"

cd "${REPO_ROOT}"

BINS=(rhex-craft lgateway usher-iroh keytool)
BUILD_ARGS=(build --release)
for b in "${BINS[@]}"; do
  BUILD_ARGS+=(-p "${b}")
done

if [[ -n "${TARGET}" ]]; then
  echo "=== Building release binaries for target: ${TARGET} ==="
  rustup target add "${TARGET}" >/dev/null 2>&1 || true
  cargo "${BUILD_ARGS[@]}" --target "${TARGET}"
  BIN_SRC="${REPO_ROOT}/target/${TARGET}/release"
  PKG_NAME="lattice-node-${TARGET}"
else
  HOST_TAG="$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)"
  echo "=== Building release binaries for host: ${HOST_TAG} ==="
  cargo "${BUILD_ARGS[@]}"
  BIN_SRC="${REPO_ROOT}/target/release"
  PKG_NAME="lattice-node-${HOST_TAG}"
fi

STAGE="${OUT_DIR}/${PKG_NAME}"
rm -rf "${STAGE}"
mkdir -p "${STAGE}/bin"

for b in "${BINS[@]}"; do
  if [[ -f "${BIN_SRC}/${b}" ]]; then
    cp "${BIN_SRC}/${b}" "${STAGE}/bin/"
    chmod +x "${STAGE}/bin/${b}"
  elif [[ -f "${BIN_SRC}/${b}.exe" ]]; then
    cp "${BIN_SRC}/${b}.exe" "${STAGE}/bin/"
  else
    echo "Missing compiled binary: ${BIN_SRC}/${b}" >&2
    exit 1
  fi
done

cp "${SCRIPT_DIR}/setup.sh" "${STAGE}/setup.sh"
cp "${SCRIPT_DIR}/setup.bat" "${STAGE}/setup.bat"
cp "${SCRIPT_DIR}/README.md" "${STAGE}/README.md"
chmod +x "${STAGE}/setup.sh"

cat > "${STAGE}/config.template.json" <<'JSON'
{
  "config": "./config.json",
  "bind": "0.0.0.0",
  "port": 1984,
  "root": "./",
  "enclave": "./keys/",
  "i_am": "./iam.cbor",
  "scopes": "./scopes/",
  "usher_map": "./ushers.cbor",
  "trans_registry": "./trans.cbor",
  "trans_store": "./trans/",
  "bootstrap": "./bootstrap/",
  "storage_share": {
    "medium": "disk",
    "allocation": { "mode": "percent", "percent": 15.0 }
  }
}
JSON

if [[ "${TARGET}" == *"windows"* ]]; then
  ZIPBALL="${OUT_DIR}/${PKG_NAME}.zip"
  (cd "${OUT_DIR}" && zip -qr "${ZIPBALL}" "${PKG_NAME}")
  echo "=== Packaged: ${ZIPBALL} ==="
else
  TARBALL="${OUT_DIR}/${PKG_NAME}.tar.gz"
  tar -C "${OUT_DIR}" -czf "${TARBALL}" "${PKG_NAME}"
  echo "=== Packaged: ${TARBALL} ==="
fi
