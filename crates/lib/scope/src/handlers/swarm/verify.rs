use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rhex::{
    Rhex,
    data::RhexData,
    rt_structs::{
        data::RtRecordData,
        swarm::{SwarmJoinClaim, compute_invite_id, compute_join_proof},
    },
};

pub fn verify_swarm_join_claim(rhex: &Rhex) -> Result<(SwarmJoinClaim, [u8; 32])> {
    let rd = RhexData::from_slice(&rhex.data)
        .map_err(|e| anyhow::anyhow!("Invalid join_claim RhexData: {e}"))?;
    let RhexData::Json(jbytes) = rd else {
        bail!("Expected Json RhexData in swarm:join_claim");
    };
    let rec: RtRecordData = serde_json::from_slice(&jbytes)?;
    let RtRecordData::Plain { payload, .. } = rec else {
        bail!("Expected plain RtRecordData in swarm:join_claim");
    };
    let claim: SwarmJoinClaim = serde_json::from_value(payload)?;
    if claim.kind != "swarm:join_claim" {
        bail!("Unexpected join_claim kind");
    }
    let secret_bytes: [u8; 32] = URL_SAFE_NO_PAD
        .decode(claim.invite_secret_b64.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid invite_secret length"))?;
    if hex::encode(compute_invite_id(&secret_bytes)) != claim.invite_id_hex {
        bail!("Invite secret does not match invite_id_hex");
    }
    if hex::encode(compute_join_proof(&secret_bytes, &claim.node_id)) != claim.proof_hex {
        bail!("Invalid join proof");
    }
    Ok((claim, secret_bytes))
}
