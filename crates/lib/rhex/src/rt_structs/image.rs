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

/// Payload representation for `record:image` records.
///
/// `data` may be a `data:` URI, an HTTP(S)/relative URL, a 32-byte base64url
/// blob hash/ticket, or raw base64/base64url-encoded image bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtRecordImage {
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_mime")]
    pub mime: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub data: String,
}

fn default_mime() -> String {
    "image/png".to_string()
}

impl RtRecordImage {
    /// Resolves `self.data` into a source string suitable for `image_gallery` (`single: true`):
    /// - URLs / `data:` URIs / `/blob/...` paths are returned verbatim.
    /// - Raw base64/base64url image payloads (> 32 bytes) are converted to `data:<mime>;base64,...`.
    /// - 32-byte hashes or blob tickets are returned verbatim so `image_gallery` prefixes `/blob/`.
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
            "image/png"
        } else {
            self.mime.trim()
        };
        if let Ok(bytes) = URL_SAFE_NO_PAD
            .decode(trimmed)
            .or_else(|_| STANDARD.decode(trimmed))
        {
            if bytes.len() > 32 && mime.starts_with("image/") {
                return format!("data:{mime};base64,{}", STANDARD.encode(&bytes));
            }
        }
        trimmed.to_string()
    }
}

impl ToWeb for RtRecordImage {
    fn to_web_form(&self) -> Vec<WebFormItem> {
        let src = self.display_src();
        let label = if self.title.trim().is_empty() {
            "Image"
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
                    "image",
                    label,
                    WebFieldKind::Text,
                    if src.is_empty() {
                        json!([])
                    } else {
                        json!([src])
                    },
                )
                .with_widget(WebWidget::ImageGallery {
                    single: Some(true),
                    blob_prefix: None,
                })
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
            WebPanel::new("Image Record", entries).with_icon("image"),
        )]
    }

    fn empty_web_form() -> Vec<WebFormItem> {
        vec![WebFormItem::Panel(
            WebPanel::new(
                "Image Record",
                vec![
                    WebFormItem::Field(
                        WebField::new("title", "Title", WebFieldKind::Text, json!(""))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new("mime", "MIME Type", WebFieldKind::Text, json!("image/png"))
                            .with_width(WebWidth::Half),
                    ),
                    WebFormItem::Field(
                        WebField::new(
                            "data",
                            "Image File (or URL / Blob Ticket)",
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
            .with_icon("image"),
        )]
    }
}

impl FromWeb for RtRecordImage {
    fn from_web(val: &Value) -> Result<Self> {
        let data = val
            .get("data")
            .or_else(|| val.get("image"))
            .or_else(|| val.get("url"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if data.is_empty() {
            return Err(anyhow!("Missing image 'data'"));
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
                .unwrap_or("image/png")
                .to_string(),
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
pub struct ImageRecordCodec;

impl WebRecordCodec for ImageRecordCodec {
    fn decode_to_web(&self, raw_rhex_data: &[u8]) -> Result<Vec<WebFormItem>> {
        let rd: RhexData = cbor2::from_slice(raw_rhex_data)?;
        let item = match rd {
            RhexData::Binary(bytes) => cbor2::from_slice::<RtRecordImage>(&bytes)?,
            RhexData::Json(bytes) => serde_json::from_slice::<RtRecordImage>(&bytes)?,
            RhexData::BlobRef { hash, mime, .. } => RtRecordImage {
                title: String::new(),
                mime: if mime.is_empty() { default_mime() } else { mime },
                caption: String::new(),
                data: URL_SAFE_NO_PAD.encode(hash),
            },
            _ => return Err(anyhow!("Unsupported RhexData variant for record:image")),
        };
        Ok(item.to_web_form())
    }

    fn encode_from_web(&self, val: &Value) -> Result<RhexData> {
        let item = RtRecordImage::from_web(val)?;
        Ok(RhexData::Binary(cbor2::to_canonical_vec(&item)?))
    }

    fn web_form(&self) -> Vec<WebFormItem> {
        RtRecordImage::empty_web_form()
    }
}
