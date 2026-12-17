# Managing a Lattice Swarm (CLI & Web UI Guide)

A Lattice **swarm** is a coordinated group of nodes (`usher-iroh` instances) sharing storage, quorum, and scope replication around a swarm scope (by default `swarm`, or any custom scope you claim).

You can manage your swarm from the **command line** (`usher-iroh` and `rhex-craft`) or visually from the **LGateway Web UI** (**Swarm** tab). Both talk to the exact same underlying Lattice records and usher endpoints—use whichever fits your workflow.

---

## Quick Comparison: CLI vs. Web UI

| Task | Web UI (`lgateway` → Swarm Tab) | CLI (`usher-iroh` / `rhex-craft`) |
| :--- | :--- | :--- |
| **Initialize a seed node** | *(Run `usher-iroh` on the host first)* | `usher-iroh init --dir ./lattice --name node1` |
| **Start node & listen** | *(Target via top-right Usher selector)* | `usher-iroh listen --config ./lattice/config.json` |
| **Claim a scope as a swarm** | Click **Claim Swarm** in Scope Status banner | Appends `swarm:init` (or `usher-iroh init`) |
| **Mint a one-time invite** | Fill **Mint Encrypted Invite R⬢** form → **Mint Invite R⬢** | `usher-iroh invite` or `rhex-craft swarm invite` |
| **Join an existing swarm** | Copy the generated command from the invite box | `usher-iroh join "<uri>" --usher <ep> --key <passkey>` |
| **View fleet & storage pool** | Top summary cards + **Swarm Fleet & Join Approvals** | `rhex-craft swarm nodes --address <usher_ep>` |
| **Ping / inspect a node** | Click node card → **Ping Status** / **Copy Node ID** | `rhex-craft swarm nodes --address <usher_ep>` |
| **Approve a pending node** | Click **Approve & Add** on pending node card | `rhex-craft swarm approve --address <ep> --node <id>` |
| **Kick / remove a node** | Click node card → **Kick from Swarm** | Append `swarm:remove` / `request:swarm.kick` |
| **Inspect swarm records** | **Swarm Scope Records (`record:data`)** drawer or **Browse Scope** | `rhex-craft swarm inspect --address <usher_ep>` |

---

## 1. Starting Your Seed Node & Claiming a Swarm

Before you can manage a swarm in the Web UI or via `rhex-craft`, at least one seed `usher-iroh` node must be initialized and running.

### Via CLI

1. **Initialize the seed node** (creates the `-root-` and `swarm` scopes plus `config.json`):
   ```bash
   usher-iroh init --dir ./lattice --name node1
   ```
   *Tip: Pass `--key-file path/to/existing.key` if you want to reuse a pre-generated Falcon-512 key instead of creating a new one.*

2. **Start listening**:
   ```bash
   usher-iroh listen --config ./lattice/config.json
   ```
   Optional flags you may want when starting a node:
   - `--swarm-scope <scope>`: Use a custom swarm scope instead of `swarm`.
   - `--share-medium disk|ram` and `--share-percent <pct>` (or `--share-bytes <bytes>`): Set how much storage this node shares with the pool.
   - `--unsafe-dev-auto-approve`: *(Local loopback dev only)* Automatically approves incoming join requests without manual confirmation.

### Via Web UI (`lgateway`)

1. Open `lgateway` and make sure your **Target Usher (Endpoint ID)** in the top-right key control points to your running seed usher.
2. Switch to the **Swarm** tab.
3. In the top address bar, enter the swarm scope you want to manage (for example `swarm/$` or `my.team.swarm/$`) and click **Retrieve**.
4. Check the **Scope Status** banner:
   - **✓ Scope ready · Append allowed**: Your active author key has permission to mint invites and manage the swarm.
   - **Unclaimed**: If the scope exists but hasn't been initialized as a swarm yet, click **Claim Swarm** to append a `swarm:init` record.
   - **Read-only**: Switch your active author key in the top-right selector to a key in a group allowed to append `record:data` / `swarm:init` on that scope.

---

## 2. Inviting a New Node

Swarm invites are **one-time, post-quantum encrypted `record:data` entries** (encrypted with `blake3-xof-mac-v1`). The invite contains the swarm scope, gossip peer, assigned role, linked scopes, and an expiration timestamp.

### Via Web UI (`lgateway`)

1. Go to the **Swarm** tab and open the **Mint Encrypted Invite R⬢ (`record:data`)** panel.
2. Fill in the invite options:
   - **Alias (optional)**: A human-friendly label like `node2-onboard`. If set, `lgateway` also appends an `alias:set` record so the invite URI uses `@node2-onboard` instead of a raw hash.
   - **TTL (seconds)**: How long the invite stays valid (minimum `30`, default `600` seconds / 10 minutes).
   - **Node Role**:
     - `usher (Actor + Quorum)` — Full participating node that can sign and serve requests.
     - `mirror (Read/Sync Only)` — Passive replica that syncs and serves reads.
   - **Linked Scopes**: Comma-separated list of additional scopes the joining node should sync (e.g., `org.acme.docs`).
   - **Target Node SigilID / EndpointId (optional)**: Leave blank so any node with the passkey can use it, or bind it to a specific node key.
3. Click **Mint Invite R⬢**.
4. Copy the ready-to-run **Join command** shown in the result box and share it securely with the operator of the new node.

### Via CLI

You can mint an invite either directly from the seed node's config (`usher-iroh`) or remotely from any authorized workstation (`rhex-craft`):

**Option A — Using `usher-iroh` (on the seed node):**
```bash
usher-iroh invite \
  --config ./lattice/config.json \
  --scope swarm \
  --alias node2-onboard \
  --ttl 600 \
  --role usher \
  --linked org.acme.docs
```

