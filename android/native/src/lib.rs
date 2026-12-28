use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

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
    Shell {
        command: String,
        timeout_ms: u32,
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
            Self::Shell { .. } => "shell",
            Self::Stop => "stop",
        }
    }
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
