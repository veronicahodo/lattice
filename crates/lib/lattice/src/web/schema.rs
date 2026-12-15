use anyhow::{Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rhex::{
    data::RhexData,
    signature::{format_sigil, parse_sigil_id},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::web::{
    WebField, WebFieldKind, WebFormItem, WebPanel, WebRecordCodec, WebTone, WebWidget, WebWidth,
};

fn default_version() -> u32 {
    1
}

/// Wire encoding of the record payload described by a `SchemaSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SchemaEncoding {
    #[default]
    Cbor,
    Json,
}

/// Optional per-field wire codec for translating between UI strings and binary/sigil types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WireCodec {
    #[default]
    Auto,
    Utf8,
    Sigil,
    Base64Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaField {
    pub name: String,
    pub label: String,
    pub kind: WebFieldKind,
    #[serde(default)]
    pub wire_codec: WireCodec,
    #[serde(default)]
    pub default_value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget: Option<WebWidget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<WebTone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<WebWidth>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub readonly: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaPanel {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<WebTone>,
    #[serde(default)]
    pub fields: Vec<SchemaField>,
}

/// Declarative on-Lattice schema (`schema:set`) that drives both `ToWeb` display
/// and `FromWeb` form encoding/validation without compiled Rust structs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaSpec {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt: Option<String>,
    #[serde(default)]
    pub encoding: SchemaEncoding,
    #[serde(default)]
    pub panels: Vec<SchemaPanel>,
}

impl SchemaSpec {
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        Ok(cbor2::to_canonical_vec(self)?)
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        Ok(cbor2::from_slice(bytes)?)
    }

    pub fn to_rhex_data(&self) -> Result<RhexData> {
        match self.encoding {
            SchemaEncoding::Cbor => Ok(RhexData::Binary(self.to_vec()?)),
            SchemaEncoding::Json => Ok(RhexData::Json(serde_json::to_vec(self)?)),
        }
    }

    pub fn from_rhex_data(raw_rhex_data: &[u8]) -> Result<Self> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        match rd {
            RhexData::Binary(b) => cbor2::from_slice(&b)
                .map_err(|e| anyhow!("Invalid CBOR SchemaSpec: {e}"))
                .or_else(|_| {
                    serde_json::from_slice(&b).map_err(|e| anyhow!("Invalid SchemaSpec: {e}"))
                }),
            RhexData::Json(b) => Ok(serde_json::from_slice(&b)?),
            _ => bail!("Expected Binary or Json RhexData for schema:set"),
        }
    }

    fn build_web_form(&self, values: Option<&Map<String, Value>>) -> Vec<WebFormItem> {
        self.panels
            .iter()
            .map(|p| {
                let items = p
                    .fields
                    .iter()
                    .map(|f| {
                        let raw_val = values
                            .and_then(|m| m.get(&f.name))
                            .map(|v| decode_field_value(f, v))
                            .unwrap_or_else(|| f.default_value.clone());
                        let mut wf = WebField::new(&f.name, &f.label, f.kind.clone(), raw_val);
                        if let Some(w) = &f.widget {
                            wf = wf.with_widget(w.clone());
                        }
                        if let Some(t) = &f.tone {
                            wf = wf.with_tone(t.clone());
                        }
                        if let Some(w) = &f.width {
                            wf = wf.with_width(w.clone());
                        }
                        if f.readonly {
                            wf = wf.read_only(true);
                        }
                        WebFormItem::Field(wf)
                    })
                    .collect();
                let mut panel = WebPanel::new(&p.title, items);
                if let Some(icon) = &p.icon {
                    panel = panel.with_icon(icon);
                }
                if let Some(tone) = &p.tone {
                    panel = panel.with_tone(tone.clone());
                }
                WebFormItem::Panel(panel)
            })
            .collect()
    }
}

fn encode_field_value(f: &SchemaField, val: &Value) -> Result<Value> {
    match f.wire_codec {
        WireCodec::Sigil => {
            let s = val
                .as_str()
                .ok_or_else(|| anyhow!("Field '{}' expects a SigilID string", f.name))?;
            let bytes =
                parse_sigil_id(s).map_err(|e| anyhow!("Invalid SigilID in '{}': {e}", f.name))?;
            Ok(Value::Array(bytes.into_iter().map(|b| json!(b)).collect()))
        }
        WireCodec::Base64Url => {
            let s = val
                .as_str()
                .ok_or_else(|| anyhow!("Field '{}' expects a base64url string", f.name))?;
            let bytes = URL_SAFE_NO_PAD
                .decode(s.trim())
                .map_err(|e| anyhow!("Invalid base64url in '{}': {e}", f.name))?;
            Ok(Value::Array(bytes.into_iter().map(|b| json!(b)).collect()))
        }
        WireCodec::Utf8 | WireCodec::Auto => Ok(val.clone()),
    }
}

