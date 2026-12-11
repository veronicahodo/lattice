use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::{Parser, Subcommand};
use lattice::comms::{
    BLOB_PROTOCOL,
    blob::{BlobStreamReply, BlobStreamRequest, read_cbor_frame, write_cbor_frame},
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::PeerClient,
};
use iroh::PublicKey;
use key::enclave::Enclave;
use lattice::{
    Rhex,
    rhex::{
        data::RhexData,
        intent::RhexIntent,
        rt_structs::alias::RtAliasSet,
        signature::{RhexSignature, RhexSignatureType},
    },
};
use transform::{
    descriptor::{DescriptorAction, TransformDescriptor},
    package::{TransformPackage, TransformTarget, current_platform_key},
};

const DEFAULT_WASM_TARGET: &str = "wasm32-unknown-unknown";

#[derive(Parser)]
#[command(
    name = "trans-pack",
    about = "Compile, package, sign, compress, and post Wasm transforms to the Lattice"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Compiles a wasm32-unknown-unknown transform crate and optionally writes a zstd-compressed `.trans` TransformPackage.
    Build {
        #[arg(long, default_value = "./Cargo.toml")]
        manifest_path: PathBuf,
        #[arg(long, default_value = DEFAULT_WASM_TARGET)]
        target: String,
        #[arg(long)]
        lib_name: Option<String>,
        #[arg(long)]
        descriptor: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Optional Enclave directory to Falcon-512 sign the TransformPackage
        #[arg(long)]
        enclave: Option<String>,
        /// Optional publisher SigilID in --enclave (defaults to first key)
        #[arg(long)]
        signer: Option<String>,
    },
    /// Compiles (or takes `--wasm`), packages, Falcon-512 signs, zstd-compresses, and posts a TransformPackage blob + alias to an usher.
    Post {
        #[arg(long, default_value = "./Cargo.toml")]
        manifest_path: PathBuf,
        #[arg(long, default_value = DEFAULT_WASM_TARGET)]
        target: String,
        #[arg(long)]
        lib_name: Option<String>,
        #[arg(long)]
        wasm: Option<PathBuf>,
        #[arg(long)]
        descriptor: Option<PathBuf>,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        alias: Option<String>,
        #[arg(long)]
        usher: String,
        #[arg(long, default_value = "./enclave")]
        enclave: String,
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        signer: Option<String>,
    },
}

fn build_descriptor(
    descriptor_path: Option<PathBuf>,
    wasm_path: &Path,
    hash: [u8; 32],
) -> Result<TransformDescriptor> {
    if let Some(d_path) = descriptor_path {
        let raw = std::fs::read_to_string(&d_path)?;
        let mut d: DescriptorJson = serde_json::from_str(&raw)?;
        d.hash = Some(hash);
        d.into_descriptor()
    } else {
        Ok(TransformDescriptor {
            name: wasm_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("transform")
                .to_string(),
            src: String::new(),
            version: "0.1.0".to_string(),
            action: DescriptorAction::Validate,
            trigger: ("*".to_string(), "*".to_string()),
            input: vec![],
            output: vec![],
            hash,
        })
    }
}

