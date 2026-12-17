use anyhow::Result;
use iroh::PublicKey;
use rhex::{
    Rhex,
    check::CheckStatus,
    data::RhexData,
    rt_structs::usher::UsherRole,
    signature::RhexSignatureType::{self, Observer, Quorum},
};

use crate::scope::Scope;

impl Scope {
    /// Resolves a signature's `AgileKey` (Falcon-512, 10-byte SigilID or full inline key)
    /// to `(signer_sigil, optional_endpoint_pk, full_verifying_key_bytes)`.
    pub fn resolve_sig_pk_and_bytes(
        &self,
        sig: &rhex::signature::RhexSignature,
        rhex: &Rhex,
    ) -> Option<([u8; 10], Option<PublicKey>, Vec<u8>)> {
        match sig.pk.algo {
            rhex::signature::RhexSigAlgo::Falcon512 => {
                let sigil = sig.pk.sigil_id_bytes()?;
                if sig.pk.key_bytes.len() == 10 {
                    let endpoint_pk = self.sigil_to_endpoint.get(&sigil).copied();
                    if let Some(pq_pk) = self.sigil_pq_keys.get(&sigil) {
                        return Some((sigil, endpoint_pk, pq_pk.to_vec()));
                    }
                    let mut found_pk: Option<Vec<u8>> = None;
                    let mut found_ep: Option<PublicKey> = endpoint_pk;
                    for other in &rhex.sigs {
                        if other.pk.algo == rhex::signature::RhexSigAlgo::Falcon512
                            && other.pk.key_bytes.len() > 10
                            && other.pk.sigil_id_bytes() == Some(sigil)
                        {
                            if found_pk.is_none() {
                                found_pk = Some(other.pk.key_bytes.clone());
                            }
                            if matches!(other.t, rhex::signature::RhexSignatureType::Usher) {
                                found_ep = Some(rhex.intent.usher);
                            }
                        }
                    }
                    if let Some(pk_bytes) = found_pk {
                        return Some((sigil, found_ep, pk_bytes));
                    }
                    None
                } else {
                    if let Some(registered_pq) = self.sigil_pq_keys.get(&sigil) {
                        if registered_pq.as_ref() == sig.pk.key_bytes.as_slice() {
                            let ep = self.sigil_to_endpoint.get(&sigil).copied().or_else(|| match sig.t {
                                rhex::signature::RhexSignatureType::Usher => Some(rhex.intent.usher),
                                rhex::signature::RhexSignatureType::Quorum(_)
                                    if rhex.intent.rt == "lattice:genesis"
                                        || rhex.intent.rt == "scope:genesis" =>
                                {
                                    Some(rhex.intent.usher)
                                }
                                _ => None,
                            });
                            return Some((sigil, ep, registered_pq.to_vec()));
                        }
                        return None;
                    }
                    let ep = match sig.t {
                        rhex::signature::RhexSignatureType::Author => {
                            if sigil != rhex.intent.author {
                                return None;
                            }
                            None
                        }
                        rhex::signature::RhexSignatureType::Usher => Some(rhex.intent.usher),
                        rhex::signature::RhexSignatureType::Quorum(_)
                            if rhex.intent.rt == "lattice:genesis"
                                || rhex.intent.rt == "scope:genesis" =>
                        {
                            Some(rhex.intent.usher)
                        }
                        rhex::signature::RhexSignatureType::Observer(_) => None,
                        _ => return None,
                    };
                    Some((sigil, ep, sig.pk.key_bytes.clone()))
                }
            }
        }
    }

    pub fn check_same_scope(&self, rhex: &Rhex) -> Result<CheckStatus> {
        // See if this record is even for this scope
        if self.name != rhex.intent.scope {
            return Ok(CheckStatus::NotThisScope {
                presented: rhex.intent.scope.to_string(),
                expected: self.name.to_string(),
            });
        };
        Ok(CheckStatus::Success)
    }