fn decode_field_value(f: &SchemaField, val: &Value) -> Value {
    match f.wire_codec {
        WireCodec::Sigil => {
            if let Some(arr) = val.as_array()
                && arr.len() == 10
                && let Some(bytes) = arr
                    .iter()
                    .map(|x| x.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect::<Option<Vec<u8>>>()
                && let Ok(fixed) = <[u8; 10]>::try_from(bytes)
            {
                return json!(format_sigil(&fixed));
            }
            val.clone()
        }
        WireCodec::Base64Url => {
            if let Some(arr) = val.as_array()
                && let Some(bytes) = arr
                    .iter()
                    .map(|x| x.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect::<Option<Vec<u8>>>()
            {
                return json!(URL_SAFE_NO_PAD.encode(&bytes));
            }
            val.clone()
        }
        WireCodec::Utf8 | WireCodec::Auto => val.clone(),
    }
}

/// Runtime `WebRecordCodec` driven entirely by a declarative `SchemaSpec`.
#[derive(Debug, Clone)]
pub struct DynamicSchemaCodec {
    pub spec: SchemaSpec,
}

impl DynamicSchemaCodec {
    pub fn new(spec: SchemaSpec) -> Self {
        Self { spec }
    }
}

impl WebRecordCodec for DynamicSchemaCodec {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        let val: Value = match rd {
            RhexData::Binary(bytes) => cbor2::from_slice(&bytes)
                .or_else(|_| serde_json::from_slice(&bytes))
                .map_err(|e| anyhow!("Failed to decode Binary payload for SchemaSpec: {e}"))?,
            RhexData::Json(bytes) => serde_json::from_slice(&bytes)?,
            RhexData::Mixed { meta, .. } => serde_json::from_slice(&meta)?,
            _ => bail!("Unsupported RhexData variant for SchemaSpec"),
        };
        let map = val
            .as_object()
            .ok_or_else(|| anyhow!("Expected object payload for SchemaSpec"))?;
        Ok(self.spec.build_web_form(Some(map)))
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let obj = val
            .as_object()
            .ok_or_else(|| anyhow!("Expected JSON object input for SchemaSpec"))?;
        let mut out = Map::new();
        for panel in &self.spec.panels {
            for f in &panel.fields {
                if let Some(raw_v) = obj.get(&f.name) {
                    if f.required
                        && (raw_v.is_null()
                            || raw_v.as_str().map(|s| s.trim().is_empty()).unwrap_or(false))
                    {
                        bail!("Missing required field '{}'", f.name);
                    }
                    out.insert(f.name.clone(), encode_field_value(f, raw_v)?);
                } else if f.required {
                    bail!("Missing required field '{}'", f.name);
                } else if !f.default_value.is_null() {
                    out.insert(f.name.clone(), encode_field_value(f, &f.default_value)?);
                }
            }
        }
        let payload = Value::Object(out);
        match self.spec.encoding {
            SchemaEncoding::Cbor => Ok(RhexData::Binary(cbor2::to_canonical_vec(&payload)?)),
            SchemaEncoding::Json => Ok(RhexData::Json(serde_json::to_vec(&payload)?)),
        }
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        self.spec.build_web_form(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_schema_codec_roundtrips_cbor_with_wire_codecs() {
        let spec = SchemaSpec {
            version: 1,
            rt: Some("asset:register".to_string()),
            encoding: SchemaEncoding::Cbor,
            panels: vec![SchemaPanel {
                title: "Asset".to_string(),
                icon: Some("box".to_string()),
                tone: None,
                fields: vec![
                    SchemaField {
                        name: "serial".to_string(),
                        label: "Serial".to_string(),
                        kind: WebFieldKind::Text,
                        wire_codec: WireCodec::Auto,
                        default_value: json!(""),
                        widget: None,
                        tone: None,
                        width: Some(WebWidth::Half),
                        required: true,
                        readonly: false,
                    },
                    SchemaField {
                        name: "digest".to_string(),
                        label: "Digest".to_string(),
                        kind: WebFieldKind::Binary,
                        wire_codec: WireCodec::Base64Url,
                        default_value: json!(""),
                        widget: None,
                        tone: None,
                        width: Some(WebWidth::Half),
                        required: true,
                        readonly: false,
                    },
                ],
            }],
        };

        let codec = DynamicSchemaCodec::new(spec);
        let b64 = URL_SAFE_NO_PAD.encode([7u8; 32]);
        let rhex_data = codec
            .encode_from_web(&json!({
                "serial": "SN-42",
                "digest": b64,
            }))
            .unwrap();
        let raw = rhex_data.to_vec().unwrap();
        let items = codec.decode_to_web(&raw).unwrap();
        let WebFormItem::Panel(p) = &items[0] else {
            panic!("expected panel");
        };
        let WebFormItem::Field(f_serial) = &p.entries[0] else {
            panic!("expected field");
        };
        let WebFormItem::Field(f_digest) = &p.entries[1] else {
            panic!("expected field");
        };
        assert_eq!(f_serial.default_value, json!("SN-42"));
        assert_eq!(f_digest.default_value, json!(b64));
    }
}
