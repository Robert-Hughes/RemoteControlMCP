# Android extension

## Status

The Android target is a native arm64 application plus a separate ADB-initiated shell helper. It intentionally does not depend on Shizuku, root, accessibility services, a VPN, or changes to the Windows/Unix desktop server. It shares the desktop Rust MCP protocol bootstrap and ping contract, uses the same `rmcp` version, ToolRouter, Streamable HTTP transport, and typed JSON schemas. Desktop GUI, process-launch and filesystem tools retain their previous behaviour.

The Android prototype has been tested on a physical Android 17 foldable. The local-only build installed successfully, ran the native MCP server as an ordinary app UID and the helper as UID 2000; actual initialize, tools/list, ping, helper_status and device_info calls succeeded over private Unix HTTP. Wrong helper credentials were refused; out-of-range input was rejected without sending simulated input. The helper detached from ADB (PPID 1). A valid MCP tap opened the app's audit dialog, swipe operated within it, Back dismissed it, and screenshot returned a valid full-resolution PNG. UI Stop and force-stop removed native app/helper processes and closed the MCP socket. The packaged official ARM64 tunnel runtime executed its version command through the native launcher under the app UID. A separate credential-free debug probe confirmed native bionic DNS and TLS 1.3 to OpenAI, with HTTP 401 expected without authorisation. An owner-approved separate Android-only restricted runtime key was entered through the masked direct PC-to-ADB final-file prompt. The owner explicitly enabled the debug tunnel. Both app-UID processes and detached shell helper were confirmed live; private health /readyz returned HTTP 200 and /health/control-plane returned HTTP 200 with schema 1, status ok, successful authenticated poll and zero failures. A separate ChatGPT plugin for the Razr was created and showed connected; its first actual remote tool invocation remains the final independent verification.

## Architecture

```text
                             OpenAI Secure MCP Tunnel
                                        ^ outbound HTTPS
                                        |
                  Android application UID (sandbox)
                  +-------------------------------------+
                  | Owner UI and foreground service     |
                  | persistent notification / Stop      |
                  |              | child processes      |
                  |      official tunnel runtime        |
                  |              | private Unix HTTP    |
                  |      Rust rmcp server (:mcp.sock)   |
                  +--------------+----------------------+
                                 |
                      authenticated local IPC
                         127.0.0.1:61338 only
                                 |
                  +--------------v----------------------+
                  | Shell helper, Android UID 2000      |
                  | Started once via approved adb       |
                  | Fixed typed commands, no tunnel key |
                  +-------------------------------------+
```

The app UID and shell UID are distinct. The app owns the UI, credential storage, audit log, MCP endpoint, and tunnel process. The helper's executable is a small independent Rust binary. It receives a one-time session key on stdin, dials the local app IPC endpoint, mutually authenticates and only then detaches from the ADB shell. It has no externally reachable listener or tunnel credentials. It accepts typed operations and a bounded shell command tool while the owner-enabled session is active.

The ordinary app has INTERNET, ACCESS_NETWORK_STATE (normal permission), and notification/foreground-service permissions. It does not request root, accessibility, all-files access, contacts, SMS, camera or microphone access. It disables backups. Start is explicit, Stop is immediately available via both UI and notification, sessions expire after 24h, there is no automatic boot start and the Android service returns START_NOT_STICKY. A new session requires a fresh ADB helper start. A new app/tunnel process gets a parent-death signal so it does not outlive its supervising app. Ending the native server closes its IPC socket, making the helper exit on EOF. A normal remote tunnel reconnection does not start another shell helper.

### Two separate IPC paths

**MCP to tunnel**: the app creates a Unix socket in a mode-0700 private directory, with a mode-0600 socket (normally `/data/user/0/org.remotecontrolmcp.android/files/session/mcp.sock`). There is no MCP TCP listener on the phone. The tunnel's upstream URL uses the supported Unix socket syntax and cannot be accessed by other ordinary apps. A public or loopback TCP HTTP listener would be inappropriate because unrelated Android apps with INTERNET permission may access it.