    /// # check_prev
    /// Makes sure the presented `intent.prev` matches the scope head,
    /// or `curr` of the last Rhex in the Scope
    pub fn check_prev(&self, rhex: &Rhex) -> Result<CheckStatus> {
        // Does previous match head?
        if rhex.intent.prev != self.head {
            return Ok(CheckStatus::PrevHashMismatch {
                presented: rhex.intent.prev,
                expected: self.head,
            });
        };
        Ok(CheckStatus::Success)
    }

    /// # check_nonce
    /// Checks to see if the `intent.nonce` has been reused for this
    /// Scope
    ///
    pub fn check_nonce_mem(&self, nonce: [u8; 16]) -> CheckStatus {
        if self.seen_nonces.contains(&nonce) {
            CheckStatus::NonceReused
        } else {
            CheckStatus::Success
        }
    }

    pub fn check_nonce(&self, nonce: [u8; 16], path: &String) -> Result<CheckStatus> {
        // skim for nonce reuse
        if self.check_nonce_reused(nonce, path)? {
            return Ok(CheckStatus::NonceReused);
        };
        Ok(CheckStatus::Success)
    }

    /// # check_rt_access
    /// check to make sure we can append this record as the author
    /// at this coordinate.
    ///    
    pub fn check_rt_access(&self, rhex: &Rhex) -> Result<CheckStatus> {
        if rhex.intent.rt == "lattice:genesis" {
            if self.name.is_empty() && self.head.is_none() {
                return Ok(CheckStatus::Success);
            }
            return Ok(CheckStatus::RtNotAllowed);
        }
        let time = time::get_current_time();
        let groups = self.member_of_at(&rhex.intent.author, &time)?;
        let policy = self.get_policy_at(&time);
        let submittable = policy.can_submit(&rhex.intent.rt, &groups);
        if !submittable {
            if groups.is_empty() {
                return Ok(CheckStatus::AccessDenied);
            }
            return Ok(CheckStatus::RtNotAllowed);
        }
        Ok(CheckStatus::Success)
    }

    pub fn check_rt_access_per(
        &self,
        rt: &String,
        key: &[u8; 10],
        time: &Option<u64>,
    ) -> Result<CheckStatus> {
        let time = if let Some(time) = time {
            time.clone()
        } else {
            time::get_current_time()
        };
        let groups = self.member_of_at(key, &time)?;
        let policy = self.get_policy_at(&time);
        let submittable = policy.can_submit(rt, &groups);
        if !submittable {
            if groups.is_empty() {
                return Ok(CheckStatus::AccessDenied);
            }
            return Ok(CheckStatus::RtNotAllowed);
        }
        Ok(CheckStatus::Success)
    }

    /// # check_authors(self, rhex, time)
    ///
    /// Checks to make sure each author has valid access to the scope
    /// at that time
    ///
    pub fn check_authors(&self, rhex: &Rhex, time: &u64) -> Result<Vec<CheckStatus>> {
        let mut output = Vec::new();
        let mut pos: u8 = 0;

        let author_sigs = rhex.get_sigs(&RhexSignatureType::Author).unwrap_or_default();

        for sig in &author_sigs {
            if sig.t != RhexSignatureType::Author {
                output.push(CheckStatus::SignatureInvalid(pos));
            } else if let Some((author_sigil, _, pk_bytes)) = self.resolve_sig_pk_and_bytes(sig, rhex) {
                let valid = author_sigil == rhex.intent.author
                    && sig
                        .validate_with_pq_bytes(&rhex.get_hash(RhexSignatureType::Author), &pk_bytes)
                        .unwrap_or(false);
                if !valid {
                    output.push(CheckStatus::SignatureInvalid(pos));
                } else if self.name.is_empty()
                    && self.head.is_none()
                    && rhex.intent.rt == "lattice:genesis"
                {
                    output.push(CheckStatus::Success);
                } else {
                    output.push(self.check_rt_access_per(
                        &rhex.intent.rt,
                        &author_sigil,
                        &Some(*time),
                    )?);
                }
            } else {
                output.push(CheckStatus::SignatureInvalid(pos));
            }
            pos += 1;
        }
        Ok(output)
    }

