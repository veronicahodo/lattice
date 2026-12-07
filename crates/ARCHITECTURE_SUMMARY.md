# Lattice (`R⬢`) — Crate Inventory, Architecture & Technical Analysis Summary

**Target:** Post-quantum, user-sovereign distributed ledger and compute mesh built in Rust over Iroh QUIC (`rhex/v0`, `rhex-blob/v1`, `iroh-gossip`), with a thin local/mobile web gateway (`lgateway`) and standalone usher daemon (`usher-iroh`).  
**Workspace:** 17 crates (5 binaries, 12 libraries), ~28,196 lines of Rust/HTML/JS across `crates/bin/*` and `crates/lib/*`.

---

## 1. What We Are Working Towards

1. **Three-Primitive Ledger Interaction:** Every user/node interaction reduces to (a) reading a scope (`lattice://<scope>/`), (b) reading a record (`lattice://<scope>/<id>` via `@alias`, bare 64-char hex default, `hex:`, or `base64:`), or (c) appending a signed `Rhex` (`author` → `usher` → `quorum` → `submit`).
2. **Post-Quantum First Identity:** Falcon-512 (`897 B` PK, `1,281 B` SK, `~666 B` sig) is the primary root identity (`💠XXXX-XXXX-XXXX-XXXX` `SigilID` = `BLAKE3(pq_pk)[0..10]` in Crockford base32). Iroh Ed25519 transport keys (`EndpointId`) are deterministically derived from `pq_sk` (`BLAKE3("LATTICE_IROH_TRANSPORT_V1" || pq_sk)`) strictly for QUIC networking.
3. **Thin Membrane Client + Sovereign Server:**
   - `usher-iroh` is the always-on node daemon (desktop, home server, RPi w/ SSD, or VPS mirror) owning chain state, gossip sync, blob storage, transforms, and lineage caching.
   - `lgateway` is a thin HTTP/WebView shim (`rhex` + `comms` + `key` + `axum`, **zero** dependency on `lattice` or `scope`) holding only the user's personal `Enclave` keys and communicating with `usher-iroh` over Iroh. Target end-state is embedding `lgateway` inside Tauri/iOS/Android WebViews with hardware-sealed biometric `Enclave` backends.
4. **R⬢-Native Swarm Onboarding:** No off-chain invite servers or shared private keys. Nodes initialize with `usher-iroh init`, mint one-time encrypted `record:data` invites (`usher-iroh invite --scope <scope> --alias <name>`), and join via `usher-iroh join "lattice://<sigil>:<scope>/@<alias>" --usher <pk> --key <secret>`, which decrypts the invite, posts a signed `SwarmJoinClaim`, and receives automatic `key:grant` + `usher:assign`.

---

## 2. Contents of `crates/`

### Binaries (`crates/bin/*`)
| Crate | LOC | Role & Key Modules |
| :--- | ---: | :--- |
| **`usher-iroh`** | 6,561 | Primary network daemon & CLI (`init`, `invite`, `join`, `listen`, `submit`). Handles Iroh QUIC RPC (`server/`), `author`/`usher`/`quorum`/`observe`/`append` pipeline, `gossip/` scope & blob sync, `request/` (`query:{rhex,head,policy,lineage,blob,blob_token}`), `swarm.rs` (`SwarmRegistry`, `verify_join_claim_on_swarm`), `storage.rs` (disk/RAM quotas), and `trans/` (`libloading` transforms). |
| **`lgateway`** | 7,603 | Web-facing thin client shim (`127.0.0.1:1978`). Rust backend (~2,060 LOC across `gateway/{mod,scope,append,blob,swarm,convert,types}.rs`) + embedded UI (`templates/index.html`, `static/{shell,scope_browser,ui_kit,lens_builder,swarm_lens,markrhex,icons,time,append,settings}.js`). Depends only on `rhex`, `comms`, `key`, `util`, `axum`, `iroh`. |
| **`rhex-craft`** | 1,553 | Power-user CLI (`build`, `finalize`, `genesis`, `view`, `submit`, `swarm {nodes,approve,inspect,invite,join}`) for step-by-step R⬢ construction, head fetching, and manual signing. |
| **`trans-pack`** | 472 | Packages compiled native transform libraries (`.dylib`/`.so`/`.dll`) into `iroh-blobs` + `request:transform_install` R⬢ records. |
| **`keytool`** | 464 | Key enclave CLI (`generate`, `view`, `sign`, `import`, `upgrade`, multi-threaded `vanity` for Falcon-512 `SigilID` prefixes). |