**Helper to app**: the shell helper cannot depend on accessing the app's private filesystem. Its loopback-only TCP connection is authenticated using a fresh 256-bit random key generated by the app and shown to the owner only as a one-time setup code. The key is never transmitted over IPC: each side sends a random nonce and proves possession with a role-separated HMAC-SHA256 over both nonces; verification is constant time. This protects against replay and against an unrelated app impersonating the IPC server or helper. The listener accepts only a single authenticated connection per session and closes immediately thereafter. The temporary private secret file is removed once authenticated. The setup code is not printed by the setup script, passed in arguments, or logged. The UI prevents screen capture of the code before authentication. A new session uses a fresh key. Other local apps could cause denial of service against the unprivileged loopback listener before authentication, but cannot acquire privileged operations without knowing that session key.

The typed request/response protocol uses length-prefixed JSON with 16 MiB hard upper bound on frames, fixed operation enum and invalid argument rejection. Typed commands use fixed absolute program and argument vectors, five-second deadlines and bounded output. Shell mode invokes /system/bin/sh -c under UID 2000, never root, directly with the owner-approved command. The MCP server and helper both validate coordinate/range bounds. Screenshot output is capped at 10 MiB and uses Android's ordinary shell screenshot mechanism, which respects secure surfaces. The app never logs screen content, key values, input coordinates, or tool results. The audit shows timestamp, operation name and lifecycle events. It is local to the app and capped/rotated at 1 MiB.

### IPC alternative investigation (Razr, 28 December 2026)

The installed executable path is not an identity proof. Linux Unix-domain sockets can authenticate local peers with SO_PEERCRED (Android LocalSocket exposes the same kernel credential data); the app would check shell UID 2000, and the helper would check the package UID obtained from the Android package manager. However, direct abstract Unix socket connections require SELinux unix_stream_socket connectto permission in addition to normal Linux socket checks.

