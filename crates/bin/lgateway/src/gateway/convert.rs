use lattice::web::WebCodecRegistry;
use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::PublicKey;
use rhex::{
    Rhex,
    data::RhexData,
    intent::RhexIntent,
    signature::{RhexSigAlgo, RhexSignature, RhexSignatureType, format_sigil, parse_sigil_id, sigil_bytes_for_pk},
};

use super::types::*;

fn format_sigil_10(bytes10: &[u8]) -> String {
    let crockford = base32::encode(base32::Alphabet::Crockford, bytes10);
    format!(
        "💠{}-{}-{}-{}",
        &crockford[0..4],
        &crockford[4..8],
        &crockford[8..12],
        &crockford[12..16]
    )
}

pub fn decode_32(encoded: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded)?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected 32 bytes for key/hash"))
}

pub fn resolve_target_address(as_key: Option<&str>, default_usher: PublicKey) -> Result<PublicKey> {
    match as_key {
        Some(k) if !k.trim().is_empty() => Ok(PublicKey::from_bytes(&decode_32(k.trim())?)?),
        _ => Ok(default_usher),
    }
}

pub fn web_intent_to_rhex(w: &WebRhexIntent) -> Result<RhexIntent> {
    Ok(RhexIntent {
        prev: if w.prev.is_empty() {
            None
        } else {
            Some(decode_32(&w.prev)?)
        },
        nonce: RhexIntent::gen_nonce(),
        scope: w.scope.clone(),
        author: parse_sigil_id(&w.author)?,
        usher: PublicKey::from_bytes(&decode_32(&w.usher)?)?,
        schema: if w.schema.is_empty() {
            None
        } else {
            Some(w.schema.clone())
        },
        rt: w.rt.clone(),
        data_hash: if w.data_hash.is_empty() {
            None
        } else {
            Some(decode_32(&w.data_hash)?)
        },
    })
}

pub fn rhex_to_web(r: &Rhex, codecs: &WebCodecRegistry) -> WebRhex {
    let curr_bytes = r.curr.unwrap_or_else(|| r.calc_curr());
    WebRhex {
        curr: URL_SAFE_NO_PAD.encode(curr_bytes),
        intent: WebRhexIntent {
            prev: r
                .intent
                .prev
                .map(|p| URL_SAFE_NO_PAD.encode(p))
                .unwrap_or_default(),
            scope: r.intent.scope.clone(),
            author: format_sigil(&r.intent.author),
            usher: URL_SAFE_NO_PAD.encode(r.intent.usher),
            author_sigil: Some(format_sigil(&r.intent.author)),
            usher_sigil: Some(
                r.get_sigs(&RhexSignatureType::Usher)
                    .ok()
                    .and_then(|v| v.first().and_then(|s| s.pk.sigil_id_bytes()))
                    .map(|b| format_sigil_10(&b))
                    .unwrap_or_else(|| format_sigil_10(&sigil_bytes_for_pk(r.intent.usher.as_bytes()))),
            ),
            schema: r.intent.schema.clone().unwrap_or_default(),
            rt: r.intent.rt.clone(),
            data_hash: r
                .intent
                .data_hash
                .map(|h| URL_SAFE_NO_PAD.encode(h))
                .unwrap_or_default(),
        },
        context: r.context.as_ref().map(|c| WebRhexContext {
            at: c.at,
            s: c.s
                .as_ref()
                .map(|sp| (sp.s_ref.clone(), URL_SAFE_NO_PAD.encode(&sp.s_data))),
        }),
        sigs: r.sigs.iter().map(sig_to_web).collect(),
        data: r.data.clone(),
        data_view: decode_web_rhex_data(&r.data),
        display: codecs
            .decode_to_web(&r.intent.rt, &r.data)
            .and_then(|res| res.ok()),
    }
}

pub fn decode_web_rhex_data(raw: &[u8]) -> WebRhexData {
    if raw.is_empty() {
        return WebRhexData::None;
    }
    let rd = cbor2::from_slice::<RhexData>(raw).unwrap();
    match rd {
        RhexData::None => WebRhexData::None,
        RhexData::Json(bytes) => {
            let json = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
            });
            WebRhexData::Json { json }
        }
        RhexData::Binary(bytes) => WebRhexData::Binary {
            base64url: URL_SAFE_NO_PAD.encode(&bytes),
        },
        RhexData::Mixed { meta, binary } => {
            let meta_val = serde_json::from_slice(&meta).unwrap_or_else(|_| {
                serde_json::Value::String(String::from_utf8_lossy(&meta).into_owned())
            });
            WebRhexData::Mixed {
                meta: meta_val,
                base64url: URL_SAFE_NO_PAD.encode(&binary),
            }
        }
        RhexData::Removed(reason) => WebRhexData::Removed { reason },
        RhexData::BlobRef { hash, size, mime } => WebRhexData::BlobRef {
            hash: URL_SAFE_NO_PAD.encode(hash),
            size,
            mime,
        },
    }
}

fn sig_to_web(s: &RhexSignature) -> WebRhexSignature {
    let kind = match s.pk.algo {
        RhexSigAlgo::Ed25519 => "ed25519",
        RhexSigAlgo::Falcon512 => "falcon512",
    };
    let t = match s.t {
        RhexSignatureType::Author => "author",
        RhexSignatureType::Usher => "usher",
        RhexSignatureType::Quorum(_) => "quorum",
        RhexSignatureType::Observer(_) => "observer",
        RhexSignatureType::Other => "other",
    };
    let sigil = if s.pk.key_bytes.len() == 10 {
        Some(format_sigil_10(&s.pk.key_bytes))
    } else if !s.pk.key_bytes.is_empty() {
        Some(format_sigil_10(&sigil_bytes_for_pk(&s.pk.key_bytes)))
    } else {
        None
    };
    WebRhexSignature {
        key: WebAgileKey {
            kind: kind.to_string(),
            key: URL_SAFE_NO_PAD.encode(&s.pk.key_bytes),
            sigil,
        },
        sig: URL_SAFE_NO_PAD.encode(&s.sig),
        t: t.to_string(),
    }
}

// ============================================================================
// Iroh-Blobs Traversal Endpoint (`GET /blob/{ticket}`)