    /// # check_quorum
    ///
    /// Checks the quorum count, and then iterates over the sigs to
    /// make sure they are valid for this submission
    ///
    pub fn check_quorum_and_observers(&self, rhex: &Rhex, time: &u64) -> Result<CheckStatus> {
        let is_open_genesis =
            self.name.is_empty() && self.head.is_none() && rhex.intent.rt == "lattice:genesis";
        let all_ushers = self.usher_index_at(time.clone())?;
        let actor_ushers = all_ushers.get(&UsherRole::Actor).cloned().unwrap_or_default();
        let quorum_ushers = all_ushers.get(&UsherRole::Quorum);
        let mut quorum_ushers = if quorum_ushers.is_some() {
            quorum_ushers.unwrap().clone()
        } else {
            vec![]
        };
        quorum_ushers.extend(actor_ushers);
        if is_open_genesis && !quorum_ushers.contains(&rhex.intent.usher) {
            quorum_ushers.push(rhex.intent.usher);
        }
        let policy = self.get_policy_at(time);
        let groups = if is_open_genesis {
            vec!["world_line_zero".to_string()]
        } else {
            self.member_of_at(&rhex.intent.author, &time)?
        };
        // Get the window so we know if quorum sigs are within it
        let window = policy.get_window(&rhex.intent.rt, &groups)?;

        // Make separate vecs for unique quorum and observer signers
        let mut pos: u8 = 0;
        let mut quorum_sigs = Vec::new();
        let mut observer_sigs = Vec::new();
        let mut seen_signers: std::collections::HashSet<[u8; 10]> = std::collections::HashSet::new();
        for sig in rhex.sigs.iter() {
            match sig.t {
                Quorum(time) | Observer(time) => {
                    let Some(ref ctx) = rhex.context else {
                        return Ok(CheckStatus::SignatureInvalid(pos));
                    };
                    let rhex_time = ctx.at;
                    if time < rhex_time {
                        return Ok(CheckStatus::SignatureInvalid(pos));
                    }
                    if (time - rhex_time) < window {
                        match sig.t {
                            Quorum(_) => {
                                let Some((sigil, Some(ep_pk), _)) = self.resolve_sig_pk_and_bytes(sig, rhex) else {
                                    return Ok(CheckStatus::SignatureInvalid(pos));
                                };
                                if quorum_ushers.contains(&ep_pk) && seen_signers.insert(sigil) {
                                    quorum_sigs.push(sig.clone());
                                }
                            }
                            Observer(_) => {
                                let Some((sigil, ep_opt, _)) = self.resolve_sig_pk_and_bytes(sig, rhex) else {
                                    return Ok(CheckStatus::SignatureInvalid(pos));
                                };
                                let same_as_author = !is_open_genesis && sigil == rhex.intent.author;
                                let same_as_usher = !is_open_genesis
                                    && (ep_opt == Some(rhex.intent.usher)
                                        || sigil == rhex::signature::sigil_bytes_for_pk(rhex.intent.usher.as_bytes()));
                                if same_as_author || same_as_usher {
                                    return Ok(CheckStatus::SignatureInvalid(pos));
                                }
                                if seen_signers.insert(sigil) {
                                    observer_sigs.push(sig.clone());
                                }
                            }
                            _ => continue,
                        }
                    } else {
                        return Ok(CheckStatus::SignatureNotInWindow(pos));
                    }
                }
                _ => {}
            }
            pos += 1;
        }

        // Check to see if the number of sigs even matches what we
        // provided in the R⬢
        let k = policy.get_k(&rhex.intent.rt, &groups)? as usize;
        let o = policy.get_o(&rhex.intent.rt, &groups)? as usize;
        let quorum_count = quorum_sigs.len();
        let observer_count = quorum_sigs.len() + observer_sigs.len();
        if quorum_count < k {
            return Ok(CheckStatus::QuorumCountUnder {
                provided: quorum_count,
                k,
            });
        }
        if observer_count < o {
            return Ok(CheckStatus::ObserverCountUnder {
                provided: observer_count,
                o,
            });
        }

        Ok(CheckStatus::Success)
    }

