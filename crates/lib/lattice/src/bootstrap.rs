use crate::Lattice;
use anyhow::Result;

impl Lattice {
    pub fn bootstrap(&mut self, path: &String) -> Result<()> {
        let ushers = crate::usher::map::disk_from(&format!("{}/ushers.cbor", path));
        self.ushers = ushers;
        Ok(())
    }
}
