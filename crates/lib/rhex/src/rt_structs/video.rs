use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};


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