**Option B — Using `rhex-craft` (remote CLI):**
```bash
rhex-craft swarm invite \
  --address <USHER_ENDPOINT_B64> \
  --scope swarm \
  --alias node2-onboard \
  --ttl 600 \
  --role usher \
  --linked org.acme.docs \
  --enclave ./keys
```

Both commands print the `URI`, `Usher`, `Key` (cipher passkey), and a complete copy-pasteable `join` command.

---

## 3. Joining an Existing Swarm

Once you have the invite URI, usher endpoint ID, and cipher passkey, run the join command on the new node.

### Using `usher-iroh join` (Recommended for new `usher-iroh` nodes)

```bash
usher-iroh join "lattice://<sigil>:<scope>/@node2-onboard" \
  --usher "<USHER_ENDPOINT_B64>" \
  --key "<CIPHER_PASSKEY_B64>" \
  --dir ./lattice-node2 \
  --medium disk \
  --percent 10
```

What this does automatically:
- Initializes `./lattice-node2` (or imports `--key-file` if provided).
- Fetches and decrypts the one-time invite record.
- Posts a signed `swarm:claim` (`SwarmJoinClaim`) to the swarm scope.
- Skips the challenge cleanly if the node's key is already enrolled in the swarm.

After joining, start the node:
```bash
usher-iroh listen --config ./lattice-node2/config.json
```

### Using `rhex-craft swarm join` (Standalone / Enclave-based join)

```bash
rhex-craft swarm join "lattice://<sigil>:<scope>/@node2-onboard" \
  --usher "<USHER_ENDPOINT_B64>" \
  --key "<CIPHER_PASSKEY_B64>" \
  --enclave ./keys \
  --medium disk \
  --percent 10
```

*Tip: If the invite URI includes a `<sigil>:` prefix and that usher's key is already in your local enclave, you can omit `--usher`.*

---

## 4. Monitoring Fleet Health & Storage

### Via Web UI (`lgateway`)

The **Swarm** tab gives you a live overview of the cluster:
- **Summary Cards**: Shows **Online / Total** swarm nodes (plus any nodes waiting on a status probe) and the **Shared Swarm Pool** progress bar (`used`, `free`, and `total` bytes across all nodes).
- **Swarm Fleet & Join Approvals**: Each node card displays:
  - Sigil and Endpoint ID
  - Role (`usher`, `mirror`, `seed-usher`) and `Seed / Local` badge
  - Membership badge (**In Fold** vs. **Pending Approval**)
  - Live probe badge (**Online**, **Offline**, or **Waiting for response…**)
  - Storage medium (`Disk` or `RAM (Diskless)`), allocation percentage/bytes, and usage bar
  - Synced scopes on that node
- **Node Action Drawer**: Click any node card to reveal quick actions:
  - **Ping Status**: Sends a live `swarm:node.status` probe directly to that node.
  - **Copy Node ID**: Copies the node's base64url Endpoint ID to your clipboard.
- **Swarm Scope Records (`record:data`)**: Lists decrypted `swarm:claim` and `record:data` entries on the right-hand panel. Click any entry to expand its JSON payload. (Unopened one-time encrypted invites are hidden to reduce noise.)
- **Browse Scope**: Click **Browse Scope** in the top action bar to jump directly to the Scope Browser for the active swarm scope.
- **History**: Click **History** in the top action bar to switch between recently inspected swarm scopes.

### Via CLI (`rhex-craft`)

List all nodes known to an usher with their approval state, storage medium, and used/quota bytes:
```bash
rhex-craft swarm nodes --address <USHER_ENDPOINT_B64> --enclave ./keys
```

Inspect all records in the swarm scope:
```bash
rhex-craft swarm inspect --scope swarm --address <USHER_ENDPOINT_B64> --enclave ./keys
```

---

## 5. Approving & Removing (Kicking) Nodes

### Approving a Pending Node

Unless `--unsafe-dev-auto-approve` is enabled on the seed usher, newly joined nodes remain in **Pending Approval** until an authorized operator approves them.

- **Web UI**: Locate the node marked **Pending Approval** in **Swarm Fleet & Join Approvals** and click **Approve & Add**.
- **CLI**:
  ```bash
  rhex-craft swarm approve \
    --address <USHER_ENDPOINT_B64> \
    --node <TARGET_NODE_ENDPOINT_B64> \
    --enclave ./keys
  ```

### Removing (Kicking) a Node

If a node needs to be removed from the swarm fold:

1. In the **Web UI** (**Swarm** tab), click the node's card in **Swarm Fleet & Join Approvals**.
2. Click **Kick from Swarm**.
   - `lgateway` appends a `swarm:remove` record to the swarm scope and sends a best-effort `request:swarm.kick` to the seed usher to drop it from memory immediately.
   - *Note: You cannot kick the active Seed / Local node from itself.*

---

## Troubleshooting

| Symptom | Likely Cause & Fix |
| :--- | :--- |
| **Scope not found** in Web UI | The scope hasn't been created on the target usher yet. Check that your **Target Usher** in the top-right key menu is pointing to the right `EndpointId`, or create the scope first. |
| **Scope is read-only for active key** | Your selected author key isn't in a group permitted by the scope's `policy:set` to append `record:data` or `swarm:init`. Switch to an authorized key in the top-right selector. |
| **Invite R⬢ not found / expired** | Invites are short-lived (`ttl` defaults to `600` seconds). Mint a fresh invite and run `join` before it expires. |
| **Node shows `Offline` after joining** | Ensure `usher-iroh listen` is running on the joined node and reachable over iroh, then click the node card and hit **Ping Status**. |
| **Unauthorized `swarm.nodes` or `swarm.approve`** | Make sure `--enclave` points to the enclave containing an enrolled/authorized key for that usher. |
