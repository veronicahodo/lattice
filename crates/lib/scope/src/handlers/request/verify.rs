use anyhow::{Result, bail};
use rhex::{Rhex, data::RhexData, rt_structs::request::RtRequestRhex};

pub fn verify_request_rhex(rhex: &Rhex) -> Result<RtRequestRhex> {
    if rhex.data.is_empty() {
        return Ok(RtRequestRhex {
            identifiers: vec![],
            include_data: None,
            max_inline_bytes: None,
        });
    }
    let request_rhex = match RhexData::from_slice(&rhex.data) {
        Err(_) => bail!("verify `query:rhex` could not CBOR decode data"),
        Ok(data) => match data {
            RhexData::Binary(bin) => RtRequestRhex::from_slice(&bin)?,
            RhexData::Json(json) => serde_json::from_slice::<RtRequestRhex>(&json)?,
            RhexData::None => RtRequestRhex {
                identifiers: vec![],
                include_data: None,
                max_inline_bytes: None,
            },

            _ => bail!("verify `query:rhex` wrong data type (either ::Json, ::Binary, ::None)"),
        },
    };

    Ok(request_rhex)
}

pub fn verify_request_head(rhex: &Rhex) -> Result<()> {
    if rhex.data.len() == 0 {
        return Ok(());
    }
    match RhexData::from_slice(&rhex.data) {
        Err(_) => bail!("verify `query:head` failed to deCBOR ::None? Really?"),
        Ok(data) => match data {
            RhexData::None => return Ok(()),
            _ => bail!(
                "verify `query:head` had something other than ::None because crack is a thing I guess."
            ),
        },
    }
}

pub fn verify_request_policy(rhex: &Rhex) -> Result<()> {
    if rhex.data.len() == 0 {
        return Ok(());
    }
    match RhexData::from_slice(&rhex.data) {
        Err(_) => bail!("verify `query:policy` failed to deCBOR ::None? Really?"),
        Ok(data) => match data {
            RhexData::None => return Ok(()),
            _ => bail!(
                "verify `query:policy` had something other than ::None because crack is a thing I guess."
            ),
        },
    }
}
