# Audit

## Things I Have Questions About

### `/crates`

#### `/crates/bin/`

##### `/crates/bin/keytool`

- Seems like there was a lot of reference to PublicKey. PublicKey is only used on Endpoints... so usher addressing. I don't know why we are even using it for filenames anymore, as a key doesn't necessarily need a PublicKey evaluation. Use lowercase SigilID for storage.
- `import.rs` Appears to import only an ed25519 key. It should also do pre-generated Falcon 512 keys too.
- `keytool view` - Change this to also allow a dir in target and have it show a summary of the key files in the dir
- `keytool sign` should be removed... as odd as that will sound, because without estabilishing a clock it can only sign as author and really if that's all it can do we can do that elsewhere.

##### `/crates/bin/lgateway`

- Kill the docs. We'll revamp them later because none of them are really even correct anymore.
- Does `./gateway/append.rs#post_append` handle quorum and observers correctly? Because if it has `k` but not `o`, and there's no more ushers in the scope or just because we'd rather a public observer we need to have it grab an observer some how (dedicated nodes that just take 32 bytes and signs over it with the current time in micromarks), that way time is incapable of being out of sync because the observer has no idea what it's signing, but in the case of meeting observer count it means they are taking the hash of the author sig + usher sig... aka `SIG( H( author_sig = SIG( H( rhex.intent ) ) || usher_sig = SIG( H( H( author_sigs[0..n] ) || rhex.context ) ) || time_in_micromarks ) )`. Because it has NO IDEA how to draw a time from that, and has no idea how many other observers are requested, anything but responding with the truest time possible shows us as outliers that can't be trusted.
- Are we literally using PublicKey just for file addressing? This seems hella dumb. Everything seems to be working around an Enclave that takes u8; 32... which is not what we need now. Use SigilID for file addressing, and indexing in the enclave. The PublicKey should only really be used as an EndpointId because we are not bringing ed25519 keys for authoring forward.
- `gateway/blob.rs` appears to use PublicKeys as well... but is that just for addressing the enclave?
- `gateway/mod.rs` has router entries for /swarm/* and I feel like those are again, supposed to be entries into a scope... I feel like we might be doing some of the work `usher-iroh`... I don't feel like we need different API endpoints when swarm is just reading records/appending from a scope.
- Yeah, `gateway/scope.rs` is doing all kinds of gymnastics to get the right version of the key in the right context. Refactor all this
- I aso don't see how the `post_swarm_*` even works... it's doing a `request:swarm_nodes` which should do nothing because if you want to see the nodes, just read the scope for the issued tokens and confirmation from nodes. `request:swarm_nodes` requires a bunch of logic for a separate query.
- `gateway/types.rs` make sure we are using all these. PostTemplate.scope is already flagged as unused. See if we can't slim up our comms.
- `static/` add tailwind local copy so we can operate offline.
