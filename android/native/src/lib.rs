#[path = "../../../src/binary_content.rs"]
pub mod binary_content;
#[path = "../../../src/file_core/mod.rs"]
pub mod file_core;
#[path = "../../../src/instruction_catalog.rs"]
pub mod instruction_catalog;
#[path = "../../../src/process_contract.rs"]
pub mod process_contract;
#[path = "../../../src/request_log.rs"]
pub mod request_log;

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const MAX_BINARY_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
pub const SHELL_UID: u32 = 2000;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    DeviceInfo,
    Tap {
        x: u32,
        y: u32,
    },
    Swipe {
        x1: u32,
        y1: u32,
        x2: u32,
        y2: u32,
        duration_ms: u32,
    },
    Key {
        key: Key,
    },
    Screenshot,
    ListPackages {
        include_system: bool,
    },
    LaunchApp {
        package: String,
    },
    InputText {
        text: String,
    },
    ListSharedFiles {
        path: String,
        limit: u32,
    },
    ReadSharedFile {
        path: String,
        offset: u64,
        max_bytes: u32,
    },
    ReadBinaryFile {
        path: String,
        max_bytes: u64,
    },
    StageUpload {
        name: String,
        size: u64,
        sha256: String,
    },
    CreateSharedFile {
        path: String,
        data_base64: String,
    },
    Shell {
        command: String,
        timeout_ms: u32,
    },
    LaunchProcess {
        request: process_contract::LaunchProcessRequest,
    },
    ProcessStatus {
        pid: u32,
    },
    StopProcess {
        pid: u32,
    },
    ReadFile {
        request: file_core::contract::ReadFileRequest,
    },
    WriteFile {
        request: file_core::contract::WriteFileRequest,
    },
    InsertBeforeLine {
        request: file_core::contract::InsertFileRequest,
    },
    InsertAfterLine {
        request: file_core::contract::InsertFileRequest,
    },
    ListDirectory {
        request: file_core::inspect::ListDirectoryRequest,
    },
    FileInfo {
        request: file_core::inspect::FileInfoRequest,
    },
    Stop,
}
#[derive(Debug, Copy, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Back,
    Home,
    AppSwitch,
    Enter,
    Escape,
    VolumeUp,
    VolumeDown,
    PlayPause,
    Next,
    Previous,
}
impl Key {
    pub fn code(self) -> &'static str {
        match self {
            Self::Back => "4",
            Self::Home => "3",
            Self::AppSwitch => "187",
            Self::Enter => "66",
            Self::Escape => "111",
            Self::VolumeUp => "24",
            Self::VolumeDown => "25",
            Self::PlayPause => "85",
            Self::Next => "87",
            Self::Previous => "88",
        }
    }
}
impl Request {
    pub fn validate(&self) -> bool {
        let coordinate = |x: u32| x <= 8192;
        match *self {
            Self::Tap { x, y } => coordinate(x) && coordinate(y),
            Self::Swipe {
                x1,
                y1,
                x2,
                y2,
                duration_ms,
            } => [x1, y1, x2, y2].into_iter().all(coordinate) && (1..=3000).contains(&duration_ms),
            Self::Shell {
                ref command,
                timeout_ms,
            } => {
                !command.trim().is_empty()
                    && command.len() <= 8192
                    && !command.contains('\0')
                    && (1..=30_000).contains(&timeout_ms)
            }
            Self::ListDirectory { ref request } => {
                valid_shared_path(&request.path) && (1..=500).contains(&request.limit)
            }
            Self::FileInfo { ref request } => valid_binary_path(&request.path),
            Self::ReadFile { ref request } => {
                valid_binary_path(&request.path)
                    && file_core::read_file::validate_read_file_fields(request).is_ok()
            }
            Self::WriteFile { ref request } => {
                valid_shared_path(&request.path)
                    && file_core::write_file::validate_write_file_fields(request).is_ok()
            }
            Self::InsertBeforeLine { ref request } | Self::InsertAfterLine { ref request } => {
                valid_shared_path(&request.path)
                    && file_core::insert_file::validate_insert_file_fields(request).is_ok()
            }
            Self::LaunchProcess { ref request } => valid_launch_request(request),
            Self::ProcessStatus { pid } | Self::StopProcess { pid } => pid > 0,
            Self::LaunchApp { ref package } => valid_package(package),
            Self::InputText { ref text } => valid_input_text(text),
            Self::ListSharedFiles { ref path, limit } => {
                valid_shared_path(path) && (1..=500).contains(&limit)
            }
            Self::ReadSharedFile {
                ref path,
                max_bytes,
                ..
            } => valid_shared_path(path) && (1..=1_048_576).contains(&max_bytes),
            Self::ReadBinaryFile {
                ref path,
                max_bytes,
            } => valid_binary_path(path) && (1..=MAX_BINARY_FILE_BYTES).contains(&max_bytes),
            Self::StageUpload {
                ref name,
                size,
                ref sha256,
            } => {
                valid_stage_name(name)
                    && size <= 100 * 1024 * 1024
                    && sha256.len() == 64
                    && sha256.bytes().all(|b| b.is_ascii_hexdigit())
            }
            Self::CreateSharedFile {
                ref path,
                ref data_base64,
            } => valid_shared_path(path) && data_base64.len() <= 10924,
            _ => true,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::DeviceInfo => "device_info",
            Self::Tap { .. } => "tap",
            Self::Swipe { .. } => "swipe",
            Self::Key { .. } => "key",
            Self::Screenshot => "screenshot",
            Self::ListPackages { .. } => "list_packages",
            Self::LaunchApp { .. } => "launch_app",
            Self::InputText { .. } => "input_text",
            Self::ListSharedFiles { .. } => "list_shared_files",
            Self::ReadSharedFile { .. } => "read_shared_file",
            Self::CreateSharedFile { .. } => "create_shared_file",
            Self::ReadBinaryFile { .. } => "read_binary_file",
            Self::StageUpload { .. } => "stage_upload",
            Self::Shell { .. } => "shell",
            Self::LaunchProcess { .. } => "launch_process",
            Self::ProcessStatus { .. } => "process_status",
            Self::StopProcess { .. } => "stop_process",
            Self::ReadFile { .. } => "read_file",
            Self::WriteFile { .. } => "write_file",
            Self::InsertBeforeLine { .. } => "insert_before_line",
            Self::InsertAfterLine { .. } => "insert_after_line",
            Self::ListDirectory { .. } => "list_directory",
            Self::FileInfo { .. } => "file_info",
            Self::Stop => "stop",
        }
    }
}
// These parameter checks are shared by MCP and the shell worker.
pub const JOB_DIRECTORY: &str = "/data/local/tmp/remote-control-mcp-jobs";
pub const MAX_JOB_OUTPUT: u64 = 8 * 1024 * 1024;
pub fn valid_binary_path(path: &str) -> bool {
    if valid_shared_path(path) {
        return true;
    }
    if let Some(name) = path.strip_prefix(&format!("{UPLOAD_DIRECTORY}/")) {
        return valid_stage_name(name);
    }
    if let Some(rest) = path.strip_prefix(&format!("{JOB_DIRECTORY}/")) {
        let parts: Vec<_> = rest.split('/').collect();
        return parts.len() == 3
            && parts[0].starts_with("session-")
            && valid_stage_name(parts[0])
            && parts[1].parse::<u32>().is_ok_and(|n| (1..=32).contains(&n))
            && matches!(parts[2], "stdout.log" | "stderr.log");
    }
    false
}
pub fn valid_launch_request(request: &process_contract::LaunchProcessRequest) -> bool {
    let args = request.arguments.as_deref().unwrap_or_default();
    let clean = |s: &str| !s.contains('\0') && s.len() <= 8192;
    serde_json::to_vec(request).is_ok_and(|data| data.len() < 16_000)
        && !request.process_name.is_empty()
        && clean(&request.process_name)
        && request.working_directory.as_deref().is_none_or(clean)
        && args.len() <= 128
        && args.iter().map(String::len).sum::<usize>() <= 32768
        && args.iter().all(|s| clean(s))
        && request.environment.variables.len() <= 64
        && request.environment.variables.iter().all(|(key, val)| {
            !key.is_empty() && !key.contains('=') && clean(key) && val.as_deref().is_none_or(clean)
        })
        && request.timeout_ms.is_none_or(|n| (1..=30_000).contains(&n))
        && request
            .max_output_bytes
            .is_none_or(|n| (1..=65536).contains(&n))
}
pub const UPLOAD_DIRECTORY: &str = "/data/local/tmp/remote-control-mcp-uploads";
pub fn valid_stage_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'.' | b'-' | b'_'))
}
pub fn valid_package(package: &str) -> bool {
    !package.is_empty()
        && package.len() <= 255
        && package.split('.').all(|segment| {
            let mut chars = segment.bytes();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}
pub fn valid_input_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 512
        && text.bytes().all(|c| (32..=126).contains(&c))
        && !text.contains("%s")
}
pub fn valid_shared_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 1024
        || path.chars().any(char::is_control)
        || path.contains('\\')
    {
        return false;
    }
    let path = path.trim_end_matches('/');
    let rest = if path == "/sdcard" || path == "/storage/emulated/0" {
        ""
    } else if let Some(rest) = path.strip_prefix("/sdcard/") {
        rest
    } else if let Some(rest) = path.strip_prefix("/storage/emulated/0/") {
        rest
    } else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let parts: Vec<_> = rest.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return false;
    }
    !(parts.len() >= 2
        && parts[0].eq_ignore_ascii_case("Android")
        && (parts[1].eq_ignore_ascii_case("data") || parts[1].eq_ignore_ascii_case("obb")))
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub ok: bool,
    pub text: String,
}
impl Response {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            ok: true,
            text: text.into(),
        }
    }
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: text.into(),
        }
    }
}

