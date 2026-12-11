use anyhow::Result;
use rhex::{Rhex, data::RhexData, rt_structs::policy::RtPolicySet};

use crate::scope::{Scope, handlers};

fn filter_rhex_data(mut items: Vec<Rhex>, include_data: bool, max_inline: Option<u64>) -> Result<Vec<Rhex>> {
    if include_data && max_inline.is_none() {
        return Ok(items);
    }
    for r in &mut items {
        if RhexData::is_control_rt(&r.intent.rt) {
            continue;
        }
        let over_limit = max_inline.is_some_and(|lim| (r.data.len() as u64) > lim);
        if !include_data || over_limit {
            r.data = RhexData::Removed("deferred".to_string()).to_vec()?;
        }
    }
    Ok(items)
}

pub fn action_request_rhex(rhex: &Rhex, scope: &Scope, scope_dir: &String) -> Result<Vec<Rhex>> {
    let mut output = Vec::new();
    let chain = Rhex::chain_from_disk(scope_dir)?;
    let request = handlers::request::verify::verify_request_rhex(rhex)?;
    let include_data = request.include_data.unwrap_or(true);
    let max_inline = request.max_inline_bytes;
    if request.identifiers.len() == 0 {
        return filter_rhex_data(chain, include_data, max_inline);
    }
    if request.identifiers.len() == 1 && request.identifiers[0] == "genesis" {
        let first = chain.into_iter().take(1).collect();
        return filter_rhex_data(first, include_data, max_inline);
    }
    if request.identifiers.len() == 1 {
        if let Some(raw) = request.identifiers[0].strip_prefix("after:") {
            let clean = raw.trim();
            let head_opt: Option<[u8; 32]> = if clean.len() == 64 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
                hex::decode(clean).ok().and_then(|b| b.try_into().ok())
            } else {
                use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                URL_SAFE_NO_PAD.decode(clean).ok().and_then(|b| b.try_into().ok())
            };
            if let Some(target_head) = head_opt {
                if let Some(pos) = chain.iter().position(|r| r.curr == Some(target_head)) {
                    return filter_rhex_data(chain[pos + 1..].to_vec(), include_data, max_inline);
                }
            }
            return filter_rhex_data(chain, include_data, max_inline);
        }
    }
    for item in request.identifiers_to_addresses_with_head(&scope.aliases, scope.head)? {
        for rhex in &chain {
            if rhex.curr == Some(item) {
                output.push(rhex.clone());
            }
        }
    }

    filter_rhex_data(output, include_data, max_inline)
}

pub fn action_request_head(_rhex: &Rhex, scope: &Scope) -> Result<Option<[u8; 32]>> {
    Ok(scope.head)
}

pub fn action_request_policy(_rhex: &Rhex, scope: &Scope) -> Result<RtPolicySet> {
    let time = time::get_current_time();
    let policy = scope.get_policy_at(&time);
    Ok(policy)
}
