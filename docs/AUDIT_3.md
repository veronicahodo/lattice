# Things to Audit

## `/crates/bin/keytool`

- `import.rs` looks like it imports a ed25519 key, not our new falcon keys. We should not be using ed25519 for lattice signatures. Which brings up a thing... how are we listing the usher endpoint in the intent, but then using the usher's falcon key for signing? Because I don't think you can correlate the two without more data, correct?
- `upgrade.rs` can be stubbed, since there's nothing to upgrade from, as we generated all new falcon keys.
- `vanity.rs` needs to have the hardcoded crockford chars stripped because `base32` is exposed in the workspace and we should just use that.

## `/crates/bin/lgateway`

- `gateway/append.rs` has hard coded ephemeral record types. These I believe are defined in on of the `lib` crates. Reference those, instead of hard coding, so when we add more to the core we don't have to update everything. Also, the file is like 700 lines long almost. It's huge because there's so much hard coded matching. If we need to break it up further I'm down. maybe a `gateway/append/` dir instead of one monolithic file.
- `gateway/blob.rs` looks pretty good, but look at it anyways and make sure we have security in place to keep people without the appropriate key from accessing blobs.
- `gateway/convert.rs` just needs to be cleaned up and stripped of ed25519 usage for signing
- `gateway/mod.rs` - `struct GatewayState` is MASSIVE! Omg. The memory footprint has to be nuts. At least make sure everything we are carrying there needs to be there. Let's also make sure we are using all the routs and layers in `fn lgateway_router`.
- `gateway/scope.rs` has some issues in my mind. A: `fn get_keys` just tosses up whatever we have. I still don't like that. I feel like there needs to be some sort of "challenge" to make that work... I just don't know how. Not a fan of username/password, but open to anything else. B: Are all records signed now with SigilID for Author? Because on scope gen you have to have the full key there... right? or are we relying on the payload to say "This pq_pk is equal to that sigil"? Also... lineage is in here? I feel like that's separate. And is the back end actually calculating lineage correctly?
- `gateway/swarm.rs` - Why is swarm encrypt it's own thing? There should be an encrypt a typical payload, like whatever the payload of append can be, that just gets a toggle for encrypting. Swarm isn't anything privileged per se. It's just when we point the swarm controls to a scope we pick up what we need from either encrypted record:data (to keep it blind) or swarm:* with an encrypted payload. I guess we probably should talk about how we manage that. Let's address that in the summary.
- `gateway/types.rs` just needs to be glanced over to make sure there's no extra structs or enums that aren't used anymore, or that don't really make sense.
- `lib.rs` Gonna be real. hate all the environment variables. Let's work on making it a config file.
- `main.rs` - Why does it feel like so much is duplicated from usher-iroh, or am I just on one? The whole point of `lgateway` is basically a JSON to Rhex converter and vice versa. Please explain in summary if it actually does this and I'm being paranoid, or there is some overlap we can trim away.
- `static/swarm_lens.js` Like I like the look, but why are we not just building a lens over the scope? In summary let's discuss what controls we need to add and how we can string together functionality while keeping our read/append model.
- `static/tailwind.css` Did previous actions basically clone tailwind components we used? Can we just not pull in a compressed production version or something? Do I need to provide that?
- `static/time.js` triple check the math based on the comments on top. The time needs to meet those specific parameters to keep the chain valid and any fuck ups now are disastrous down the road.
- `static/settings.js` trying to figure out what this references "lg_scope_cache::" because that doesn't follow any syntax I've designed. Just provide an answer in summary.
- `templates/index.html` Um, really the only thing here is in the unified address bar, the "lattice://" and the entered text are kinda apart from each other. Kinda wanna have this tight like it was typed at the same time, just the prefix is a different color.
- `Cargo.toml` Are we still using futures-lite? make sure we are using all these items.

## `/crates/bin/rhex-craft`

- `genesis/` - We are no longer using this. We just write the lattice:genesis records with rhex-craft. Please remove it and any references.
- `submit.rs` Observer steps are wrong... observer signature should be over the same as quorum H( H( sorted_author_sigs) || usher_sig ), because we have no idea what the time is later to be able to recreate the hash served to the observer. Observer still responds with `RhexSignatureType::Observer(time)` where time is local to the signer, not the requester.
- `swarm.rs` - I swear to god we are reimplementing this in usher-iroh _differently_ and _again_ so like... this is where we need to make sure all the functions from usher-iroh, lgateway, and rhex-craft just pull from `/crates/lib/comms` or whatever. Literally: `lgateway` is a shim for JSON to Rhex, `usher-iroh` handles I/O for both Iroh and the machine. `rhex-craft` just takes the same JSON conversion from `lgateway`. So all of them are executing the same action in the append... so there shouldn't be 3 different implementations.

