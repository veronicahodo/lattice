# Things to audit

This is our magnum opus. We want to make this as enterprise ready, as iron clad as possible. Flaws now turn into catastrophic failure down the road so we want to go over this the best we can.

## `/crates/bin/lgateway`

- Make sure we cannot flood a node with the gateway. There should be limits on all the API calls.
- This ties into a lot of other parts, but we need to have a "naughty" list of keys that have abused us and are cut off, with the ability to whitelist something in case it needs the throughput.
- Make sure blobs are passed to the background so we aren't hung on uploading a 4GB file.
- Make sure the full suite of swarm commands are available. We should be able to kick nodes, although allow them to rejoin with a new token should it be issued to them.
- `/crates/bin/lgateway/templates/scopes/-root-/` What even is this? This must be left over from something. Remove unless you can see where it's used, which I doubt it is.

## `/crates/bin/trans-pack`

- Make sure we are making lattice compatible packages, so we can post them to a scope (via a blob) and the keys auto-verify on previously accepted developers, or prompt for acceptance. This requires a "personal" scope, usually `lattice://sigil.xxxx-xxxx-xxxx-xxxx.[pick a name]` that we can write "transform:approve" that will either approve an address (lattice://transform.whatever.action/hex_address) or a key (xxxx-xxxx-xxxx-xxxx) or inside a `record:data` encrypted record. That way we can allow just that one, that developer, or deny.
- Can we compress the packages? I feel like since they are reference once type things the one off decompression to have it handing around is acceptable.

## `/crates/bin/usher-iroh`

We need a complete security audit on this. While I understand Iroh provides a lot of buffer as far as security, we still need to make sure there's no space for shell execution, buffer overflows, DoS, anything that could disrupt our comms, corrupt the lattice, or otherwise hurt nodes interacting.

- Append seems pretty rock solid, but maybe we could make a fuzzer? Really, just throw some ideas in the summary doc about how we would do this. I don't really want to spend the workload on it now.
- Gossip could use some work. Make sure each node that is connecting is getting a list from a swarm peer of the scopes we care about. Maybe even devise a query:head format that takes multiple scopes, but is only available to swarm members.
- Make sure observe is a blind sign with the correct micromark time. Then make sure we are using it to anchor a non-forgeable timestamp. Make suggestions in the summary on how we can promote observers, and maybe how they can get something in return for their service.
- Make sure we are either allowing transforms or not. Transforms have to be able to be not utilized, for instance, verification transforms can not be required for a record to validate. They can cause a record NOT to be validated, but if the transform is not available, it just acts like nothing happened. Validation will work on non-transform enabled nodes because as long as the basic checks work, there's no transform to say the payload is incorrect.
- `query:*` is actually in the dir `request`, so like... change that lol. `request:*` is kinda not a core set anymore. `query:*` is ephemeral most of the time, unless the scope specifically enforces it.
- Make sure responses do not include sensitive data unless they are a member of the swarm. We should try and do as much OpSec for the user as possible.
- I'm not a huge fan of locking into one usher while making queries. An usher pool should have a way to determine which usher to reach out to. Like basic load balancing I guess. I keep falling back to DNS MX priorities and the back of my head says "No, that's stupid". Provide in the summary possible solutions.
- Can we cap transforms from doing too much? Either on time or load? Again, take no action, just provide options in the summary.
- Make sure bootstrap can take a chain file and build out from there. We want to be able to provide the root chain (to a point, I guess, no need to put every top level scope), the current set of root ushers, and the genesis key. The usher should be able to build everything it needs from that. Add to summary what we need to finish that.
