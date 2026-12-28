#[cfg(test)]
pub(crate) use crate::file_core::write_file::install_blocking_test_hook;
use crate::file_core::write_file::{failure_result, write_file_blocking};
pub(crate) use crate::file_core::write_file::{validate_write_file_request, write_file_summary};
use crate::mcp::*;

impl McpServer {
    pub async fn write_file_impl(
        &self,
        params: rmcp::handler::server::wrapper::Parameters<rmcp::model::JsonObject>,
    ) -> Result<rmcp::model::CallToolResult, rmcp::ErrorData> {
        let req: WriteFileRequest =
            match rmcp::serde_json::from_value(rmcp::serde_json::Value::Object(params.0)) {
                Ok(req) => req,
                Err(error) => {
                    return Ok(argument_error_result(missing_argument_message(
                        &error,
                        &[
                            "path",
                            "start_line",
                            "end_line",
                            "expected_text",
                            "text",
                            "create_if_missing",
                        ],
                    )));
                }
            };
        let replacement_bytes = req.text.len() as u64;
        let id = self.start_request(RequestData::WriteFile {
            path: req.path.clone(),
            start_line: req.start_line,
            end_line: req.end_line,
            replacement_bytes,
            create_if_missing: req.create_if_missing,
        });
        let path = match validate_write_file_request(&req) {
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
            "write_file",
            RequestTimeoutOutcome::WriteFileMayContinue,
            async {
                let fallback_req = req.clone();
                let fallback_path = path.clone();
                let result =
                    match tokio::task::spawn_blocking(move || write_file_blocking(req, path)).await
                    {
                        Ok(result) => result,
                        Err(error) => failure_result(
                            &fallback_req,
                            &fallback_path,
                            WriteFileStatus::WriteFailed,
                            format!("Blocking file-write task failed: {error}"),
                        ),
                    };

                let update = RequestUpdate::WriteFileResponded {
                    status: result.status,
                    error: result.error.clone(),
                    replaced_line_count: result.replaced_line_count,
                    inserted_bytes: result.inserted_bytes,
                };
                let summary = write_file_summary(&result);
                self.finish_structured_request(id, summary, &result, false, update)
            },
        )
        .await
    }
}
