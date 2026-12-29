//! Shared, bounded local request diagnostics. Never serialize the protocol envelope or binary blocks.
use chrono::{SecondsFormat, Utc};
use rmcp::model::{CallToolRequestParams, CallToolResponse, ContentBlock};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

pub const MAX_FIELD_CHARS: usize = 4096;
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DETAIL_CHARS: usize = 24 * 1024;
const MAX_ITEMS: usize = 64;
const REDACTED: &str = "[redacted]";

#[derive(Clone)]
pub struct RequestLog {
    inner: Arc<Inner>,
}
struct Inner {
    path: Mutex<Option<PathBuf>>,
    sequence: AtomicU64,
    prefix: String,
    limit: u64,
    sensitive_jobs: Mutex<SensitiveJobs>,
}
#[derive(Default)]
struct SensitiveJobs {
    pids: HashSet<u64>,
    paths: VecDeque<String>,
}
pub struct RequestRecord {
    log: RequestLog,
    id: String,
    tool: String,
    start: Instant,
    sensitive: bool,
    done: bool,
}

impl RequestLog {
    pub fn open(path: PathBuf) -> Self {
        Self::with_path(Some(path), MAX_LOG_BYTES)
    }
    pub fn disabled() -> Self {
        Self::with_path(None, MAX_LOG_BYTES)
    }
    fn with_path(path: Option<PathBuf>, limit: u64) -> Self {
        Self {
            inner: Arc::new(Inner {
                path: Mutex::new(path),
                sequence: AtomicU64::new(1),
                prefix: format!("{}-{}", std::process::id(), Utc::now().timestamp_millis()),
                limit,
                sensitive_jobs: Mutex::new(SensitiveJobs::default()),
            }),
        }
    }
    pub fn begin(&self, request: &CallToolRequestParams) -> RequestRecord {
        let id = format!(
            "{}-{}",
            self.inner.prefix,
            self.inner.sequence.fetch_add(1, Ordering::Relaxed)
        );
        let tool = safe_text(request.name.as_ref(), MAX_FIELD_CHARS);
        // The opaque protocol envelope (_meta, request_state, input_responses) is never logged.
        // FileParams URLs are intentionally not included, even in nested/later metadata.
        let sensitive = request.name == "input_text"
            || request.arguments.as_ref().is_some_and(|args| {
                args.iter()
                    .filter(|(key, _)| !(request.name == "receive_file" && key.as_str() == "file"))
                    .any(|(key, value)| sensitive_key(key) || contains_sensitive(value))
            })
            || self.matches_sensitive_job(request);
        let mut budget = MAX_DETAIL_CHARS;
        let arguments = request.arguments.as_ref().map_or(Value::Null, |args| {
            sanitize_map(
                args,
                &mut budget,
                0,
                sensitive,
                request.name == "receive_file",
            )
        });
        self.write(
            json!({"event":"request_started","request_id":id,"tool":tool,"arguments":arguments}),
        );
        RequestRecord {
            log: self.clone(),
            id,
            tool,
            start: Instant::now(),
            sensitive,
            done: false,
        }
    }
    fn matches_sensitive_job(&self, request: &CallToolRequestParams) -> bool {
        let guard = self
            .inner
            .sensitive_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(args) = request.arguments.as_ref() else {
            return false;
        };
        args.get("pid")
            .and_then(Value::as_u64)
            .is_some_and(|id| guard.pids.contains(&id))
            || args
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|path| {
                    let normalized = path.replace('\\', "/").to_ascii_lowercase();
                    guard.paths.iter().any(|p| p == &normalized)
                })
    }
    fn remember_sensitive_job(&self, value: &Value) {
        let mut guard = self
            .inner
            .sensitive_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(pid) = value.get("pid").and_then(Value::as_u64) {
            // A reused PID stays redacted, which is safer than exposing an unrelated later job.
            if guard.pids.len() < 4096 {
                guard.pids.insert(pid);
            }
        }
        for key in ["stdout_file", "stderr_file"] {
            if let Some(path) = value.get(key).and_then(Value::as_str) {
                if guard.paths.len() >= 8192 {
                    guard.paths.pop_front();
                }
                guard
                    .paths
                    .push_back(path.replace('\\', "/").to_ascii_lowercase());
            }
        }
    }
    fn write(&self, mut record: Value) {
        let mut guard = self.inner.path.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = guard.as_ref() else { return };
        record["timestamp"] = json!(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
        let result = serde_json::to_vec(&record)
            .map_err(io::Error::other)
            .and_then(|mut bytes| {
                bytes.push(b'\n');
                append_record(path, &bytes, self.inner.limit)
            });
        if result.is_err() {
            // A diagnostic failure must not fail a tool or reveal a path/key in stderr.
            eprintln!("Request diagnostic logging failed and has been disabled for this process");
            *guard = None;
        }
    }
}

