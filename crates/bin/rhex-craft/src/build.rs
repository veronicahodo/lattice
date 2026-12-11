use std::{fs, path::Path};

use anyhow::{Ok, Result, bail};
use base64::Engine as _;
use iroh::PublicKey;
use lattice::web::WebCodecRegistry;
use lattice::scope::rhex::{Rhex, data::RhexData};

use crate::get_head;

#[allow(clippy::too_many_arguments)]
pub async fn build(
    prev: Option<String>,
    scope: String,
    author: String,
    usher: String,
    schema: Option<String>,
    rt: String,
    data: Option<String>,
    json: Option<String>,
    output: String,
    get_head: bool,
    enclave: Option<String>,
) -> Result<()> {
    let author: [u8; 10] = if let std::result::Result::Ok(raw32) = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(author.trim())
        .and_then(|v| <[u8; 32]>::try_from(v).map_err(|_| base64::DecodeError::InvalidLength(0)))
    {
        let pk = PublicKey::from_bytes(&raw32)?;
        if let Some(ep) = enclave.as_ref() {
            let mut enc = key::enclave::Enclave::new(Some(ep));
            let _ = enc.populate();
            enc.sigil_for_iroh(&pk)
                .unwrap_or_else(|_| lattice::scope::rhex::signature::sigil_bytes_for_pk(pk.as_bytes()))
        } else {
            lattice::scope::rhex::signature::sigil_bytes_for_pk(pk.as_bytes())
        }
    } else {
        lattice::scope::rhex::signature::parse_sigil_id(&author)?
    };
    let usher = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(usher)?;
    let usher = PublicKey::from_bytes(usher[..].try_into()?)?;

    let (data_slice, data_hash) = if let Some(json_arg) = json {
        let raw_str = if Path::new(&json_arg).is_file() {
            fs::read_to_string(&json_arg)?
        } else {
            json_arg
        };
        let mut val: serde_json::Value = serde_json::from_str(&raw_str)?;
        if rt == "scope:request"
            && let Some(ep) = enclave.as_ref()
            && let Some(subscope) = val.get("scope").and_then(|v| v.as_str()).map(|s| s.to_string())
        {
            let needs_token = match val.get("token") {
                None | Some(serde_json::Value::Null) => true,
                Some(serde_json::Value::String(s)) => s.trim().is_empty(),
                Some(serde_json::Value::Array(a)) => a.is_empty(),
                _ => false,
            };
            if needs_token {
                let mut enc = key::enclave::Enclave::new(Some(ep));
                enc.populate()?;
                if enc.has_sigil(&author) {
                    let tok = lattice::scope::handlers::scope::action::generate_scope_request_token(
                        &enc,
                        &author,
                        &author,
                        &subscope,
                        0,
                        rand::random(),
                    )?;
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert(
                            "token".to_string(),
                            serde_json::Value::String(
                                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&tok),
                            ),
                        );
                    }
                }
            }
        }
        let codecs = WebCodecRegistry::with_builtins();
        let rd = match codecs.encode_from_web(&rt, &val) {
            Some(std::result::Result::Ok(rd)) => rd,
            Some(std::result::Result::Err(e)) => {
                bail!("WebCodec encode failed for '{}': {e}", rt);
            }
            None => RhexData::Json(serde_json::to_vec(&val)?),
        };
        let hash = rd.get_data_hash();
        (rd.to_vec()?, Some(hash))
    } else if let Some(d) = &data {
        let slice = fs::read(d)?;
        let hash = match RhexData::from_slice(&slice) {
            std::result::Result::Ok(rd) => Some(rd.get_data_hash()),
            std::result::Result::Err(_) => {
                let mut hasher = blake3::Hasher::new();
                hasher.update(&slice);
                hasher.update(&slice);
                Some(hasher.finalize().into())
            }
        };
        (slice, hash)
    } else {
        (cbor2::to_canonical_vec(&RhexData::None)?, None)
    };

    let mut rhex = Rhex::new();
    let prev_hash = if get_head {
        get_head::get_head_from_lattice(&author, &usher, &scope, enclave.as_ref()).await?
    } else {
        match prev {
            Some(p) => Some(
                base64::engine::general_purpose::URL_SAFE_NO_PAD
                    .decode(p)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("prev must decode to 32 bytes"))?,
            ),
            None => None,
        }
    };

    rhex.intent.prev = prev_hash;
    rhex.intent.scope = scope;
    rhex.intent.author = author;
    rhex.intent.usher = usher;
    rhex.intent.schema = schema;
    rhex.intent.rt = rt;
    rhex.intent.data_hash = data_hash;
    rhex.data = data_slice;
    println!("{}", rhex.pretty_print());
    rhex.single_disk_put(&output)?;
    println!("Wrote to {}.", output);
    Ok(())
}
