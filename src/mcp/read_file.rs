#[cfg(test)]
pub(crate) use crate::file_core::read_file::install_blocking_test_hook;
use crate::file_core::read_file::{failure_result, read_file_blocking};
pub(crate) use crate::file_core::read_file::{read_file_summary, validate_read_file_request};
use crate::mcp::*;

impl McpServer {
    pub async fn read_file_impl(
        &self,
        params: rmcp::handler::server::wrapper::Parameters<rmcp::model::JsonObject>,
    ) -> Result<rmcp::model::CallToolResult, rmcp::ErrorData> {
        let req: ReadFileRequest =
            match rmcp::serde_json::from_value(rmcp::serde_json::Value::Object(params.0)) {
                Ok(req) => req,
                Err(error) => {
                    return Ok(argument_error_result(missing_argument_message(
                        &error,
                        &["path", "start_line", "end_line"],
                    )));
                }
            };
        let id = self.start_request(RequestData::ReadFile {
            path: req.path.clone(),
            start_line: req.start_line,
            end_line: req.end_line,
        });
        let path = match validate_read_file_request(&req) {
            Ok(path) => path,
            Err(error) => {
                self.update_request(
                    id,
                    RequestUpdate::Rejected {
                        error: error.clone(),
                    },
                );
                return Ok(argument_error_result(error));
            }
        };

        self.run_request_with_timeout(
            id,
            "read_file",
            RequestTimeoutOutcome::ReadFileMayContinue,
            async {
                let fallback_req = req.clone();
                let fallback_path = path.clone();
                let result = match tokio::task::spawn_blocking(move || {
                    read_file_blocking(req, path)
                })
                .await
                {
                    Ok(result) => result,
                    Err(error) => failure_result(
                        &fallback_req,
                        &fallback_path,
                        ReadFileStatus::ReadFailed,
                        format!("Blocking file-read task failed: {error}"),
                    ),
                };

                let update = RequestUpdate::ReadFileResponded {
                    status: result.status,
                    error: result.error.clone(),
                    actual_start_line: result.actual_start_line,
                    actual_end_line: result.actual_end_line,
                    next_start_line: result.next_start_line,
                    eof: result.eof,
                    text: result.text.clone(),
                };

                let summary = read_file_summary(&result);
                self.finish_structured_request(id, summary, &result, false, update)
            },
        )
        .await
    }
}