## `/crates/bin/trans-pack`

It's huge. Break it up into separate `.rs` files.

## `/crates/bin/usher-iroh`

- `append/mod.rs` - Another huge file. Break it out into more files.
- `append/store.rs` - `fn append_store` I don't think is used anymore. Verify and remove if that's the case.
- `author/mod.rs` - AuthorSign is disabled until we can figure out capability-token auth. Provide suggestions in summary.
- `gossip/blob_sync.rs` needs analysis to make sure we can't exploit it.
- `gossip/sync.rs` is also big. Please expand into multiple files.
- `observe/mod.rs` is, I think, the accurate way to calc observer signatures. But also I feel like it should be in a library and not in `usher-iroh`
- `quorum/mod.rs` gives a pass to quorum on `lattice:genesis`, and that does not need to be the case anymore.
- `response/` is unused? Remove if so.
- `server/appstate.rs` once again seems like a massive memory footprint. `trans_registry` can bloat easily.
- `server/blob_handler.rs` Why are we using civil time? The only time we shouldn't be using micromarks is when displaying to user, and it's only in conjunction with Genesis Time (GT)
- `server/mod.rs` I feel like the displaying of the address in v4/v6 could be integrated into `server/address.rs`
- `server/process.rs` make sure we are tight here. Make sure there's no code escape or smashing this that makes it go awry.
- `usher/` this feels weirdly named. the whole thing is the usher, why are we making a sub crate called usher? Also, this seems to implement some IAm shit... but like, I don't think IAm works as I intended. IAm is supposed to be so you can have multiple devices, and just because the key isn't local to your current device, if another node has it, it sigs instead of your local. This is only available for AuthorSign and QuorumSign because UsherSign would require an usher rewrite. It should never really need to be on UsherSign anyways because your already specifying the key in the address.
- `config.rs` - There has to be a better way. It just _looks_ bad. Are we using all these flags?
- `log.rs` is necessary? I don't feel like that's the case but what do I know.
- `setup.rs` is huge. Again, feels like a bunch of swarm controls that could be elsewhere.
- `swarm.rs` - Like I said in `lgateway`, feel like we're doing the same thing differently here.

## `/crates/lib/key`

- We're storing the ed25519 key in the struct? I thought the secret key was a derivative of the falcon key, so there's no need to store, since again... the only thing we are using it for is Iroh's comms, and not any cryptography in records.
- There seems to be a lot of legacy code to support ed25519 signing, and like I've stated before, we are gonna instance a new lattice, so no legacy code for supporting ed25519 signing.
- `crypto.rs` - Make sure this is rock solid. This breaks it's shitty for the whole lattice.
- `enclave.rs` In summary explain how we are securing this. Explain how AEAD sealed files get used. `keytool` didn't seem to have the access to this. It also needs to be able to access encrypted files. Also, still haven't spun up dev environments to build the apps, so using just analysis make sure our enclave works as intended.
- `lib.rs` still is focused on ed25519. Again, ed25519 is only for Iroh comms and even then we need to make sure we are creating a path forward for when Iroh upgrades.

## `/crates/lib/lattice`

