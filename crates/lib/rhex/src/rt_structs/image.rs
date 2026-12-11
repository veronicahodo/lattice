use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};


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

