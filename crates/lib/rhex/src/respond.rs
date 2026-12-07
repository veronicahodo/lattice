use anyhow::Result;

use crate::{Rhex, data::RhexData, signature::sigil_bytes_for_pk};

impl Rhex {
    pub fn reply_to(
        rhex: &Rhex,
        rt: &String,
        schema: &Option<String>,
        data: &RhexData,
    ) -> Result<Self> {
        let mut out = Rhex::new();
        out.intent.scope = rhex.intent.scope.clone();
        out.intent.author = sigil_bytes_for_pk(rhex.intent.usher.as_bytes());
        out.intent.usher = rhex.intent.usher;
        out.intent.rt = rt.clone();
        out.intent.schema = schema.clone();
        (out.intent.data_hash, out.data) = match data {
            RhexData::None => (None, vec![]),
            _ => (Some(data.get_hash()), data.to_vec()?),
        };
        Ok(out)
    }
}
