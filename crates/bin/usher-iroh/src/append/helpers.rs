use anyhow::Result;
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::{
        check::CheckStatus,
        context::RhexContext,
        signature::RhexSignatureType,
    },
};

use crate::config::UsherIrohConfig;

pub fn sign_and_finalize_as_usher(
    rhex: &mut Rhex,
    scope: Option<&lattice::scope::Scope>,
    enclave: &Enclave,
    config: &UsherIrohConfig,
) -> Result<()> {
    let usher_key = rhex.intent.usher;
    if let Ok(sigil) = enclave.sigil_for_iroh(&usher_key) {
        rhex.intent.author = sigil;
    }

    let author_hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, author_sig) = enclave.sign_agile(&usher_key, &author_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        author_sig,
        RhexSignatureType::Author,
    ));

    let at = time::get_current_time();
    rhex.context = Some(RhexContext { at, s: config.build_context_spatial() });

    let usher_hash = rhex.get_hash(RhexSignatureType::Usher);
    let (is_pq, pk_bytes, usher_sig) = enclave.sign_agile(&usher_key, &usher_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        usher_sig,
        RhexSignatureType::Usher,
    ));

    let quorum_hash = rhex.get_hash(RhexSignatureType::Quorum(at));
    let (is_pq, pk_bytes, quorum_sig) = enclave.sign_agile(&usher_key, &quorum_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        is_pq,
        pk_bytes,
        quorum_sig,
        RhexSignatureType::Quorum(at),
    ));

    rhex.finalize()?;
    Ok(())
}

pub fn is_transform_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:transform.install" | "request:transform.unload" | "request:transform.list"
    )
}

pub fn is_access_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:access.block"
            | "request:access.unblock"
            | "request:access.whitelist"
            | "request:access.unwhitelist"
            | "request:access.list"
    )
}

pub fn is_swarm_request(rhex: &Rhex) -> bool {
    matches!(
        rhex.intent.rt.as_str(),
        "request:swarm.join" | "request:swarm.nodes" | "request:swarm.approve" | "request:swarm.kick"
    )
}

pub fn is_query(rhex: &Rhex) -> bool {
    let query_types = [
        "query:rhex",
        "query:data",
        "query:policy",
        "query:head",
        "query:heads",
        "query:lineage",
        "query:blob.token",
        "query:blob",
        "swarm:node.status",
    ];
    query_types.contains(&rhex.intent.rt.as_str())
}

pub fn sign_and_finalize_as_usher_with_author(
    rhex: &mut Rhex,
    scope: Option<&lattice::scope::Scope>,
    enclave: &Enclave,
    author_sigil: [u8; 10],
    usher_key: PublicKey,
    config: &UsherIrohConfig,
) -> Result<()> {
    let author_hash = rhex.get_hash(RhexSignatureType::Author);
    let (a_pq, a_pk, author_sig) = enclave.sign_agile_sigil(&author_sigil, &author_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        a_pq,
        a_pk,
        author_sig,
        RhexSignatureType::Author,
    ));

    let at = time::get_current_time();
    rhex.context = Some(RhexContext { at, s: config.build_context_spatial() });

    let usher_hash = rhex.get_hash(RhexSignatureType::Usher);
    let (u_pq, u_pk, usher_sig) = enclave.sign_agile(&usher_key, &usher_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        u_pq,
        u_pk,
        usher_sig,
        RhexSignatureType::Usher,
    ));

    let quorum_hash = rhex.get_hash(RhexSignatureType::Quorum(at));
    let (q_pq, q_pk, quorum_sig) = enclave.sign_agile(&usher_key, &quorum_hash)?;
    rhex.sigs.push(crate::usher::sign::make_agile_sig(
        scope,
        &rhex.intent.rt,
        q_pq,
        q_pk,
        quorum_sig,
        RhexSignatureType::Quorum(at),
    ));

    rhex.finalize()?;
    Ok(())
}

pub fn verify_request_author_sig(
    rhex: &Rhex,
    scope: Option<&lattice::scope::Scope>,
) -> std::result::Result<(), CheckStatus> {
    let author_sigs = rhex
        .get_sigs(&RhexSignatureType::Author)
        .unwrap_or_default();
    if author_sigs.is_empty() {
        return Err(CheckStatus::SignatureInvalid(0));
    }
    let sig_hash = rhex.get_hash(RhexSignatureType::Author);
    for (idx, sig) in author_sigs.iter().enumerate() {
        let valid = if let Some(sc) = scope {
            sc.resolve_sig_pk_and_bytes(sig, rhex).is_some_and(|(sigil, _, pk_bytes)| {
                sigil == rhex.intent.author
                    && sig.validate_with_pq_bytes(&sig_hash, &pk_bytes).unwrap_or(false)
            })
        } else {
            sig.pk.sigil_id_bytes() == Some(rhex.intent.author)
                && sig.validate(&sig_hash).unwrap_or(false)
        };
        if valid {
            return Ok(());
        }
        if idx == 0 {
            return Err(CheckStatus::SignatureInvalid(0));
        }
    }
    Err(CheckStatus::SignatureInvalid(0))
}