pub fn write_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> io::Result<()> {
    let data = serde_json::to_vec(value).map_err(io::Error::other)?;
    if data.len() > MAX_FRAME {
        return Err(io::Error::other("oversized frame"));
    }
    writer.write_all(&(data.len() as u32).to_be_bytes())?;
    writer.write_all(&data)
}
pub fn read_frame<T: serde::de::DeserializeOwned>(reader: &mut impl Read) -> io::Result<T> {
    let mut len = [0; 4];
    reader.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(io::Error::other("invalid frame length"));
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    serde_json::from_slice(&data).map_err(io::Error::other)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_parameters() {
        for p in ["android", "org.remotecontrolmcp.android", "com.app_123"] {
            assert!(valid_package(p));
        }
        for p in ["", "-p", "org..app", "org.app;id", "org/abc", "123.org"] {
            assert!(!valid_package(p));
        }
        for s in ["hello world", "a;$(id)", "100%", "!#"] {
            assert!(valid_input_text(s));
        }
        for s in ["", "new\nline", "%s", "é"] {
            assert!(!valid_input_text(s));
        }
        for path in [
            "/sdcard",
            "/sdcard/Download/file.txt",
            "/storage/emulated/0/Pictures/x.png",
        ] {
            assert!(valid_shared_path(path));
        }
        for path in [
            "/data/local/tmp",
            "/sdcard/../data",
            "/sdcard/Android/data/a",
            "/sdcard/Android/obb",
            "/storage/emulated/1/file",
            "/sdcard//bad",
            "/sdcard/./a",
        ] {
            assert!(!valid_shared_path(path));
        }
    }
    #[test]
    fn launch_contract_matches_desktop_and_validates_limits() {
        use super::process_contract::*;
        let mut req: LaunchProcessRequest = serde_json::from_str(r#"{"process_name":"/system/bin/sh","arguments":["-c","printf test"],"environment":{"inherit":true,"variables":{}},"detached":true}"#).unwrap();
        assert!(valid_launch_request(&req));
        assert!(
            Request::LaunchProcess {
                request: req.clone()
            }
            .validate()
        );
        req.timeout_ms = Some(30001);
        assert!(!valid_launch_request(&req));
        req.timeout_ms = Some(1);
        req.max_output_bytes = Some(65537);
        assert!(!valid_launch_request(&req));
        req.max_output_bytes = Some(16384);
        req.arguments = Some(vec!["x".repeat(16000)]);
        assert!(!valid_launch_request(&req));
        assert!(!Request::ProcessStatus { pid: 0 }.validate());
        assert!(
            !Request::ReadBinaryFile {
                path: "/sdcard/Android/data/example/x".into(),
                max_bytes: 100
            }
            .validate()
        );
        assert!(
            !Request::ReadBinaryFile {
                path: "/sdcard/Download/x".into(),
                max_bytes: MAX_BINARY_FILE_BYTES + 1
            }
            .validate()
        );
        assert!(
            Request::ReadBinaryFile {
                path: "/sdcard/Download/x".into(),
                max_bytes: 1
            }
            .validate()
        );
    }
    #[test]
    fn line_file_contract_preserves_bounds_and_storage_policy() {
        use file_core::contract::*;
        let mut write = WriteFileRequest {
            path: "/sdcard/Download/synthetic.txt".into(),
            start_line: 1,
            end_line: 1,
            expected_text: "old".into(),
            text: "literal ;$(id)".into(),
            create_if_missing: false,
        };
        assert!(
            Request::WriteFile {
                request: write.clone()
            }
            .validate()
        );
        write.path = "/sdcard/Android/data/forbidden.txt".into();
        assert!(
            !Request::WriteFile {
                request: write.clone()
            }
            .validate()
        );
        write.path = "/sdcard/../data/local/tmp/x".into();
        assert!(
            !Request::WriteFile {
                request: write.clone()
            }
            .validate()
        );
        write.path = "/sdcard/Download/synthetic.txt".into();
        write.text = "x".repeat(256 * 1024 + 1);
        assert!(
            !Request::WriteFile {
                request: write.clone()
            }
            .validate()
        );
        // Even maximum JSON escaping fits the 4 MiB request PFD cap.
        write.text = "\0".repeat(256 * 1024);
        write.expected_text = "\0".repeat(256 * 1024);
        let request = Request::WriteFile { request: write };
        assert!(request.validate());
        let mut frame = Vec::new();
        write_frame(&mut frame, &request).unwrap();
        assert!(frame.len() < 4 * 1024 * 1024);
        let req = read_frame::<Request>(&mut &frame[..]).unwrap();
        assert!(req.validate());
    }
    #[test]
    fn framing() {
        let mut data = vec![];
        write_frame(&mut data, &Request::Tap { x: 10, y: 20 }).unwrap();
        assert!(matches!(
            read_frame::<Request>(&mut &data[..]).unwrap(),
            Request::Tap { x: 10, y: 20 }
        ));
        assert!(read_frame::<Request>(&mut &[0xff, 0xff, 0xff, 0xff][..]).is_err());
    }
    #[test]
    fn bounded() {
        assert!(!Request::Tap { x: 8193, y: 0 }.validate());
        assert!(
            !Request::Swipe {
                x1: 0,
                y1: 0,
                x2: 0,
                y2: 0,
                duration_ms: 3001
            }
            .validate()
        );
        assert!(serde_json::from_str::<Request>(r#"{"operation":"exec","command":"id"}"#).is_err());
        assert!(
            Request::Shell {
                command: "id".into(),
                timeout_ms: 1000
            }
            .validate()
        );
        assert!(
            !Request::Shell {
                command: "id".into(),
                timeout_ms: 30001
            }
            .validate()
        );
        assert!(
            !Request::Shell {
                command: "".into(),
                timeout_ms: 1000
            }
            .validate()
        );
        assert!(
            serde_json::from_str::<Request>(r#"{"operation":"tap","x":1,"y":1,"command":"id"}"#)
                .is_err()
        );
    }
}
#[cfg(target_os = "android")]
pub fn boot_seconds() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) } == 0 {
        u64::try_from(time.tv_sec).ok()
    } else {
        None
    }
}

/// Accept only the response to this specific request; reject old or oversized snapshots.
pub fn device_info_reply(reply: &str, request_id: u128) -> Option<&str> {
    if reply.len() > 1024 {
        return None;
    }
    let (id, state) = reply.split_once('\n')?;
    if id.parse::<u128>().ok()? != request_id || state.trim().is_empty() {
        return None;
    }
    Some(state.trim_end())
}

#[cfg(test)]
mod device_info_tests {
    use super::device_info_reply;
    #[test]
    fn rejects_stale_or_invalid_reply() {
        assert_eq!(
            device_info_reply("42\nAndroid 17\nInteractive: false", 42),
            Some("Android 17\nInteractive: false")
        );
        assert_eq!(device_info_reply("41\nAndroid 17", 42), None);
        assert_eq!(device_info_reply("not-a-request\nAndroid 17", 42), None);
        assert_eq!(device_info_reply("42\n", 42), None);
        assert_eq!(
            device_info_reply(&format!("42\n{}", "x".repeat(1024)), 42),
            None
        );
    }
}
