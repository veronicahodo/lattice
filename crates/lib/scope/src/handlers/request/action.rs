use anyhow::Result;
use rhex::{Rhex, rt_structs::policy::RtPolicySet};

use crate::{Scope, handlers};

pub fn action_request_rhex(rhex: &Rhex, scope: &Scope, scopes_path: &String) -> Result<Vec<Rhex>> {
    let mut output = Vec::new();
    let chain = Rhex::chain_from_disk(&format!("{}{}/", scopes_path, rhex.intent.scope))?;
    let request = handlers::request::verify::verify_request_rhex(rhex)?;
    if request.identifiers.len() == 0 {
        return Ok(chain);
    }
    for item in request.identifiers_to_addresses(&scope.aliases)? {
        for rhex in &chain {
            if rhex.curr == Some(item) {
                output.push(rhex.clone());
            }
        }
    }

    Ok(output)
}

pub fn action_request_head(_rhex: &Rhex, scope: &Scope) -> Result<Option<[u8; 32]>> {
    println!("Scope Data: {:#?}", scope);
    Ok(scope.head)
}

pub fn action_request_policy(_rhex: &Rhex, scope: &Scope) -> Result<RtPolicySet> {
    let time = time::get_current_time();
    let policy = scope.get_policy_at(&time);
    Ok(policy)
}
