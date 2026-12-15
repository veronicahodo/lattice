use std::collections::BTreeMap;

use anyhow::Result;
use iroh::PublicKey;
use lattice::comms::submit::PeerClient;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::Parser;
use key::enclave::Enclave;
use lattice::rhex::{data::RhexData, rt_structs::alias::RtAliasSet};
use transform::package::{TransformPackage, TransformTarget, current_platform_key};

mod cli;
mod pack;
mod publish;

use cli::{Cli, Cmd};
use pack::{build_descriptor, compile_wasm, sign_package};
use publish::{append_record, decode_pk, push_blob, query_head};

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