impl RequestRecord {
    pub fn finish(mut self, result: &Result<CallToolResponse, rmcp::ErrorData>) {
        let (status, detail) = match result {
            Ok(CallToolResponse::Complete(response)) => {
                let mut budget = MAX_DETAIL_CHARS;
                let detail = if let Some(content) = &response.structured_content {
                    if self.sensitive {
                        self.log.remember_sensitive_job(content);
                    }
                    // Structured content already captures the response; don't duplicate JSON
                    // or copy images/resources from content blocks.
                    if self.sensitive {
                        sensitive_result(content, &mut budget)
                    } else {
                        sanitize_value(content, &mut budget, 0, false)
                    }
                } else if self.sensitive {
                    json!(REDACTED)
                } else {
                    let mut blocks = Vec::new();
                    for block in response.content.iter().take(MAX_ITEMS) {
                        let item = match block {
                            ContentBlock::Text(text) => {
                                // Android shell and some legacy tools return textual JSON.
                                // Parse and sanitize object keys when possible.
                                if let Ok(value) = serde_json::from_str::<Value>(&text.text) {
                                    sanitize_value(&value, &mut budget, 0, false)
                                } else {
                                    json!(bounded_text(&text.text, &mut budget))
                                }
                            }
                            ContentBlock::Image(image) => {
                                json!({"type":"image","mime_type":safe_text(&image.mime_type, 128),"encoded_chars":image.data.len()})
                            }
                            ContentBlock::Audio(audio) => {
                                json!({"type":"audio","mime_type":safe_text(&audio.mime_type, 128),"encoded_chars":audio.data.len()})
                            }
                            _ => json!({"type":"resource","data":REDACTED}),
                        };
                        blocks.push(item);
                    }
                    if response.content.len() > MAX_ITEMS {
                        blocks.push(json!("[truncated blocks]"));
                    }
                    json!(blocks)
                };
                (
                    if response.is_error.unwrap_or(false) {
                        "tool_error"
                    } else {
                        "completed"
                    },
                    detail,
                )
            }
            Ok(CallToolResponse::InputRequired(_)) => ("input_required", json!(REDACTED)),
            Ok(CallToolResponse::Task(_)) => ("task_created", json!(REDACTED)),
            Ok(_) => ("other_response", json!(REDACTED)),
            Err(error) => (
                "rpc_error",
                if self.sensitive {
                    json!(REDACTED)
                } else {
                    // Error data can contain echoed request state; keep a bounded message only.
                    json!({"message":safe_text(&error.message, MAX_FIELD_CHARS)})
                },
            ),
        };
        self.finished(status, detail);
    }
    fn finished(&mut self, status: &str, detail: Value) {
        self.done = true;
        self.log.write(json!({
            "event":"request_finished","request_id":self.id,"tool":self.tool,
            "status":status,"duration_ms":self.start.elapsed().as_millis().min(u64::MAX as u128) as u64,
            "result":detail
        }));
    }
}
impl Drop for RequestRecord {
    fn drop(&mut self) {
        if !self.done {
            self.finished("cancelled", Value::Null);
        }
    }
}

