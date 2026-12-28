# Android extension

## Status

The Android target is a native arm64 application plus a separate ADB-initiated shell helper. It intentionally does not depend on Shizuku, root, accessibility services, a VPN, or changes to the Windows/Unix desktop server. It shares the desktop Rust MCP protocol bootstrap and ping contract, uses the same `rmcp` version, ToolRouter, Streamable HTTP transport, and typed JSON schemas. Desktop GUI, process-launch and filesystem tools retain their previous behaviour.

The Android extension is physically verified on the Razr running Android 17. A native app-UID Rust server and separate official Go tunnel establish authenticated OpenAI connectivity, while the UID-2000 Binder broker and Rust worker provide shell capabilities. The v0.1.8 Binder migration passes local MCP ping/helper/device status, shell UID/stdout/stderr/exit/timeout, screenshot and single-attachment rejection. Actual remote ChatGPT connector calls also pass, including screenshot/tap/swipe/Back on the app itself. The earlier authenticated TCP prototype remains only in Git history. v0.1.9 removes the obsolete shared-token protocol implementation and dependencies after the successful migration; installed and retested on the physical Razr.

## Architecture

```text
                             OpenAI Secure MCP Tunnel
                                        ^ outbound HTTPS
                                        |
                  Android application UID (sandbox)
                  +-------------------------------------+
                  | Owner UI and foreground service     |
                  | persistent notification / Stop      |
                  |      official tunnel runtime        |
                  |              | private Unix HTTP    |
                  |      Rust rmcp server (:mcp.sock)   |
                  |              | private Unix frames  |
                  |      Java app Binder relay          |
                  +--------------+----------------------+
                                 |
                  authenticated Android Binder IPC
                  kernel caller UID / PFD response pipes
                                 |
                  +--------------v----------------------+
                  | Java app_process broker, shell UID  |
                  |       inherited stdin/stdout        |
                  | Rust native command worker, UID2000 |
                  +-------------------------------------+
```

The app UID and shell UID are distinct. The app owns the UI, tunnel credential, audit log, MCP endpoint, and tunnel process. The installed native helper ELF acts as both a small launcher and worker executable. A no-argument ADB invocation derives its package-managed sibling APK path, detaches and starts the Java broker with app_process and that APK's classpath. The worker runs only as a child of the broker and receives typed frames via inherited pipes. Neither process receives the tunnel key or opens a network listener.

The ordinary app has INTERNET, ACCESS_NETWORK_STATE (normal permission), and notification/foreground-service permissions. It does not request root, accessibility, all-files access, contacts, SMS, camera or microphone access. It disables backups. Start is explicit, Stop is immediately available via both UI and notification, sessions expire after 24h, there is no automatic boot start and the Android service returns START_NOT_STICKY. A new session requires a fresh ADB helper start. The app and tunnel children use parent-death signals; the Java Binder broker links to app-process death and supports an explicit Stop request, and its worker has an independent parent-death signal and deadline. Normal tunnel reconnection does not start another helper.

### Two separate IPC paths

**MCP to tunnel**: the app creates a Unix socket in a mode-0700 private directory, with a mode-0600 socket (normally `/data/user/0/org.remotecontrolmcp.android/files/session/mcp.sock`). There is no MCP TCP listener on the phone. The tunnel's upstream URL uses the supported Unix socket syntax and cannot be accessed by other ordinary apps. A public or loopback TCP HTTP listener would be inappropriate because unrelated Android apps with INTERNET permission may access it.

