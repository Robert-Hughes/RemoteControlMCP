//! Common line-oriented file request and result contracts.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadFileStatus {
    Completed,
    Truncated,
    NotFound,
    AccessDenied,
    NotAFile,
    ReadFailed,
    LineTooLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WriteFileStatus {
    Completed,
    Created,
    NotFound,
    ParentNotFound,
    ParentNotADirectory,
    AccessDenied,
    NotAFile,
    RangeOutOfBounds,
    ContentMismatch,
    ReadFailed,
    WriteFailed,
    ReplaceFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsertFileStatus {
    Completed,
    NotFound,
    AccessDenied,
    NotAFile,
    RangeOutOfBounds,
    ContentMismatch,
    ReadFailed,
    WriteFailed,
    ReplaceFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertFilePosition {
    Before,
    After,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReadFileRequest {
    /// Absolute path, or a path relative to the host temporary directory. The path is literal.
    pub path: String,
    /// First line to return, using 1-based numbering.
    #[schemars(schema_with = "positive_integer_schema")]
    pub start_line: u64,
    /// Last line to return, inclusive. The requested range may contain at most 500 lines.
    #[schemars(schema_with = "positive_integer_schema")]
    pub end_line: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReadFileResult {
    pub status: ReadFileStatus,
    pub error: Option<String>,
    pub path: String,
    #[schemars(schema_with = "positive_integer_schema")]
    pub requested_start_line: u64,
    #[schemars(schema_with = "positive_integer_schema")]
    pub requested_end_line: u64,
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub actual_start_line: Option<u64>,
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub actual_end_line: Option<u64>,
    /// Selected logical lines in `<line_number>: <content>` form. Number prefixes are not file content.
    pub text: String,
    pub eof: Option<bool>,
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub next_start_line: Option<u64>,
    pub lossy_utf8: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WriteFileRequest {
    /// Absolute path, or a path relative to the host temporary directory. The path is literal.
    pub path: String,
    /// First existing line to replace, using 1-based numbering.
    #[schemars(schema_with = "positive_integer_schema")]
    pub start_line: u64,
    /// Last existing line to replace, inclusive. The selected range may contain at most 500 lines.
    #[schemars(schema_with = "positive_integer_schema")]
    pub end_line: u64,
    /// Exact unnumbered logical content expected in the selected range, with lines joined by LF. The edit is rejected if it differs. Do not include read_file's `<line_number>: ` prefixes.
    pub expected_text: String,
    /// UTF-8 replacement text, limited to 256 KiB when encoded. An empty value deletes the selected range.
    pub text: String,
    /// Whether a missing file may be created. Creation requires range 1-1 and empty expected_text.
    pub create_if_missing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WriteFileResult {
    pub status: WriteFileStatus,
    pub error: Option<String>,
    pub path: String,
    #[schemars(schema_with = "positive_integer_schema")]
    pub requested_start_line: u64,
    #[schemars(schema_with = "positive_integer_schema")]
    pub requested_end_line: u64,
    #[schemars(schema_with = "nullable_nonnegative_integer_schema")]
    pub replaced_line_count: Option<u64>,
    #[schemars(schema_with = "nonnegative_integer_schema")]
    pub inserted_bytes: u64,
    /// First line in the bounded numbered post-edit excerpt; null when unavailable or no lines remain.
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub post_edit_start_line: Option<u64>,
    /// Last line in the bounded numbered post-edit excerpt; null when unavailable or no lines remain.
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub post_edit_end_line: Option<u64>,
    /// One bounded post-edit representation in `<line_number>: <content>` form. Prefixes are not file content.
    pub post_edit_text: String,
    /// Whether the post-edit excerpt omitted a complete line because of its 16 KiB byte limit.
    pub post_edit_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InsertFileRequest {
    /// Absolute path, or a path relative to the host temporary directory. The path is literal.
    pub path: String,
    /// Existing 1-based line used as the insertion anchor.
    #[schemars(schema_with = "positive_integer_schema")]
    pub line: u64,
    /// Exact unnumbered logical content expected on the anchor line. The insertion is rejected if it differs. Do not include read_file's `<line_number>: ` prefix or a line terminator.
    pub expected_anchor_text: String,
    /// Non-empty UTF-8 text to insert, limited to 256 KiB when encoded. Line-number prefixes returned by read_file must not be included.
    #[schemars(schema_with = "nonempty_string_schema")]
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InsertFileResult {
    /// Completed on success; otherwise identifies the runtime failure category.
    pub status: InsertFileStatus,
    /// Filesystem or operating-system detail for a runtime failure; null on success.
    pub error: Option<String>,
    /// Resolved absolute request path.
    pub path: String,
    /// Original validated 1-based insertion anchor.
    #[schemars(schema_with = "positive_integer_schema")]
    pub requested_line: u64,
    /// UTF-8 byte length supplied in text on success; zero on failure. Synthesized separators are excluded.
    #[schemars(schema_with = "nonnegative_integer_schema")]
    pub inserted_bytes: u64,
    /// First line in the bounded numbered post-edit excerpt; null when unavailable or no lines remain.
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub post_edit_start_line: Option<u64>,
    /// Last line in the bounded numbered post-edit excerpt; null when unavailable or no lines remain.
    #[schemars(schema_with = "nullable_positive_integer_schema")]
    pub post_edit_end_line: Option<u64>,
    /// One bounded post-edit representation in `<line_number>: <content>` form. Prefixes are not file content.
    pub post_edit_text: String,
    /// Whether the post-edit excerpt omitted a complete line because of its 16 KiB byte limit.
    pub post_edit_truncated: bool,
}

fn positive_integer_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": "integer", "minimum": 1 })
}

fn nullable_positive_integer_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "anyOf": [
            { "type": "integer", "minimum": 1 },
            { "type": "null" }
        ]
    })
}

fn nonnegative_integer_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": "integer", "minimum": 0 })
}

fn nonempty_string_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": "string", "minLength": 1 })
}

fn nullable_nonnegative_integer_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "anyOf": [
            { "type": "integer", "minimum": 0 },
            { "type": "null" }
        ]
    })
}