fn append_record(path: &Path, bytes: &[u8], limit: u64) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::metadata(path)
        .is_ok_and(|meta| meta.len() > 0 && meta.len().saturating_add(bytes.len() as u64) > limit)
    {
        let old = path.with_extension("old.jsonl");
        match fs::remove_file(&old) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        fs::rename(path, old)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

fn sensitive_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    [
        "apikey",
        "password",
        "passwd",
        "secret",
        "credential",
        "authorization",
        "cookie",
        "token",
        "sessionid",
        "tunnelid",
        "signedurl",
        "privatekey",
        "accesskey",
        "clientsecret",
        "oauth",
        "authheader",
    ]
    .iter()
    .any(|marker| normalized.contains(marker))
        || matches!(
            normalized.as_str(),
            "data"
                | "blob"
                | "database64"
                | "base64"
                | "meta"
                | "requeststate"
                | "inputresponses"
                | "headers"
                | "fileurl"
        )
}
fn sensitive_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    // Conservative: redact a complete string, not just a guessed token substring.
    // Any URL might contain a signed path, even without an obvious query.
    ["http://","https://","file://","sk-","bearer ","basic ","authorization","password","passwd","credential",
     "secret","api_key","api-key","apikey","access_token","refresh_token","token=","token:",
     "private_key","private key","tunnel.key","tunnel-id","session-id","mcp-session","session_auth",
     ".ssh",".env",".pem",".p12",".pfx",".key","id_rsa","id_ed25519","cookie","login data",
     "printenv","env:","get-childitem env:","gci env:","dir env:","$env:","/proc/self/environ","/proc/","certutil -decode",
     "encodedcommand","-enc ","-----begin","akia","x-amz-","x-goog-signature","eyj"]
        .iter().any(|marker| lower.contains(marker))
        || lower.trim() == "env" || lower.trim() == "set"
        // Length-based fallback for unlabeled bearer/API tokens, JWTs, signed path segments
        // and raw base64. Known structured SHA-256 receipts are handled separately. Path segments are
        // inspected independently so ordinary managed-job output paths remain useful.
        || text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '=')))
            .any(|word| word.len() >= 40 && word.bytes().any(|b| b.is_ascii_digit())
                && word.bytes().any(|b| b.is_ascii_alphabetic()))
}
fn contains_sensitive(value: &Value) -> bool {
    match value {
        Value::String(s) => sensitive_text(s),
        Value::Array(a) => a.iter().any(contains_sensitive),
        Value::Object(m) => m.iter().any(|(key, value)| {
            sensitive_key(key)
                || (key == "variables" && value.as_object().is_some_and(|m| !m.is_empty()))
                || contains_sensitive(value)
        }),
        _ => false,
    }
}
pub fn safe_text(value: &str, max: usize) -> String {
    if sensitive_text(value) {
        return REDACTED.to_owned();
    }
    truncate(value, max)
}
fn truncate(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_owned();
    }
    let kept: String = value.chars().take(max).collect();
    format!("{kept} [truncated {} characters]", count - max)
}
fn bounded_text(value: &str, budget: &mut usize) -> String {
    let result = safe_text(value, MAX_FIELD_CHARS.min(*budget));
    *budget = budget.saturating_sub(result.chars().count());
    result
}
fn sanitize_map(
    map: &Map<String, Value>,
    budget: &mut usize,
    depth: usize,
    hide_strings: bool,
    is_receive: bool,
) -> Value {
    if depth >= 8 || *budget == 0 {
        return json!("[truncated detail]");
    }
    let mut out = Map::new();
    for (key, value) in map.iter().take(MAX_ITEMS) {
        if *budget == 0 {
            break;
        }
        let safe_key = bounded_text(key, budget);
        let sanitized = if sensitive_key(key)
            || (is_receive && key == "file")
            || key == "variables"
            || key == "data_base64"
        {
            json!(REDACTED)
        } else if key == "sha256"
            && value
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            // Receipt hashes are diagnostic metadata, not raw file content.
            value.clone()
        } else if key == "status"
            && value.as_str().is_some_and(|s| {
                s.len() < 50 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            })
        {
            value.clone()
        } else {
            sanitize_value(value, budget, depth + 1, hide_strings)
        };
        out.insert(safe_key, sanitized);
    }
    if out.len() < map.len() {
        out.insert("_truncated".to_owned(), json!(true));
    }
    Value::Object(out)
}
fn sanitize_value(value: &Value, budget: &mut usize, depth: usize, hide_strings: bool) -> Value {
    if depth >= 8 || *budget == 0 {
        return json!("[truncated detail]");
    }
    match value {
        Value::String(s) => {
            if hide_strings {
                json!(REDACTED)
            } else {
                json!(bounded_text(s, budget))
            }
        }
        Value::Object(m) => sanitize_map(m, budget, depth, hide_strings, false),
        Value::Array(a) => {
            let mut out = Vec::new();
            for value in a.iter().take(MAX_ITEMS) {
                if *budget == 0 {
                    break;
                }
                // Charge budget for non-string elements too to cap nested scalar arrays.
                *budget = budget.saturating_sub(8);
                out.push(sanitize_value(value, budget, depth + 1, hide_strings));
            }
            if out.len() < a.len() {
                out.push(json!("[truncated items]"));
            }
            json!(out)
        }
        _ => {
            *budget = budget.saturating_sub(8);
            value.clone()
        }
    }
}
fn sensitive_result(value: &Value, budget: &mut usize) -> Value {
    let Some(map) = value.as_object() else {
        return json!(REDACTED);
    };
    let fields: Map<String, Value> = map
        .iter()
        .filter(|(key, _)| {
            matches!(
                key.as_str(),
                "status"
                    | "pid"
                    | "exit_code"
                    | "size"
                    | "sha256"
                    | "actual_start_line"
                    | "actual_end_line"
                    | "eof"
                    | "next_start_line"
            )
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    json!({"metadata":sanitize_map(&fields, budget, 0, true, false),"detail":REDACTED})
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::CallToolResult;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "rmcp-request-test-{}-{}.jsonl",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }
    fn records(path: &Path) -> Vec<Value> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
    fn request(tool: &'static str, arguments: Value) -> CallToolRequestParams {
        CallToolRequestParams::new(tool).with_arguments(arguments.as_object().unwrap().clone())
    }
    fn response(value: Value) -> Result<CallToolResponse, rmcp::ErrorData> {
        let mut result = CallToolResult::success(vec![]);
        result.structured_content = Some(value);
        Ok(CallToolResponse::Complete(result))
    }
    #[test]
    fn logs_correlated_details_outcomes_and_cancellation() {
        let path = path();
        let log = RequestLog::open(path.clone());
        log.begin(&request("launch_process",json!({"process_name":"example","arguments":["--version"],"timeout_ms":1000})))
            .finish(&response(json!({"status":"completed","exit_code":0,"stdout":"hello\nworld","stderr":"test warning","pid":125})));
        log.begin(&request(
            "read_file",
            json!({"path":"test.txt","start_line":1,"end_line":2}),
        ))
        .finish(&Ok(CallToolResponse::Complete(CallToolResult::error(
            vec![ContentBlock::text("not found")],
        ))));
        drop(log.begin(&request("ping", json!({}))));
        let rows = records(&path);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0]["arguments"]["arguments"][0], "--version");
        assert_eq!(rows[1]["result"]["stdout"], "hello\nworld");
        assert_eq!(rows[1]["result"]["stderr"], "test warning");
        assert_eq!(
            safe_text(
                "/data/local/tmp/remote-control-mcp-jobs/session-1798584620316274238-10241/1/stderr.log",
                MAX_FIELD_CHARS
            ),
            "/data/local/tmp/remote-control-mcp-jobs/session-1798584620316274238-10241/1/stderr.log"
        );
        assert_eq!(rows[1]["result"]["exit_code"], 0);
        assert_eq!(rows[1]["status"], "completed");
        assert_eq!(rows[3]["status"], "tool_error");
        assert_eq!(rows[5]["status"], "cancelled");
        for pair in rows.as_chunks::<2>().0 {
            assert_eq!(pair[0]["request_id"], pair[1]["request_id"]);
            assert_eq!(pair[0]["tool"], pair[1]["tool"]);
            assert!(pair[0]["timestamp"].as_str().unwrap().ends_with('Z'));
            assert!(pair[1]["duration_ms"].is_u64());
        }
        assert_ne!(rows[0]["request_id"], rows[2]["request_id"]);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn excludes_credentials_opaque_state_urls_and_binary_payload() {
        let path = path();
        let log = RequestLog::open(path.clone());
        let file_request=request("receive_file",json!({"file":{"download_url":"https://example.com/staged?signature=do-not-retain","token":"short-fictional-credential"},"destination":"note.txt"}))
            .with_request_state("opaque-state-is-private");
        log.begin(&file_request).finish(&response(
            json!({"status":"completed","path":"note.txt","sha256":"a".repeat(64),"size":12}),
        ));
        log.begin(&request("input_text", json!({"text":"typed-private-data"})))
            .finish(&response(json!({"text":"typed-private-data"})));
        log.begin(&request("launch_process",json!({"process_name":"example","arguments":["--password","tiny-private-value"],"environment":{"variables":{"EXAMPLE":"unlabeled-env-value"}}})))
            .finish(&response(json!({"status":"completed","pid":222,"stdout":"unlabeled-result-value","stdout_file":"job/output.log"})));
        log.begin(&request("process_status", json!({"pid":222})))
            .finish(&response(
                json!({"status":"completed","stdout":"unlabeled-result-value"}),
            ));
        log.begin(&request(
            "read_file",
            json!({"path":"job/output.log","start_line":1,"end_line":2}),
        ))
        .finish(&response(
            json!({"status":"completed","text":"unlabeled-result-value"}),
        ));
        log.begin(&request(
            "read_file",
            json!({"path":"tunnel.key","start_line":1,"end_line":1}),
        ))
        .finish(&response(
            json!({"status":"completed","text":"unlabeled-tunnel-value"}),
        ));
        log.begin(&request("ping", json!({})))
            .finish(&Err(rmcp::ErrorData::internal_error(
                "plain error",
                Some(json!({"data":"private-error-data"})),
            )));
        log.begin(&request("screenshot", json!({})))
            .finish(&Ok(CallToolResponse::Complete(CallToolResult::success(
                vec![ContentBlock::image("image-private-payload", "image/png")],
            ))));
        let content = fs::read_to_string(&path).unwrap();
        for private in [
            "do-not-retain",
            "short-fictional-credential",
            "opaque-state-is-private",
            "typed-private-data",
            "tiny-private-value",
            "unlabeled-env-value",
            "unlabeled-result-value",
            "unlabeled-tunnel-value",
            "private-error-data",
            "image-private-payload",
        ] {
            assert!(!content.contains(private), "leaked {private}");
        }
        assert!(content.contains("note.txt"));
        assert!(content.contains(&"a".repeat(64)));
        assert!(content.contains("image/png"));
        assert!(content.contains("plain error"));
        assert!(content.contains("rpc_error"));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn caps_unicode_and_nested_details_and_rotates_complete_lines() {
        let path = path();
        let log = RequestLog::with_path(Some(path.clone()), 40_000);
        let long = "é".repeat(MAX_FIELD_CHARS + 1000);
        log.begin(&request("shell", json!({"command":long,"timeout_ms":500})))
            .finish(&response(json!({"stdout":long})));
        let rows = records(&path);
        assert!(
            rows[0]["arguments"]["command"]
                .as_str()
                .unwrap()
                .contains("[truncated 1000 characters]")
        );
        assert_eq!(
            rows[0]["arguments"]["command"]
                .as_str()
                .unwrap()
                .chars()
                .take(MAX_FIELD_CHARS)
                .collect::<String>(),
            "é".repeat(MAX_FIELD_CHARS)
        );
        for _ in 0..5 {
            log.begin(&request("shell", json!({"command":long})))
                .finish(&response(json!({"stdout":long})));
        }
        let old = path.with_extension("old.jsonl");
        assert!(old.is_file());
        for file in [&path, &old] {
            assert!(fs::metadata(file).unwrap().len() <= 40_000);
            assert!(!records(file).is_empty());
            fs::remove_file(file).unwrap();
        }
        let mut budget = MAX_DETAIL_CHARS;
        let nested = json!({"array":vec![json!({"array":vec![1;100]});100]});
        let limited = sanitize_value(&nested, &mut budget, 0, false);
        assert!(limited.to_string().contains("truncated"));
    }
    #[test]
    fn explicit_environment_values_hide_even_unlabelled_echo() {
        let path = path();
        let log = RequestLog::open(path.clone());
        log.begin(&request(
            "launch_process",
            json!({"process_name":"echo","environment":{"variables":{"EXAMPLE":"unmarked-value"}}}),
        ))
        .finish(&response(
            json!({"status":"completed","stdout":"unmarked-value"}),
        ));
        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains("unmarked-value")
        );
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn write_failure_does_not_fail_operation() {
        let path = path();
        fs::create_dir(&path).unwrap();
        let log = RequestLog::open(path.clone());
        log.begin(&request("ping", json!({})))
            .finish(&response(json!({"status":"completed"})));
        assert!(log.inner.path.lock().unwrap().is_none());
        fs::remove_dir(path).unwrap();
    }
}