**Helper to app**: the shell Java broker opens the explicitly named bootstrap ContentProvider through trusted Android ActivityManager and PackageManager services, validates provider package and UID, and passes its callback Binder object over an actual authenticated Binder call. The provider checks kernel calling UID exactly 2000, requires an active, unexpired owner session, and permits only one attachment. The broker checks the exact current app UID on every callback; root and unrelated UIDs are refused. Provider permission DUMP is additional defense-in-depth, not the identity check. Binder death recipients and explicit Stop govern lifecycle. The app-side Java relay connects to the native server's mode-0600 helper.sock in the same app-private directory; native SO_PEERCRED verifies the ordinary app UID. Requests are bounded (16 KiB); large results pass through bounded ParcelFileDescriptor pipes, avoiding Binder's transaction-size limit. The old TCP/HMAC token exchange is removed. No one-time helper credential or network listener exists.
The typed request/response protocol uses length-prefixed JSON with 16 MiB hard upper bound on frames, fixed operation enum and invalid argument rejection. Typed commands use fixed absolute program and argument vectors, five-second deadlines and bounded output. Shell mode invokes /system/bin/sh -c under UID 2000, never root, directly with the supplied command. The MCP server and helper both validate coordinate/range bounds. Screenshot output is capped at 10 MiB and uses Android's ordinary shell screenshot mechanism, which respects secure surfaces. The app never logs screen content, key values, input coordinates, or tool results. The audit shows timestamp, operation name and lifecycle events. It is local to the app and capped/rotated at 1 MiB.

### IPC alternative investigation (Razr, 28 December 2026)

The installed executable path is not an identity proof. Linux Unix-domain sockets can authenticate local peers with SO_PEERCRED (Android LocalSocket exposes the same kernel credential data); the app would check shell UID 2000, and the helper would check the package UID obtained from the Android package manager. However, direct abstract Unix socket connections require SELinux unix_stream_socket connectto permission in addition to normal Linux socket checks.

