use std::sync::Arc;

use anyhow::Result;
use rhex::Rhex;

use crate::scope::{Scope, handlers};

impl Scope {
    /// # process_scope_changes(self, rhex)
    ///
    /// This takes a R⬢ and sees if it makes any modifications to
    /// the scope's access, ushers, and status.
    ///
    pub fn process_scope_changes(&mut self, rhex: &Rhex) -> Result<()> {
        self.seen_nonces.insert(rhex.intent.nonce);
        self.sigil_keys.insert(
            rhex::signature::sigil_bytes_for_pk(rhex.intent.usher.as_bytes()),
            rhex.intent.usher,
        );
        for sig in &rhex.sigs {
            if sig.pk.algo == rhex::signature::RhexSigAlgo::Falcon512 && sig.pk.key_bytes.len() > 10 {
                let sigil = rhex::signature::sigil_bytes_for_pk(&sig.pk.key_bytes);
                match sig.t {
                    rhex::signature::RhexSignatureType::Author => {
                        if sigil == rhex.intent.author {
                            self.sigil_pq_keys
                                .entry(sigil)
                                .or_insert_with(|| Arc::from(sig.pk.key_bytes.as_slice()));
                        }
                    }
                    rhex::signature::RhexSignatureType::Usher => {
                        self.sigil_pq_keys
                            .entry(sigil)
                            .or_insert_with(|| Arc::from(sig.pk.key_bytes.as_slice()));
                        self.sigil_to_endpoint
                            .entry(sigil)
                            .or_insert(rhex.intent.usher);
                    }
                    rhex::signature::RhexSignatureType::Quorum(_)
                        if rhex.intent.rt == "lattice:genesis"
                            || rhex.intent.rt == "scope:genesis" =>
                    {
                        self.sigil_pq_keys
                            .entry(sigil)
                            .or_insert_with(|| Arc::from(sig.pk.key_bytes.as_slice()));
                        self.sigil_to_endpoint
                            .entry(sigil)
                            .or_insert(rhex.intent.usher);
                    }
                    _ => {}
                }
            }
        }
        match rhex.intent.rt.as_str() {
            "scope:request" => handlers::scope::walk::walk_scope_request(rhex)?,
            "scope:create" => {
                if let Ok(rhex::data::RhexData::Binary(bin)) =
                    rhex::data::RhexData::from_slice(&rhex.data)
                    && let Ok(sc) = rhex::rt_structs::scope::RtScopeCreate::from_slice(&bin)
                    && let Some(curr) = rhex.curr
                {
                    let at = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
                    self.created_subscopes.insert(curr, (sc.scope, at));
                }
            }
            "lattice:genesis" => {
                handlers::scope::walk::walk_lattice_genesis_scope(rhex, self)?;
                if rhex.curr.is_some() {
                    self.genesis_hash = rhex.curr;
                }
            }
            "scope:genesis" => {
                handlers::scope::walk::walk_scope_genesis(rhex, self)?;
                if rhex.curr.is_some() {
                    self.genesis_hash = rhex.curr;
                }
            }
            "scope:end" => {}
            "scope:revoke" => handlers::scope::walk::walk_scope_revoke(rhex, self)?,

            "key:grant" => {
                handlers::key::walk::walk_key_grant(rhex, self)?;
                if let Ok(rhex::data::RhexData::Binary(bin)) =
                    rhex::data::RhexData::from_slice(&rhex.data)
                    && let Ok(kg) = rhex::rt_structs::key::RtKeyGrant::from_slice(&bin)
                {
                    for (sigil, pq_pk) in kg.pq_keys {
                        if rhex::signature::sigil_bytes_for_pk(&pq_pk) == sigil {
                            self.sigil_pq_keys
                                .entry(sigil)
                                .or_insert_with(|| Arc::from(pq_pk.as_slice()));
                        }
                    }
                }
            }
            "key:revoke" => handlers::key::walk::walk_key_revoke(rhex, self)?,

            "usher:assign" => {
                handlers::usher::walk::walk_usher_assign(rhex, self)?;
                if let Ok(rhex::data::RhexData::Binary(bin)) =
                    rhex::data::RhexData::from_slice(&rhex.data)
                    && let Ok(ua) = rhex::rt_structs::usher::RtUsherAssign::from_slice(&bin)
                {
                    for (ep_pk, pq_pk) in ua.pq_keys {
                        let sigil = rhex::signature::sigil_bytes_for_pk(&pq_pk);
                        self.sigil_pq_keys
                            .entry(sigil)
                            .or_insert_with(|| Arc::from(pq_pk.as_slice()));
                        self.sigil_to_endpoint.entry(sigil).or_insert(ep_pk);
                    }
                }
                for um in self.ushers.values() {
                    for pk in um.keys() {
                        self.sigil_keys
                            .insert(rhex::signature::sigil_bytes_for_pk(pk.as_bytes()), *pk);
                    }
                }
            }
            "usher:mirror" => handlers::usher::walk::walk_usher_mirror(rhex, self)?,
            "usher:dismiss" => handlers::usher::walk::walk_usher_dismiss(rhex, self)?,

            "policy:set" => handlers::policy::walk::walk_policy_set(rhex, self)?,
            "chain:merge" => {
                if let Ok(rhex::data::RhexData::Binary(bin)) =
                    rhex::data::RhexData::from_slice(&rhex.data)
                    && let Ok(m) = rhex::rt_structs::scope::RtChainMerge::from_slice(&bin)
                {
                    self.archived_forks.insert(m.losing_tip);
                }
            }
            "swarm:claim" => {
                handlers::swarm::walk::walk_swarm_join_claim(rhex, self)?;
            }
            "record:data"
                if rhex.intent.schema.as_deref() == Some("lattice://schema.swarm.join_claim/@0") =>
            {
                handlers::swarm::walk::walk_swarm_join_claim(rhex, self)?;
            }
            _ => {}
        }

        for (sigil, ep) in &self.sigil_to_endpoint {
            crate::util::log::register_endpoint_sigil(ep, *sigil);
        }
        Ok(())
    }

    pub fn process_scope_append(&mut self, rhex: &Rhex) -> Result<Vec<Rhex>> {
        let mut output = Vec::new();
        match rhex.intent.rt.as_str() {
            "scope:request" => output.push(handlers::scope::action::action_scope_request(rhex, self)?),
            "scope:genesis" => handlers::scope::action::action_scope_genesis()?,
            "scope:end" => {}
            "scope:revoke" => handlers::scope::action::action_scope_revoke()?,

            "key:grant" => handlers::key::action::action_key_grant()?,
            "key:revoke" => handlers::key::action::action_key_revoke()?,

            "usher:assign" => handlers::usher::action::action_usher_assign(rhex)?,
            "usher:mirror" => handlers::usher::action::action_usher_mirror(rhex)?,
            "usher:dismiss" => handlers::usher::action::action_usher_dismiss(rhex)?,

            "policy:set" => handlers::policy::action::action_policy_set()?,
            _ => {}
        }

        Ok(output)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScopeUpdateStatus {
    Success,
    NotUsed,
    Failed(String),
}

impl<T> From<anyhow::Result<T>> for ScopeUpdateStatus {
    fn from(res: anyhow::Result<T>) -> Self {
        match res {
            std::result::Result::Ok(_) => ScopeUpdateStatus::Success,
            std::result::Result::Err(err) => ScopeUpdateStatus::Failed(err.to_string()),
        }
    }
}
