use anyhow::{Result, bail};

use crate::{Rhex, context::RhexContext, intent::RhexIntent, signature::RhexSignature};

impl Rhex {
    pub fn build_with(
        intent: &RhexIntent,
        context: &Option<RhexContext>,
        sigs: &Vec<RhexSignature>,
        data: &Option<Vec<u8>>,
    ) -> Rhex {
        Rhex {
            magic: Rhex::MAGIC,
            intent: intent.clone(),
            context: context.clone(),
            sigs: sigs.clone(),
            data: data.clone().unwrap_or_else(|| vec![]),
            curr: None,
        }
    }

    pub fn finalize(&mut self) -> Result<()> {
        if self.context.is_none() {
            bail!("Not final!");
        }
        self.curr = Some(self.calc_curr());
        Ok(())
    }
}