fn sign_package(
    pkg: &mut TransformPackage,
    enclave: &Enclave,
    signer: Option<&str>,
) -> Result<[u8; 10]> {
    let pub_sigil = if let Some(s) = signer {
        key::Key::parse_sigil_10(s)
            .ok_or_else(|| anyhow::anyhow!("Invalid --signer SigilID: {s}"))?
    } else {
        enclave
            .sigil_ids
            .first()
            .copied()
            .ok_or_else(|| anyhow::anyhow!("No sigil keys in enclave"))?
    };
    pkg.sign_with_enclave(enclave, &pub_sigil)?;
    Ok(pub_sigil)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Build {
            manifest_path,
            target,
            lib_name,
            descriptor,
            out,
            enclave: enclave_dir,
            signer,
        } => {
            let (wasm_path, bin, hash) =
                compile_wasm(&manifest_path, &target, lib_name.as_deref())?;
            println!("Built:    {}", wasm_path.display());
            println!("Target:   {}", current_platform_key());
            println!("BLAKE3:   {}", hex::encode(hash));

            if let Some(out_path) = out {
                let desc = build_descriptor(descriptor, &wasm_path, hash)?;
                let mut pkg = TransformPackage::new(desc, bin);
                if let Some(enc_dir) = enclave_dir {
                    let mut enc = Enclave::new(Some(&enc_dir));
                    enc.populate()?;
                    let pub_sigil = sign_package(&mut pkg, &enc, signer.as_deref())?;
                    println!(
                        "Signed:   💠{}",
                        key::Key::format_sigil_10(&pub_sigil).to_lowercase()
                    );
                }
                let pkg_bytes = pkg.to_vec()?;
                std::fs::write(&out_path, &pkg_bytes)?;
                println!(
                    "Wrote TransformPackage ({} B zstd) -> {}",
                    pkg_bytes.len(),
                    out_path.display()
                );
            }
        }
        Cmd::Post {
            manifest_path,
            target,
            lib_name,
            wasm,
            descriptor,
            scope,
            alias,
            usher,
            enclave: enclave_dir,
            author,
            signer,
        } => {
            let (wasm_path, bin, bin_hash) = if let Some(p) = wasm {
                let bytes = std::fs::read(&p)?;
                let h: [u8; 32] = blake3::hash(&bytes).into();
                (p, bytes, h)
            } else {
                compile_wasm(&manifest_path, &target, lib_name.as_deref())?
            };

            let usher_pk = decode_pk(&usher)?;
            let mut enclave = Enclave::new(Some(&enclave_dir));
            enclave.populate()?;
            let author_pk = if let Some(a) = author {
                decode_pk(&a)?
            } else {
                let first = enclave
                    .keys
                    .first()
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("No keys in enclave '{enclave_dir}'"))?;
                PublicKey::from_bytes(&first)?
            };

            let desc = build_descriptor(descriptor, &wasm_path, bin_hash)?;
            let mut pkg = TransformPackage::new(desc, bin);
            let pub_sigil = sign_package(&mut pkg, &enclave, signer.as_deref())?;
            let pkg_bytes = pkg.to_vec()?;

            let client = PeerClient::bind_default().await?;
            let blob_hash =
                push_blob(&client, &enclave, author_pk, usher_pk, &scope, &pkg_bytes).await?;
            println!(
                "Uploaded TransformPackage blob {} ({} B zstd)",
                hex::encode(blob_hash),
                pkg_bytes.len()
            );

            let head = query_head(&client, &enclave, author_pk, usher_pk, &scope).await?;
            let blob_ref = RhexData::BlobRef {
                hash: blob_hash,
                size: pkg_bytes.len() as u64,
                mime: "application/vnd.lattice.transform+zstd".to_string(),
            };
            let blob_curr = append_record(
                &client,
                &enclave,
                author_pk,
                usher_pk,
                &scope,
                head,
                "record:data",
                blob_ref,
            )
            .await?;
            println!(
                "Appended BlobRef record {}",
                URL_SAFE_NO_PAD.encode(blob_curr)
            );

            let alias_name = alias.unwrap_or_else(|| {
                let stem = wasm_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("transform");
                format!("{}-{}", current_platform_key(), stem)
            });
            let alias_payload = RtAliasSet {
                label: alias_name.clone(),
                address: blob_curr,
            };
            let alias_data = RhexData::Binary(alias_payload.to_vec()?);
            let _alias_curr = append_record(
                &client,
                &enclave,
                author_pk,
                usher_pk,
                &scope,
                Some(blob_curr),
                "alias:set",
                alias_data,
            )
            .await?;

            let uri = format!("lattice://{scope}/@{alias_name}");
            let mut targets = BTreeMap::new();
            targets.insert(
                current_platform_key(),
                TransformTarget {
                    uri: uri.clone(),
                    hash: bin_hash,
                },
            );
            println!("Aliased:  {uri}");
            println!(
                "Signer:   💠{}",
                key::Key::format_sigil_10(&pub_sigil).to_lowercase()
            );
            println!("BLAKE3:   {}", hex::encode(bin_hash));
            println!("Target:   {}", serde_json::to_string_pretty(&targets)?);
        }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct DescriptorJson {
    name: String,
    #[serde(default)]
    src: String,
    #[serde(default = "default_ver")]
    version: String,
    action: String,
    trigger: (String, String),
    #[serde(default)]
    input: Vec<(String, Vec<String>)>,
    #[serde(default)]
    output: Vec<(String, Vec<String>)>,
    #[serde(skip)]
    hash: Option<[u8; 32]>,
}

