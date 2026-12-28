# AGENTS.md

Instructions for future coding agents working in this repository.

## Project scope

* This is a lightweight cross-platform Rust GUI application.
* The GUI runs on the main thread using eframe/egui.
* The MCP server runs on a dedicated background thread using a single-threaded Tokio runtime.
* MCP transport uses Streamable HTTP on the fixed loopback endpoint `http://127.0.0.1:61337/mcp`.
* The HTTP listener must remain loopback-only.
* Diagnostics must go to stderr or the GUI event channel.
* Avoid unnecessary dependencies and abstractions.

## Android target

The Android build is isolated under android/ to keep desktop dependencies/deployments unchanged. Read docs/ANDROID.md before making changes. Its MCP HTTP transport is an app-private Unix socket, and its shell helper connects over authenticated local Binder IPC. Keep the shell UID and app UID separated; shell and managed process tools require the explicit, active, unexpired owner session and authenticated helper, and are subject to existing Android permissions. Do not expose an unauthenticated Android listener, add persistent privileged background access, or store real tunnel secrets in the repository.

## Formatting

After changing Rust code, run:

```powershell
cargo fmt
```

Before reporting completion, verify formatting with:

```powershell
cargo fmt --check
```

## Compilation

Run:

```powershell
cargo check
```

## Linting

Run:

```powershell
cargo clippy --all-targets -- -D warnings
```

All warnings in project code must be fixed rather than suppressed unless there is a clear documented reason.

## Tests

To run the automated tests:

```powershell
cargo test
```

MCP protocol integration tests run over an in-memory duplex transport (`tokio::io::duplex`) and do not require Node or the MCP Inspector.

Do not add tests merely to satisfy a process requirement. Add them when the architecture and behaviours to test are clear.

## Full validation sequence

Expected validation sequence:

```powershell
cargo fmt --check
cargo check
cargo test
cargo clippy --all-targets -- -D warnings
cargo build
```

## MCP Inspector

To run an interactive external smoke test:

```powershell
.\target\debug\remote-control-mcp.exe
npx -y @modelcontextprotocol/inspector
```

In the Inspector, select Streamable HTTP and connect to `http://127.0.0.1:61337/mcp`.
