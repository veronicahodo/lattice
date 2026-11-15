use anyhow::{Result, anyhow, bail};
use comms::chatter::{ChatterResponse, ChatterResponseType};
use key::enclave::Enclave;
// use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{
        check::CheckStatus,
        intent::RhexIntent,
        signature::{AgileKey, RhexSigAlgo, RhexSignature, RhexSignatureType},
    },
};
use transform::{descriptor::DescriptorAction, registry::TransformRegistry};

use crate::{append::store::append_disk, config::UsherIrohConfig, request, trans};

pub mod store;

pub async fn submit_rhex(
    config: &UsherIrohConfig,
    rhex: &Rhex,
    lattice: &mut Lattice,
    trans_reg: &mut TransformRegistry,
    enclave: &Enclave,
) -> Result<ChatterResponse> {
    let time = time::get_current_time();

    if is_request(&rhex) {
        println!("Received request: {}", rhex.intent.rt);
        let result = request::process_request(lattice, rhex, config)?;
        let mut signed = Vec::new();
        for r in result {
            let mut rclone = r.clone();
            let sig = enclave.sign(&r.intent.author, &rhex.get_hash(RhexSignatureType::Author))?;
            rclone.sigs.push(RhexSignature {
                pk: AgileKey {
                    algo: RhexSigAlgo::Ed25519,
                    key_bytes: rhex.intent.author.to_vec(),
                },
                sig: sig.to_vec(),
                t: RhexSignatureType::Author,
            });
            signed.push(rclone);
        }
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Accepted(rhex.intent.get_hash()),
            payload: signed,
        });
    }

    {
        let scope = lattice
            .scopes
            .get_mut(&rhex.intent.scope)
            .ok_or_else(|| anyhow!("Can't find scope."))?;

        let status = scope.final_check(rhex, &time)?;
        if (status.len() != 1) || (status[0] != CheckStatus::Success) {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(status),
                payload: vec![],
            });
        }
        scope.process_scope_changes(rhex)?;
        let _process_out = scope.process_scope_append(rhex)?;
    }

    lattice.process_lattice_changes(rhex, &config.scopes, &config.verbose)?;

    let output: (CheckStatus, Vec<RhexIntent>) =
        trans::fire_transforms(rhex, trans_reg, DescriptorAction::Appending)?;
    if output.0 != CheckStatus::Success {
        bail!("Failed transform actions");
    }

    append_disk(rhex, &config.scopes).await?;
    let scope = lattice.scopes.get_mut(&rhex.intent.scope).unwrap();
    let head = rhex.curr.unwrap();
    scope.head = Some(head.clone());

    Ok(ChatterResponse {
        version: 0,
        response: ChatterResponseType::Appended {
            scope: rhex.intent.scope.clone(),
            final_hash: head.clone(),
        },
        payload: vec![],
    })
}

fn is_request(rhex: &Rhex) -> bool {
    let request_types = [
        "request:rhex",
        "request:data",
        "request:policy",
        "request:head",
    ];
    request_types.contains(&rhex.intent.rt.as_str())
}