### Libraries (`crates/lib/*`)
| Crate | LOC | Role & Key Modules |
| :--- | ---: | :--- |
| **`rhex`** | 5,052 | Core wire & DAG types: `Rhex`, `RhexIntent`, `RhexContext`, `RhexData`, `RhexSignature` (`Ed25519` / `Falcon512` inline & 10-byte `SigilId`), `rt_structs/*` (`policy`, `scope`, `key`, `usher`, `alias`, `request`, `data`, `swarm`, `identity`), `web.rs` (`WebCodecRegistry`), `check.rs`, `chain.rs`. |
| **`scope`** | 2,403 | Per-scope state machine (`Scope`), temporal `policy_map`, `memberships`, `ushers` (`Actor`/`Quorum`/`Mirror`), `aliases`, `sigil_pq_keys`, `sigil_to_endpoint`, `claimed_invites`, `created_subscopes`, and `handlers/{alias,key,policy,request,scope,swarm,usher}/{verify,walk,action}.rs`. |
| **`key`** | 853 | `Key` (Falcon-512 primary + derived Ed25519), `Enclave` (`populate`, `sign_agile`, `sign_agile_sigil`), and `crypto.rs` (`blake3-xof-mac-v1` AEAD deriving master keys from Falcon-512 `pq_sk` with legacy Ed25519 fallback). |
| **`comms`** | 830 | Shared Iroh networking: `PeerClient` (connection reuse, `usher_sign`, `quorum_sign`, `finalize_rhex`, fast `close()`), `ChatterRequest`/`Response`, and `blob.rs` (`BlobCapToken` + PoP verification, `query_blob_head`, `run_sliding_window_funnel`). |
| **`lattice`** | 718 | Multi-scope container (`Lattice`), disk replay (`startup.rs`), `scope:create`/`scope:update` lattice mutations (`handlers/`), and `lineage.rs` (`verify_lineage`, `verify_lineage_cached`). |
| **`transform`** | 675 | Dynamic transform ABI (`libloading`), `Descriptor` (`Lattice://` scope/@alias triggers, `Validate`/`Appending` hooks), `TransformRegistry`, `Package`. |
| **`blobstore`** | 487 | Content-addressed BLAKE3 blob store (`iroh-blobs` / disk) scoped by `(scope, hash)` with range reads and quota accounting. |
| **`iam`** | 196 | Node identity/location table (`IAm`) checked by `usher` before signing. |
| **`time`** | 145 | Sidereal Galactic Time (`GT[Sol.Luna.Turn@Mark.Submark.Micromarks]`, `1 micromark ≈ 86.164 µs`) anchored to `lattice:genesis`. |
| **`usher`** | 100 | `Usher` / `UsherMap` directory structs and CBOR persistence (`ushers.cbor`). |
| **`util`** | 91 | Unified structured logging (`util::log`). |
| **`processor`** | 13 | Placeholder/stub crate. |

---

## 3. Dense Architectural & Protocol Analysis

