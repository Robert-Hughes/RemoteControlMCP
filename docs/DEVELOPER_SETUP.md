# OpenAI Secure MCP Tunnel Developer Setup

This guide documents the complete developer setup used to connect this local Streamable HTTP Model Context Protocol (MCP) server to ChatGPT through an OpenAI Secure MCP Tunnel. It covers **Windows (PowerShell)**, **macOS (bash/zsh)**, and **Linux (bash/zsh)**, and targets the **release executable**. The examples use `remote-control-mcp` for the application binary; on Windows the built executable is `remote-control-mcp.exe`.

The existing installations use distinct registrations and connector display names **Remote Control MCP - Manta** and **Remote Control MCP - Razr**. This guide is the desktop procedure; [Android setup](ANDROID.md) uses an app-private Unix endpoint, dedicated credential and Binder shell helper. Do not recreate an existing tunnel or reuse its key on another device. Refresh the relevant existing app tool discovery after adding tools; an already-open conversation may retain old schemas. Rob's own ChatGPT connector settings use Always allow for all Manta and Razr tools (Razr changed 29 December 2026); this is his chosen platform permission configuration, not a necessary setup step for other users. It does not start an Android session or change Android app/battery permissions.

## 1. Overview and Scope

This setup allows a ChatGPT client to securely invoke the local `remote-control-mcp` application using an outbound-only polling connection. 

* **Private and Local:** The MCP server remains entirely private within the local network.
* **No Public URLs or Inbound Ports:** No inbound firewall ports or public URLs are opened or exposed.
* **Outbound Polling:** The `tunnel-client` daemon establishes an outbound HTTPS connection to the OpenAI-hosted Secure MCP Tunnel control plane and polls for command dispatches.
* **Independent Application Lifecycle:** `remote-control-mcp` runs independently and listens only on `127.0.0.1:61337`; it does not need to be restarted when the tunnel client starts or stops.
* **Loopback HTTP:** `tunnel-client` connects to `http://127.0.0.1:61337/mcp` over Streamable HTTP. This TCP listener is not reachable from other machines.
* **Continuous Operation:** The tunnel client must remain running continuously for ChatGPT application discovery and for executing all incoming MCP tool calls.

### Platform conventions

The application and the `tunnel-client` daemon both store configuration in the platform user-config directory. The table below lists the equivalent locations on each supported platform.

| Convention | Windows | macOS | Linux |
|---|---|---|---|
| Shell | PowerShell | bash / zsh | bash / zsh |
| Tunnel client binary | `tunnel-client.exe` | `tunnel-client` | `tunnel-client` |
| User config directory | `%APPDATA%` | `~/.config` | `${XDG_CONFIG_HOME:-$HOME/.config}` |
| Launcher path file | `%APPDATA%\RemoteControlMCP\tunnel-client-path.txt` | `~/.config/RemoteControlMCP/tunnel-client-path.txt` | `~/.config/RemoteControlMCP/tunnel-client-path.txt` |
| Automatic-start setting | `%APPDATA%\RemoteControlMCP\start-tunnel-automatically.txt` | `~/.config/RemoteControlMCP/start-tunnel-automatically.txt` | `~/.config/RemoteControlMCP/start-tunnel-automatically.txt` |
| Maximum request timeout | `%APPDATA%\RemoteControlMCP\maximum-request-timeout.txt` | `~/.config/RemoteControlMCP/maximum-request-timeout.txt` | `~/.config/RemoteControlMCP/maximum-request-timeout.txt` |
| Application working directory | `%TEMP%\RemoteControlMCP` | `$TMPDIR/RemoteControlMCP` (normally beneath `/var/folders`) | `/tmp/RemoteControlMCP` |
| Runtime key file | `%APPDATA%\tunnel-client\remote-control-mcp.key` | `~/.config/tunnel-client/remote-control-mcp.key` | `~/.config/tunnel-client/remote-control-mcp.key` |
| Tunnel profile | `%APPDATA%\tunnel-client\remote-control-mcp.yaml` | `~/.config/tunnel-client/remote-control-mcp.yaml` | `~/.config/tunnel-client/remote-control-mcp.yaml` |
| Tunnel logs | `%TEMP%\RemoteControlMCP` | `$TMPDIR/RemoteControlMCP` (normally beneath `/var/folders`) | `/tmp/RemoteControlMCP` |

These are the same user-config locations the `tunnel-client` daemon uses for its own profiles, so the runtime key file is shared between the manual CLI flow and the GUI launch button. The tunnel client resolves its profile directory as `$XDG_CONFIG_HOME/tunnel-client` when that variable is set, otherwise `~/.config/tunnel-client`, and only falls back to the operating system's user-config directory (such as `%APPDATA%` on Windows) when `HOME` is unset. On macOS `HOME` is always set, so `~/.config` applies there too.

