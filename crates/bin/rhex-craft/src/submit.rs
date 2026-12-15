use std::path::PathBuf;

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::PeerClient,
};
use iroh::PublicKey;
use key::{Key, enclave::Enclave};
use lattice::scope::rhex::{
    Rhex,
    signature::{RhexSignature, RhexSignatureType},
};

pub async fn submit(
    rhex_path: String,
    address: Option<String>,
    request: Option<String>,
    token_b64: Option<String>,
    enclave_path: Option<String>,
) -> Result<()> {
    let version: u16 = 0;
    println!("Opening {}...", rhex_path);
    let rhex_out = rhex_path.clone();
    let mut rhex: Rhex = cbor2::from_slice(&std::fs::read(PathBuf::from(&rhex_path))?)?;
    let address = string_to_address(&rhex, address)?;

    let token_bytes = match token_b64 {
        Some(t) if !t.trim().is_empty() => URL_SAFE_NO_PAD.decode(t.trim())?,
        _ => vec![],
    };

    let enclave = match enclave_path {
        Some(ep) if !ep.trim().is_empty() => {
            let mut enc = Enclave::new(Some(&ep));
            enc.populate()?;
            Some(enc)
        }
        _ => None,
    };

    let steps: Vec<String> = match request.as_deref().map(str::trim) {
        None | Some("") | Some("all") | Some("auto") => resolve_remaining_steps(&rhex),
        Some(raw) => raw
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
    };

    if steps.is_empty() {
        println!("No remaining steps to execute.");
        return Ok(());
    }

    let client = PeerClient::bind_default().await?;
    let res = run_steps(
        &client,
        version,
        address,
        &mut rhex,
        &rhex_out,
        &steps,
        &token_bytes,
        enclave.as_ref(),
    )
    .await;
    client.close().await;
    res
}

fn resolve_remaining_steps(rhex: &Rhex) -> Vec<String> {
    let mut steps = Vec::new();
    let has_author = rhex
        .sigs
        .iter()
        .any(|s| matches!(s.t, RhexSignatureType::Author));
    let has_usher = rhex
        .sigs
        .iter()
        .any(|s| matches!(s.t, RhexSignatureType::Usher))
        && rhex.context.is_some();
    let has_quorum = rhex
        .sigs
        .iter()
        .any(|s| matches!(s.t, RhexSignatureType::Quorum(_)));

    if !has_author {
        steps.push("author".to_string());
    }
    if !has_usher {
        steps.push("usher".to_string());
    }
    if !has_quorum {
        steps.push("quorum".to_string());
    }
    steps.push("submit".to_string());
    steps
}