fn default_ver() -> String {
    "0.1.0".to_string()
}

impl DescriptorJson {
    fn into_descriptor(self) -> Result<TransformDescriptor> {
        let action = match self.action.to_lowercase().as_str() {
            "validate" => DescriptorAction::Validate,
            "appending" | "append" => DescriptorAction::Appending,
            other => bail!("Invalid action '{other}'; expected 'validate' or 'appending'"),
        };
        Ok(TransformDescriptor {
            name: self.name,
            src: self.src,
            version: self.version,
            action,
            trigger: self.trigger,
            input: self.input,
            output: self.output,
            hash: self.hash.unwrap_or([0u8; 32]),
        })
    }
}

fn compile_wasm(
    manifest_path: &Path,
    target: &str,
    lib_name: Option<&str>,
) -> Result<(PathBuf, Vec<u8>, [u8; 32])> {
    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--release")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--target")
        .arg(target);
    let status = cmd.status().context("Failed to spawn cargo build")?;
    if !status.success() {
        bail!("cargo build --release --target {target} failed");
    }

    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let pkg_name = if let Some(n) = lib_name {
        n.replace('-', "_")
    } else {
        let raw = std::fs::read_to_string(manifest_path)?;
        raw.lines()
            .find_map(|l| {
                let l = l.trim();
                l.strip_prefix("name")
                    .and_then(|r| r.trim().strip_prefix('='))
                    .map(|v| v.trim().trim_matches('"').replace('-', "_"))
            })
            .ok_or_else(|| anyhow::anyhow!("Could not infer crate name from Cargo.toml"))?
    };

    let filename = format!("{pkg_name}.wasm");
    let wasm_path = manifest_dir
        .join("target")
        .join(target)
        .join("release")
        .join(&filename);
    let bytes = std::fs::read(&wasm_path)
        .with_context(|| format!("Compiled Wasm module not found at {}", wasm_path.display()))?;
    let hash: [u8; 32] = blake3::hash(&bytes).into();
    Ok((wasm_path, bytes, hash))
}

fn decode_pk(b64: &str) -> Result<PublicKey> {
    let raw: [u8; 32] = URL_SAFE_NO_PAD
        .decode(b64.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32-byte base64url public key"))?;
    Ok(PublicKey::from_bytes(&raw)?)
}

fn sign_author(enclave: &Enclave, rhex: &mut Rhex) -> Result<()> {
    let hash = rhex.get_hash(RhexSignatureType::Author);
    let (is_pq, pk_bytes, sig) = enclave.sign_agile_sigil(&rhex.intent.author, &hash)?;
    rhex.sigs.push(RhexSignature::from_agile_sigil(
        is_pq,
        &pk_bytes,
        sig,
        RhexSignatureType::Author,
    ));
    Ok(())
}

async fn push_blob(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
    bytes: &[u8],
) -> Result<[u8; 32]> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = "record:data".to_string();
    let mut auth_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_author(enclave, &mut auth_rhex)?;

    let conn = client.endpoint.connect(usher, BLOB_PROTOCOL).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write_cbor_frame(
        &mut send,
        &BlobStreamRequest::Push {
            scope: scope.to_string(),
            mime: Some("application/vnd.lattice.transform+zstd".to_string()),
            expected_size: Some(bytes.len() as u64),
            auth_rhex: Some(auth_rhex),
        },
    )
    .await?;
    let ack: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !ack.ok {
        bail!("{}", ack.error.unwrap_or_else(|| "Blob push rejected".into()));
    }
    send.write_all(bytes).await?;
    send.finish()?;
    let done: BlobStreamReply = read_cbor_frame(&mut recv).await?;
    if !done.ok {
        bail!("{}", done.error.unwrap_or_else(|| "Blob push failed".into()));
    }
    done.hash.ok_or_else(|| anyhow::anyhow!("Missing hash from usher"))
}

