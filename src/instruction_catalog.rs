//! Shared instruction composition and startup snapshot loading.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

pub const GENERAL_INSTRUCTIONS: &str = include_str!("../instructions/GENERAL.md");
pub const MACHINE_INSTRUCTIONS_HEADING: &str = "# Machine-specific instructions";
// Preserve desktop's existing unbounded text-file behaviour. Android's app-owned local
// guidance is deliberately small enough for ordinary connector instruction delivery.
#[cfg(any(target_os = "android", test))]
pub const ANDROID_LOCAL_MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug)]
pub enum Platform {
    #[cfg(any(not(target_os = "android"), test))]
    Desktop,
    #[cfg(any(target_os = "android", test))]
    Android,
}
impl Platform {
    fn embedded(self) -> &'static str {
        match self {
            #[cfg(any(not(target_os = "android"), test))]
            Self::Desktop => include_str!("../instructions/DESKTOP.md"),
            #[cfg(any(target_os = "android", test))]
            Self::Android => include_str!("../instructions/ANDROID.md"),
        }
    }
    fn local_max_bytes(self) -> Option<u64> {
        match self {
            #[cfg(any(not(target_os = "android"), test))]
            Self::Desktop => None,
            #[cfg(any(target_os = "android", test))]
            Self::Android => Some(ANDROID_LOCAL_MAX_BYTES),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalInstructionsDiagnostic {
    Loaded { path: PathBuf },
    Warning { path: PathBuf, message: String },
}

pub struct LoadedServerInstructions {
    pub instructions: Arc<str>,
    pub diagnostic: LocalInstructionsDiagnostic,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GetInstructionsResult {
    pub instructions: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetInstructionsRequest {}

pub fn read_local_instructions(path: &Path, max_bytes: Option<u64>) -> io::Result<Option<String>> {
    let result = if let Some(maximum) = max_bytes {
        fs::File::open(path).and_then(|file| {
            let mut bytes = Vec::new();
            file.take(maximum + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > maximum {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "local instruction file is too large",
                ));
            }
            String::from_utf8(bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        })
    } else {
        fs::read_to_string(path)
    };
    match result {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn embedded_instructions(platform: Platform, instructions_dir: &Path) -> String {
    format!(
        "{}\n\n{}",
        GENERAL_INSTRUCTIONS.trim(),
        platform.embedded().trim()
    )
    .replace("${INSTRUCTIONS_DIR}", &instructions_dir.to_string_lossy())
}

pub fn compose_instructions(
    platform: Platform,
    local: Option<&str>,
    instructions_dir: &Path,
) -> Arc<str> {
    let general = embedded_instructions(platform, instructions_dir);
    let Some(local) = local.map(str::trim).filter(|contents| !contents.is_empty()) else {
        return Arc::from(general);
    };
    Arc::from(format!(
        "{general}\n\n---\n\n{MACHINE_INSTRUCTIONS_HEADING}\n\n{local}"
    ))
}

pub fn load_server_instructions_from_path(
    platform: Platform,
    path: &Path,
) -> LoadedServerInstructions {
    let instructions_dir = path.parent().unwrap_or(Path::new("."));
    let warning = |message: String| {
        eprintln!(
            "Warning: failed to load machine-specific MCP instructions from {}: {message}",
            path.display()
        );
        LoadedServerInstructions {
            instructions: compose_instructions(platform, None, instructions_dir),
            diagnostic: LocalInstructionsDiagnostic::Warning {
                path: path.to_path_buf(),
                message,
            },
        }
    };
    match read_local_instructions(path, platform.local_max_bytes()) {
        Ok(Some(contents)) if !contents.trim().is_empty() => {
            eprintln!(
                "Loaded machine-specific MCP instructions from {}",
                path.display()
            );
            LoadedServerInstructions {
                instructions: compose_instructions(platform, Some(&contents), instructions_dir),
                diagnostic: LocalInstructionsDiagnostic::Loaded {
                    path: path.to_path_buf(),
                },
            }
        }
        Ok(Some(_)) => warning("file is empty".to_string()),
        Ok(None) => warning("file not found".to_string()),
        Err(error) => warning(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    fn fixture_path() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "rmcp-instructions-{}-{}.md",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }
    #[test]
    fn common_and_platform_guidance_do_not_conflict() {
        let dir = Path::new("data dir");
        let desktop = compose_instructions(Platform::Desktop, Some("desktop fixture"), dir);
        let android = compose_instructions(Platform::Android, Some("android fixture"), dir);
        for text in [&desktop, &android] {
            assert!(text.contains(GENERAL_INSTRUCTIONS.trim()));
            assert!(text.contains(MACHINE_INSTRUCTIONS_HEADING));
            assert!(!text.contains("${INSTRUCTIONS_DIR}"));
            assert!(text.contains("expected_anchor_text"));
        }
        assert!(desktop.contains("100,000,000 bytes"));
        assert!(desktop.contains("Maximum request timeout"));
        assert!(desktop.contains("data dir"));
        assert!(desktop.contains("desktop fixture"));
        assert!(!desktop.contains("shell UID 2000"));
        assert!(android.contains("10 MiB"));
        assert!(android.contains("shell UID 2000"));
        assert!(android.contains("cmd <service> help"));
        assert!(android.contains("https://developer.android.com/tools/adb"));
        assert!(android.contains("https://developer.android.com/tools/dumpsys"));
        assert!(android.contains("android fixture"));
        assert!(!android.contains("100,000,000 bytes"));
        assert!(!android.contains("Maximum request timeout"));
    }
    #[test]
    fn local_contents_are_snapshotted_and_reloaded_without_recompile() {
        let path = fixture_path();
        let missing = load_server_instructions_from_path(Platform::Android, &path);
        assert!(matches!(
            missing.diagnostic,
            LocalInstructionsDiagnostic::Warning { .. }
        ));
        fs::write(&path, "  first local instruction\n").unwrap();
        let first = load_server_instructions_from_path(Platform::Android, &path);
        assert!(matches!(
            first.diagnostic,
            LocalInstructionsDiagnostic::Loaded { .. }
        ));
        assert!(first.instructions.ends_with("first local instruction"));
        fs::write(&path, "second local instruction").unwrap();
        let second = load_server_instructions_from_path(Platform::Android, &path);
        assert!(second.instructions.ends_with("second local instruction"));
        assert!(first.instructions.ends_with("first local instruction"));
        fs::write(&path, " \n\t").unwrap();
        assert!(matches!(
            load_server_instructions_from_path(Platform::Android, &path).diagnostic,
            LocalInstructionsDiagnostic::Warning { .. }
        ));
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(matches!(
            load_server_instructions_from_path(Platform::Android, &path).diagnostic,
            LocalInstructionsDiagnostic::Warning { .. }
        ));
        fs::write(&path, vec![b'x'; ANDROID_LOCAL_MAX_BYTES as usize + 1]).unwrap();
        let large = load_server_instructions_from_path(Platform::Android, &path);
        assert!(matches!(
            large.diagnostic,
            LocalInstructionsDiagnostic::Warning { .. }
        ));
        assert_eq!(large.instructions, missing.instructions);
        assert!(matches!(
            load_server_instructions_from_path(Platform::Desktop, &path).diagnostic,
            LocalInstructionsDiagnostic::Loaded { .. }
        ));
        fs::remove_file(path).unwrap();
    }
}
