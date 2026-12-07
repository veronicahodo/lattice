use anyhow::{Result, anyhow};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    data::RhexData,
    web::{
        FromWeb, ToWeb, WebField, WebFieldKind, WebFormItem, WebPanel, WebRecordCodec, WebWidget,
        WebWidth,
    },
};

/// Payload representation for `record:video` records.
///
/// `data` is typically a 32-byte base64url BLAKE3 blob hash (from `POST /blob`),
/// or a URL / `/blob/...` path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtRecordVideo {
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_video_mime")]
    pub mime: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub data: String,
}

fn default_video_mime() -> String {
    "video/mp4".to_string()
}

impl RtRecordVideo {
    /// Resolves `self.data` into a source string suitable for `video_player`:
    /// - URLs / `data:` URIs / `/blob/...` paths are returned verbatim.
    /// - 32-byte hashes or blob tickets are returned verbatim so `video_player` prefixes `/blob/`.
    /// - Raw base64/base64url payloads (> 32 bytes) are converted to `data:<mime>;base64,...`.
    pub fn display_src(&self) -> String {
        let trimmed = self.data.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if trimmed.starts_with("data:")
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with('/')
        {
            return trimmed.to_string();
        }
        let mime = if self.mime.trim().is_empty() {
            "video/mp4"
        } else {
            self.mime.trim()
        };
        if let Ok(bytes) = URL_SAFE_NO_PAD
            .decode(trimmed)
            .or_else(|_| STANDARD.decode(trimmed))
        {
            if bytes.len() > 32 && mime.starts_with("video/") {
                return format!("data:{mime};base64,{}", STANDARD.encode(&bytes));
            }
        }
        trimmed.to_string()
    }

    /// Extracts a 32-byte BLAKE3 blob hash if `self.data` encodes one.
    pub fn blob_hash(&self) -> Option<[u8; 32]> {
        let trimmed = self.data.trim();
        let bytes = URL_SAFE_NO_PAD.decode(trimmed).ok()?;
        bytes.try_into().ok()
    }
}

impl ToWeb for RtRecordVideo {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let src = self.display_src();
        let label = if self.title.trim().is_empty() {
            "Video"
        } else {
            self.title.trim()
        };
        let mut entries = vec![
            WebFormItem::Field(
                WebField::new("title", "Title", WebFieldKind::Text, json!(self.title))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new("mime", "MIME Type", WebFieldKind::Text, json!(self.mime))
                    .with_width(WebWidth::Half),
            ),
            WebFormItem::Field(
                WebField::new(
                    "video",
                    label,
                    WebFieldKind::Text,
                    if src.is_empty() { json!("") } else { json!(src) },
                )
                .with_widget(WebWidget::VideoPlayer { blob_prefix: None })
                .with_width(WebWidth::Full)
                .read_only(true),
            ),
        ];
        if !self.caption.trim().is_empty() {
            entries.push(WebFormItem::Field(
                WebField::new("caption", "Caption", WebFieldKind::Text, json!(self.caption))
                    .with_width(WebWidth::Full),
            ));
        }
        vec![WebFormItem::Panel(
            WebPanel::new("Video Record", entries).with_icon("video"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Video Record",
                vec![
                    WebFormItem::Field(
                        WebField::new("title", "Title", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("mime", "MIME Type", WebFieldKind::Text, json!("video/mp4"))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "data",
                            "Video File (streams via /blob) or Blob Hash",
                            WebFieldKind::Binary,
                            json!(""),
                        )
                        .with_widget(WebWidget::FileBase64)
                        .with_width(WebWidth::Full),
                    ),
                    WebFormItem::Field(
                        WebField::new("caption", "Caption", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Full),
                    ),
                ],
            )
            .with_icon("video"),
        )]
    }
}

impl FromWeb for RtRecordVideo {
    fn from_web(val: &Value) -> Result<Self> {
        let data = val
            .get("data")
            .or_else(|| val.get("video"))
            .or_else(|| val.get("url"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if data.is_empty() {
            return Err(anyhow!("Missing video 'data'"));
        }
        Ok(Self {
            title: val
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            mime: val
                .get("mime")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("video/mp4")
                .to_string(),
            size: val.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
            caption: val
                .get("caption")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            data,
        })
    }
}

#[derive(Default)]
pub struct VideoRecordCodec;

impl WebRecordCodec for VideoRecordCodec {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        let item = match rd {
            RhexData::Binary(bytes) => cbor2::from_slice::<RtRecordVideo>(&bytes)?,
            RhexData::Json(bytes) => serde_json::from_slice::<RtRecordVideo>(&bytes)?,
            RhexData::BlobRef { hash, size, mime } => RtRecordVideo {
                title: String::new(),
                mime: if mime.is_empty() {
                    default_video_mime()
                } else {
                    mime
                },
                size,
                caption: String::new(),
                data: URL_SAFE_NO_PAD.encode(hash),
            },
            _ => return Err(anyhow!("Unsupported RhexData variant for record:video")),
        };
        Ok(item.to_web_form())
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = RtRecordVideo::from_web(val)?;
        Ok(RhexData::Binary(cbor2::to_canonical_vec(&item)?))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        RtRecordVideo::empty_web_form()
    }
}
