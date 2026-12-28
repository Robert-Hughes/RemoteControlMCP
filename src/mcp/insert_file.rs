use crate::file_core::insert_file::{failure_result, insert_file_blocking};
pub(crate) use crate::file_core::insert_file::{insert_file_summary, validate_insert_file_request};
use crate::mcp::*;

impl McpServer {
    pub async fn insert_file_impl(
        &self,
        params: rmcp::handler::server::wrapper::Parameters<rmcp::model::JsonObject>,
        position: InsertFilePosition,
        tool_name: &'static str,
    ) -> Result<rmcp::model::CallToolResult, rmcp::ErrorData> {
        let req: InsertFileRequest =
            match rmcp::serde_json::from_value(rmcp::serde_json::Value::Object(params.0)) {
                Ok(req) => req,
                Err(error) => {
                    return Ok(argument_error_result(missing_argument_message(
                        &error,
                        &["path", "line", "expected_anchor_text", "text"],
                    )));
                }
            };
        let id = self.start_request(RequestData::InsertFile {
            path: req.path.clone(),
            line: req.line,
            position,
            insertion_bytes: req.text.len() as u64,
        });
        let path = match validate_insert_file_request(&req) {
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
            tool_name,
            RequestTimeoutOutcome::WriteFileMayContinue,
            async {
                let fallback_req = req.clone();
                let fallback_path = path.clone();
                let result = match tokio::task::spawn_blocking(move || {
                    insert_file_blocking(req, path, position)
                })
                .await
                {
                    Ok(result) => result,
                    Err(error) => failure_result(
                        &fallback_req,
                        &fallback_path,
                        InsertFileStatus::WriteFailed,
                        format!("Blocking file-insertion task failed: {error}"),
                    ),
                };
                let update = RequestUpdate::InsertFileResponded {
                    status: result.status,
                    error: result.error.clone(),
                    inserted_bytes: result.inserted_bytes,
                };
                let summary = insert_file_summary(&result, position);
                self.finish_structured_request(id, summary, &result, false, update)
            },
        )
        .await
    }
}
