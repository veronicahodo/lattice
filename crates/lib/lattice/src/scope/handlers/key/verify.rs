use anyhow::{Result, bail};
use rhex::{
    Rhex,
    data::RhexData,
    rt_structs::key::{RtKeyGrant, RtKeyRevoke},
};
use serde_json::Value;

use crate::scope::Scope;

pub fn verify_key_grant(rhex: &Rhex, scope: &Scope) -> Result<RtKeyGrant> {
    let data = match RhexData::from_slice(&rhex.data) {
        Err(_) => bail!("verify `key:grant` failed CBOR on decode"),
        Ok(data) => data,
    };
    let key_grant = match data {
        RhexData::Binary(bin) => RtKeyGrant::from_slice(&bin)?,
        RhexData::Mixed { meta, binary } => {
            let keys: Vec<[u8; 10]> = cbor2::from_slice(&binary)?;
            let json: Value = serde_json::from_slice(&meta)?;
            let groups = match json.get("groups") {
                None => bail!("Groups not set in `key:grant` ::Mixed"),
                Some(groups) => match groups.as_array() {
                    None => bail!("Groups empty in `key:grant` ::Mixed"),
                    Some(array) => array,
                },
            };
            let exp = match json.get("exp") {
                None => 1_000_000_000_000_000 as u64,
                Some(time) => time.as_u64().unwrap(),
            };
            let mut groups_string = Vec::new();
            for group in groups {
                groups_string.push(group.as_str().unwrap().to_string());
            }
            RtKeyGrant {
                groups: groups_string,
                keys,
                pq_keys: vec![],
                eff: rhex.context.clone().unwrap().at,
                exp,
            }
        }
        _ => bail!("Wrong data type on verify `key:grant`"),
    };

    // Is all this really necessary?
    let time = match &rhex.context {
        Some(context) => context.at,
        None => time::get_current_time(),
    };
    let policy = scope.get_policy_at(&time);
    let membership = scope.member_of_at(&rhex.intent.author, &time)?;
    if policy.can_submit("key:grant", &membership) {
        Ok(key_grant)
    } else {
        bail!("verify `key:grant` cannot submit this data successfully")
    }
}

pub fn verify_key_revoke(rhex: &Rhex) -> Result<RtKeyRevoke> {
    let key_revoke = match RhexData::from_slice(&rhex.data) {
        Err(_) => bail!("verify `key:revoke` failed CBOR on decode"),
        Ok(data) => match data {
            RhexData::Binary(bin) => RtKeyRevoke::from_slice(&bin)?,
            _ => bail!("verify `key:revoke` failed CBOR decode on RtKeyRevoke"),
        },
    };
    Ok(key_revoke)
}