    /// # check_usher
    /// Currently just checks to see if the Usher is listed as valid
    /// in the Scope. Future this may actually do more.
    ///
    pub fn check_usher(&self, rhex: &Rhex, time: &u64) -> Result<CheckStatus> {
        if self.name.is_empty() && self.head.is_none() && rhex.intent.rt == "lattice:genesis" {
            return Ok(CheckStatus::Success);
        }
        let current_usher = self.ushers_at(*time)?;
        let usher = current_usher
            .get(&UsherRole::Actor)
            .and_then(|m| m.get(&rhex.intent.usher));
        if usher.is_none() {
            return Ok(CheckStatus::InvalidUsher);
        }
        Ok(CheckStatus::Success)
    }

    /// # check_time_reversal
    /// Basically just makes sure we're not trying to creep in an
    /// 'earlier' Rhex
    ///
    pub fn check_time_reversal(&self, rhex: &Rhex) -> Result<CheckStatus> {
        // Have we gone backwards in time?
        let latest = self.latest_time();
        let presented = rhex
            .context
            .as_ref()
            .map(|c| c.at)
            .ok_or_else(|| anyhow::anyhow!("Missing context"))?;
        if latest > presented {
            return Ok(CheckStatus::TimeReversal {
                presented,
                prev: latest,
            });
        }
        Ok(CheckStatus::Success)
    }

    /// # full_check
    /// Checks all the possible common errors. This basically checks
    /// each Rhex field for validity. (Minus nonce reuse, because that
    /// actually calls for pulling the whole chain in, which is not
    /// something we want on quick checks)
    pub fn check_control_data(&self, rhex: &Rhex) -> Result<CheckStatus> {
        if !RhexData::is_control_rt(&rhex.intent.rt) {
            return Ok(CheckStatus::Success);
        }
        if rhex.data.is_empty() {
            // During UsherSign / QuorumSign, `rhex.data` is intentionally omitted while `data_hash` is set.
            if rhex.intent.rt == "alias:set" && rhex.intent.data_hash.is_none() {
                return Ok(CheckStatus::DataIncorrectType {
                    submitted: "empty".to_string(),
                    expected: "RhexData::Binary(RtAliasSet)".to_string(),
                });
            }
            return Ok(CheckStatus::Success);
        }
        match RhexData::from_slice(&rhex.data) {
            Ok(RhexData::BlobRef { .. }) | Ok(RhexData::Removed(_)) => {
                Ok(CheckStatus::DataIncorrectType {
                    submitted: "blob_ref/removed".to_string(),
                    expected: "inline control data".to_string(),
                })
            }
            Ok(RhexData::Binary(bin)) if rhex.intent.rt == "scope:request" => {
                if let Ok(req) = crate::rhex::rt_structs::scope::RtScopeRequest::from_slice(&bin)
                    && !crate::scope::handlers::scope::action::is_direct_child_scope(&self.name, &req.scope)
                {
                    return Ok(CheckStatus::InvalidScope(req.scope));
                }
                Ok(CheckStatus::Success)
            }
            Ok(RhexData::Binary(bin)) if rhex.intent.rt == "alias:set" => {
                let Ok(alias_set) = crate::rhex::rt_structs::alias::RtAliasSet::from_slice(&bin) else {
                    return Ok(CheckStatus::DataFailedCborDecode);
                };
                if !Rhex::is_valid_alias_label(&alias_set.label) {
                    return Ok(CheckStatus::InvalidAliasTarget(format!(
                        "Invalid alias label '{}'",
                        alias_set.label
                    )));
                }
                if !self.seen_hashes.contains(&alias_set.address) {
                    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                    return Ok(CheckStatus::InvalidAliasTarget(format!(
                        "Target hash {} does not exist in scope '{}'",
                        URL_SAFE_NO_PAD.encode(alias_set.address),
                        self.name
                    )));
                }
                Ok(CheckStatus::Success)
            }
            Ok(_) if rhex.intent.rt == "alias:set" => Ok(CheckStatus::DataIncorrectType {
                submitted: "non-binary".to_string(),
                expected: "RhexData::Binary(RtAliasSet)".to_string(),
            }),
            Ok(_) => Ok(CheckStatus::Success),
            Err(status) => Ok(status),
        }
    }

