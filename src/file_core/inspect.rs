use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListDirectoryRequest {
    pub path: String,
    /// Maximum immediate entries, between 1 and 500.
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileInfoRequest {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FileInfo {
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    pub modified_unix_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DirectoryList {
    pub path: String,
    pub entries: Vec<FileInfo>,
    pub truncated: bool,
}

fn describe(name: String, metadata: fs::Metadata) -> FileInfo {
    let kind = if metadata.file_type().is_symlink() {
        "symlink"
    } else if metadata.is_dir() {
        "directory"
    } else if metadata.is_file() {
        "file"
    } else {
        "other"
    };
    FileInfo {
        name,
        kind: kind.into(),
        size: metadata.is_file().then_some(metadata.len()),
        modified_unix_seconds: metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
    }
}

pub fn file_info(path: &Path) -> io::Result<FileInfo> {
    Ok(describe(
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned(),
        fs::symlink_metadata(path)?,
    ))
}

pub fn list_directory(path: &Path, limit: u32) -> io::Result<DirectoryList> {
    if !(1..=500).contains(&limit) {
        return Err(io::Error::other("limit must be 1-500"));
    }
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in fs::read_dir(path)? {
        if entries.len() >= limit as usize {
            truncated = true;
            break;
        }
        let item = item?;
        entries.push(file_info(&item.path())?);
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(DirectoryList {
        path: path.to_string_lossy().into_owned(),
        entries,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_listing_and_bounds() {
        let path =
            std::env::temp_dir().join(format!("rcmcp-file-info-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("one.txt"), b"abc").unwrap();
        fs::create_dir(path.join("two")).unwrap();
        let list = list_directory(&path, 2).unwrap();
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.entries[0].size, Some(3));
        assert_eq!(list.entries[1].kind, "directory");
        assert!(!list.truncated);
        assert!(list_directory(&path, 1).unwrap().truncated);
        assert!(list_directory(&path, 0).is_err());
        fs::remove_file(path.join("one.txt")).unwrap();
        fs::remove_dir(path.join("two")).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