A read-only native policy probe on the physical Razr running Android 17 queried the actual live shell and untrusted_app_34 security domains using libselinux selinux_check_access. With SELinux enforcing, both shell-to-app and app-to-shell unix_stream_socket connectto checks were denied (errno 13); Binder call permission was allowed both ways. The probe was compiled in a temporary directory, run as the normal shell UID, removed immediately, and did not change SELinux policy, app state, or the active session. Testing a process launched using run-as would be misleading because its SELinux domain is runas_app rather than the installed app's untrusted_app_34. This matches AOSP's [app-domain policy](https://android.googlesource.com/platform/system/sepolicy/+/main/private/app.te), which grants operations on existing connected Unix socket descriptors and Binder communication but not arbitrary cross-domain connectto.

Binder was therefore selected rather than maintaining a custom shared-key loopback protocol. On Razr, shell and app can exchange Binder calls and PFD pipes without special permissions or SELinux changes. Binder also enables future Android-native framework operations in the Java shell broker. The first bootstrap used a ContextResolver, which incorrectly attributed the standalone shell caller to package android and Android rejected it. The implemented solution obtains the provider from IActivityManager.getContentProviderExternal and calls IContentProvider with the true shell UID/package AttributionSource. This works on Android 17; older API signature variants are handled explicitly and fail closed if unsupported. No LoadedApk.makeApplication is used.

Binder is local to the handset and does not require continuous Wi-Fi, remote ADB connectivity, or the PC after bootstrap. An on-device ADB client could later pair through Android's wireless debugging UI and run the same installed launcher, replacing the PC only for that initial shell-UID launch. Pairing/starting the helper is distinct from the continuing local Binder transport; it is not part of the current build.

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
| list_packages | shell helper via Binder | JSON package names; third-party default, optional system packages |
| launch_app | shell helper via Binder | resolve main launcher activity of validated package and start explicit component |
| input_text | shell helper via Binder | literal printable ASCII, max 512 characters; excludes Android's reserved %s sequence |
| list_shared_files | shell helper via Binder | immediate entries, maximum 500; shared-storage roots only |
| read_shared_file | shell helper via Binder | regular file base64 chunk, offset/next_offset/size/eof, max 1 MiB |
| receive_file | app download + shell staging via Binder PFD | ChatGPT fileParams, up to 100 MiB, SHA-256 verification, exclusive shell-owned staging path |
| read_binary_file | shell helper via Binder | native MCP image/embedded resource for shared storage, staged uploads or managed job logs; up to 10 MiB |
| launch_process | shell helper + managed native supervisor | desktop request/result schema; literal executable/arguments, foreground or detached |
| process_status | shell helper | current session managed PID, latest status, exit code, bounded output tail, paths |
| stop_process | shell helper | cancel managed PID in current session |
| create_shared_file | shell helper via Binder | new file only, base64 decoded length max 8192 bytes; existing parent directory required |
| shell | shell helper via IPC; owner-enabled session | command (max 8192 bytes), timeout 1–30000 ms, bounded stdout/stderr 64 KiB each, exit status/truncation |
| screenshot | shell helper via IPC | `/system/bin/screencap -p`, bounded PNG image block |

The native server requests fresh device information through its private process pipe; the ordinary Java service queries ConnectivityManager, PowerManager, KeyguardManager and Build.VERSION, then writes a request-bound mode-0600 reply atomically in the private session directory. Timeout returns unavailable instead of stale data. No shell helper or new runtime permission is needed. Device lock and keyguard lock are separate Android API concepts; transport describes the active network as reported by Android, not an inferred public IP or carrier. The file is removed at session stop.

Tool descriptions communicate capabilities and parameters rather than prescribing a client approval workflow; client policies apply independently of this server. The app session gate is a technical access control, not a substitute for client policies. Secure Android surfaces still follow Android policy. There is no root operation or Android host ADB transport API. Shell is an escape hatch equivalent to a bounded adb shell command, not an entire ADB host: pairing, device transport management, host push/pull, forwarding, streaming and install transport require separate implementations. Android shell UID and SELinux restrictions still apply. Shell commands can modify settings, access shell-readable data and change device state; client policies apply to the command and its consequences independently of the server. Typed shared file operations are limited to /sdcard or /storage/emulated/0, exclude Android/data and Android/obb, reject path traversal and canonical escapes, and refuse overwrite on create. Large file reads use bounded PFD response streaming; create is deliberately small because requests are bounded. Future larger writes or explicitly selected private documents may use a dedicated transfer protocol or Storage Access Framework grants. Future additional capability tools should extend this typed enum, validate both endpoints, and add focused tests.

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
2. While waiting for the helper, the phone shows the actual installed command. Copy it into any PC terminal with authorised ADB:

   ```text
   adb shell <current nativeLibraryDir>/libandroid_helper.so
   ```

   There are no arguments, temporary PC files, checkout dependencies or helper credentials. The APK path is randomised per installation, so use the current displayed command. The stable alternative (PowerShell or POSIX shell) derives it dynamically:

   ```powershell
   adb shell 'p=$(pm path org.remotecontrolmcp.android | head -n 1); d=${p#package:}; "${d%/*}/lib/arm64/libandroid_helper.so"'
   ```

   Use adb -s <serial> if several devices are attached. The optional checkout helper script simply performs this lookup. No run-as is required for Binder helper bootstrap in debug or release.
3. The phone reports shell helper connected after authentication. The debug-only local smoke test `android/scripts/Test-AndroidMcp.ps1 -ExpectHelper -ExpectShell` checks the tools plus harmless shell UID/exit/timeout behaviour.
4. Stop from the app or persistent notification. ADB is not needed while the authenticated session is active. A new session or reboot requires a fresh helper bootstrap.

## Shell escape hatch

Start enables the shell capability together with the configured session. The helper is started with the no-argument native launcher, and both endpoints enforce the session capability; no secondary user checkbox or confirmation is needed. Start/Stop, expiry, authentication and audit remain the same. Tool descriptions state technical capabilities; client policies govern each call. Command/output content is never logged; fixed operation/status audit records remain. The shell process uses null stdin, a separate process group, bounded stdout/stderr, timeout and best-effort cancellation on Binder Stop/death and worker stdin closure. Stop cannot undo completed changes, and deliberately daemonised processes can escape a process group. This is not a general remote ADB server or root access.

The physical v0.1.8 Binder smoke test passed shell UID 2000, separate stdout/stderr, exit 7 and timeout. The no-argument installed native launcher and single-attachment rejection were verified. Screenshot PNG (2232 x 2484, 262655 bytes) traversed the PFD response path. The app, tunnel, broker and worker process domains were verified independently.

## Direct file transfer and managed processes

The desktop and Android native servers share the ChatGPT file input schema, metadata and HTTPS download/integrity logic in src/file_transfer.rs. The connector presents the file argument as an upload-capable local file reference. The server receives the platform-rewritten authorized URL and file ID; it accepts only HTTPS on known OpenAI content hosts, validates the DNS result and redirects, avoids ambient proxies, checks the byte limit, and streams SHA-256 without recording signed URLs. Desktop receives into a new file at the destination path. Android downloads as the ordinary app UID and streams through the authenticated Binder input PFD into a shell-owned mode-0700 directory (/data/local/tmp/remote-control-mcp-uploads) with exclusive final placement after checking length and hash again. A failed download or interrupted transfer never creates a final partial destination. On the physical Razr, Android denied shell-UID hardlink creation even between two shell-owned files in this directory (v0.1.12 returned EACCES at publication). v0.1.13 instead uses kernel renameat2 with RENAME_NOREPLACE, an atomic exclusive rename; no overwrite or insecure copy fallback. A stage filename (or exact staging path) is accepted; use an explicit shell command for later installation or other use of a staged APK, not a special install permission.

The new read_binary_file supports native MCP image and embedded-resource content, using the same MIME detection and URI formatting as desktop. Its Android limit is 10 MiB to fit base64 and JSON overhead within the 16 MiB Binder-frame ceiling; shared-storage paths, staged uploads and managed job stdout/stderr logs are supported. No private Android/data or Android/obb access is added. Existing read_shared_file remains suitable for chunked shared-storage reads.

launch_process shares the desktop Rust request/result contract, but executes Android shell-UID commands with the handset's own operating system and SELinux rules. It does not add a shell implicitly: choose /system/bin/sh with separate -c and command arguments for shell syntax. Standard input is closed. Android defaults to /data/local/tmp and an explicit ordinary shell environment, not the app or tunnel environment. Foreground timeout is 1–30000 ms (30 s when omitted); timeout_action detach lets work continue without holding the MCP request open. Detached timeout_action stop can set the same bounded stop timer. Foreground, detached, timeout-detached and stopped outcomes return job PID, status, optional exit code and log filenames. Nonzero exit codes are completed process outcomes. process_status and stop_process are for PIDs launched in this authenticated session, not arbitrary system PIDs. A separate native supervisor holds a private inherited worker control pipe and terminates the process group when the worker exits, session ends, cancellation is requested, or a deadline is reached. As with shell, deliberately daemonised descendants can escape a process group; the owner Start/Stop is not an undo mechanism.

The shell-owned job directory (/data/local/tmp/remote-control-mcp-jobs) contains uniquely scoped session directories with numbered jobs, stdout.log, stderr.log and a status.json. At most 8 jobs run concurrently and at most 32 are launched per helper session. Each output stream retains up to 8 MiB, with excess drained rather than blocking the process. A completed result reports output truncation if the cap was exceeded. Inline output tails default to 16 KiB and may request up to 64 KiB per stream. Logs survive process completion and session Stop for later inspection; remove only specifically identified old job directories when no longer needed. Captured output is not added to the app audit; only operation names and outcomes appear there.

Actual ChatGPT connector fileParams transfer was verified independently on Manta desktop and Razr Android (28 December 2026). The same 1,048,576-byte deterministic synthetic text file was supplied via the connector upload argument; each host received the exact bytes and independently confirmed SHA-256 1536bf32fadf17a5cb6555b302c1aefccf2e65444b7ade276daeaf8b6173ef6e. The shell staging file had mode 0600 on Razr. Both received test destinations were removed. No real credentials, signed URLs, or private input files were used.

After actual connector refresh, all 20 Android tools were externally verified. An independent 23-byte synthetic shared-storage file was returned through read_binary_file as an exact native MCP embedded resource blob. Detached PID 20819 completed with exit 7, captured exact stdout RCMCP-start and RCMCP-end (each newline-terminated) and stderr RCMCP-stderr (newline-terminated); native binary retrieval of its stdout matched exactly. PID 20827 was stopped, reported timed_out_stopped, and output contained only the cancellation-start marker. External shell verified UID 2000. The synthetic file, both specific job log/status files and their directories were removed. The active owner session was retained.

The v0.1.13 physical local MCP integration test passed all 20 tool names, shell UID/exit/deadline checks, foreground and detached process completion, stdout/stderr integrity and exit status, native embedded resource bytes from a job log, managed cancellation, and timeout-detach completion. Test jobs and logs were removed individually. Both debug and unsigned release APKs built, the Windows desktop suite passed 150 tests, and the Android host suite passed five tests; desktop and ARM64 Android Clippy passed with warnings treated as errors.

### Actual external APK deployment verification

28 December 2026: prepared two disposable manifest-only APKs with no code, activities or requested permissions, signed with the same existing SDK debug certificate. Via the refreshed ChatGPT Razr connector only (no ADB transport or phone UI), transferred v1 and v2 using receive_file; both 8,538-byte files matched their independent SHA-256 checks. Verified unique fixture package absent before test, then shell-UID pm install of v1 returned Success and package metadata versionCode 1/versionName 1.0. pm install -r of v2 returned Success and metadata versionCode 2/versionName 2.0. Exact package uninstalled, both specific staged APKs removed, package absence confirmed. Existing app/key/session unaffected. This verifies ordinary forward app installation/update through the full remote fileParams + Binder staging + Android package-manager path.

## Tunnel provisioning

Use a separately registered OpenAI Secure MCP Tunnel for the Android device; never reuse the desktop tunnel ID/key. The official runtime can be built for GOOS=android GOARCH=arm64 using the NDK and packaged as `android/prebuilt/arm64-v8a/libtunnel_client.so` (ignored generated binary; see the pinned build script below). The desktop application's existing tunnel configuration stays untouched.

Build the official runtime from a separate clean checkout of https://github.com/openai/tunnel-client at pinned commit 72a71696e39463b60e1b9a9eb87fe98d75c3aec1. Run `android/scripts/Build-AndroidTunnel.ps1 -SourceDirectory <checkout>` with Go 1.27.5 and the existing NDK. The script builds the narrow runtime entry point with native bionic DNS, 16 KiB ELF alignment, records build provenance, ELF metadata, actual Android dependency inventory and upstream notices under ignored prebuilt. The APK does not redistribute the upstream runtime unless this local build artifact is supplied. Upstream license report currently covers desktop platforms; any public Android distribution should independently validate the Android-specific dependency license notices.

The owner opens Settings, enters the dedicated tunnel ID, and uses Enter Android tunnel key to paste directly into a masked, screenshot-protected dialog. Saving writes a new final mode-0600 key file directly inside app-private storage (no staging file and no replacement of an existing key). Start enables the configured session. A document-picker import remains available as an alternative when a key file already exists. For an owner-authorised debug build with the key displayed on the PC, `android/scripts/Enter-AndroidTunnelKey.ps1` offers a masked PC prompt and streams the entered value directly over existing ADB stdin to the app's final private key file. It creates no temporary secret file, refuses overwrite/active-session entry, and verifies file size and mode 0600; the owner still starts the configured session in the app. On a debuggable development build, the Settings and import screens warn that an authorised ADB host can extract the credential. An owner-authorised alternative for development is `android/scripts/Import-AndroidTunnelKey.ps1 -KeyFile <dedicated downloaded runtime key file>`, which sends the local file directly through authenticated ADB stdin into the app-private directory (no key in command arguments, public phone storage, chat or logs). It refuses replacement of an existing key or import during an active session and verifies mode 0600 and byte count. This script does not enable the tunnel; owner must still configure its ID and Start the session in the app. The app stores the key with mode 0600 inside its own private storage and keeps backups disabled. This protects against ordinary other apps but does not make a debuggable app's key inaccessible to an authorised ADB host. It passes only the key-file path, no secret bytes in environment variables or argv. Forget removes the local key; revocation at the OpenAI portal remains necessary if the owner wants to invalidate the credential itself.

Status deliberately distinguishes the local MCP/helper and remote tunnel readiness. The app can run local smoke-test operations before the first authenticated control-plane poll completes; the single Connecting to tunnel status remains until both runtime readiness and a successful authenticated poll are verified. Health is sampled every five seconds, so an actual external tool call can complete a few seconds before Connected appears. On the v0.1.13 external transfer test the operation completed 1.7 seconds before the health status changed to Connected; subsequent component health reported HTTP 200, status ok, zero consecutive failures, successful poll timestamp, and current poll age within deadline.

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

- Host: native formatting, four remaining protocol/typed parameter tests and Clippy pass; twelve Java UID/session authorization checks, five audit-formatting and nine combined dashboard status checks pass. The old custom token tests were removed with the unused implementation.
- Android: debug and unsigned non-debug release APKs build using the existing SDK/NDK. Physical Android 17 Binder bootstrap, kernel caller authentication, one-helper-only rejection, app and helper process domains, typed/shell commands, fresh status and PFD screenshot verified. First migration attempt's attribution error diagnosed and fixed as above.
- External connector: independently connected Razr ChatGPT plugin successfully returned instructions, ping, helper status and Android version, and executed app-only screenshot, tap, swipe and Back. The existing Manta connector also passed its separate credential rotation and ping. Choose the intended device; the plugin/tunnel IDs and credentials are distinct.
- On 28 Dec at 14:07 GMT the owner disabled Wi-Fi, retained mobile data, and locked the screen. External ping/helper succeeded and screenshot was black as expected. This earlier transport test verified continuous ADB/Wi-Fi is not required. The Binder design preserves that property; current explicit device_info reports transport, interactive and lock state from normal Android APIs.
- UI: desktop plug/network icon, single Start/Stop with one combined status, running requests and newest-first formatted history, with tunnel ID/key and diagnostics behind Settings. Actual v0.1.9 handset hierarchy confirmed Stopped before start and Connected after authenticated poll plus helper attachment.
- Physical Stop on the v0.1.8 Binder session removed all four processes (MCP, tunnel, Java broker and Rust worker), private helper socket and recorded Session stopped. Installed v0.1.9 retaining the tunnel credential; direct launcher and complete smoke tests passed again. Force-stop of v0.1.9 also removed all four app/broker processes via death handling. Installed v0.1.10 and verified all 15 MCP tools, package listing and validated own-app launch, exact literal input in transient Settings search, private path and invalid argument rejection, new file creation, overwrite refusal, directory listing, byte-exact 1 MiB synthetic shared-file read via PFD and cleanup. Android-target Clippy and Debug/Release build passed. After refreshing the actual Razr ChatGPT connector, all 15 tools were discovered; externally delivered shell UID 2000, ping, helper_status, device_info (locked and Wi-Fi), list_packages (own package present), and synthetic shared-file create/list/read (exact 19 bytes) succeeded, with the fixture cleaned up. After the owner unlocked the phone, external device_info reported interactive/unlocked, launch_app opened Remote Control MCP and Android Settings, tap opened Settings search, and input_text entered the exact literal RCMCP test 100% ; (screen verified). The query was cleared and Remote Control MCP restored. All 15 tools have now been verified through the actual external connector. v0.1.11 removes the remaining swipe description approval phrase; tool descriptions are neutral and capability-focused. Non-debug signed deployment and older Android versions have not been tested.
