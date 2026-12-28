use rmcp::model::MetaObject;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// OpenAI's fileParams schema requires all four properties, but only two required.
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenAIFile {
    pub download_url: String,
    pub file_id: String,
    #[serde(default)]
    #[schemars(with = "String")]
    pub mime_type: Option<String>,
    #[serde(default)]
    #[schemars(with = "String")]
    pub file_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReceiveFileInput {
    pub file: OpenAIFile,
    pub destination: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DownloadReceipt {
    pub size: u64,
    pub sha256: String,
}

pub fn file_params_metadata() -> MetaObject {
    MetaObject(
        serde_json::json!({"openai/fileParams":["file"]})
            .as_object()
            .unwrap()
            .clone(),
    )
}

fn allowed_host(host: &str) -> bool {
    host == "oaiusercontent.com"
        || host.ends_with(".oaiusercontent.com")
        || matches!(
            host,
            "files.openai.com" | "cdn.openai.com" | "api.openai.com"
        )
}

fn validate_url(url: &reqwest::Url) -> Result<String, String> {
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "File URL must use HTTPS with the standard port and no embedded credentials/fragment."
                .into(),
        );
    }
    let host = url.host_str().ok_or("File URL has no host.")?;
    if !allowed_host(host) {
        // Host only, never return a signed URL or query.
        return Err(format!("File download host is not permitted: {host}"));
    }
    Ok(host.to_owned())
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_ipv4(ip),
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return public_ipv4(v4);
            }
            let s = ip.segments();
            (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8)
        }
    }
}

fn validate_file(file: &OpenAIFile) -> Result<reqwest::Url, String> {
    if file.file_id.is_empty()
        || file.file_id.len() > 512
        || file.file_id.chars().any(char::is_control)
        || file.download_url.len() > 16384
    {
        return Err("Invalid file input.".into());
    }
    // Optional display metadata is never used as a path or HTTP header.
    let _ = (&file.mime_type, &file.file_name);
    let url = reqwest::Url::parse(&file.download_url).map_err(|_| "Invalid file download URL.")?;
    validate_url(&url)?;
    Ok(url)
}

/// An exclusive new file removed on failure/cancellation. The signed URL is never
/// included in errors, logs, process arguments, or persisted metadata.
pub struct PendingFile {
    path: PathBuf,
    file: File,
    keep: bool,
}
impl PendingFile {
    pub fn create(path: &Path) -> Result<Self, String> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let file = options
            .open(path)
            .map_err(|e| format!("Could not exclusively create output file: {e}"))?;
        Ok(Self {
            path: path.to_owned(),
            file,
            keep: false,
        })
    }
    #[cfg(any(not(target_os = "android"), test))]
    pub fn commit(mut self) {
        self.keep = true;
    }
    #[cfg(target_os = "android")]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.keep {
            // Windows permits removal with Rust's default share-delete file handle.
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub async fn receive(
    file: &OpenAIFile,
    output: &mut PendingFile,
) -> Result<DownloadReceipt, String> {
    let url = validate_file(file)?;
    tokio::time::timeout(
        Duration::from_secs(90),
        receive_inner(url, &mut output.file),
    )
    .await
    .map_err(|_| "File download timed out.".to_string())?
}

async fn receive_inner(
    mut url: reqwest::Url,
    output: &mut File,
) -> Result<DownloadReceipt, String> {
    for _ in 0..=3 {
        let host = validate_url(&url)?;
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 443))
            .await
            .map_err(|_| "File download DNS lookup failed.")?
            .collect();
        if addrs.is_empty() || addrs.iter().any(|a| !public_ip(a.ip())) {
            return Err("File download resolved to a non-public or unavailable address.".into());
        }
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(85))
            .resolve_to_addrs(&host, &addrs)
            .build()
            .map_err(|_| "HTTPS client initialisation failed.")?;
        let mut response = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| "HTTPS file request failed.")?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("Invalid file redirect.")?;
            url = url
                .join(location)
                .map_err(|_| "Invalid file redirect URL.")?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!(
                "File request returned HTTP {}.",
                response.status().as_u16()
            ));
        }
        if response
            .headers()
            .get(reqwest::header::CONTENT_ENCODING)
            .is_some_and(|v| v.as_bytes() != b"identity")
        {
            return Err("Unexpected HTTP content encoding.".into());
        }
        let expected = response.content_length();
        if expected.is_some_and(|n| n > MAX_UPLOAD_BYTES) {
            return Err("File exceeds 100 MiB limit.".into());
        }
        let mut size = 0u64;
        let mut hash = Sha256::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "File download stream failed.")?
        {
            size = size
                .checked_add(chunk.len() as u64)
                .ok_or("File size overflow.")?;
            if size > MAX_UPLOAD_BYTES {
                return Err("File exceeds 100 MiB limit.".into());
            }
            hash.update(&chunk);
            output
                .write_all(&chunk)
                .map_err(|e| format!("Could not write output: {e}"))?;
        }
        if expected.is_some_and(|n| n != size) {
            return Err("Downloaded byte length does not match HTTP length.".into());
        }
        output
            .flush()
            .map_err(|e| format!("Could not flush output: {e}"))?;
        return Ok(DownloadReceipt {
            size,
            sha256: format!("{:x}", hash.finalize()),
        });
    }
    Err("Too many file redirects.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_schema() {
        let schema = serde_json::to_value(schemars::schema_for!(OpenAIFile)).unwrap();
        let properties = schema["properties"].as_object().unwrap();
        for name in ["download_url", "file_id", "mime_type", "file_name"] {
            assert_eq!(properties[name]["type"], "string");
        }
        assert_eq!(
            schema["required"],
            serde_json::json!(["download_url", "file_id"])
        );
        assert_eq!(
            file_params_metadata().0["openai/fileParams"],
            serde_json::json!(["file"])
        );
    }
    #[test]
    fn url_policy() {
        for url in [
            "https://files.oaiusercontent.com/file?token=x",
            "https://cdn.openai.com/file",
        ] {
            assert!(validate_url(&reqwest::Url::parse(url).unwrap()).is_ok());
        }
        for url in [
            "http://files.oaiusercontent.com/a",
            "https://files.oaiusercontent.com.evil.test/a",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://foo@files.oaiusercontent.com/a",
            "https://files.oaiusercontent.com:8443/a",
        ] {
            assert!(validate_url(&reqwest::Url::parse(url).unwrap()).is_err());
        }
        for ip in [
            "127.0.0.1",
            "192.168.1.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(public_ip("8.8.8.8".parse().unwrap()));
    }
    #[test]
    fn exclusive_cleanup() {
        let path = std::env::temp_dir().join(format!("rcmcp-file-test-{}", std::process::id()));
        let mut pending = PendingFile::create(&path).unwrap();
        pending.file.write_all(b"fixture").unwrap();
        assert!(PendingFile::create(&path).is_err());
        drop(pending);
        assert!(!path.exists());
        let pending = PendingFile::create(&path).unwrap();
        pending.commit();
        assert!(path.exists());
        fs::remove_file(path).unwrap();
    }
}