### Architecture

```text
       ┌───────────┐
       │  ChatGPT  │
       └─────┬─────┘
             │
             ▼
 ┌───────────────────────┐
 │     OpenAI-hosted     │
 │   Secure MCP Tunnel   │
 └───────────┬───────────┘
             ▲
             │ outbound HTTPS polling
             │ (port 443)
 ┌───────────┴───────────┐
 │      tunnel-client     │  (Local Host)
 └───────────┬───────────┘
             │
             │ Streamable HTTP over loopback TCP
             ▼ (127.0.0.1:61337/mcp)
 ┌───────────────────────┐
 │    remote-control-mcp  │  (Local Rust GUI App)
 └───────────────────────┘
```

---

## 2. Prerequisites

Before starting, ensure you have:

* **Operating System:** Windows with PowerShell, or macOS/Linux with a bash or zsh shell.
* **Rust Toolchain:** Cargo and `rustc` installed and available in your environment path.
* **Local Repository:** A local clone of the `RemoteControlMCP` repository.
* **OpenAI Platform Organisation:** Access to an OpenAI Platform developer organisation.
* **ChatGPT Workspace:** A Pro, Plus, Business, Enterprise, or Education account eligible for Developer mode on the web.
* **Required Tunnel Permissions:**
  * **Tunnels Read + Manage:** Needed to create, edit, or delete a tunnel endpoint in the Platform settings.
  * **Tunnels Read + Use:** Needed to run the `tunnel-client` daemon locally and select the tunnel when creating the ChatGPT application.
  * *Note: Platform tunnel permissions are managed via Organisation RBAC roles. They are separate from ChatGPT Developer mode settings.*
