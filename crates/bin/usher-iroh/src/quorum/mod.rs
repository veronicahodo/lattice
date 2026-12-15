use anyhow::Result;
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{
        check::CheckStatus,
        context::RhexContext,
        intent::RhexIntent,
        rt_structs::usher::UsherRole,
        signature::{RhexSignature, RhexSignatureType},
    },
};

pub fn sign_as_quorum(
    address: &PublicKey,
    enclave: &Enclave,
    intent: &RhexIntent,
    context: &RhexContext,
    sigs: &Vec<RhexSignature>,
    lattice: &Lattice,
) -> Result<ChatterResponse> {
    let rhex = Rhex::build_with(intent, &Some(context.clone()), sigs, &None);
    let Some(scope) = lattice.scopes.get(&rhex.intent.scope) else {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::NotUsherForThisScope]),
            payload: vec![],
        });
    };
    let time = if intent.rt == "lattice:genesis" {
        0
    } else {
        time::get_current_time()
    };

    let is_open_genesis =
        scope.name.is_empty() && scope.head.is_none() && intent.rt == "lattice:genesis" && &intent.usher == address;
    let is_quorum_member = is_open_genesis
        || scope
            .usher_index_at(time)
            .ok()
            .map(|idx| {
                idx.get(&UsherRole::Actor).is_some_and(|v| v.contains(address))
                    || idx.get(&UsherRole::Quorum).is_some_and(|v| v.contains(address))
            })
            .unwrap_or(false);
    if !is_quorum_member {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::NotUsherForThisScope]),
            payload: vec![],
        });
    }

    if rhex.get_sigs(&RhexSignatureType::Usher).unwrap_or_default().is_empty() {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::SignatureInvalid(1)]),
            payload: vec![],
        });
    }

    let status = if crate::swarm::is_swarm_join_claim_intent(&rhex.intent) {
        if !crate::swarm::verify_inline_author_sig(&rhex) {
            vec![CheckStatus::SignatureInvalid(0)]
        } else if scope.head != rhex.intent.prev {
            vec![CheckStatus::PrevHashMismatch { presented: rhex.intent.prev, expected: scope.head }]
        } else {
            vec![CheckStatus::Success]
        }
    } else {
        scope.full_check(&rhex, &time)?
    };
    if status != [CheckStatus::Success] {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(status),
            payload: vec![],
        });
    }
    let sig_hash = rhex.get_hash(RhexSignatureType::Quorum(time));
    let (is_pq, pk_bytes, sig_bytes) = enclave.sign_agile(address, &sig_hash)?;
    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::QuorumSignResponse {
            sig_hash,
            sig: crate::usher::sign::make_agile_sig(
                Some(scope),
                &rhex.intent.rt,
                is_pq,
                pk_bytes,
                sig_bytes,
                RhexSignatureType::Quorum(time),
            ),
        },
        payload: vec![],
    })
}