    pub fn full_check(&self, rhex: &Rhex, time: &u64) -> Result<Vec<CheckStatus>> {
        let mut outputs = Vec::new();
        if self.revoked {
            outputs.push(CheckStatus::ScopeRevoked);
        }
        if !Rhex::is_valid_scope_name(&rhex.intent.scope) {
            outputs.push(CheckStatus::InvalidScope(rhex.intent.scope.clone()));
        }
        if !Rhex::is_valid_rt(&rhex.intent.rt) {
            outputs.push(CheckStatus::InvalidRt(rhex.intent.rt.clone()));
        }
        if rhex.sigs.len() > 64 {
            outputs.push(CheckStatus::SignatureInvalid(64));
        }
        outputs.push(self.check_control_data(rhex)?);
        outputs.push(rhex.check_data_size()?);
        outputs.push(rhex.check_schema()?);
        outputs.push(self.check_same_scope(rhex)?);
        outputs.push(self.check_prev(rhex)?);
        outputs.push(self.check_nonce_mem(rhex.intent.nonce));
        outputs.extend(self.check_authors(rhex, time)?);
        outputs.push(self.check_usher(rhex, time)?);
        for (i, sig) in rhex.sigs.iter().take(64).enumerate() {
            let ok = self
                .resolve_sig_pk_and_bytes(sig, rhex)
                .is_some_and(|(_, _, pk_bytes)| {
                    sig.validate_with_pq_bytes(&rhex.get_hash(sig.t), &pk_bytes)
                        .unwrap_or(false)
                });
            if !ok {
                outputs.push(CheckStatus::SignatureInvalid(i.min(255) as u8));
            }
        }

        outputs.retain(|o| *o != CheckStatus::Success);

        if outputs.len() > 0 {
            Ok(outputs)
        } else {
            Ok(vec![CheckStatus::Success])
        }
    }