* **Workspace Association:** The tunnel must be associated with both the owning Platform organisation and the target ChatGPT workspace.
* **Tunnel Client CLI:** The `tunnel-client` binary (named `tunnel-client.exe` on Windows) downloaded from the [Platform Tunnels console](https://platform.openai.com/settings/organization/tunnels) or an official release. See [Downloading the tunnel client](#downloading-the-tunnel-client) below.

### Downloading the tunnel client

The tunnel client CLI is distributed by OpenAI from two places:

* The [Platform Tunnels console](https://platform.openai.com/settings/organization/tunnels): use the download link there, which always points at the currently supported release.
* The [latest public release on GitHub](https://github.com/openai/tunnel-client/releases/latest): releases are tagged with plain semantic versions and ship archives for Linux (amd64/arm64), macOS (amd64/arm64), and Windows (amd64/arm64). On macOS the client is also published in the official `openai/tools` Homebrew tap.

The [official Secure MCP Tunnels guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels) is the canonical reference for the whole flow.

Install the client on the same machine that runs the local MCP application.

**macOS (recommended — Homebrew):**

```bash
brew install openai/tools/tunnel-client
TunnelClient="$(command -v tunnel-client)"
test -x "$TunnelClient"
tunnel-client --version
tunnel-client help quickstart
```

Homebrew installs the command at `/opt/homebrew/bin/tunnel-client` on Apple silicon and `/usr/local/bin/tunnel-client` on Intel Macs. Using `command -v` keeps the rest of this guide correct for either architecture. Upgrade it later with:

```bash
brew upgrade openai/tools/tunnel-client
```

If Homebrew is not installed, install it from [brew.sh](https://brew.sh), or use the macOS archive from the latest public release. For a manually downloaded macOS binary, make it executable with `chmod +x /path/to/tunnel-client`.

**Windows:** the executable is `tunnel-client.exe`.

**Linux:** extract the archive for the machine architecture, then make the executable runnable:

```bash
chmod +x /path/to/tunnel-client
```

On Windows and Linux, confirm the downloaded binary works: `tunnel-client --version` prints the release version, and `tunnel-client help quickstart` is the official first-run command. Keep the absolute path to the binary handy, because section 6 records it for the GUI launch button.

> [!NOTE]
> If macOS shows a security prompt for a freshly downloaded binary, right-click it in Finder, select **Open**, and confirm once; subsequent launches run normally.

---

## 3. Build and Validate the Local MCP Server

First, compile and validate the Rust GUI application locally:

**Windows (PowerShell):**

```powershell
cd C:\path\to\RemoteControlMCP
cargo fmt --check
cargo check
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
Test-Path .\target\release\remote-control-mcp.exe
```

The final command must return `True`.

**macOS / Linux (bash or zsh):**

```bash
cd /path/to/RemoteControlMCP
cargo fmt --check
cargo check
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
test -x ./target/release/remote-control-mcp
```

`test -x` succeeds only if the executable exists and is executable.

> [!IMPORTANT]
> Start the application directly before using `doctor`, the tunnel client, or MCP Inspector:
>
> **Windows:**
> ```powershell
> .\target\release\remote-control-mcp.exe
> ```
>
> **macOS / Linux:**
> ```bash
> ./target/release/remote-control-mcp
> ```
>
> The GUI reports that it is waiting for an MCP client and offers to launch the configured tunnel client after the remaining setup steps are complete.

---

## 4. Create the OpenAI Tunnel

To set up the tunnel in the OpenAI control plane:

1. Open [Platform Tunnel Settings](https://platform.openai.com/settings/organization/tunnels).
2. Select **Create Tunnel**.
3. Provide a recognisable development name, such as:
   ```text
   Remote Control MCP - Development
   ```
4. Associate the tunnel with the correct Platform organisation and the target ChatGPT workspace.
5. Copy the generated `tunnel_id`. This ID is structured like `tunnel_<your-tunnel-id>` (e.g. `tunnel_abc123...`).

> [!WARNING]
> If a tunnel is only associated with the Platform organisation and not linked to your ChatGPT workspace, it will not appear in the ChatGPT app configuration settings.

---

## 5. Create the Runtime API Key

> [!IMPORTANT]
> The runtime API key is not displayed with the tunnel ID on the tunnel configuration page. It must be created separately.

1. Navigate to the [Platform API Keys Settings](https://platform.openai.com/settings/organization/api-keys).
2. Create a new API key.
3. Restrict its scope to the minimum permissions required to run and use tunnels: choose **Restricted** and select **Tunnels Read + Use**.
4. Copy the API key and store it securely (e.g. in a credential manager). Do not use an Admin API key for general tunnel runtime execution.

> [!CAUTION]
> **Security Requirement:** Runtime API keys are secrets.
> * They must never be committed to source control or pasted into documentation, screenshots, issue reports, or shared logs.
> * If a key is ever exposed in terminal transcripts or shell histories, revoke and replace it immediately.
> * The key is stored in a separate access-controlled file, not in the generated profile, application configuration, command line, or repository.
> * The setup below restricts the key file to the current user account (Windows ACL, or Unix mode 0600).

---

## 6. Configure the Shell Session Securely

Define path and identifier variables to make your commands portable. Use an absolute path to the downloaded tunnel client.

### Windows (PowerShell)

```powershell
$TunnelClient = (Resolve-Path -LiteralPath "C:\path\to\tunnel-client.exe").Path
$TunnelId = "tunnel_<your-tunnel-id>"
$McpEndpoint = "http://127.0.0.1:61337/mcp"
```

Record the tunnel-client executable path for the GUI launch button:

```powershell
$LauncherConfigDirectory = Join-Path $env:APPDATA "RemoteControlMCP"
$TunnelClientPathFile = Join-Path $LauncherConfigDirectory "tunnel-client-path.txt"
New-Item -ItemType Directory -Path $LauncherConfigDirectory -Force | Out-Null
[System.IO.File]::WriteAllText(
    $TunnelClientPathFile,
    $TunnelClient,
    [System.Text.UTF8Encoding]::new($false)
)
```

Next, prompt for the runtime API key, write it without a trailing newline or UTF-8 BOM, and restrict the file to the current Windows account:

```powershell
$KeyDirectory = Join-Path $env:APPDATA "tunnel-client"
$KeyFile = Join-Path $KeyDirectory "remote-control-mcp.key"
New-Item -ItemType Directory -Path $KeyDirectory -Force | Out-Null

$secureRuntimeKey = Read-Host "OpenAI tunnel runtime API key" -AsSecureString
$runtimeKey = [System.Net.NetworkCredential]::new("", $secureRuntimeKey).Password
try {
    [System.IO.File]::WriteAllText(
        $KeyFile,
        $runtimeKey,
        [System.Text.UTF8Encoding]::new($false)
    )
} finally {
    Remove-Variable runtimeKey -ErrorAction SilentlyContinue
    Remove-Variable secureRuntimeKey -ErrorAction SilentlyContinue
}

$keyAcl = Get-Acl -LiteralPath $KeyFile
$keyAcl.SetAccessRuleProtection($true, $false)
foreach ($accessRule in @($keyAcl.Access)) {
    [void]$keyAcl.RemoveAccessRuleSpecific($accessRule)
}
$currentUserSid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
$keyRule = [System.Security.AccessControl.FileSystemAccessRule]::new(
    $currentUserSid,
    [System.Security.AccessControl.FileSystemRights]::FullControl,
    [System.Security.AccessControl.AccessControlType]::Allow
)
[void]$keyAcl.AddAccessRule($keyRule)
Set-Acl -LiteralPath $KeyFile -AclObject $keyAcl

$KeyReference = "file:$KeyFile"
```

### Rotating an existing Windows runtime key without a staged secret

The existing per-user tunnel runtime key can be replaced using the masked prompt in
`scripts/Rotate-MantaRuntimeKey.ps1`. It changes only the final
`remote-control-mcp.key` file, preserving its permissions, and does not change the
tunnel profile/ID or start/stop any process. Its prior credential is held only in
that interactive process's memory for rollback; no additional secret file is
created. Do not close the prompt before verifying the new tunnel.

1. Verify an independent device-control path is available in case the desktop tunnel
   restarts unsuccessfully. Run the known local rotation script interactively.
2. Paste the separately created restricted runtime key at the masked prompt.
3. After the new credential is written, leave the prompt waiting for KEEP or RESTORE.
4. Stop and restart only the existing desktop tunnel with the application GUI.
   Verify a real remote MCP ping through the same connector and tunnel ID.
5. If the replacement works, enter KEEP. Otherwise enter RESTORE, then restart
   the old tunnel and verify the connector again. Do not revoke the original key
   until the new credential has been independently verified.

On a machine whose PowerShell execution policy blocks local scripts, use an
explicit, owner-approved process-scoped execution policy exemption for this
known script only. Do not change the user's or computer's saved execution policy.

### macOS (bash or zsh)

Resolve the Homebrew-installed executable and define the tunnel settings:

```bash
TunnelClient="$(command -v tunnel-client)"
TunnelId="tunnel_<your-tunnel-id>"
McpEndpoint="http://127.0.0.1:61337/mcp"
test -x "$TunnelClient"
```

Record that absolute Homebrew path for the GUI launch button:

```bash
LauncherConfigDirectory="$HOME/.config/RemoteControlMCP"
TunnelClientPathFile="$LauncherConfigDirectory/tunnel-client-path.txt"
mkdir -p "$LauncherConfigDirectory"
printf '%s' "$TunnelClient" > "$TunnelClientPathFile"
```

On Apple silicon, the resulting file normally contains `/opt/homebrew/bin/tunnel-client`. On Intel Macs, it normally contains `/usr/local/bin/tunnel-client`.

### Linux (bash or zsh)

```bash
TunnelClient="/absolute/path/to/tunnel-client"
TunnelId="tunnel_<your-tunnel-id>"
McpEndpoint="http://127.0.0.1:61337/mcp"
```

Record the tunnel-client executable path for the GUI launch button:

```bash
LauncherConfigDirectory="${XDG_CONFIG_HOME:-$HOME/.config}/RemoteControlMCP"
TunnelClientPathFile="$LauncherConfigDirectory/tunnel-client-path.txt"
mkdir -p "$LauncherConfigDirectory"
printf '%s' "$TunnelClient" > "$TunnelClientPathFile"
```

### macOS and Linux runtime key file

Next, prompt for the runtime API key, write it without a trailing newline, and restrict the file to the current user account:

```bash
KeyDirectory="${XDG_CONFIG_HOME:-$HOME/.config}/tunnel-client"
KeyFile="$KeyDirectory/remote-control-mcp.key"
mkdir -p "$KeyDirectory"

umask 077
printf "OpenAI tunnel runtime API key: "
read -rs RuntimeKey
echo
printf '%s' "$RuntimeKey" > "$KeyFile"
chmod 600 "$KeyFile"
unset RuntimeKey

KeyReference="file:$KeyFile"
```

> [!NOTE]
> On macOS `XDG_CONFIG_HOME` is normally unset, so these commands resolve to `~/.config`. The tunnel client resolves its config directory the same way on every platform where `HOME` is set (see the platform conventions table in section 1).

On macOS, verify the launcher path and protected key without printing the key:

```bash
test -x "$(cat "$HOME/.config/RemoteControlMCP/tunnel-client-path.txt")"
test "$(stat -f '%Lp' "$HOME/.config/tunnel-client/remote-control-mcp.key")" = "600"
```

> [!NOTE]
> The key remains plaintext at rest so that `tunnel-client` can read it non-interactively, but the file's permissions are restricted to your account: a Windows ACL in the PowerShell flow above, and Unix mode 0600 in the macOS/Linux flow. The application checks that this exact non-empty file exists but never reads its contents. `tunnel-client` resolves the `file:` reference itself. The `read` builtin does not echo input and is not recorded in shell history.

---

## 7. Create or Migrate the HTTP Profile

Initialize a local profile named `remote-control-mcp` that points to the already-running loopback HTTP server:

**Windows (PowerShell):**

```powershell
& $TunnelClient init `
    --sample sample_mcp_remote_no_auth `
    --profile remote-control-mcp `
    --tunnel-id $TunnelId `
    --mcp-server-url $McpEndpoint `
    --control-plane-api-key-ref $KeyReference
```

**macOS / Linux (bash or zsh):**

```bash
"$TunnelClient" init \
    --sample sample_mcp_remote_no_auth \
    --profile remote-control-mcp \
    --tunnel-id "$TunnelId" \
    --mcp-server-url "$McpEndpoint" \
    --control-plane-api-key-ref "$KeyReference"
```

The generated configuration profile will be saved to the tunnel client's platform user-config directory:

* Windows: `%APPDATA%\tunnel-client\remote-control-mcp.yaml`
* macOS: `~/.config/tunnel-client/remote-control-mcp.yaml`
* Linux: `~/.config/tunnel-client/remote-control-mcp.yaml`

If this machine already has the former stdio profile, migrate it by rerunning the command with `--force`. This preserves the named profile and tunnel ID you supply while replacing the old `mcp.command` binding with `mcp.server_urls`:

**Windows (PowerShell):**

```powershell
& $TunnelClient init `
    --sample sample_mcp_remote_no_auth `
    --profile remote-control-mcp `
    --tunnel-id $TunnelId `
    --mcp-server-url $McpEndpoint `
    --control-plane-api-key-ref $KeyReference `
    --force
```

**macOS / Linux (bash or zsh):**

```bash
"$TunnelClient" init \
    --sample sample_mcp_remote_no_auth \
    --profile remote-control-mcp \
    --tunnel-id "$TunnelId" \
    --mcp-server-url "$McpEndpoint" \
    --control-plane-api-key-ref "$KeyReference" \
    --force
```

> [!WARNING]
> The `--force` flag replaces the existing profile file immediately. Do not include it in first-run commands.

---

## 8. Validate the Profile with Doctor

Verify that the profile is fully operational before connecting:

**Windows (PowerShell):**

```powershell
& $TunnelClient doctor `
    --profile remote-control-mcp `
    --control-plane.api-key $KeyReference `
    --explain
```

**macOS / Linux (bash or zsh):**

```bash
"$TunnelClient" doctor \
    --profile remote-control-mcp \
    --control-plane.api-key "$KeyReference" \
    --explain
```

### Expected Results

A successful check will print an overall result of:
```text
RESULT ok
NEXT   tunnel-client run --profile remote-control-mcp
```

The application must be running while `doctor` probes the MCP endpoint. The output should show pass results for configuration checks, including profile loading, tunnel ID, API key availability, and MCP server reachability.

> [!NOTE]
> The following status indicators are expected for this local HTTP tunnel:
> * `mcp_server_reachable   PASS` while `remote-control-mcp` is running
> * `oauth_metadata         PASS` with a message that OAuth metadata is not advertised
> * `codex_plugin           SKIP` (Optional check, not required for basic ChatGPT tunnel operation)

---

## 9. Start the Tunnel Client

Start the tunnel client daemon manually with the protected key-file reference:

**Windows (PowerShell):**

```powershell
& $TunnelClient run `
    --profile remote-control-mcp `
    --control-plane.api-key $KeyReference
```

**macOS / Linux (bash or zsh):**

```bash
"$TunnelClient" run \
    --profile remote-control-mcp \
    --control-plane.api-key "$KeyReference"
```

For longer development sessions, increase the maximum lifetime of the local MCP transport connection from the tunnel client's 10-minute default:

**Windows (PowerShell):**

```powershell
& $TunnelClient run `
    --profile remote-control-mcp `
    --control-plane.api-key $KeyReference `
    --mcp.connection-max-ttl 24h
```

**macOS / Linux (bash or zsh):**

```bash
"$TunnelClient" run \
    --profile remote-control-mcp \
    --control-plane.api-key "$KeyReference" \
    --mcp.connection-max-ttl 24h
```

This reduces HTTP session rotation during a typical development session. It does not repair an already stale MCP session; after restarting the tunnel or local MCP process, start a new ChatGPT conversation so that the new connection receives a fresh MCP `initialize` handshake.

Alternatively, select **Start Secure MCP Tunnel** in the already-running application. It uses the recorded tunnel-client path, the fixed `remote-control-mcp` profile, the runtime key file `remote-control-mcp.key` in the platform user-config directory (see section 6), and its own displayed HTTP endpoint. It starts the tunnel on an ephemeral loopback health port, waits for `/readyz`, and continues monitoring the tunnel process. While it is waiting, **Cancel tunnel launch** terminates the supervised tunnel-client process. Once connected, **Stop Secure MCP Tunnel** terminates it without closing the local MCP application and leaves the tunnel ready to be started again. Logs are written beneath the system temporary directory (`%TEMP%` on Windows, `$TMPDIR` on macOS and Linux).

Select **Start automatically** beside the tunnel button to launch the tunnel once the local MCP listener is ready on future application starts. The preference is stored in the application configuration directory shown in the platform conventions table. Automatic launch is attempted once per application start; a failure remains visible and can be retried manually.

For ChatGPT, set **Maximum request timeout** to **110 seconds** in the same GUI panel. The default `0` leaves the local request watchdog disabled. The value is stored in `maximum-request-timeout.txt` in the application configuration directory and applies to subsequent tool requests immediately; a server restart is not required. The rationale for 110 seconds and the special foreground `launch_process` handling are documented in the troubleshooting section below.

* **Manual launch:** Leave the terminal pane open. The process must remain active to handle connection dispatches.
* **GUI-button launch:** The tunnel client runs detached from the console and stops when the GUI closes.
* **Structured Logs:** Manual launches write structured logs to the terminal. GUI-button launches write them beneath the system temporary directory.
* **Independent UI:** The local Rust GUI remains open whether the tunnel is connected or not.
* **Connection Status:** The compact GUI panel groups the HTTP server state with its endpoint and the supervised tunnel state with its action button, followed by independent HTTP connection and MCP session counts. The tunnel can be started, cancelled, or stopped without restarting the local MCP server.
* **Admin Interface:** A manually launched tunnel client exposes its browser-based admin UI at the profile's configured health address. By default, this is:
  ```text
  http://127.0.0.1:8080/ui
  ```
  The GUI button deliberately uses an ephemeral loopback health port so it cannot collide with another local service.

---

## 10. Enable ChatGPT Developer Mode

1. Open [ChatGPT](https://chatgpt.com) in your web browser.
2. Go to **Settings** → **Security and login**.
3. Enable **Developer mode**.

*Note: If you are using a managed workspace, the workspace administrator must permit Developer mode before you can toggle this setting.*

---

## 11. Create the ChatGPT Developer-Mode App

Ensure `tunnel-client run` is still active, then:

1. Open **Settings** → **Plugins** (or the corresponding Apps/Connectors manager).
2. Click the plus button to add a new developer-mode application.
3. Configure the metadata:
   * **Name:** `Remote Control MCP`
   * **Description:** `Connects ChatGPT to the local Remote Control MCP development server. Use the ping tool to verify the connection.`
4. Under **Connection**, select **Tunnel**.
5. Choose your tunnel (`Remote Control MCP - Development`) from the dropdown or paste the `tunnel_id`.
6. Select **no authentication** (or the equivalent non-authenticated setup) because the MCP server does not implement an additional OAuth layer; the separately registered Secure MCP Tunnel still uses its restricted runtime credential.
7. Click **Create app**.
8. Verify that ChatGPT detects the exposed tool:
   * `ping`

The newly created application will appear in your workspace draft list.

---

## 12. Test from a New ChatGPT Conversation

> [!IMPORTANT]
> Creating or enabling a developer-mode app does not retroactively add it to an active, existing chat session. You must start a new conversation.

1. Open a **new chat** in ChatGPT.
2. Click the **+** button in the composer box.
3. Select **More** or **Developer mode**.
4. Choose **Remote Control MCP** from the tools list.
5. Send the following prompt:
   ```text
   Use only the Remote Control MCP app. Call its ping tool and report the exact response.
   ```

### Expected Results

* **ChatGPT Output:** `pong`
* **Rust GUI Logging:**
  ```text
  Connected
  Tool 'ping' requested by client
  Tool 'ping' responded with 'pong'
  ```

This confirms the complete path of execution:
`ChatGPT` → `OpenAI Tunnel Control Plane` → `local tunnel-client` → `remote-control-mcp` → `ping tool` → `pong response`.

---

## 13. Stop and Clean Up

When you are finished testing:

1. Stop the `tunnel-client` daemon by pressing `Ctrl+C` in its terminal, or stop it from the system process manager (Task Manager on Windows, Activity Monitor on macOS, or your desktop's process tool on Linux) if it was launched by the GUI button.
2. Close the Rust GUI application when finished. If it launched the tunnel client, closing the GUI also stops that tunnel-client process.
3. The protected runtime key file remains available for the next launch. If you are decommissioning the setup, revoke the key in the OpenAI Platform Dashboard and then delete the runtime key file in your platform user-config directory:
   * Windows: `%APPDATA%\tunnel-client\remote-control-mcp.key`
   * macOS: `~/.config/tunnel-client/remote-control-mcp.key`
   * Linux: `~/.config/tunnel-client/remote-control-mcp.key`

---

## 14. Troubleshooting

### MCP server is not reachable
* **Symptom:** `doctor` reports that `http://127.0.0.1:61337/mcp` is unreachable, or the tunnel starts but cannot initialize MCP.
* **Fix:** Start `remote-control-mcp` first (`remote-control-mcp.exe` on Windows) and confirm that its GUI shows the same local endpoint. If it reports a bind error, another copy or process already owns port `61337`; close that process before starting this build.

### Runtime API key file is missing
* **Symptom:** The GUI reports that the runtime key file is missing (`%APPDATA%\tunnel-client\remote-control-mcp.key` on Windows, `~/.config/tunnel-client/remote-control-mcp.key` on macOS and Linux) or `tunnel-client` reports an invalid `file:` API-key reference.
* **Fix:** Repeat the key-file creation and permission commands in section 6 (Windows ACL in PowerShell, `chmod 600` in bash/zsh), then run `doctor` with `--control-plane.api-key $KeyReference`.

### Tunnel-client executable path is missing
* **Symptom:** The GUI cannot launch `tunnel-client` (`tunnel-client.exe` on Windows) or reports that `tunnel-client-path.txt` is invalid.
* **Fix:** If the binary is not installed yet, download it as described in [section 2](#downloading-the-tunnel-client). Then repeat the launcher-path commands in section 6. The file must contain one existing absolute path to the tunnel-client executable.

On macOS with Homebrew, diagnose and repair the launcher path with:

```bash
brew list openai/tools/tunnel-client
TunnelClient="$(command -v tunnel-client)"
test -x "$TunnelClient"
mkdir -p "$HOME/.config/RemoteControlMCP"
printf '%s' "$TunnelClient" > "$HOME/.config/RemoteControlMCP/tunnel-client-path.txt"
```

### Profile already exists
* **Symptom:** `profile "remote-control-mcp" already exists`
* **Fix:** If you want to update the profile with new arguments, run the `init` command with the `--force` flag.

### Tunnel does not appear in ChatGPT
* **Check:**
  * Is `tunnel-client run` active and showing successful polling logs?
  * Did you associate the tunnel with the correct ChatGPT workspace in the OpenAI Platform Tunnels settings?
  * Does the app creator account have both `Tunnels Read` and `Tunnels Use` permissions?
  * Is **Developer mode** enabled in ChatGPT?
  * Do all checks in `doctor --explain` show as passed?

### App works in a new chat but not an old chat

* **Cause:** Developer-mode app selection is conversation-scoped. Existing conversations may not support an app that was not selected when their tool context was established.
* **Fix:** Start a new conversation and select the app from the composer’s Developer mode tool list.

### Doctor still reports a stdio target
* **Cause:** The existing `remote-control-mcp` profile still contains the former `mcp.command` configuration.
* **Fix:** Run the HTTP `init` command in section 7 with `--force`, then rerun `doctor`. The MCP server reachability check should pass while the application is running.

### Large volume of startup logs
* **Explanation:** Verbose structured logging is normal when the tunnel client initiates. Check the doctor status and the status of your Rust GUI rather than relying on log volume as a health indicator.

### Long-running `launch_process` calls fail near the tunnel response deadline

A foreground `launch_process` call can have several independent timeout layers. They should not be confused:

```text
ChatGPT / tool caller
        │
        │ observed outer tool-call lifetime ≈120s
        ▼
OpenAI tunnel control plane
        │
        │ command includes response_timeout
        ▼
tunnel-client
        │
        │ normally converts response_timeout to a local deadline
        ▼
RemoteControlMCP
        │
        │ Maximum request timeout (all MCP tools; 0 = disabled)
        ▼
launch_process cooperative child deadline
        │
        │ timeout_ms / timeout_action, possibly reduced by request limit
        ▼
child process
```

RemoteControlMCP therefore exposes **Maximum request timeout**, stored as `maximum-request-timeout.txt` in the application user-config directory. The default is `0`, meaning that RemoteControlMCP imposes no request-wide deadline. When a non-zero value is configured, every MCP tool call is bounded by that local deadline and expiration is returned as an MCP `isError: true` result with a useful explanation. This is deliberately preferable to allowing a longer upstream timeout to expire first, because the latter can surface to ChatGPT only as an opaque transport failure such as `ToolError: UNKNOWN` / `ExceptionGroup`.

Every locally generated timeout result follows the same `Outcome:` vocabulary. Maximum-request-timeout errors name the configured per-request limit and tool, while ordinary `launch_process timeout_ms` errors identify the caller-configured process timeout; both then report the resulting state with `Outcome:`. For file tools this explicitly warns when already-started blocking work may still finish; for `launch_process` it distinguishes a detached and still-running child, a stopped child, and a child whose stop could not be confirmed. Cooperative `launch_process` timeout responses retain the normal structured launch result, including PID and stdout/stderr file paths when available.

For the ChatGPT setup tested here, configure **Maximum request timeout = 110 seconds**. ChatGPT and the Secure MCP Tunnel have both been observed to stop accepting a result at approximately 120 seconds, so 110 seconds leaves roughly ten seconds for RemoteControlMCP's error response to traverse the tunnel. The approximately-120-second value is an observed external limit, not an MCP protocol guarantee; if OpenAI changes that behaviour, reassess the local setting rather than treating 110 seconds as universally required.

`launch_process` is special because the generic request watchdog alone is not sufficient cancellation. Foreground process execution runs in `spawn_blocking`; timing out and dropping the async wait does **not** stop the blocking worker or the child process it owns. RemoteControlMCP therefore cooperates with its existing process-timeout machinery:

* It calculates a foreground process budget slightly below the Maximum request timeout, reserving up to one second for stop/detach cleanup and response construction. At a 110-second request limit this budget is **109 seconds**.
* If foreground `timeout_ms` is omitted, the effective process timeout becomes that cooperative budget and `timeout_action` defaults to `detach`.
* If a caller supplies a `timeout_ms` longer than the cooperative budget, it is reduced to the budget. An explicitly supplied `timeout_action` (`stop` or `detach`) is preserved.
* A caller-supplied timeout that is already shorter than the cooperative budget is left unchanged and retains the ordinary `launch_process` timeout semantics.
* `detached = true` launches are not clamped by this mechanism because the MCP request returns immediately; any explicit detached stop timeout remains a background process policy rather than a foreground request deadline.
* The normal request-wide watchdog still runs at the full Maximum request timeout as a final guard in case process cleanup or response construction itself fails to finish in the reserved headroom.

So this is **not quite a simple clamp to 110 seconds**. With a 110-second Maximum request timeout, an omitted or overly long foreground process timeout is clamped to 109 seconds so RemoteControlMCP can stop or detach the child and still return the helpful timeout error before the 110-second request watchdog expires.

The generic watchdog on the file tools is a response deadline rather than a universal cancellation facility. Their bounded filesystem work also uses `spawn_blocking`, and an operating-system operation already in progress cannot be forcibly cancelled by dropping its async waiter. Such work may therefore finish in the background after the MCP timeout; in particular, callers should not interpret a timed-out mutating file-tool response as proof that an in-progress staged write could not subsequently reach its atomic commit.

The need for this local safeguard was reproduced on 2026-08-25 with `/bin/sleep 180`, `timeout_ms = 130000`, and `timeout_action = "stop"`, before Maximum request timeout existed:

* RemoteControlMCP started the request and, approximately 130 seconds later, correctly produced `TimedOutStopped` (`isError = true`).
* With an unmodified tunnel client, the command's OpenAI-supplied `response_timeout` expired at approximately 120 seconds, so tunnel-client abandoned the in-flight command before the RemoteControlMCP result existed.
* A deliberately experimental tunnel-client build was then used to ignore the command `response_timeout`. RemoteControlMCP still ran to its own 130-second timeout, proving that the local dispatcher deadline had been bypassed, but the ChatGPT tool invocation still failed at approximately 120 seconds with the same opaque caller-side failure rather than accepting the later result.
* A 55-second control run returned RemoteControlMCP's normal `timed_out_stopped` error successfully, confirming that the structured timeout result itself works when it wins the race.

The experiment demonstrated two separate approximately-120-second boundaries: tunnel-client normally enforces the control-plane `response_timeout`, and the ChatGPT/tool-caller side also has an independent outer lifetime. Disabling only tunnel-client enforcement does **not** make a foreground call usable beyond the outer caller lifetime.

A source audit found no second hidden approximately-120-second timeout in the normal `tunnel-client run` MCP forwarding path. Relevant local limits include `mcp.connection-max-ttl` (10 minutes by default), an unset MCP `http.Client.Timeout`, zero `ResponseHeaderTimeout`, a 90-second idle-connection timeout that does not apply to active requests, and the separate control-plane polling/startup limits. None replaces the need for RemoteControlMCP to finish its own response before the external caller lifetime.

For work expected to run longer than the configured request limit, use detached execution and inspect the returned stdout/stderr files later rather than extending a foreground timeout beyond the available MCP response lifetime.

---
## References

* [OpenAI Secure MCP Tunnels Guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels)
* [OpenAI Developer Mode Guide](https://developers.openai.com/api/docs/guides/developer-mode)
* [OpenAI ChatGPT Apps SDK Guide](https://developers.openai.com/apps-sdk/deploy/connect-chatgpt)
* [OpenAI Platform Tunnels Console](https://platform.openai.com/settings/organization/tunnels)
* [OpenAI Platform API Keys Console](https://platform.openai.com/settings/organization/api-keys)
* [ChatGPT Connector Settings Console](https://chatgpt.com/plugins)