### A. Cryptographic & Identity Model
- **Signatures:** `RhexSignature` supports inline full keys (`897 B` Falcon-512) for `lattice:genesis`, `scope:genesis`, and stateless ephemeral queries, and compact 10-byte `SigilId` references for normal appended records. `Scope::process_scope_changes` pins `sigil → pq_pk` and `sigil → EndpointId` first-seen from `genesis`, `key:grant`, and `usher:assign`.
- **Encryption (`blake3-xof-mac-v1`):** Authenticated stream cipher (256-bit BLAKE3 XOF + 256-bit keyed BLAKE3 MAC, 24-byte random nonce, bound to `(version, algo, key_id, scope, rt)`). Master keys derive from Falcon-512 `pq_sk` (`DOMAIN_PQ_MASTER`), providing 128-bit post-quantum symmetric security.
- **Size & Serialization Discipline:** All byte buffers use `#[serde(with = "serde_bytes")]` in canonical CBOR (`cbor2`). `Rhex::data_size()` enforces `MAX_DATA = 2,048 B` and `MAX_OVERALL = 10,240 B`.

### B. Consensus, Admittance & Rate Limiting
- **Append Pipeline:** `Author` signs `intent` → `Usher` stamps `RhexContext { at, s }` and signs → `Quorum` (`k` of `quorum` ushers within `window`) signs → `finalize` computes BLAKE3 `curr` hash → `Submit` runs `Scope::final_check` (author, quorum, observer, `prev == head`, `data_hash`, delay, transforms) and persists `<prev_hex>.rhex` (or `genesis.rhex`).
- **Policy & Anti-Hammering:** `RtPolicySet` evaluates `(rt, groups)` rules for `k`, `o`, `delay`, `window`. `BUILT_IN_QUERY_RTS` (`query:{rhex,data,policy,head,lineage,blob_token,blob}`) enforce `check_rt_access` + `DelayTracker` (`delay: 0` configurable per scope).
- **Lineage Anchoring:** Every `scope:genesis` stores `parent_create_hash` and `parent_at` pointing to its parent scope's `scope:create`. `Lattice::verify_lineage_cached` walks `child → parent → … → "" (lattice:genesis)` in memory and caches verified `LineageReport`s.

### C. URI Grammar (`lattice://`)
- Canonical form: `lattice://[<sigil>:]<scope>/[<id>]` (where `<sigil>` is 16-char Crockford `xxxx-xxxx-xxxx-xxxx`, `<scope>` is `-root-` or dotted path, and `<id>` is `@alias`, bare 64-char hex, `hex:<hex>`, or `base64:<b64>`). Scheme, sigil, scope, `@alias`, and hex normalize to lowercase while preserving `base64:` case.

### D. Security Boundaries & Known Gaps for Next Tasks
1. **Stubbed `scope:request` token validation:** `validate_scope_request_token` in `lib/scope/src/handlers/scope/action.rs` currently returns `Ok(())`; production public nodes need real capability/payment token verification and `--auto-approve` disabled.
2. **Native transform RCE surface:** `libloading` runs `.so`/`.dylib` transforms in-process with full OS privileges and is incompatible with iOS App Store `dlopen` rules. Needs signature allowlisting and/or Wasm sandboxing.
3. **RPC & DoS bounds:** `usher-iroh/src/server/process.rs` currently caps incoming RPC streams at `50 MB` before CBOR decode; tightening per-stream limits for `Rhex` RPCs (`~1 MB`) protects low-RAM SBCs (e.g. Raspberry Pi).
4. **Partial-node lineage proof sync:** `Lattice::verify_lineage_cached` currently expects ancestor scopes to be loaded in `lattice.scopes`; nodes mirroring only a leaf sub-scope will need to fetch and pin ancestor `scope:genesis` / `scope:create` / `lattice:genesis` proof records from peers.
5. **Mobile `lgateway` readiness:** `lgateway` already embeds `templates/` and `static/` via `include_str!`, but `index.html` still loads `cdn.tailwindcss.com/3.4.17` externally and `Enclave` stores unencrypted `.key` files on disk. Moving to a `lib` crate + pre-compiled CSS + OS biometric key-sealing (`LAContext`/Keystore) completes mobile readiness.
