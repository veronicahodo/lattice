
use anyhow::{Result, bail};
use lattice::comms::{
    chatter::{ChatterRequest, ChatterRequestType, ChatterResponseType},
    submit::PeerClient,
};
use iroh::PublicKey;
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    rt_structs::{
        key::{RtKeyGrant, RtKeyRevoke},
        policy::RtPolicySet,
        usher::{RtUsherAssign, RtUsherDismiss, UsherRole},
    },
};

use crate::gateway::GatewayState;

/// `POST /append` -> Signs with local `Enclave` (or delegates via `token`), then runs UsherSign -> QuorumSign -> Submit.
use crate::gateway::append::helpers::{pick_signing_sigil, sign_rhex_query};

pub async fn run_remote_author_sign(
    client: &PeerClient,
    version: u16,
    address: PublicKey,
    rhex: &mut Rhex,
    token: Vec<u8>,
) -> Result<()> {
    let req = ChatterRequest {
        version,
        address,
        request: ChatterRequestType::AuthorSign {
            intent: rhex.intent.clone(),
            token,
        },
    };
    let response = client.send(vec![req]).await?;
    match &response
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty response"))?
        .response
    {
        ChatterResponseType::AuthorSignResponse { intent_hash, sig } => {
            if intent_hash != &rhex.intent.get_hash() {
                bail!("Intent hash mismatch on AuthorSignResponse");
            }
            rhex.sigs.push(sig.clone());
            Ok(())
        }
        ChatterResponseType::Rejected(status) => bail!("AuthorSign rejected: {:?}", status),
        other => bail!("Unexpected AuthorSign response: {:?}", other),
    }
}

pub async fn run_usher_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.usher_sign(version, address, rhex).await
}

pub async fn run_quorum_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.quorum_sign(version, address, rhex).await
}


pub async fn run_observer_sign(client: &PeerClient, version: u16, address: PublicKey, rhex: &mut Rhex) -> Result<()> {
    client.observer_sign(version, address, rhex).await
}

pub async fn fetch_quorum_and_observer_targets(
    state: &GatewayState,
    scope: &str,
    rt: &str,
    author_sigil: &[u8; 10],
    usher_addr: PublicKey,
) -> (usize, usize, Vec<PublicKey>, Vec<PublicKey>) {
    let mut k_req = 1usize;
    let mut o_req = 0usize;
    let mut quorum_ushers = Vec::new();
    let mut observer_ushers = Vec::new();

    let Ok(signer_sigil) = pick_signing_sigil(&state.enclave).await else {
        return (k_req, o_req, quorum_ushers, observer_ushers);
    };

    // 1. Fetch scope records (for author groups + usher:assign / usher:dismiss)
    let mut groups: Vec<String> = Vec::new();
    let mut r_intent = RhexIntent::new();
    r_intent.scope = scope.to_string();
    r_intent.author = signer_sigil;
    r_intent.usher = usher_addr;
    r_intent.rt = "query:rhex".to_string();
    let mut r_req = Rhex::build_with(&r_intent, &None, &vec![], &None);
    if sign_rhex_query(&state.enclave, &mut r_req).await.is_ok() {
        let req = ChatterRequest {
            version: state.protocol_version,
            address: usher_addr,
            request: ChatterRequestType::Submit(r_req),
        };
        if let Ok(resps) = state.client.send(vec![req]).await
            && let Some(first) = resps.first()
        {
            for rec in &first.payload {
                let Ok(rd) = RhexData::from_slice(&rec.data) else { continue };
                let bytes = match rd {
                    RhexData::Binary(b) => b,
                    _ => continue,
                };
                match rec.intent.rt.as_str() {
                    "key:grant" => {
                        if let Ok(kg) = RtKeyGrant::from_slice(&bytes)
                            && kg.keys.contains(author_sigil)
                        {
                            for g in kg.groups {
                                if !groups.contains(&g) {
                                    groups.push(g);
                                }
                            }
                        }
                    }
                    "key:revoke" => {
                        if let Ok(kr) = RtKeyRevoke::from_slice(&bytes)
                            && kr.keys.contains(author_sigil)
                        {
                            groups.retain(|g| !kr.groups.contains(g));
                        }
                    }
                    "usher:assign" => {
                        if let Ok(ua) = RtUsherAssign::from_slice(&bytes) {
                            for role in &ua.roles {
                                match role {
                                    UsherRole::Actor | UsherRole::Quorum => {
                                        for pk in &ua.keys {
                                            if !quorum_ushers.contains(pk) {
                                                quorum_ushers.push(*pk);
                                            }
                                        }
                                    }
                                    UsherRole::Observer => {
                                        for pk in &ua.keys {
                                            if !observer_ushers.contains(pk) {
                                                observer_ushers.push(*pk);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "usher:dismiss" => {
                        if let Ok(ud) = RtUsherDismiss::from_slice(&bytes) {
                            quorum_ushers.retain(|pk| !ud.keys.contains(pk));
                            observer_ushers.retain(|pk| !ud.keys.contains(pk));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. Fetch active policy for (rt, groups)
    let mut p_intent = RhexIntent::new();
    p_intent.scope = scope.to_string();
    p_intent.author = signer_sigil;
    p_intent.usher = usher_addr;
    p_intent.rt = "query:policy".to_string();
    let mut p_req = Rhex::build_with(&p_intent, &None, &vec![], &None);
    if sign_rhex_query(&state.enclave, &mut p_req).await.is_ok() {
        let req = ChatterRequest {
            version: state.protocol_version,
            address: usher_addr,
            request: ChatterRequestType::Submit(p_req),
        };
        if let Ok(resps) = state.client.send(vec![req]).await
            && let Some(first) = resps.first()
            && let Some(reply) = first.payload.first()
            && let Ok(RhexData::Binary(bytes)) = RhexData::from_slice(&reply.data)
            && let Ok(policy) = RtPolicySet::from_slice(&bytes)
        {
            let rt_s = rt.to_string();
            if let Ok(k) = policy.get_k(&rt_s, &groups) {
                k_req = k as usize;
            }
            if let Ok(o) = policy.get_o(&rt_s, &groups) {
                o_req = o as usize;
            }
        }
    }

    (k_req, o_req, quorum_ushers, observer_ushers)
}

