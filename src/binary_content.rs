//! Portable binary MIME detection and resource URI formatting.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadBinaryFileContentKind {
    Image,
    EmbeddedResource,
}
fn extension_mime(path: &Path) -> Option<(&'static str, ReadBinaryFileContentKind)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let image = ReadBinaryFileContentKind::Image;
    let resource = ReadBinaryFileContentKind::EmbeddedResource;
    match extension.as_str() {
        "png" => Some(("image/png", image)),
        "jpg" | "jpeg" => Some(("image/jpeg", image)),
        "webp" => Some(("image/webp", image)),
        "gif" => Some(("image/gif", image)),
        "bmp" => Some(("image/bmp", image)),
        "tif" | "tiff" => Some(("image/tiff", image)),
        "avif" => Some(("image/avif", image)),
        "pdf" => Some(("application/pdf", resource)),
        "zip" => Some(("application/zip", resource)),
        "gz" => Some(("application/gzip", resource)),
        "7z" => Some(("application/x-7z-compressed", resource)),
        "mp3" => Some(("audio/mpeg", resource)),
        "wav" => Some(("audio/wav", resource)),
        "mp4" => Some(("video/mp4", resource)),
        _ => None,
    }
}

fn magic_mime(bytes: &[u8]) -> Option<(&'static str, ReadBinaryFileContentKind)> {
    let image = ReadBinaryFileContentKind::Image;
    let resource = ReadBinaryFileContentKind::EmbeddedResource;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", image))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("image/jpeg", image))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", image))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", image))
    } else if bytes.starts_with(b"%PDF-") {
        Some(("application/pdf", resource))
    } else {
        None
    }
}

pub fn detect_mime(path: &Path, bytes: &[u8]) -> (&'static str, ReadBinaryFileContentKind) {
    extension_mime(path)
        .or_else(|| magic_mime(bytes))
        .unwrap_or((
            "application/octet-stream",
            ReadBinaryFileContentKind::EmbeddedResource,
        ))
}

fn percent_encode_uri_path(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            encoded.push(byte as char);
        } else {
            use std::fmt::Write as _;
            write!(&mut encoded, "%{byte:02X}").expect("writing to String cannot fail");
        }
    }
    encoded
}

pub fn file_resource_uri(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let encoded = percent_encode_uri_path(&normalized);
    if cfg!(target_os = "windows") {
        if encoded.starts_with("//") {
            format!("file:{encoded}")
        } else {
            format!("file:///{}", encoded.trim_start_matches('/'))
        }
    } else {
        format!("file://{encoded}")
    }
}
