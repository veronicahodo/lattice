use anyhow::{Result, bail};
// use key::enclave::Enclave;
use lattice::{
    Lattice,
    Rhex,
    rhex::{
        data::RhexData,
        //intent::RhexIntent,
        //signature::{AgileKey, RhexSigAlgo, RhexSignature, RhexSignatureType},
    },
    //scope::Scope,
};

use crate::config::UsherIrohConfig;

pub mod head;
pub mod policy;
pub mod rhex;

pub fn process_request(
    lattice: &Lattice,
    rhex: &Rhex,
    config: &UsherIrohConfig,
) -> Result<Vec<Rhex>> {
    let scope = lattice.scopes.get(&rhex.intent.scope);
    let scope = if scope.is_none() {
        bail!("We don't have this scope");
    } else {
        scope.unwrap()
    };

    let scope_name_dir = match scope.name.as_str() {
        "" => "-root-".to_string(),
        _ => scope.name.clone(),
    };

    let mut response_rhex = Rhex::reply_to(rhex, &"".to_string(), &None, &RhexData::None)?;

    let response = match rhex.intent.rt.as_str() {
        "request:rhex" => {
            let chain = rhex::request_rhex(
                rhex,
                &format!("{}{}/", config.scopes, scope_name_dir),
                scope,
            )?;
            chain
        }
        "request:policy" => {
            let policy = policy::request_policy(rhex, scope)?;
            let data = RhexData::Binary(policy.to_vec()?);
            response_rhex.intent.rt = "response:policy".to_string();
            response_rhex.intent.schema = Some("rhex://schema.response.policy/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        "request:head" => {
            let head = head::request_head(rhex, scope)?;
            let data = RhexData::Binary(cbor2::to_canonical_vec(&head)?);
            response_rhex.intent.rt = "response:head".to_string();
            response_rhex.intent.schema = Some("rhex://schema.response.head/@0".to_string());
            response_rhex.data = data.to_vec()?;
            response_rhex.intent.data_hash = Some(data.get_data_hash());
            vec![response_rhex]
        }
        _ => {
            vec![]
        }
    };

    Ok(response)
    /*Ok(match rhex.intent.rt.as_str() {
        "request:rhex" => request_rhex(&format!("{}{}", &config.scopes, &scope_filename), &scope)?,
        "request:policy" => vec![request_policy(scope, rhex, enclave)?],
        _ => vec![],
    })*/
}

/* fn request_policy(scope: &Scope, rhex: &Rhex, enclave: &Enclave) -> Result<Rhex> {
    let time = time::get_current_time();
    let mut intent = RhexIntent::new();
    intent.scope = scope.name.clone();
    intent.author = rhex.intent.usher.clone();
    // Actually should be the sender's key, not the authors.
    // FIXME: later
    intent.usher = rhex.intent.author.clone();
    intent.schema = Some("rhex://schema.scope.policy/@0".to_string());
    intent.rt = "respone:policy".to_string();
    let data = RhexData::Binary(scope.get_policy_at(&time).to_vec()?).to_vec()?;
    intent.data_hash = Some(blake3::hash(&data).as_bytes().clone());
    let rhex = Rhex::build_with(
        &intent,
        &None,
        &vec![RhexSignature {
            pk: AgileKey {
                algo: RhexSigAlgo::Ed25519,
                key_bytes: rhex.intent.usher.to_vec(),
            },
            sig: enclave
                .sign(
                    &rhex.intent.usher,
                    &rhex.get_hash(RhexSignatureType::Author),
                )?
                .to_vec(),
            t: RhexSignatureType::Author,
        }],
        &Some(data),
    );
    Ok(rhex)
} */
