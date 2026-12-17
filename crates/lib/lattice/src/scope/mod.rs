use std::{collections::{HashMap, HashSet}, sync::Arc};

use crate::scope::membership::Membership;

use anyhow::Result;
use iroh::PublicKey;
pub use rhex;
use rhex::rt_structs::{
    policy::RtPolicySet,
    usher::{UsherRole, UsherStatus},
};

pub mod append;
pub mod check;
pub mod genesis;
pub mod get_policy_at;
pub mod handlers;
pub mod manage;
pub mod membership;
pub mod ushers;
pub mod validate;
pub mod walk;

#[derive(Debug, Clone)]
pub struct Scope {
    // canonical name of the scope
    pub name: String,
    // policy calculated from Rhex
    pub policy_map: Vec<(u64, RtPolicySet)>,
    // groups of members
    pub memberships: HashMap<([u8; 10], String), Vec<Membership>>,
    // ushers in the scope and their priority
    pub ushers: HashMap<UsherRole, HashMap<PublicKey, Vec<UsherStatus>>>,
    // List of aliases and their targets
    pub aliases: HashMap<String, [u8; 32]>,
    // The current hash of the last record in the chain.
    pub head: Option<[u8; 32]>,
    // Last updated
    pub updated: u64,
    pub revoked: bool,
    pub archived_forks: HashSet<[u8; 32]>,
    pub seen_nonces: HashSet<[u8; 16]>,
    pub seen_hashes: HashSet<[u8; 32]>,
    pub sigil_keys: HashMap<[u8; 10], PublicKey>,
    pub sigil_pq_keys: HashMap<[u8; 10], Arc<[u8]>>,
    pub sigil_to_endpoint: HashMap<[u8; 10], PublicKey>,
    pub genesis_hash: Option<[u8; 32]>,
    pub parent_create_hash: Option<[u8; 32]>,
    pub parent_at: Option<u64>,
    pub created_subscopes: HashMap<[u8; 32], (String, u64)>,
    pub claimed_invites: HashSet<String>,
    pub spent_scope_tokens: HashSet<[u8; 16]>,
}

impl Scope {
    pub fn new(name: &String, creator: &PublicKey) -> Result<Self> {
        let creator_sigil = rhex::signature::sigil_bytes_for_pk(creator.as_bytes());
        Self::new_with_sigil(name, creator_sigil, creator)
    }

    pub fn new_with_sigil(
        name: &String,
        creator_sigil: [u8; 10],
        creator_usher: &PublicKey,
    ) -> Result<Self> {
        let ship = Membership {
            issued: 0,
            eff: 0,
            exp: 1_000_000_000_000_000,
            by: creator_sigil,
        };
        let mut memberships = HashMap::new();
        let mut ushers = HashMap::new();
        let mut endpoint = HashMap::new();
        endpoint.insert(
            *creator_usher,
            vec![UsherStatus {
                issued: 0,
                eff: 0,
                exp: 1_000_000_000_000_000,
                by: creator_sigil,
            }],
        );
        ushers.insert(UsherRole::Actor, endpoint);

        let default_policy: RtPolicySet = match name.as_str() {
            "" => {
                memberships.insert((creator_sigil, "world_line_zero".to_string()), vec![ship]);
                RtPolicySet::default_lattice_policy()
            }
            _ => {
                memberships.insert((creator_sigil, "creator".to_string()), vec![ship]);
                RtPolicySet::default_scope_policy()
            }
        };

        let mut sigil_keys = HashMap::new();
        sigil_keys.insert(
            rhex::signature::sigil_bytes_for_pk(creator_usher.as_bytes()),
            *creator_usher,
        );

        let mut new_policy = Vec::new();
        new_policy.push((0, default_policy));
        Ok(Self {
            name: name.to_string(),
            policy_map: new_policy,
            memberships,
            ushers,
            aliases: HashMap::new(),
            head: None,
            updated: 0,
            revoked: false,
            archived_forks: HashSet::new(),
            seen_nonces: HashSet::new(),
            seen_hashes: HashSet::new(),
            sigil_keys,
            sigil_pq_keys: HashMap::new(),
            sigil_to_endpoint: HashMap::new(),
            genesis_hash: None,
            parent_create_hash: None,
            parent_at: None,
            created_subscopes: HashMap::new(),
            claimed_invites: HashSet::new(),
            spent_scope_tokens: HashSet::new(),
        })
    }
}

impl Scope {
    /// Computes the canonical personal `self.<sigil_id>` scope name for `pk`.
    pub fn self_scope_name(sigil: &[u8; 10]) -> String {
        let s = key::Key::format_sigil_10(sigil).to_lowercase();
        format!("self.{s}")
    }

    /// Returns `true` if `sigil` is not yet pinned in this scope's key directory
    /// (meaning a signer MUST attach its full inline public key so verifiers can resolve it).
    pub fn needs_inline_key(&self, sigil: &[u8; 10], is_pq: bool) -> bool {
        if is_pq {
            !self.sigil_pq_keys.contains_key(sigil)
        } else {
            !self.sigil_keys.contains_key(sigil)
        }
    }

    /// Interns this scope's Falcon-512 public keys against a shared `pool` so identical
    /// 897-byte keys across scopes share a single `Arc<[u8]>` allocation while keeping
    /// per-scope key pinning isolated.
    pub fn dedupe_pq_keys_from(&mut self, pool: &mut HashMap<[u8; 10], Arc<[u8]>>) {
        for (sigil, pk_arc) in self.sigil_pq_keys.iter_mut() {
            if let Some(shared) = pool.get(sigil) {
                if shared.as_ref() == pk_arc.as_ref() {
                    *pk_arc = Arc::clone(shared);
                }
            } else {
                pool.insert(*sigil, Arc::clone(pk_arc));
            }
        }
    }
}