- `blobstore/mod.rs` make sure, much like in usher and lgateway, that this is secure and we can't leak data to people that have never had access to it.
- `comms/blob.rs` - I feel like this might be the gateway to the transforms creating hardware interactions. Like at the end of the day we are shoving binary to either a disk or a device. Let's make that a conduit, so we can also later mount transform export as binary data input to hardware. Suggest methods that provide a universality between the disk append and perceiving any hardware interaction. What I'm thinking is a High Performance Capacity (HPC)... a one shot action to hardware that shits back R⬢ to incorporate back into the lattice.
- `comms/chatter.rs` make sure there's no way to jump the process... no signing as usher without author, no quorum without usher, and observer is blind to what it's doing.
- `comms/pool.rs` Make sure this is solid as well... we don't want people to be able to exploit the usher selection algorithm or find weak nodes to hammer.
- `/crates/lib/lattice/src/handlers/lattice/verify.rs` (and `walk.rs`) <- what is this path? I feel like this could be somewhere better?
- `iam/mod.rs` Ok... so IAm I don't think is actively doing much right now, correct? Like... I think I explained previously, IAm is basically so we can know what keys are where and how we can sign as those keys. In the summary provide a path to that safely.
- `processor/mod.rs` There's no way we need this, right? Remove if the case.
- `scope/genesis/` feels like it's doing the same thing as in the handlers dir. I prefer it here I guess.
- `scope/handlers/` let's make sure these are all working like they should. Make sure all the record types process correctly.
- `walk/` Still used? I don't feel like it is. If it is, it should probably be somewhere else named something else.
- `build_from_genesis.rs` is completely commented out. Remove please.
- `scope/check.rs` make sure we are applying all the appropriate checks
- `scope/from_chain.rs` takes in TransformRegistry but never uses it. I feel like this whole thing isn't used anymore because we have record handling in here, which is not where it should be. Please analyze and make suggestions in summary.
- `scope/manage.rs` Make sure this is right. Again we have another place that record types are hardcoded. Let's make sure we aren't doing this in 10 other places.
- `scope/mod.rs` `struct Scope` is big... and has a ton of sigil values. And then we have things like claimed invites, forks, revocation... I just feel like all of this is stuff we need can be built as needed. I feel like we are trying to handle all possibilities at once with this scope structure. Offer suggestions in summary.
- `scope/process_key.rs` seems redundant compared to other parts (handlers, especially)
- `usher/` Make sure we are using this, because this keeps us from querying every time. Summarize how much it would take to include Tor integration in the summary.
- `web/builtins.rs` feels dumb. We've got all the ToWeb/FromWeb entries here. I don't like this. If we are using `handlers/` I feel like they should be in there with the individual record type processing, right?
- `web/mod.rs` show in summary any additional controls you think might come in handy, as I'm sure this isn't exhaustive by any means.
- `web/schema.rs` Make a separate doc in canvas called "Schema How To" and shows the ways to define schema and how to submit them as a `schema:set` and potentially alias them to `lattice://scope/@version-num`
- `bootstrap.rs` feels really small and only loads the usher map from disk...? Why? I feel like this was meant to be more.
- `lineage.rs` make sure this looks right and isn't bloated (it kinda feels that way). Also, make sure we can't forge lineage.

## `/crates/lib/rhex`

- `rt_structs` This was supposed to be the place that we handle the ins and outs of specific record structures, but now I feel this is spread EVERYWHERE. The idea was "I need to change `policy:set` so I'm going to `rt_structs` and looking at `policy.rs`. I know we can't pack the ToWeb/FromWeb here because then we are circular referencing `lattice`, but put some suggestions in summary.
- `build.rs` `fn build` is not referenced by what I can tell. Remove if the case.
- `check.rs` Since we can now look up schema, we should fix `fn check_schema`.
- `context.rs` Are we able to establish spacial for an usher? Like `s_ref` is basically _what_ `s_data` is... e.g. "Lat/Long", "Building/Rack/Node". Make a config file thing I guess... or a command line option... or both lol
- `data.rs` once again has a hardcoded list of record types. Still doesn't feel right even here.
- `intent.rs` So since we are shortening the author to a sigilID, make sure when we are receiving a record for submission (or query) and the author isn't explicitly recorded in the scope through a *:genesis or usher:assign/key:grant that the full author key is in the signature because OTHERWISE we have no idea of making sure the sigil matches the sig.
- `print.rs` tighten up `pretty_print`... make it show more concise information. Sigs/keys/data... pretty much anything Base64 we need to just show the first 5 and last 5 bytes or so... and then offer a version that does expand all that. Make sure `/crates/bin/rhex-craft` uses this in the compact version by default and allow a `--full` command on view.
- `signature.rs` another critical part, please make sure we are not screwing up signatures in any way.
- `validate.rs` only used ed25519? That doesn't seem right or helpful. Maybe we are doing this elsewhere?

## `/crates/lib/time`

- `lib.rs` make sure we are doing time math right here as well.

## `/crates/lib/transform`

- Make sure we are mounting correctly. Change it to make our current URI schema valid, so instead of "mount", use the standard ".subscope" notation (accept "{scope}.subscope" as well), OR in the RARE chance we need the full name of the scope under another scope I guess have "other.scope.{scope}". Also make sure we are pulling in the additional values it needs. So we mount onto a scope that either triggers by verification or appending, and then we need to have it collect other values in the form of a lattice values (`lattice://some.scope::named.value`) or whole records (`lattice://some.scope/hash`), it's up to the transform to correctly provide the ability to deCBOR the data depending on the value. Single values are obviously the raw data, but records need to be deCBORed into a R⬢ (rhex).
- I'm not really ready for this part, so just make sure that the code makes sense and there's no immediate issues. If you think of anything, please put it in the summary.
