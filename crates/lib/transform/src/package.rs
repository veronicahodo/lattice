use std::{collections::BTreeMap, fs};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::descriptor::TransformDescriptor;

/// Platform-specific binary reference inside a multi-platform `TransformPackage`.
/// Example `uri`: `"lattice://my.scope/@windows-my-transform"` or `"lattice://my.scope/@macos-aarch64-my-transform"`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransformTarget {
    pub uri: String,
    pub hash: [u8; 32],
}

/// Returns the canonical platform key for the current host, e.g. `"macos-aarch64"`,
/// `"linux-x86_64"`, or `"windows-x86_64"`.
pub fn current_platform_key() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformPackage {
    pub magic: [u8; 8],
    pub descriptor: TransformDescriptor,
    #[serde(default)]
    pub targets: BTreeMap<String, TransformTarget>,
    #[serde(default)]
    pub binary: Vec<u8>,
}

impl TransformPackage {
    pub fn new(descriptor: TransformDescriptor, binary: Vec<u8>) -> Self {
        Self {
            magic: *b"TRANS\x00\x00\x00",
            descriptor,
            targets: BTreeMap::new(),
            binary,
        }
    }

    pub fn from_targets(
        descriptor: TransformDescriptor,
        targets: BTreeMap<String, TransformTarget>,
    ) -> Self {
        Self {
            magic: *b"TRANS\x00\x00\x00",
            descriptor,
            targets,
            binary: Vec::new(),
        }
    }

    /// Selects the target matching `current_platform_key()` (e.g. `"macos-aarch64"`)
    /// or falls back to `std::env::consts::OS` (e.g. `"windows"` / `"macos"` / `"linux"`).
    pub fn resolve_target_for_host(&self) -> Option<&TransformTarget> {
        let full = current_platform_key();
        self.targets
            .get(&full)
            .or_else(|| self.targets.get(std::env::consts::OS))
    }

    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(slice)?)
    }

    pub fn disk_get(path: String) -> Result<Self> {
        let file_bin = fs::read(path)?;
        Self::from_slice(&file_bin)
    }
}