#[allow(clippy::too_many_arguments)]
async fn run_steps(
    client: &PeerClient,
    version: u16,
    address: PublicKey,
    rhex: &mut Rhex,
    rhex_out: &str,
    steps: &[String],
    token_bytes: &[u8],
    enclave: Option<&Enclave>,
) -> Result<()> {
    for step in steps {
        if step == "author" {
            if let Some(enc) = enclave {
                if enc.sigils.contains_key(&rhex.intent.author) {
                    let hash = rhex.get_hash(RhexSignatureType::Author);
                    let (is_pq, pk_bytes, sig) = enc.sign_agile_sigil(&rhex.intent.author, &hash)?;
                    let use_inline =
                        rhex.intent.rt == "lattice:genesis" || rhex.intent.rt == "scope:genesis";
                    rhex.sigs.push(if use_inline {
                        RhexSignature::from_agile_inline(
                            is_pq,
                            pk_bytes,
                            sig,
                            RhexSignatureType::Author,
                        )
                    } else {
                        RhexSignature::from_agile_sigil(
                            is_pq,
                            &pk_bytes,
                            sig,
                            RhexSignatureType::Author,
                        )
                    });
                    rhex.single_disk_put(&rhex_out.to_string())?;
                    println!(
                        "Signed locally as author 💠{}",
                        Key::format_sigil_10(&rhex.intent.author)
                    );
                    continue;
                }
            }
        }

        let request_type = match step.as_str() {
            "author" => ChatterRequestType::AuthorSign {
                intent: rhex.intent.clone(),
                token: token_bytes.to_vec(),
            },
            "usher" => ChatterRequestType::UsherSign {
                intent: rhex.intent.clone(),
                sigs: rhex.sigs.clone(),
            },
            "quorum" => {
                let ctx = rhex
                    .context
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("Cannot run 'quorum' without usher context"))?;
                ChatterRequestType::QuorumSign {
                    intent: rhex.intent.clone(),
                    context: ctx,
                    sigs: rhex.sigs.clone(),
                }
            }
            "observer" => {
                let digest = rhex.observer_digest();
                ChatterRequestType::ObserverSign(digest)
            }
            "submit" => {
                *rhex = finalize(rhex)?;
                rhex.single_disk_put(&rhex_out.to_string())?;
                ChatterRequestType::Submit(rhex.clone())
            }
            other => bail!("Unknown submit step: '{other}'"),
        };

        let chatter = ChatterRequest {
            version,
            address,
            request: request_type,
        };
        let response = client.send(vec![chatter]).await?;
        let Some(first) = response.first() else {
            bail!("Empty response from usher for step '{step}'");
        };

        match step.as_str() {
            "author" => match &first.response {
                ChatterResponseType::AuthorSignResponse { intent_hash, sig } => {
                    if intent_hash != &rhex.intent.get_hash() {
                        bail!("Got the sig for the wrong R⬢ intent");
                    }
                    let author_sig = URL_SAFE_NO_PAD.encode(&sig.sig);
                    println!(
                        "Received author sig: 💠{} ({})",
                        Key::format_sigil_10(&rhex.intent.author),
                        author_sig
                    );
                    rhex.sigs.push(sig.clone());
                    rhex.single_disk_put(&rhex_out.to_string())?;
                }
                ChatterResponseType::Rejected(status) => {
                    bail!("AuthorSign rejected: {:?}", status);
                }
                other => bail!("Unexpected AuthorSign response: {:?}", other),
            },
            "usher" => match &first.response {
                ChatterResponseType::UsherSignResponse {
                    usher_hash,
                    context,
                    sig,
                } => {
                    let usher_sig = URL_SAFE_NO_PAD.encode(&sig.sig);
                    println!(
                        "Received usher sig: 💠{} ({})",
                        Key::sigil_id(&rhex.intent.usher),
                        usher_sig
                    );
                    rhex.context = Some(context.clone());
                    rhex.sigs.push(sig.clone());
                    let usher_calc = rhex.get_hash(RhexSignatureType::Usher);
                    if usher_hash != &usher_calc {
                        bail!("Wrong hash for usher sig!");
                    }
                    rhex.single_disk_put(&rhex_out.to_string())?;
                }
                ChatterResponseType::Rejected(status) => {
                    bail!("UsherSign rejected: {:?}", status);
                }
                other => bail!("Unexpected UsherSign response: {:?}", other),
            },
            "observer" => match &first.response {
                ChatterResponseType::ObserverSignResponse(sig) => {
                    let obs_time = match sig.t {
                        RhexSignatureType::Observer(t) => t,
                        _ => bail!("Invalid observer signature type"),
                    };
                    let expected = Rhex::observer_time_hash(&rhex.observer_digest(), obs_time);
                    if !sig.validate(&expected)? {
                        bail!("Observer signature failed validation");
                    }
                    rhex.sigs.push(sig.clone());
                    rhex.single_disk_put(&rhex_out.to_string())?;
                    println!("Added observer sig @ {} and saved!", obs_time);
                }
                ChatterResponseType::Rejected(status) => {
                    bail!("ObserverSign rejected: {:?}", status);
                }
                other => bail!("Unexpected ObserverSign response: {:?}", other),
            },
            "quorum" => match &first.response {
                ChatterResponseType::QuorumSignResponse { sig_hash, sig } => {
                    let quorum_time = match sig.t {
                        RhexSignatureType::Quorum(t) => t,
                        _ => bail!("Invalid quorum signature type"),
                    };
                    let hash = rhex.get_hash(RhexSignatureType::Quorum(quorum_time));
                    if &hash != sig_hash {
                        bail!("Hashes don't match for quorum");
                    }
                    rhex.sigs.push(sig.clone());
                    rhex.single_disk_put(&rhex_out.to_string())?;
                    println!("Added quorum sig @ {} and saved!", quorum_time);
                }
                ChatterResponseType::Rejected(status) => {
                    bail!("QuorumSign rejected: {:?}", status);
                }
                other => bail!("Unexpected QuorumSign response: {:?}", other),
            },
            "submit" => match &first.response {
                ChatterResponseType::Appended { scope, final_hash } => {
                    let b64 = URL_SAFE_NO_PAD.encode(final_hash);
                    println!(
                        "Appended to scope '{}' -> {}",
                        if scope.is_empty() { "-root-" } else { scope },
                        b64
                    );
                    println!("Final Hash: {}", b64);
                }
                ChatterResponseType::Accepted(h) => {
                    let b64 = URL_SAFE_NO_PAD.encode(h);
                    println!("Accepted ({})", b64);
                    println!("Final Hash: {}", b64);
                }
                ChatterResponseType::Rejected(status) => {
                    bail!("Submit rejected: {:?}", status);
                }
                other => println!("{:?}", other),
            },
            _ => {}
        }
    }
    Ok(())
}

fn string_to_address(rhex: &Rhex, string: Option<String>) -> Result<PublicKey> {
    Ok(if let Some(s) = string {
        PublicKey::from_bytes(
            &URL_SAFE_NO_PAD
                .decode(s)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("Expected 32-byte key"))?,
        )?
    } else {
        rhex.intent.usher
    })
}

fn finalize(rhex: &Rhex) -> Result<Rhex> {
    let mut r = rhex.clone();
    r.sort_sigs();
    let iroh = r.to_iroh()?;
    let hash = iroh.to_hash()?;
    r.curr = Some(*hash.as_bytes());
    Ok(r)
}