A read-only native policy probe on the physical Razr running Android 17 queried the actual live shell and untrusted_app_34 security domains using libselinux selinux_check_access. With SELinux enforcing, both shell-to-app and app-to-shell unix_stream_socket connectto checks were denied (errno 13); Binder call permission was allowed both ways. The probe was compiled in a temporary directory, run as the normal shell UID, removed immediately, and did not change SELinux policy, app state, or the active session. Testing a process launched using run-as would be misleading because its SELinux domain is runas_app rather than the installed app's untrusted_app_34. This matches AOSP's [app-domain policy](https://android.googlesource.com/platform/system/sepolicy/+/main/private/app.te), which grants operations on existing connected Unix socket descriptors and Binder communication but not arbitrary cross-domain connectto.

A future Binder transport could authenticate an explicit app service/provider with kernel transaction UID checks: app verifies shell UID 2000, shell bridge obtains the explicit installed component via trusted package/activity services and verifies exact package UID for app callbacks. A Binder ParcelFileDescriptor socketpair handoff, with local same-UID relay/SCM_RIGHTS to the native Rust processes, might permit connected Unix descriptors without the direct connectto operation. This requires an actual descriptor-passing and lifetime test on the device; Binder call policy alone does not establish full feasibility. Until then the existing mutually authenticated loopback IPC remains the supported transport. Bundling the helper and piping a one-time token directly on-device removes manual token copying in development without relaxing authentication.
### MCP tool map

| MCP tool | Process/UID | Operation / limits |
|---|---|---|
| get_instructions | app | Android-specific instructions; no helper |
| ping | app | `pong` via common MCP contract |
| helper_status | shell helper via IPC | Authenticated connection health |
| device_info | ordinary app APIs | Android release, active network transport (Wi-Fi/cellular/VPN/Ethernet/other), interactive state, device and keyguard lock state; deliberately no identifiers, addresses, serial, account or location |
| tap | shell helper via IPC | `/system/bin/input tap x y`, integer coordinates 0–8192 |
| swipe | shell helper via IPC | `input swipe x1 y1 x2 y2 duration_ms`; same bounds, duration 1–3000 ms |
| key | shell helper via IPC | `input keyevent` with fixed Back, Home, App Switch, Enter, Escape, Volume up/down, Play/Pause, Next, Previous enum |
| shell | shell helper via IPC; owner-enabled session | command (max 8192 bytes), timeout 1–30000 ms, bounded stdout/stderr 64 KiB each, exit status/truncation |
| screenshot | shell helper via IPC | `/system/bin/screencap -p`, bounded PNG image block; only with owner's consent |

The native server requests fresh device information through its private process pipe; the ordinary Java service queries ConnectivityManager, PowerManager, KeyguardManager and Build.VERSION, then writes a request-bound mode-0600 reply atomically in the private session directory. Timeout returns unavailable instead of stale data. No shell helper or new runtime permission is needed. Device lock and keyguard lock are separate Android API concepts; transport describes the active network as reported by Android, not an inferred public IP or carrier. The file is removed at session stop.

Tool descriptions communicate capabilities and parameters rather than prescribing a client approval workflow; client policies apply independently of this server. The app session gate is a technical access control, not a substitute for client policies. Secure Android surfaces still follow Android policy. There is no root operation or Android host ADB transport API. Shell is an escape hatch equivalent to a bounded adb shell command, not an entire ADB host: pairing, device transport management, host push/pull, forwarding, streaming and install transport require separate implementations. Android shell UID and SELinux restrictions still apply. Shell commands can modify settings, access shell-readable data and change device state; client policies apply to the command and its consequences independently of the server. Future file transfer should build on explicit Storage Access Framework document/folder grants or an app-owned staging area, not general shell access. Future additional capability tools should extend this typed enum, validate both endpoints, and add focused tests.

## Build and install

Prerequisites: JDK 17, Android SDK 36, NDK 30.0.16248370, Rust stable with target aarch64-linux-android, Gradle wrapper 8.11.1. The Android build doesn't require installing another Android SDK or replacing desktop tooling. Existing Rust/Android dependencies are locked. The Gradle build's native step uses the NDK linker and cargo --locked --offline (pre-fetch dependencies deliberately in a clean environment if not already cached).

From repository root with PowerShell:

```powershell
cd android
.\gradlew.bat assembleDebug --offline
adb install -r app\build\outputs\apk\debug\app-debug.apk
```

The APK packages the Rust executable as an extracted native library called libandroid_server.so, allowing execution from the package-managed executable directory rather than writable app data. The separate native helper is also packaged as libandroid_helper.so; its unbundled build output is at `android/native/target/aarch64-linux-android/release/android-helper`. Release builds must be signed with an owner-controlled, non-debug signing key outside the repository. The debuggable SDK-signed APK is explicitly supported for development: an authorised ADB host can extract its private runtime key via run-as. Only use a separate, narrowly scoped and revocable Android-specific key; never reuse the desktop tunnel credential. The Settings page states debug key-extraction risk. Start is the single explicit action to enable the configured session; no repeated confirmations. A non-debuggable release avoids this ordinary run-as extraction risk and remains the recommended later deployment; to switch signing identities, uninstall only the debug package before installing the independently signed release. Build using assembleRelease. With a dedicated owner-controlled signing keystore outside the checkout, use `android/scripts/Sign-AndroidRelease.ps1 -Keystore <path>`; signing prompts for its password interactively, checks that the APK is not debuggable and verifies its signature. Back up the signing keystore securely to retain the ability to install future updates.

1. Configure the dedicated tunnel ID and credential in Settings if remote access is wanted. Start the session with the single Start control; grant notification permission if needed. The configured tunnel and shell-capable MCP server start together.
2. While waiting for the helper, the phone displays a self-contained command. On a PC with an already authorised ADB connection (use `adb -s <serial>` if more than one device is attached), run the following in PowerShell or a POSIX shell:

   ```powershell
   adb shell 'p=$(pm path org.remotecontrolmcp.android | head -n 1); d=${p#package:}; run-as org.remotecontrolmcp.android cat files/session/helper-secret | "${d%/*}/lib/arm64/libandroid_helper.so" --detach --allow-shell'
   ```

   This debug-only command discovers the installed APK and packaged executable dynamically; its one-time token passes directly through an on-device pipe, never through host arguments or a staging file. On a non-debuggable release, use the displayed interactive ADB command and type the one-time token with remote terminal echo disabled. The original checkout-based `android/scripts/Start-AndroidHelper.ps1` remains an alternative for development/test builds.
3. The phone reports shell helper connected after authentication. The debug-only local smoke test `android/scripts/Test-AndroidMcp.ps1 -ExpectHelper -ExpectShell` checks the tools plus harmless shell UID/exit/timeout behaviour.
4. Stop from the app or persistent notification. ADB is not needed while the authenticated session is active. A new session or reboot requires a fresh helper bootstrap.
## Shell escape hatch

Start enables the shell capability together with the configured session. The helper is started with `--allow-shell`, and both native endpoints enforce the session capability; no secondary user checkbox or confirmation is needed. Start/Stop, expiry, authentication and audit remain the same. Tool descriptions state technical capabilities; client policies govern each call. Command/output content is never logged; fixed operation/status audit records remain. The shell process uses null stdin, a separate process group, bounded stdout/stderr, timeout and best-effort cancellation on session socket closure. Stop cannot undo completed changes, and deliberately daemonised processes can escape a process group. This is not a general remote ADB server or root access.

The physical v0.1.6 smoke test passed shell UID 2000, separate stdout/stderr, exit 7 and timeout; mobile session continued. The streamlined v0.1.7 interface and bundled-helper command build successfully and await physical validation.
## Tunnel provisioning

Use a separately registered OpenAI Secure MCP Tunnel for the Android device; never reuse the desktop tunnel ID/key. The official runtime can be built for GOOS=android GOARCH=arm64 using the NDK and packaged as `android/prebuilt/arm64-v8a/libtunnel_client.so` (ignored generated binary; see the pinned build script below). The desktop application's existing tunnel configuration stays untouched.

Build the official runtime from a separate clean checkout of https://github.com/openai/tunnel-client at pinned commit 72a71696e39463b60e1b9a9eb87fe98d75c3aec1. Run `android/scripts/Build-AndroidTunnel.ps1 -SourceDirectory <checkout>` with Go 1.27.5 and the existing NDK. The script builds the narrow runtime entry point with native bionic DNS, 16 KiB ELF alignment, records build provenance, ELF metadata, actual Android dependency inventory and upstream notices under ignored prebuilt. The APK does not redistribute the upstream runtime unless this local build artifact is supplied. Upstream license report currently covers desktop platforms; any public Android distribution should independently validate the Android-specific dependency license notices.

The owner opens Settings, enters the dedicated tunnel ID, and uses Enter Android tunnel key to paste directly into a masked, screenshot-protected dialog. Saving writes a new final mode-0600 key file directly inside app-private storage (no staging file and no replacement of an existing key). Start enables the configured session. A document-picker import remains available as an alternative when a key file already exists. For an owner-authorised debug build with the key displayed on the PC, `android/scripts/Enter-AndroidTunnelKey.ps1` offers a masked PC prompt and streams the entered value directly over existing ADB stdin to the app's final private key file. It creates no temporary secret file, refuses overwrite/active-session entry, and verifies file size and mode 0600; the owner still starts the configured session in the app. On a debuggable development build, the Settings and import screens warn that an authorised ADB host can extract the credential. An owner-authorised alternative for development is `android/scripts/Import-AndroidTunnelKey.ps1 -KeyFile <dedicated downloaded runtime key file>`, which sends the local file directly through authenticated ADB stdin into the app-private directory (no key in command arguments, public phone storage, chat or logs). It refuses replacement of an existing key or import during an active session and verifies mode 0600 and byte count. This script does not enable the tunnel; owner must still configure its ID and Start the session in the app. The app stores the key with mode 0600 inside its own private storage and keeps backups disabled. This protects against ordinary other apps but does not make a debuggable app's key inaccessible to an authorised ADB host. It passes only the key-file path, no secret bytes in environment variables or argv. Forget removes the local key; revocation at the OpenAI portal remains necessary if the owner wants to invalidate the credential itself.

The tunnel child runs as the app UID and is started only after the private MCP socket is listening. Its runtime uses these arguments (with Android paths computed by the app):

```text
run
--control-plane.tunnel-id=<dedicated Android tunnel ID>
--control-plane.api-key=file:<private key file>
--mcp.server-url=channel=main,url=http://localhost/mcp,unix-socket=<private mcp.sock>
--health.unix-socket=<private health.sock>
--control-plane.poll-channel=main
--harpoon.hosts-include-loopback=false
--harpoon.hosts-include-private=false
--mcp.oauth-discovery=disabled
--log.http-raw-unsafe=false
--log.format=json
```

No Harpoon targets are configured. Raw tunnel logs are discarded instead of exposing credentials or call contents. The app logs only process lifecycle and health status. It polls /readyz and /health/control-plane (the individual component endpoint already includes details and does not accept a query string) over the private health socket; HTTP 200 means runtime readiness, and healthy control-plane polling requires evidence of a successful authenticated poll. Neither alone establishes that a remote tool call was delivered. The native launcher installs a parent-death signal before exec, and Stop forcibly terminates both app-owned children. Android's network and battery policies still apply; actual off-Wi-Fi, screen-off and process-restart resilience must be tested before considering it production-ready.

## Validation checklist

- Host: cargo fmt --check, cargo test --locked --offline, cargo clippy --locked --offline --all-targets -- -D warnings in android/native (six protocol tests including incorrect secret and role/nonce-bound replay checks).
- Android cross-compile: cargo clippy and release build for aarch64-linux-android with NDK linker; Debug and unsigned non-debuggable release APK assembled; 16 KiB ELF load alignment and release APK zip alignment checked.
- Physical handset: installed prototype, app sandbox and socket permissions confirmed, wrong helper token refused, correct helper detached at shell UID, exact MCP tool list and read-only smoke checks verified.
- Physical app-only interaction and lifecycle tests: actual unfolded-screen PNG, tap/swipe/key on the app's audit dialog, explicit Stop and force-stop cleanup verified. Test screen-off/network changes during a separately provisioned real tunnel session before persistent use.
- External provisioning: separate restricted Android registration/key, owner enable, actual runtime health and authenticated control-plane poll, connected ChatGPT plugin discovery all verified. Actual end-to-end ChatGPT connector calls delivered through the independently connected Razr plugin on 28 December 2026: get_instructions, ping returned pong, helper_status reported shell helper connected, and device_info reported Android 17. The phone audit matched these calls. An externally delivered screenshot returned a 2232×2484 unfolded-screen PNG; root observed the app audit dialog open after a remote tap, scroll after a remote swipe, and close after remote Back, restoring the main screen without ending the session. The distinct Manta desktop tunnel also passed its connector ping after restricted-key rotation. The two plugins/tunnels have independent names, registrations and credentials (Manta / Razr); choose the correct tool namespace. The v0.1.3 UI reported awaiting poll despite successful authenticated polling because it incorrectly queried the component health endpoint; v0.1.4 fixes that label and was built but not installed during the live test. On 28 December at 14:07 GMT, owner explicitly turned Wi-Fi off with mobile data on and locked screen. External ping and helper_status succeeded while screen was off; screenshot returned black, as expected. This verified mobile-data and screen-off access for the active session. Fresh explicit network/lock reporting is now implemented in v0.1.5; physical verification pending installation. External Stop/revocation check remains.

The v0.1.5 UI uses the desktop plug/network artwork, clear session controls at the top, separate helper and tunnel status, credential configuration and safety cards, and locally formatted audit timestamps. Debug and unsigned release builds and four host audit-formatting checks passed; physical visual review awaits owner-approved installation. The active v0.1.3 session was not interrupted.
