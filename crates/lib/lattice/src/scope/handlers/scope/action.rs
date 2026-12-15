use anyhow::{Result, bail};
use key::enclave::Enclave;
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::{scope::RtScopeCreate, usher::UsherRole},
    signature::{RhexSignature, RhexSignatureType},
};
use serde::{Deserialize, Serialize};

use crate::scope::{Scope, handlers};

const SCOPE_TOKEN_DOMAIN: &[u8] = b"LATTICE_SCOPE_REQUEST_TOKEN_V1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScopeRequestClaims {
    pub issuer_sigil: [u8; 10],
    pub requester_sigil: [u8; 10],
    /// Exact sub-scope name, wildcard prefix (`"org.*"`), or `"*"`.
    pub scope_pattern: String,
    /// Expiration timestamp in Galactic Time micromarks (`0` = non-expiring).
    pub exp: u64,
    pub nonce: [u8; 16],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeRequestToken {
    pub claims: ScopeRequestClaims,
    pub sig: RhexSignature,
}

fn scope_token_digest(claims: &ScopeRequestClaims) -> Result<[u8; 32]> {
    let encoded = cbor2::to_canonical_vec(claims)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(SCOPE_TOKEN_DOMAIN);
    hasher.update(&encoded);
    Ok(hasher.finalize().into())
}

fn scope_pattern_matches(pattern: &str, requested_scope: &str) -> bool {
    if pattern == "*" || pattern == requested_scope {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        return requested_scope == prefix
            || requested_scope.starts_with(&format!("{prefix}."));
    }
    false
}

/// Issues a Falcon-512 (or agile) signed `ScopeRequestToken` bound to `requester_sigil`,
/// `scope_pattern`, `exp`, and a unique 16-byte `nonce`.
pub fn generate_scope_request_token(
    enclave: &Enclave,
    issuer_sigil: &[u8; 10],
    requester_sigil: &[u8; 10],
    scope_pattern: &str,
    exp: u64,
    nonce: [u8; 16],
) -> Result<Vec<u8>> {
    let claims = ScopeRequestClaims {
        issuer_sigil: *issuer_sigil,
        requester_sigil: *requester_sigil,
        scope_pattern: scope_pattern.to_string(),
        exp,
        nonce,
    };
    let digest = scope_token_digest(&claims)?;
    let (is_pq, pk_bytes, sig_bytes) = enclave.sign_agile_sigil(issuer_sigil, &digest)?;
    let token = ScopeRequestToken {
        claims,
        sig: RhexSignature::from_agile_sigil(is_pq, &pk_bytes, sig_bytes, RhexSignatureType::Other),
    };
    Ok(cbor2::to_canonical_vec(&token)?)
}

/// Verifies a signed `scope:request` capability token against `scope`'s trusted issuers,
/// checks expiry, requester/scope binding, and prevents nonce replay.
pub fn validate_scope_request_token(
    token: &[u8],
    scope: &mut Scope,
    requester_sigil: &[u8; 10],
    requested_scope: &str,
    now: u64,
) -> Result<()> {
    if token.is_empty() {
        if scope.name == "self" && requested_scope == Scope::self_scope_name(requester_sigil) {
            return Ok(());
        }
        bail!("Missing scope:request capability token");
    }

    let parsed: ScopeRequestToken = cbor2::from_slice(token)
        .map_err(|e| anyhow::anyhow!("Invalid scope:request token CBOR: {e}"))?;
    let claims = &parsed.claims;

    if &claims.requester_sigil != requester_sigil {
        bail!("scope:request token requester_sigil mismatch");
    }
    if !scope_pattern_matches(&claims.scope_pattern, requested_scope) {
        bail!(
            "scope:request token pattern '{}' does not authorize '{}'",
            claims.scope_pattern,
            requested_scope
        );
    }
    if claims.exp != 0 && now > claims.exp {
        bail!("scope:request token expired at {} (now={})", claims.exp, now);
    }
    if scope.spent_scope_tokens.contains(&claims.nonce) {
        bail!("scope:request token nonce already spent");
    }

    // Verify issuer is an authorized Actor usher or creator/world_line_zero member of `scope`
    let groups = scope.member_of_at(&claims.issuer_sigil, &now)?;
    let is_privileged_member = groups
        .iter()
        .any(|g| g == "creator" || g == "world_line_zero");
    let is_actor_usher = scope
        .sigil_to_endpoint
        .get(&claims.issuer_sigil)
        .and_then(|ep| {
            scope
                .ushers_at(now)
                .ok()
                .and_then(|u| u.get(&UsherRole::Actor).map(|m| m.contains_key(ep)))
        })
        .unwrap_or(false);

    if !is_privileged_member && !is_actor_usher {
        bail!("scope:request token issuer is not an authorized issuer on this scope");
    }

    let issuer_pk_bytes = if let Some(pq_pk) = scope.sigil_pq_keys.get(&claims.issuer_sigil) {
        pq_pk.to_vec()
    } else if let Some(ed_pk) = scope.sigil_keys.get(&claims.issuer_sigil) {
        ed_pk.as_bytes().to_vec()
    } else {
        bail!("scope:request token issuer public key not registered in scope");
    };

    let digest = scope_token_digest(claims)?;
    let valid = parsed
        .sig
        .validate_with_pq_bytes(&digest, &issuer_pk_bytes)
        .unwrap_or(false);
    if !valid {
        bail!("scope:request token signature invalid");
    }

    scope.spent_scope_tokens.insert(claims.nonce);
    Ok(())
}