async fn query_head(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
) -> Result<Option<[u8; 32]>> {
    let mut intent = RhexIntent::new();
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = "query:head".to_string();
    let mut req_rhex = Rhex::build_with(&intent, &None, &vec![], &None);
    sign_author(enclave, &mut req_rhex)?;
    let resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::Submit(req_rhex),
        }])
        .await?;
    let first = resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty query:head response"))?;
    if let ChatterResponseType::Accepted(_) = &first.response
        && let Some(r) = first.payload.first()
        && let RhexData::Binary(b) = cbor2::from_slice::<RhexData>(&r.data)?
    {
        return Ok(cbor2::from_slice(&b)?);
    }
    Ok(None)
}

async fn append_record(
    client: &PeerClient,
    enclave: &Enclave,
    author: PublicKey,
    usher: PublicKey,
    scope: &str,
    prev: Option<[u8; 32]>,
    rt: &str,
    data: RhexData,
) -> Result<[u8; 32]> {
    let mut intent = RhexIntent::new();
    intent.prev = prev;
    intent.scope = scope.to_string();
    let author_sigil = enclave
        .sigil_for_iroh(&author)
        .unwrap_or_else(|_| lattice::rhex::signature::sigil_bytes_for_pk(author.as_bytes()));
    intent.author = author_sigil;
    intent.usher = usher;
    intent.rt = rt.to_string();
    intent.data_hash = Some(data.get_data_hash());
    let mut rhex = Rhex::build_with(&intent, &None, &vec![], &Some(data.to_vec()?));
    sign_author(enclave, &mut rhex)?;

    // UsherSign
    let u_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::UsherSign {
                intent: rhex.intent.clone(),
                sigs: rhex.sigs.clone(),
            },
        }])
        .await?;
    match &u_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty UsherSign"))?
        .response
    {
        ChatterResponseType::UsherSignResponse { context, sig, .. } => {
            rhex.context = Some(context.clone());
            rhex.sigs.push(sig.clone());
        }
        other => bail!("UsherSign failed: {other:?}"),
    }

    // QuorumSign
    let q_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::QuorumSign {
                intent: rhex.intent.clone(),
                context: rhex.context.clone().unwrap(),
                sigs: rhex.sigs.clone(),
            },
        }])
        .await?;
    match &q_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty QuorumSign"))?
        .response
    {
        ChatterResponseType::QuorumSignResponse { sig, .. } => {
            rhex.sigs.push(sig.clone());
        }
        other => bail!("QuorumSign failed: {other:?}"),
    }

    rhex.sort_sigs();
    rhex.finalize()?;
    let s_resp = client
        .send(vec![ChatterRequest {
            version: 0,
            address: usher,
            request: ChatterRequestType::Submit(rhex),
        }])
        .await?;
    match &s_resp
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty Submit"))?
        .response
    {
        ChatterResponseType::Appended { final_hash, .. } => Ok(*final_hash),
        other => bail!("Submit failed: {other:?}"),
    }
}
