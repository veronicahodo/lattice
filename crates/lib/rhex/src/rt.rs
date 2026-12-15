/// Canonical Lattice & R⬢ record type (`intent.rt`) constants and predicates.

// Genesis & Scope Lifecycle
pub const LATTICE_GENESIS: &str = "lattice:genesis";
pub const LATTICE_MANIFESTO: &str = "lattice:manifesto";
pub const SCOPE_GENESIS: &str = "scope:genesis";
pub const SCOPE_CREATE: &str = "scope:create";
pub const SCOPE_REQUEST: &str = "scope:request";
pub const SCOPE_END: &str = "scope:end";
pub const SCOPE_REVOKE: &str = "scope:revoke";

// Keys & Ushers
pub const KEY_GRANT: &str = "key:grant";
pub const KEY_REVOKE: &str = "key:revoke";
pub const USHER_ASSIGN: &str = "usher:assign";
pub const USHER_MIRROR: &str = "usher:mirror";
pub const USHER_DISMISS: &str = "usher:dismiss";

// Policy, Aliases, Chain & Schemas
pub const POLICY_SET: &str = "policy:set";
pub const ALIAS_SET: &str = "alias:set";
pub const CHAIN_MERGE: &str = "chain:merge";
pub const SCHEMA_SET: &str = "schema:set";
pub const SCHEMA_RETIRE: &str = "schema:retire";

// Swarm & User Records
pub const SWARM_CLAIM: &str = "swarm:claim";
pub const SWARM_NODE_STATUS: &str = "swarm:node.status";
pub const RECORD_DATA: &str = "record:data";
pub const RECORD_MARKDOWN: &str = "record:markdown";
pub const RECORD_LINK: &str = "record:link";
pub const RECORD_NOTE: &str = "record:note";
pub const RECORD_RAW: &str = "record:raw";
pub const RECORD_FILE: &str = "record:file";
pub const RECORD_BINARY: &str = "record:binary";

// Ephemeral Query Record Types
pub const QUERY_RHEX: &str = "query:rhex";
pub const QUERY_HEAD: &str = "query:head";
pub const QUERY_POLICY: &str = "query:policy";
pub const QUERY_USHER_MAP: &str = "query:usher_map";
pub const QUERY_SCOPE_LIST: &str = "query:scope_list";
pub const QUERY_BLOB_TOKEN: &str = "query:blob.token";
pub const QUERY_BLOB: &str = "query:blob";
pub const QUERY_LINEAGE_PROOF: &str = "query:lineage_proof";
pub const QUERY_TRANS_REGISTRY: &str = "query:trans_registry";

pub const EPHEMERAL_QUERY_RTS: &[&str] = &[
    QUERY_RHEX,
    QUERY_HEAD,
    QUERY_POLICY,
    QUERY_USHER_MAP,
    QUERY_SCOPE_LIST,
    QUERY_BLOB_TOKEN,
    QUERY_BLOB,
    QUERY_LINEAGE_PROOF,
    QUERY_TRANS_REGISTRY,
];

/// Returns `true` if `rt` is a control-plane record type whose payload must be inline.
pub fn is_control_rt(rt: &str) -> bool {
    rt.starts_with("lattice:")
        || rt.starts_with("scope:")
        || rt.starts_with("policy:")
        || rt.starts_with("key:")
        || rt.starts_with("usher:")
        || rt.starts_with("alias:")
        || rt.starts_with("schema:")
        || rt == CHAIN_MERGE
        || rt == SWARM_CLAIM
}

/// Returns `true` if `rt` is a genesis record type (`lattice:genesis` or `scope:genesis`).
pub fn is_genesis_rt(rt: &str) -> bool {
    rt == LATTICE_GENESIS || rt == SCOPE_GENESIS
}

/// Returns `true` if `rt` is an ephemeral query/request record type that is never appended to a chain.
pub fn is_ephemeral_rt(rt: &str) -> bool {
    rt.starts_with("query:") || rt.starts_with("request:") || rt == SWARM_NODE_STATUS || EPHEMERAL_QUERY_RTS.contains(&rt)
}
