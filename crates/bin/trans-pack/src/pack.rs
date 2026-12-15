use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use key::enclave::Enclave;
use transform::{
    descriptor::{DescriptorAction, TransformDescriptor},
    package::TransformPackage,
};

pub const DEFAULT_WASM_TARGET: &str = "wasm32-unknown-unknown";

pub fn build_descriptor(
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

pub fn sign_package(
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

#[derive(serde::Deserialize)]
pub struct DescriptorJson {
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

pub fn compile_wasm(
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

