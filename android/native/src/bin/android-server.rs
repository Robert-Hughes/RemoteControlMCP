#[cfg(target_os = "android")]
#[path = "../../../../src/file_transfer.rs"]
mod file_transfer;
#[cfg(target_os = "android")]
#[path = "../../../../src/protocol.rs"]
mod protocol;
#[cfg(target_os = "android")]
mod android {
    use remote_control_android::*;
    use rmcp::{
        ServerHandler,
        handler::server::tool::ToolRouter,
        handler::server::wrapper::Parameters,
        model::{CallToolResult, ContentBlock, ResourceContents, ServerInfo},
        tool, tool_handler, tool_router,
    };
    use schemars::JsonSchema;
    use serde::Deserialize;
    use std::{
        fs, io,
        os::unix::net::{UnixListener, UnixStream},
        path::PathBuf,
        sync::{Arc, Mutex},
        thread,
        time::Duration,
    };

    #[derive(Clone)]
    struct Server {
        tool_router: ToolRouter<Self>,
        connection: Arc<Mutex<Option<UnixStream>>>,
        deadline: u64,
        device_info_path: PathBuf,
        allow_shell: bool,
        request_log: request_log::RequestLog,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Tap {
        x: u32,
        y: u32,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Swipe {
        x1: u32,
        y1: u32,
        x2: u32,
        y2: u32,
        duration_ms: u32,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct KeyInput {
        key: Key,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct ShellInput {
        command: String,
        timeout_ms: u32,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct PackageList {
        #[serde(default)]
        include_system: bool,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct AppLaunch {
        package: String,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct TextInput {
        text: String,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct SharedList {
        path: String,
        limit: u32,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct SharedRead {
        path: String,
        offset: u64,
        max_bytes: u32,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct SharedCreate {
        path: String,
        data_base64: String,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct BinaryRead {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_bytes: Option<u64>,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct ProcessId {
        pid: u32,
    }
    #[tool_router]
    impl Server {
        fn new(
            connection: Arc<Mutex<Option<UnixStream>>>,
            deadline: u64,
            device_info_path: PathBuf,
            allow_shell: bool,
            request_log: request_log::RequestLog,
        ) -> Self {
            Self {
                tool_router: Self::tool_router(),
                connection,
                deadline,
                device_info_path,
                allow_shell,
                request_log,
            }
        }

        fn execute(&self, req: Request) -> CallToolResult {
            if remote_control_android::boot_seconds().is_none_or(|now| now >= self.deadline) {
                return CallToolResult::error(vec![ContentBlock::text("Owner session expired.")]);
            }
            if matches!(
                req,
                Request::Shell { .. }
                    | Request::LaunchProcess { .. }
                    | Request::ProcessStatus { .. }
                    | Request::StopProcess { .. }
            ) && !self.allow_shell
            {
                return CallToolResult::error(vec![ContentBlock::text(
                    "Shell execution is not enabled for this owner session.",
                )]);
            }
            if !req.validate() {
                return CallToolResult::error(vec![ContentBlock::text(
                    "Invalid arguments or duration.",
                )]);
            }
            let mut guard = self.connection.lock().unwrap();
            let Some(socket) = guard.as_mut() else {
                return CallToolResult::error(vec![ContentBlock::text(
                    "Shell helper not attached.",
                )]);
            };
            let result = write_frame(socket, &req).and_then(|_| read_frame::<Response>(socket));
            match result {
                Ok(r) if r.ok => {
                    if matches!(req, Request::Screenshot) {
                        CallToolResult::success(vec![ContentBlock::image(r.text, "image/png")])
                    } else if let Request::ReadBinaryFile { path, .. } = req {
                        use base64::{Engine, prelude::BASE64_STANDARD};
                        use remote_control_android::binary_content::{
                            ReadBinaryFileContentKind, detect_mime, file_resource_uri,
                        };
                        let Ok(bytes) = BASE64_STANDARD.decode(&r.text) else {
                            return CallToolResult::error(vec![ContentBlock::text(
                                "Invalid file response.",
                            )]);
                        };
                        let path = std::path::Path::new(&path);
                        let (mime, kind) = detect_mime(path, &bytes);
                        let content = match kind {
                            ReadBinaryFileContentKind::Image => ContentBlock::image(r.text, mime),
                            ReadBinaryFileContentKind::EmbeddedResource => ContentBlock::resource(
                                ResourceContents::blob(r.text, file_resource_uri(path))
                                    .with_mime_type(mime),
                            ),
                        };
                        CallToolResult::success(vec![
                            ContentBlock::text(format!(
                                "Read {} bytes from {} as {mime}.",
                                bytes.len(),
                                path.display()
                            )),
                            content,
                        ])
                    } else if matches!(
                        req,
                        Request::LaunchProcess { .. }
                            | Request::ProcessStatus { .. }
                            | Request::StopProcess { .. }
                            | Request::ListDirectory { .. }
                            | Request::FileInfo { .. }
                            | Request::ReadFile { .. }
                            | Request::WriteFile { .. }
                            | Request::InsertBeforeLine { .. }
                            | Request::InsertAfterLine { .. }
                    ) {
                        let Ok(value) = serde_json::from_str::<serde_json::Value>(&r.text) else {
                            return CallToolResult::error(vec![ContentBlock::text(
                                "Invalid process response.",
                            )]);
                        };
                        let mut result = CallToolResult::success(vec![ContentBlock::text(r.text)]);
                        result.structured_content = Some(value);
                        result
                    } else {
                        CallToolResult::success(vec![ContentBlock::text(r.text)])
                    }
                }
                Ok(r) => CallToolResult::error(vec![ContentBlock::text(r.text)]),
                Err(_) => {
                    *guard = None;
                    eprintln!("Android shell helper disconnected");
                    CallToolResult::error(vec![ContentBlock::text("Shell helper disconnected.")])
                }
            }
        }

        #[tool(
            description="Download a ChatGPT-provided file into a new shell-accessible staging file. Supply a filename (letters/digits/dot/underscore/hyphen) under /data/local/tmp/remote-control-mcp-uploads; 100 MiB limit, SHA-256 verified, no overwrite.",
            meta=crate::file_transfer::file_params_metadata(),
            annotations(read_only_hint=false,destructive_hint=false,idempotent_hint=false,open_world_hint=true)
        )]
        async fn receive_file(
            &self,
            Parameters(p): Parameters<crate::file_transfer::ReceiveFileInput>,
        ) -> CallToolResult {
            let result = async {
                if remote_control_android::boot_seconds().is_none_or(|now| now >= self.deadline) {
                    return Err("Owner session expired.".into());
                }
                if self.connection.lock().unwrap().is_none() {
                    return Err("Shell helper not attached.".into());
                }
                let name = p
                    .destination
                    .strip_prefix(&format!("{UPLOAD_DIRECTORY}/"))
                    .unwrap_or(&p.destination);
                if !valid_stage_name(name) {
                    return Err("Invalid staging filename.".into());
                }
                let unique = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "Clock unavailable.")?
                    .as_nanos();
                let path = self
                    .device_info_path
                    .parent()
                    .ok_or("Private session directory unavailable.")?
                    .join(format!(".receive-{unique}"));
                let mut pending = crate::file_transfer::PendingFile::create(&path)?;
                let receipt = crate::file_transfer::receive(&p.file, &mut pending).await?;
                if remote_control_android::boot_seconds().is_none_or(|now| now >= self.deadline) {
                    return Err("Owner session expired.".into());
                }
                let mut input =
                    fs::File::open(pending.path()).map_err(|_| "Cannot open downloaded file.")?;
                let request = Request::StageUpload {
                    name: name.to_owned(),
                    size: receipt.size,
                    sha256: receipt.sha256,
                };
                let mut guard = self.connection.lock().unwrap();
                let socket = guard.as_mut().ok_or("Shell helper disconnected.")?;
                let transfer = (|| -> io::Result<Response> {
                    write_frame(socket, &request)?;
                    let copied =
                        io::copy(&mut std::io::Read::take(&mut input, receipt.size), socket)?;
                    if copied != receipt.size {
                        return Err(io::Error::other("Wrong byte count"));
                    }
                    read_frame::<Response>(socket)
                })();
                match transfer {
                    Ok(r) if r.ok => Ok(r.text),
                    Ok(r) => Err(r.text),
                    Err(_) => {
                        *guard = None;
                        Err("Shell helper transfer failed.".into())
                    }
                }
            }
            .await;
            match result {
                Ok(v) => CallToolResult::success(vec![ContentBlock::text(v)]),
                Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
            }
        }
        #[tool(
            description = "List installed Android package names. Defaults to third-party packages; include_system=true includes system packages.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn list_packages(&self, Parameters(p): Parameters<PackageList>) -> CallToolResult {
            self.execute(Request::ListPackages {
                include_system: p.include_system,
            })
        }
        #[tool(
            description = "Launch the main launcher activity for an installed Android package, identified by package name.",
            annotations(
                read_only_hint = false,
                destructive_hint = false,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn launch_app(&self, Parameters(p): Parameters<AppLaunch>) -> CallToolResult {
            self.execute(Request::LaunchApp { package: p.package })
        }
        #[tool(
            description = "Enter literal printable ASCII text into the currently focused input target. Up to 512 characters; the Android reserved %s sequence is excluded.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn input_text(&self, Parameters(p): Parameters<TextInput>) -> CallToolResult {
            self.execute(Request::InputText { text: p.text })
        }
        #[tool(
            description = "List immediate entries in an Android shared-storage directory (/sdcard or /storage/emulated/0), returning up to limit (1-500). Android/data and Android/obb excluded.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn list_shared_files(&self, Parameters(p): Parameters<SharedList>) -> CallToolResult {
            self.execute(Request::ListSharedFiles {
                path: p.path,
                limit: p.limit,
            })
        }
        #[tool(
            description = "Read a regular Android shared-storage file chunk as base64 JSON with size, offset, next_offset and eof. Max 1 MiB per call. Android/data and Android/obb excluded.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn read_shared_file(&self, Parameters(p): Parameters<SharedRead>) -> CallToolResult {
            self.execute(Request::ReadSharedFile {
                path: p.path,
                offset: p.offset,
                max_bytes: p.max_bytes,
            })
        }
        #[tool(
            description = "Read a complete regular Android shared-storage file, previously staged upload, or managed job stdout/stderr log as a native MCP image or embedded binary resource, up to 10 MiB. Android/data and Android/obb excluded.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn read_binary_file(&self, Parameters(p): Parameters<BinaryRead>) -> CallToolResult {
            self.execute(Request::ReadBinaryFile {
                path: p.path,
                max_bytes: p.max_bytes.unwrap_or(MAX_BINARY_FILE_BYTES),
            })
        }
        #[tool(
            description = "List up to 500 immediate entries in a directory, including name, type, size and modification time. Android shared storage only.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::inspect::DirectoryList>(),
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn list_directory(
            &self,
            Parameters(p): Parameters<
                remote_control_android::file_core::inspect::ListDirectoryRequest,
            >,
        ) -> CallToolResult {
            self.execute(Request::ListDirectory { request: p })
        }
        #[tool(
            description = "Get type, size and modification time of a file or directory within supported Android shared storage, staged uploads or managed job logs.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::inspect::FileInfo>(),
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn file_info(
            &self,
            Parameters(p): Parameters<remote_control_android::file_core::inspect::FileInfoRequest>,
        ) -> CallToolResult {
            self.execute(Request::FileInfo { request: p })
        }
        #[tool(
            description = "Read a regular text file as numbered logical lines, with a 1-based inclusive range of at most 500 lines. Supports shared storage, staged files and managed job logs.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::contract::ReadFileResult>(),
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn read_file(
            &self,
            Parameters(p): Parameters<remote_control_android::file_core::contract::ReadFileRequest>,
        ) -> CallToolResult {
            self.execute(Request::ReadFile { request: p })
        }
        #[tool(
            description = "Replace the exact 1-based inclusive line range with new UTF-8 text only if its current unnumbered content equals expected_text. Explicit creation requires range 1-1 and empty expected_text. Android shared storage only.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::contract::WriteFileResult>(),
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn write_file(
            &self,
            Parameters(p): Parameters<
                remote_control_android::file_core::contract::WriteFileRequest,
            >,
        ) -> CallToolResult {
            self.execute(Request::WriteFile { request: p })
        }
        #[tool(
            description = "Insert non-empty UTF-8 text before an existing line only when expected_anchor_text matches the current unnumbered line. Android shared storage only.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::contract::InsertFileResult>(),
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn insert_before_line(
            &self,
            Parameters(p): Parameters<
                remote_control_android::file_core::contract::InsertFileRequest,
            >,
        ) -> CallToolResult {
            self.execute(Request::InsertBeforeLine { request: p })
        }
        #[tool(
            description = "Insert non-empty UTF-8 text after an existing line only when expected_anchor_text matches the current unnumbered line. Android shared storage only.",
            output_schema = rmcp::handler::server::tool::schema_for_output::<remote_control_android::file_core::contract::InsertFileResult>(),
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn insert_after_line(
            &self,
            Parameters(p): Parameters<
                remote_control_android::file_core::contract::InsertFileRequest,
            >,
        ) -> CallToolResult {
            self.execute(Request::InsertAfterLine { request: p })
        }
        #[tool(
            description = "Create a new regular file in an existing Android shared-storage directory from base64 data (up to 8192 decoded bytes). Refuses overwrite; Android/data and Android/obb excluded.",
            annotations(
                read_only_hint = false,
                destructive_hint = false,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn create_shared_file(
            &self,
            Parameters(p): Parameters<SharedCreate>,
        ) -> CallToolResult {
            self.execute(Request::CreateSharedFile {
                path: p.path,
                data_base64: p.data_base64,
            })
        }
        #[tool(
            description = "Launch a process as Android shell UID with literal executable and arguments. Supports detached execution, timeout action, bounded output tails, and durable stdout/stderr paths. Up to 8 concurrent and 32 launched jobs per session; 8 MiB retained output per stream, commands stop with the session.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = true
            )
        )]
        async fn launch_process(
            &self,
            Parameters(p): Parameters<
                remote_control_android::process_contract::LaunchProcessRequest,
            >,
        ) -> CallToolResult {
            self.execute(Request::LaunchProcess { request: p })
        }
        #[tool(
            description = "Check a process launched in this Android session by PID, including current status, exit code when available, stdout/stderr tail and durable log paths.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn process_status(&self, Parameters(p): Parameters<ProcessId>) -> CallToolResult {
            self.execute(Request::ProcessStatus { pid: p.pid })
        }
        #[tool(
            description = "Stop a managed process launched in this Android session by PID and return its status and output paths.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn stop_process(&self, Parameters(p): Parameters<ProcessId>) -> CallToolResult {
            self.execute(Request::StopProcess { pid: p.pid })
        }
        #[tool(
            description = "Execute an Android shell-UID command. Requires an active session and attached shell helper. Timeout 1-30000 ms, bounded stdout and stderr.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = true
            )
        )]
        async fn shell(&self, Parameters(p): Parameters<ShellInput>) -> CallToolResult {
            self.execute(Request::Shell {
                command: p.command,
                timeout_ms: p.timeout_ms,
            })
        }
        #[tool(
            description = "Get instructions for the Android MCP server.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn get_instructions(&self) -> CallToolResult {
            CallToolResult::success(vec![ContentBlock::text(
                "Android MCP tools only operate while the owner has explicitly enabled this session. ping checks the server; helper_status checks that ADB shell helper is attached. device_info reports Android version, active network transport and lock/interactive state using ordinary app APIs. tap, swipe, key, input_text, screenshot, list_packages, launch_app and file tools operate via the authenticated shell helper. Use read_file for 1-based numbered text, write_file for guarded exact-range replacement or explicit new file creation, insert_before_line and insert_after_line for guarded insertion, list_directory and file_info for metadata. Mutations are limited to Android shared storage. read_shared_file remains the chunked compatibility tool. The shell tool runs short commands as shell UID. launch_process instead starts an executable with literal arguments (choose /system/bin/sh explicitly for shell syntax), supports detached jobs whose output files persist, and process_status/stop_process manage jobs within the active session. Both run as shell UID while the session/helper are active. receive_file downloads a supplied ChatGPT file into the dedicated shell staging directory; read_binary_file returns native MCP image/resource output for shared-storage files up to 10 MiB. Commands run with the existing Android shell UID and SELinux restrictions, not root. Session Stop cancels the supervised process group but cannot undo completed changes or guarantee termination of deliberately daemonised children.",
            )])
        }
        #[tool(
            description = "Check the ordinary Android app MCP server.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn ping(&self) -> CallToolResult {
            CallToolResult::success(vec![ContentBlock::text(crate::protocol::PING_RESPONSE)])
        }
        #[tool(
            description = "Check whether the shell-UID helper is authenticated.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn helper_status(&self) -> CallToolResult {
            self.execute(Request::Status)
        }
        #[tool(
            description = "Read Android release version, active network transport (Wi-Fi/cellular/VPN), interactive state and device/keyguard lock state, without network identifiers or personal information.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn device_info(&self) -> CallToolResult {
            if remote_control_android::boot_seconds().is_none_or(|now| now >= self.deadline) {
                return CallToolResult::error(vec![ContentBlock::text("Owner session expired.")]);
            }
            // The Java service monitors this private process pipe and responds via a
            // mode-0600 file in the app's private directory. No helper/network privilege.
            // A unique request identifier prevents stale replies, including after restart.
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            eprintln!("Android device info request {id}");
            let end = std::time::Instant::now() + Duration::from_secs(2);
            while std::time::Instant::now() < end {
                if let Ok(reply) = fs::read_to_string(&self.device_info_path)
                    && let Some(state) = remote_control_android::device_info_reply(&reply, id)
                {
                    return CallToolResult::success(vec![ContentBlock::text(state)]);
                }
                // Calls are serialised by the current-thread runtime, as with the existing
                // synchronous helper protocol, so concurrent requests cannot replace replies.
                thread::sleep(Duration::from_millis(20));
            }
            CallToolResult::error(vec![ContentBlock::text("Fresh device state unavailable.")])
        }
        #[tool(
            description = "Tap a specified screen coordinate.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn tap(&self, Parameters(p): Parameters<Tap>) -> CallToolResult {
            self.execute(Request::Tap { x: p.x, y: p.y })
        }
        #[tool(
            description = "Swipe between screen coordinates, duration 1-3000 milliseconds.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn swipe(&self, Parameters(p): Parameters<Swipe>) -> CallToolResult {
            self.execute(Request::Swipe {
                x1: p.x1,
                y1: p.y1,
                x2: p.x2,
                y2: p.y2,
                duration_ms: p.duration_ms,
            })
        }
        #[tool(
            description = "Send a supported Android navigation or media key.",
            annotations(
                read_only_hint = false,
                destructive_hint = true,
                idempotent_hint = false,
                open_world_hint = false
            )
        )]
        async fn key(&self, Parameters(p): Parameters<KeyInput>) -> CallToolResult {
            self.execute(Request::Key { key: p.key })
        }
        #[tool(
            description = "Capture the current screen; Android secure surfaces remain protected.",
            annotations(
                read_only_hint = true,
                destructive_hint = false,
                idempotent_hint = true,
                open_world_hint = false
            )
        )]
        async fn screenshot(&self) -> CallToolResult {
            self.execute(Request::Screenshot)
        }
    }
    #[tool_handler(router=self.tool_router)]
    impl ServerHandler for Server {
        async fn call_tool(
            &self,
            request: rmcp::model::CallToolRequestParams,
            context: rmcp::service::RequestContext<rmcp::RoleServer>,
        ) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
            let record = self.request_log.begin(&request);
            let name = match request.name.as_ref() {
                "get_instructions" => "get_instructions",
                "ping" => "ping",
                "helper_status" => "helper_status",
                "device_info" => "device_info",
                "tap" => "tap",
                "swipe" => "swipe",
                "key" => "key",
                "screenshot" => "screenshot",
                "launch_process" => "launch_process",
                "process_status" => "process_status",
                "stop_process" => "stop_process",
                "shell" => "shell",
                "list_packages" => "list_packages",
                "launch_app" => "launch_app",
                "input_text" => "input_text",
                "list_shared_files" => "list_shared_files",
                "read_shared_file" => "read_shared_file",
                "list_directory" => "list_directory",
                "file_info" => "file_info",
                "read_file" => "read_file",
                "write_file" => "write_file",
                "insert_before_line" => "insert_before_line",
                "insert_after_line" => "insert_after_line",
                "read_binary_file" => "read_binary_file",
                "create_shared_file" => "create_shared_file",
                "receive_file" => "receive_file",
                _ => "unknown",
            };
            eprintln!("android request: {name}");
            let call = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
            let result = self.tool_router.call(call).await;
            record.finish(&result);
            let failed = match &result {
                Ok(rmcp::model::CallToolResponse::Complete(response)) => {
                    response.is_error.unwrap_or(false)
                }
                _ => true,
            };
            eprintln!(
                "android request result: {name} {}",
                if failed {
                    "rejected or failed"
                } else {
                    "completed"
                }
            );
            result
        }
        fn get_info(&self) -> ServerInfo {
            crate::protocol::server_info(
                "remote-control-mcp-android",
                env!("CARGO_PKG_VERSION"),
                crate::protocol::DeviceIcon::Android,
            )
        }
    }

    pub fn main() -> Result<(), Box<dyn std::error::Error>> {
        let uid = unsafe { libc::getuid() };
        unsafe {
            libc::umask(0o077);
        }
        let parent = unsafe { libc::getppid() };
        if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) } != 0
            || unsafe { libc::getppid() } != parent
            || parent <= 1
        {
            return Err("owner app is not supervising native process".into());
        }
        if uid < 10000 {
            return Err("MCP must run under an ordinary Android app UID".into());
        }
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if args.first().is_some_and(|a| a == "--exec-tunnel") {
            use std::os::unix::process::CommandExt;
            let binary = args.get(1).ok_or("tunnel binary missing")?;
            return Err(std::process::Command::new(binary)
                .args(&args[2..])
                .exec()
                .into());
        }
        let private = PathBuf::from(
            std::env::args_os()
                .nth(1)
                .ok_or("private directory required")?,
        );
        let allow_shell = args.iter().any(|a| a == "--allow-shell");
        let deadline =
            remote_control_android::boot_seconds().ok_or("clock unavailable")? + 24 * 60 * 60;
        let connection = Arc::new(Mutex::new(None));
        let conn = Arc::clone(&connection);
        // Only the same-UID app's Binder bridge can reach this app-private filesystem socket.
        // That bridge authenticates UID 2000 on the actual Binder transaction and consumes
        // one attachment per explicitly started session.
        let helper_path = private.join("helper.sock");
        if helper_path.exists() {
            fs::remove_file(&helper_path)?;
        }
        let listener = UnixListener::bind(&helper_path)?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&helper_path, fs::Permissions::from_mode(0o600))?;
        thread::spawn(move || {
            while let Ok((socket, _)) = listener.accept() {
                use std::os::fd::AsRawFd;
                let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
                let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
                if unsafe {
                    libc::getsockopt(
                        socket.as_raw_fd(),
                        libc::SOL_SOCKET,
                        libc::SO_PEERCRED,
                        (&mut cred as *mut libc::ucred).cast(),
                        &mut length,
                    )
                } != 0
                    || cred.uid != unsafe { libc::getuid() }
                {
                    continue;
                }
                let _ = socket.set_read_timeout(Some(Duration::from_secs(35)));
                let _ = socket.set_write_timeout(Some(Duration::from_secs(8)));
                *conn.lock().unwrap() = Some(socket);
                eprintln!("Android shell helper authenticated");
                break;
            }
        });
        let socket_path = private.join("mcp.sock");
        let device_info_path = private.join("device-info");
        let request_log = request_log::RequestLog::open(
            private
                .parent()
                .ok_or("private files directory missing")?
                .join("request-log.jsonl"),
        );
        if socket_path.exists() {
            fs::remove_file(&socket_path)?;
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        runtime.block_on(async move {
            let listener = tokio::net::UnixListener::bind(&socket_path)?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))?;
            use rmcp::transport::streamable_http_server::{
                StreamableHttpServerConfig, StreamableHttpService,
                session::local::LocalSessionManager,
            };
            let service = StreamableHttpService::<Server, LocalSessionManager>::new(
                move || {
                    Ok(Server::new(
                        Arc::clone(&connection),
                        deadline,
                        device_info_path.clone(),
                        allow_shell,
                        request_log.clone(),
                    ))
                },
                Default::default(),
                StreamableHttpServerConfig::default().with_sse_keep_alive(None),
            );
            let router = axum::Router::new().nest_service("/mcp", service);
            eprintln!("Android MCP private socket listening");
            axum::serve(listener, router).await?;
            Ok::<(), io::Error>(())
        })?;
        Ok(())
    }
}
#[cfg(target_os = "android")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    android::main()
}
#[cfg(not(target_os = "android"))]
fn main() {
    eprintln!("Android-only binary");
}
