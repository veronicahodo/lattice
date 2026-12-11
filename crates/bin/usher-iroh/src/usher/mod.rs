use crate::{access::KeyAccessList, config::UsherIrohConfig, server::appstate::DelayTracker, trans};
use lattice::scope::Scope;
use anyhow::Result;
use lattice::comms::chatter::{ChatterResponse, ChatterResponseType};
use lattice::iam::IAm;
use key::enclave::Enclave;
use lattice::{
    Lattice, Rhex,
    rhex::{
        check::{CheckStatus, ProcessChecks},
        context::RhexContext,
        intent::RhexIntent,
        signature::{RhexSignature, RhexSignatureType},
    },
};
use time;
use transform::{descriptor::DescriptorAction, registry::TransformRegistry};

pub mod check;
pub mod sign;

pub async fn check_delay(
    scope: &Scope,
    author: &[u8; 10],
    rt: &str,
    now: u64,
    delay_tracker: &DelayTracker,
) -> Option<CheckStatus> {
    if rt == "lattice:genesis" || rt == "scope:genesis" {
        return None;
    }
    let groups = scope.member_of_at(author, &now).unwrap_or_default();
    let policy = scope.get_policy_at(&now);
    let Ok(delay) = policy.get_delay(&rt.to_string(), &groups) else {
        return None;
    };
    if delay == 0 {
        return None;
    }
    let key = (scope.name.clone(), *author, rt.to_string());
    let guard = delay_tracker.read().await;
    if let Some(&prev_at) = guard.get(&key) {
        let earliest = prev_at.saturating_add(delay);
        if now < earliest {
            return Some(CheckStatus::DelayNotMet {
                earliest,
                presented: now,
            });
        }
    }
    None
}

pub async fn record_delay(
    scope_name: &str,
    author: &[u8; 10],
    rt: &str,
    now: u64,
    delay_tracker: &DelayTracker,
) {
    let key = (scope_name.to_string(), *author, rt.to_string());
    let mut guard = delay_tracker.write().await;
    if guard.len() > 10_000 {
        let cutoff = now.saturating_sub(1_000_000_000);
        guard.retain(|_, ts| *ts >= cutoff);
    }
    guard.insert(key, now);
}

pub async fn sign_as_usher(
    intent: &RhexIntent,
    sigs: &Vec<RhexSignature>,
    enclave: &Enclave,
    iam: &IAm,
    trans_registry: &TransformRegistry,
    lattice: &Lattice,
    delay_tracker: &DelayTracker,
    access_list: &KeyAccessList,
    config: &UsherIrohConfig,
) -> Result<ChatterResponse> {
    let mut intents = Vec::new();
    let mut output = Vec::new();

    if !Rhex::is_valid_scope_name(&intent.scope) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidScope(
                intent.scope.clone(),
            )]),
            payload: vec![],
        });
    }
    if !Rhex::is_valid_rt(&intent.rt) {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::InvalidRt(
                intent.rt.clone(),
            )]),
            payload: vec![],
        });
    }
    let mut rhex = Rhex::build_with(intent, &None, sigs, &None);

    let now_access = if rhex.intent.rt == "lattice:genesis" { 0 } else { time::get_current_time() };
    if access_list.is_blocked_sigil(&rhex.intent.author, now_access).is_some() {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(vec![CheckStatus::AccessDenied]),
            payload: vec![],
        });
    }

    // Do the checks!
    let check_output = run_checks(iam, &mut rhex, lattice);
    if check_output.is_ok() && !access_list.is_whitelisted_sigil(&rhex.intent.author) {
        if let Some(scope) = lattice.scopes.get(&rhex.intent.scope) {
            let now = if rhex.intent.rt == "lattice:genesis" { 0 } else { time::get_current_time() };
            if let Some(status) = check_delay(scope, &rhex.intent.author, &rhex.intent.rt, now, delay_tracker).await {
                return Ok(ChatterResponse {
                    version: 0,
                    response: ChatterResponseType::Rejected(vec![status]),
                    payload: vec![],
                });
            }
        }
    }

    match check_output {
        Ok(_) => {
            let (trans_status, trans_intents) =
                trans::fire_transforms(&rhex, trans_registry, DescriptorAction::Validate, config)?;
            if trans_status != CheckStatus::Success {
                output.push(trans_status);
            } else {
                intents.extend(trans_intents.iter().cloned());
            }
        }
        Err(e) => {
            return Ok(ChatterResponse {
                version: 0,
                response: ChatterResponseType::Rejected(e),
                payload: vec![],
            });
        }
    }

    if !output.is_empty() {
        return Ok(ChatterResponse {
            version: 0,
            response: ChatterResponseType::Rejected(output),
            payload: vec![],
        });
    }

    // Gen context
    // FIXME: I know. This is like the third, maybe tenth redo of the
    // usher signing and we have YET to figure out where spacial data
    // is gonna come from. And YET again, I choose to not care right now.
    let time = if rhex.intent.rt == "lattice:genesis" { 0 } else { time::get_current_time() };
    let context = RhexContext { at: time, s: config.build_context_spatial() };
    rhex.context = Some(context.clone());

    // Sign
    let scope_ref = lattice.scopes.get(&rhex.intent.scope);
    let usher_sig = sign::do_usher_sig(enclave, &rhex, scope_ref)?;
    rhex.sigs.push(usher_sig.clone());

    // build response
    let out = ChatterResponse {
        version: 0,
        response: ChatterResponseType::UsherSignResponse {
            usher_hash: rhex.get_hash(RhexSignatureType::Usher),
            context,
            sig: usher_sig.clone(),
        },
        payload: vec![],
    };

    // Return output
    Ok(out)
}

fn run_checks(
    iam: &IAm,
    rhex: &mut Rhex,
    lattice: &Lattice,
) -> Result<Vec<CheckStatus>, Vec<CheckStatus>> {
    let mut output = Vec::new();
    check::am_i(iam, &rhex.intent.usher).check_and_push_into(&mut output)?;
    let scope = lattice.scopes.get(&rhex.intent.scope);
    check::control_scope(scope).check_and_push_into(&mut output)?;
    let scope = scope.unwrap();
    let time = time::get_current_time();
    if scope.is_mirror_only(&rhex.intent.usher, time) {
        return Err(vec![CheckStatus::NotUsherForThisScope]);
    }
    if crate::swarm::is_swarm_join_claim_intent(&rhex.intent) {
        if !crate::swarm::verify_inline_author_sig(rhex) {
            return Err(vec![CheckStatus::SignatureInvalid(0)]);
        }
        if scope.head != rhex.intent.prev {
            return Err(vec![CheckStatus::PrevHashMismatch { presented: rhex.intent.prev, expected: scope.head }]);
        }
    } else {
        scope
            .check_authors(rhex, &time)
            .unwrap_or_else(|_| vec![CheckStatus::SignatureInvalid(0)])
            .check_and_push_into(&mut output)?;
        scope
            .full_check(rhex, &time)
            .unwrap_or_else(|_| vec![CheckStatus::Unknown])
            .check_and_push_into(&mut output)?;
    }
    Ok(output)
}
