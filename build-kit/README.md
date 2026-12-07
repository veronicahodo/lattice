# Lattice Node Build Kit (`build-kit/`)

This kit compiles `rhex-craft`, `lgateway`, `usher-iroh`, and `keytool` in release mode, packages them for deployment on another machine, and provides `setup.sh` to enroll a new node into an existing swarm.

---

## 1. Building & Packaging (`build_release.sh`)

Run `build_release.sh` from inside `build-kit/` (or pass `REPO_ROOT=/path/to/lattice`):

**Build for the current host:**
```bash
./build_release.sh
```

**Cross-compile for another platform:**
```bash
# Linux x86_64
./build_release.sh x86_64-unknown-linux-gnu

# Linux ARM64 (e.g. Raspberry Pi / SBC)
./build_release.sh aarch64-unknown-linux-gnu

# macOS Apple Silicon
./build_release.sh aarch64-apple-darwin

# Windows x86_64 (cross-compile from macOS/Linux with mingw-w64 or cargo-zigbuild)
./build_release.sh x86_64-pc-windows-gnu
```

### Windows Native / Cross-Compile Notes
- **Cross-compiling from macOS/Linux:** Install `mingw-w64` (`brew install mingw-w64`) and `rustup target add x86_64-pc-windows-gnu`. `build_release.sh` outputs `build-kit/dist/lattice-node-x86_64-pc-windows-gnu.zip` containing `.exe` binaries and `setup.bat`.
- **Building directly on Windows:** Install `rustup` + MSVC Build Tools and run `cargo build --release -p rhex-craft -p lgateway -p usher-iroh -p keytool`.

### Windows Target Install (`setup.bat`)
Extract the `.zip` on Windows and run from `cmd.exe`:
```bat
setup.bat --seed "<SEED_USHER_PUBKEY_BASE64>" --generate-key --medium disk --percent 15
```
Or import an existing key:
```bat
setup.bat --seed "<SEED_USHER_PUBKEY_BASE64>" --secret-key "<YOUR_BASE64URL_SECRET_KEY>" --scope "sigil.XXXX-XXXX-XXXX-XXXX"
```


*(Cross-compiling from macOS to Linux requires a matching linker such as `cross` or `zigbuild`/`x86_64-linux-gnu-gcc` configured in Cargo.)*

The script stages all binaries under `build-kit/dist/lattice-node-<target>/` alongside `setup.sh`, `config.template.json`, and `README.md`, and produces:

```text
build-kit/dist/lattice-node-<target>.tar.gz
```

---

## 2. Installing on a Target System (`setup.sh`)

Copy `lattice-node-<target>.tar.gz` to the target host, extract it, and run `setup.sh`:

```bash
tar -xzf lattice-node-*.tar.gz
cd lattice-node-*
```

### Option A — Generate a New Key & Request `sigil.<SigilID>`
Generates a fresh Ed25519 key in `./lattice-node/keys/`, submits a `scope:request` for `sigil.<xxxx-xxxx-xxxx-xxxx>` (using the new key's `SigilID`) via `rhex-craft`, verifies its spot in the scope, rehydrates the local scope cache (`--sync-scope`), and starts `usher-iroh`:

```bash
./setup.sh \
  --seed "<SEED_USHER_PUBKEY_BASE64>" \
  --generate-key \
  --medium disk \
  --percent 15
```

For a diskless device sharing 25% of RAM and also launching the web console:
```bash
./setup.sh \
  --seed "<SEED_USHER_PUBKEY_BASE64>" \
  --generate-key \
  --medium ram \
  --percent 25 \
  --with-gateway
```

### Option B — Provide Your Own Secret Key & Scope
Imports your base64url `SecretKey` into the node's enclave, verifies your key's membership/ushership in `--scope`, rehydrates the local scope cache, and starts `usher-iroh`:

```bash
./setup.sh \
  --seed "<SEED_USHER_PUBKEY_BASE64>" \
  --secret-key "<YOUR_BASE64URL_SECRET_KEY>" \
  --scope "sigil.XXXX-XXXX-XXXX-XXXX"
```

### Verifying Startup
Check `${INSTALL_DIR}/usher.log` for:
- `[OK   ] [usher-iroh] rehydrate | scope '...' cached (... record(s), key_verified=true)`
- `[OK   ] [usher-iroh] swarm     | approved by 💠... — added to the fold`