    /// # final_check
    /// This is similar to `self.full_check` except this also checks
    /// `rhex.curr` to see if it's correct and the overall record size
    ///
    pub fn final_check(&self, rhex: &Rhex, time: &u64) -> Result<Vec<CheckStatus>> {
        let mut outputs = Vec::new();
        let full = self.full_check(rhex, time)?;
        outputs.extend(full);
        if self.head.is_some() {
            outputs.push(self.check_time_reversal(rhex)?);
        }
        outputs.push(self.check_quorum_and_observers(rhex, time)?);
        outputs.push(rhex.check_data_hash()?);
        outputs.push(rhex.check_curr_hash()?);
        outputs.push(rhex.check_total_size()?);

        outputs.retain(|o| *o != CheckStatus::Success);

        if outputs.len() > 0 {
            Ok(outputs)
        } else {
            Ok(vec![CheckStatus::Success])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonce_replay_and_time_reversal_detected() {
        let pk = iroh::SecretKey::from_bytes(&[7u8; 32]).public();
        let mut scope = Scope::new(&"test".to_string(), &pk).unwrap();
        scope.updated = 500;
        let nonce = [42u8; 16];
        scope.seen_nonces.insert(nonce);
        assert_eq!(scope.check_nonce_mem(nonce), CheckStatus::NonceReused);

        let mut r = Rhex::new();
        r.context = Some(rhex::context::RhexContext { at: 400, s: None });
        assert!(matches!(
            scope.check_time_reversal(&r).unwrap(),
            CheckStatus::TimeReversal { presented: 400, prev: 500 }
        ));
    }

    #[test]
    fn blind_hash_observer_signature_verifies() {
        let mut r = Rhex::new();
        r.context = Some(rhex::context::RhexContext { at: 1_000, s: None });
        let blind = r.observer_digest();
        let obs_time = 1_050;
        let obs_msg = Rhex::observer_time_hash(&blind, obs_time);

        let k = key::Key::generate(Some("obs".to_string()), None, None);
        let (is_pq, pk_bytes, sig_bytes) = k.sign_agile(&obs_msg).unwrap();
        let obs_sig = rhex::signature::RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes.clone(),
            sig_bytes,
            Observer(obs_time),
        );
        r.sigs.push(obs_sig.clone());

        assert!(obs_sig.validate_with_pq_bytes(&r.get_hash(Observer(obs_time)), &pk_bytes).unwrap());
        let scope = Scope::new(&"test".to_string(), &iroh::SecretKey::from_bytes(&[7u8; 32]).public()).unwrap();
        assert!(scope.resolve_sig_pk_and_bytes(&obs_sig, &r).is_some());
    }

    #[test]
    fn unknown_author_requires_full_inline_key() {
        let usher_pk = iroh::SecretKey::from_bytes(&[7u8; 32]).public();
        let scope = Scope::new(&"test".to_string(), &usher_pk).unwrap();
        let stranger = key::Key::generate(Some("stranger".to_string()), None, None);

        let mut r = Rhex::new();
        r.intent.scope = "test".to_string();
        r.intent.rt = rhex::rt::RECORD_DATA.to_string();
        r.intent.author = stranger.sigil_bytes();
        r.intent.usher = usher_pk;
        let h = r.get_hash(rhex::signature::RhexSignatureType::Author);
        let (is_pq, pk_bytes, sig_bytes) = stranger.sign_agile(&h).unwrap();

        // Short 10-byte SigilID only for an unregistered author must fail resolution
        r.sigs = vec![rhex::signature::RhexSignature::from_agile_sigil(
            is_pq,
            &pk_bytes,
            sig_bytes.clone(),
            rhex::signature::RhexSignatureType::Author,
        )];
        assert!(scope.resolve_sig_pk_and_bytes(&r.sigs[0], &r).is_none());

        // Full inline Falcon-512 key matching intent.author resolves and validates
        r.sigs = vec![rhex::signature::RhexSignature::from_agile_inline(
            is_pq,
            pk_bytes.clone(),
            sig_bytes,
            rhex::signature::RhexSignatureType::Author,
        )];
        let resolved = scope.resolve_sig_pk_and_bytes(&r.sigs[0], &r);
        assert!(resolved.is_some());
        let (sigil, _, resolved_pk) = resolved.unwrap();
        assert_eq!(sigil, stranger.sigil_bytes());
        assert!(r.sigs[0].validate_with_pq_bytes(&h, &resolved_pk).unwrap());
    }

    #[test]
    fn alias_set_requires_existing_hash_in_same_scope() {
        let usher_pk = iroh::SecretKey::from_bytes(&[7u8; 32]).public();
        let mut scope = Scope::new(&"test".to_string(), &usher_pk).unwrap();
        let valid_hash = [11u8; 32];
        let foreign_hash = [99u8; 32];
        scope.seen_hashes.insert(valid_hash);

        let make_alias_rhex = |label: &str, addr: [u8; 32]| {
            let mut r = Rhex::new();
            r.intent.scope = "test".to_string();
            r.intent.rt = "alias:set".to_string();
            let payload = crate::rhex::rt_structs::alias::RtAliasSet {
                label: label.to_string(),
                address: addr,
            }
            .to_vec()
            .unwrap();
            r.data = RhexData::Binary(payload).to_vec().unwrap();
            r
        };

        let ok_rhex = make_alias_rhex("latest", valid_hash);
        assert_eq!(scope.check_control_data(&ok_rhex).unwrap(), CheckStatus::Success);

        let bad_hash_rhex = make_alias_rhex("bad", foreign_hash);
        assert!(matches!(
            scope.check_control_data(&bad_hash_rhex).unwrap(),
            CheckStatus::InvalidAliasTarget(_)
        ));
    }
}