/// Returns `true` iff `child` is an immediate, single-segment sub-scope of `parent`
/// (no skipped intermediate/grandparent levels).
pub fn is_direct_child_scope(parent: &str, child: &str) -> bool {
    if !Rhex::is_valid_scope_name(child) || child.is_empty() {
        return false;
    }
    let remainder = if parent.is_empty() {
        child
    } else if let Some(rest) = child.strip_prefix(parent).and_then(|r| r.strip_prefix('.')) {
        rest
    } else {
        return false;
    };
    !remainder.is_empty() && !remainder.contains('.')
}

pub fn action_scope_genesis() -> Result<()> {
    // Stub. `scope:genesis` doesn't cause any action at this point
    Ok(())
}

pub fn action_scope_request(rhex: &Rhex, scope: &mut Scope) -> Result<Rhex> {
    let payload = handlers::scope::verify::verify_scope_request(rhex)?;
    if !is_direct_child_scope(&rhex.intent.scope, &payload.scope) {
        bail!(
            "The `scope:request` target `{}` must be a direct child of `{}`",
            payload.scope,
            if rhex.intent.scope.is_empty() { "-root-" } else { &rhex.intent.scope }
        );
    }
    if rhex.intent.scope == "self" {
        let expected = Scope::self_scope_name(&rhex.intent.author);
        if payload.scope != expected {
            bail!(
                "In `self` scope, author may only request their own SigilID scope `{expected}` (got `{}`)",
                payload.scope
            );
        }
    }
    let now = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
    validate_scope_request_token(
        &payload.token,
        scope,
        &rhex.intent.author,
        &payload.scope,
        now,
    )?;

    let ushers = if payload.ushers.is_empty() {
        vec![rhex.intent.usher]
    } else {
        payload.ushers
    };
    let scope_create = RtScopeCreate {
        scope: payload.scope,
        creator: rhex.intent.author,
        ushers,
    };

    let data = RhexData::Binary(scope_create.to_vec()?);

    let mut intent = RhexIntent::new();
    intent.prev = rhex.curr;
    intent.scope = rhex.intent.scope.clone();
    intent.author = rhex::signature::sigil_bytes_for_pk(rhex.intent.usher.as_bytes());
    intent.usher = rhex.intent.usher;
    intent.rt = "scope:create".to_string();
    intent.schema = Some("lattice://schema.scope.create/@0".to_string());
    intent.data_hash = Some(data.get_data_hash());
    Ok(Rhex::build_with(
        &intent,
        &None,
        &vec![],
        &Some(data.to_vec()?),
    ))
}

pub fn action_scope_revoke() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::PublicKey;

    fn setup_scope_with_enclave() -> (std::path::PathBuf, Enclave, [u8; 10], Scope) {
        let dir = std::env::temp_dir().join(format!("lattice_scope_tok_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_string_lossy().to_string();
        let mut enc = Enclave::new(Some(&path));
        let k = enc.generate(Some("issuer".to_string()), None, None).unwrap();
        let issuer_sigil = k.sigil_bytes();
        let ep = k.pk.unwrap();
        let mut scope = Scope::new_with_sigil(&"org".to_string(), issuer_sigil, &ep).unwrap();
        if let Some(pq_pk) = k.pq_pk {
            scope.sigil_pq_keys.insert(issuer_sigil, std::sync::Arc::from(pq_pk.as_slice()));
        }
        scope.sigil_to_endpoint.insert(issuer_sigil, ep);
        (dir, enc, issuer_sigil, scope)
    }

    #[test]
    fn direct_child_scope_rejects_grandparent_or_unrelated() {
        assert!(is_direct_child_scope("", "motor"));
        assert!(!is_direct_child_scope("", "motor.h0d0"));
        assert!(!is_direct_child_scope("", ""));
        assert!(is_direct_child_scope("motor", "motor.h0d0"));
        assert!(!is_direct_child_scope("motor", "motor.h0d0.nameplate"));
        assert!(!is_direct_child_scope("lens", "other.sub"));
    }

    #[test]
    fn scope_request_token_valid_expired_wrong_scope_and_replay() {
        let (dir, enc, issuer_sigil, mut scope) = setup_scope_with_enclave();
        let req_sigil = [9u8; 10];
        let nonce = [7u8; 16];

        let tok = generate_scope_request_token(
            &enc,
            &issuer_sigil,
            &req_sigil,
            "org.app.*",
            1_000,
            nonce,
        )
        .unwrap();

        // Wrong requester fails
        assert!(
            validate_scope_request_token(&tok, &mut scope, &[8u8; 10], "org.app.chat", 500)
                .is_err()
        );
        // Wrong scope fails
        assert!(
            validate_scope_request_token(&tok, &mut scope, &req_sigil, "org.other", 500).is_err()
        );
        // Expired fails
        assert!(
            validate_scope_request_token(&tok, &mut scope, &req_sigil, "org.app.chat", 1_001)
                .is_err()
        );
        // Valid succeeds
        assert!(
            validate_scope_request_token(&tok, &mut scope, &req_sigil, "org.app.chat", 500).is_ok()
        );
        // Replay with same nonce fails
        assert!(
            validate_scope_request_token(&tok, &mut scope, &req_sigil, "org.app.chat", 500)
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn self_scope_allows_empty_token_for_own_sigil() {
        let ep = PublicKey::from_bytes(&[1u8; 32]).unwrap();
        let req_sigil = [3u8; 10];
        let mut self_scope = Scope::new_with_sigil(&"self".to_string(), [2u8; 10], &ep).unwrap();
        let own = Scope::self_scope_name(&req_sigil);
        assert!(validate_scope_request_token(&[], &mut self_scope, &req_sigil, &own, 100).is_ok());
        assert!(
            validate_scope_request_token(&[], &mut self_scope, &req_sigil, "self.other", 100)
                .is_err()
        );
    }
}
