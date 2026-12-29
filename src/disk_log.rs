//! Desktop lifecycle/tunnel diagnostics. Detailed calls are logged at the shared MCP boundary.
use crate::mcp::{UiEvent, UiEventKind};
use crate::request_log::{MAX_FIELD_CHARS, safe_text};
use chrono::Local;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};

pub struct DiskLog {
    writer: Option<BufWriter<File>>,
}
impl DiskLog {
    pub fn open() -> Self {
        let directory = crate::runtime_environment::application_temp_directory();
        let timestamp = Local::now().format("%Y%m%d-%H%M%S%.3f");
        let path = directory.join(format!(
            "remote-control-mcp-{}-{}.log",
            std::process::id(),
            timestamp
        ));
        let writer = std::fs::create_dir_all(&directory)
            .and_then(|_| OpenOptions::new().create_new(true).write(true).open(path))
            .ok()
            .map(BufWriter::new);
        let mut log = Self { writer };
        log.write("application_started", "Remote Control MCP started");
        log
    }
    pub fn log_ui_event(&mut self, event: &UiEvent) {
        match &event.kind {
            // Request details now have one source of truth at the actual tool-call boundary.
            // Never duplicate unsanitized Debug dumps from the UI transport.
            UiEventKind::RequestStarted { .. } | UiEventKind::RequestUpdated { .. } => {}
            kind => self.write("lifecycle", &format!("{kind:?}")),
        }
    }
    pub fn log_tunnel(&mut self, event: &str, details: impl AsRef<str>) {
        // Raw tunnel error text is not request diagnostics and could contain authentication
        // details. Keep lifecycle status; the UI retains the live diagnostic.
        let details = if event.ends_with("failed") || event.ends_with("disconnected") {
            "[details omitted; see live status]"
        } else {
            details.as_ref()
        };
        self.write(event, details);
    }
    fn write(&mut self, event: &str, details: &str) {
        let Some(writer) = self.writer.as_mut() else {
            return;
        };
        let timestamp = Local::now().to_rfc3339();
        let details = safe_text(details, MAX_FIELD_CHARS)
            .replace('\r', "\\r")
            .replace('\n', "\\n");
        let result = writeln!(writer, "{timestamp} event={event} details={details}")
            .and_then(|_| writer.flush());
        if result.is_err() {
            eprintln!("Lifecycle logging failed and has been disabled");
            self.writer = None;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{RequestId, RequestUpdate};
    use std::time::Duration;
    #[test]
    fn lifecycle_logs_no_raw_request_or_tunnel_error_details() {
        let path =
            std::env::temp_dir().join(format!("rmcp-lifecycle-test-{}.log", std::process::id()));
        let mut log = DiskLog {
            writer: Some(BufWriter::new(File::create(&path).unwrap())),
        };
        log.log_ui_event(&UiEvent {
            elapsed: Duration::ZERO,
            kind: UiEventKind::RequestUpdated {
                id: RequestId(42),
                update: RequestUpdate::InternalFailure {
                    error: "private test content".into(),
                },
            },
        });
        log.log_ui_event(&UiEvent {
            elapsed: Duration::ZERO,
            kind: UiEventKind::HttpConnectionOpened,
        });
        log.log_tunnel("tunnel_process_launched", "log_path=C:\\temp\\tunnel.log");
        log.log_tunnel("tunnel_failed", "unexpected fake credential value");
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(text.contains("HttpConnectionOpened"));
        assert!(text.contains("event=tunnel_process_launched"));
        assert!(text.contains("event=tunnel_failed"));
        assert!(!text.contains("private test content"));
        assert!(!text.contains("unexpected fake credential value"));
    }
}
