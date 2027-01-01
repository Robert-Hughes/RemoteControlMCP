# Android extension

## Current status (30 December 2026)

Android v0.1.20 (versionCode 21, arm64, API 28 minimum) is installed and verified on the Motorola Razr Fold running Android 17. The separate ChatGPT developer apps/tunnels are **Remote Control MCP - Razr** (26 tools) and **Remote Control MCP - Manta** (11 tools). Each has its own registration and restricted Tunnels Read + Use runtime credential. The Manta desktop app remains independent; see [desktop setup](DEVELOPER_SETUP.md).

The owner chose the SDK debug-signed development APK for now. A non-debuggable, independently signed release builds but has not been physically installed. Older Android versions are not yet validated. Initialization now embeds the approved Android device badge (distinct from the desktop badge) as standard serverInfo.icons metadata; the native app icon is unchanged. Actual local MCP initialize responses on both platforms were verified byte-for-byte against the respective 256x256 PNG, with identifiers and tool counts unchanged. Client icon rendering is independently controlled by the client.

## Architecture and security

- Ordinary app UID: Java owner UI/foreground service, audit, native Rust rmcp server and upstream Go tunnel runtime. Streamable HTTP binds only to a mode-0600 Unix socket in a mode-0700 app-private session directory (normally /data/user/0/org.remotecontrolmcp.android/files/session/mcp.sock). Separate private health socket for diagnostics.
- Shell UID 2000: the packaged native helper discovers its sibling base.apk, detaches from ADB, launches the Java app_process Binder broker and on demand the Rust worker. No tunnel credential, root privilege or network listener.
- The shell broker discovers the bootstrap ContentProvider via trusted package/activity-manager services and checks package UID. Provider checks Binder calling UID 2000, active owner session, one attachment. Broker callbacks check exact ordinary app UID; root/unrelated UIDs refused. Provider DUMP permission is defense-in-depth. App relay connects to private helper.sock with SO_PEERCRED checking app UID.
- Request JSON bound 4 MiB, response frame 16 MiB. Both directions use ParcelFileDescriptor pipes across Binder; independent input-stream length supports up to 100 MiB of staged binary upload. Native worker validates typed operations again.
- Explicit Start; Stop in app and persistent foreground notification. Sessions have no fixed duration (v0.1.21 onward); they remain active until explicitly stopped or interrupted, never auto-start after reboot, and use START_NOT_STICKY. Binder death and parent-death signals supervise processes; Stop/death closes worker control pipes. Continuous PC, Wi-Fi or ADB is not required after bootstrap. Notification permission/channel must remain enabled; an owner Stop, OS/app termination, reboot, update or unrecoverable helper loss still requires explicit recovery. The independent 24-hour per-job safety ceiling remains; it does not expire the session.
- Normal permissions: INTERNET, ACCESS_NETWORK_STATE, foreground service and notifications. No root, accessibility, all-files special permission, VPN, camera, contacts, microphone or SMS permission. Shell helper has ordinary ADB shell capabilities, constrained by Android/SELinux. Not a complete ADB host, nor a bypass of lock screen or secure surfaces.
- UI: one Start/Stop and combined status, running operations, newest-first history. Settings holds tunnel ID/key and diagnostics. Capped local UI audit records timestamps, fixed operation names and outcomes; detailed operation diagnostics use the same Rust request logger as desktop, in app-private files/request-log.jsonl (see below). Screen/image payloads, keys and signed URLs are not logged.

~~~text
OpenAI Secure MCP Tunnel
          | outbound HTTPS
 ordinary Android app UID
 Go runtime <-> private Unix HTTP <-> Rust MCP
                                  <-> private Unix relay
                                          |
                             authenticated Binder + PFD
                                          |
 shell UID 2000         Java app_process broker
                                  <-> Rust worker
                                  <-> managed job supervisors
~~~

## Build, install and start

Prerequisites: JDK 17, Android SDK 36, NDK 30.0.16248370, Rust stable target aarch64-linux-android, existing Gradle wrapper 8.11.1. For the upstream runtime use Go 1.27.5 and existing NDK; no extra SDK needed on established Manta setup.

Build official tunnel client from a separate clean upstream checkout (https://github.com/openai/tunnel-client, v0.0.23 commit 72a71696e39463b60e1b9a9eb87fe98d75c3aec1):

~~~powershell
.\android\scripts\Build-AndroidTunnel.ps1 -SourceDirectory <checkout>
cd android
.\gradlew.bat assembleDebug --offline
adb install -r app\build\outputs\apk\debug\app-debug.apk
~~~

Generated runtime: ignored android/prebuilt/arm64-v8a/libtunnel_client.so. The script records Bionic DNS and 16 KiB ELF alignment, build provenance, Android dependency inventory and upstream licence notices. Server/helper are extracted executables in the package-managed native library directory. No credentials or generated runtime binary committed. Public distribution requires separate Android dependency/licence review.

For release, build assembleRelease and run android/scripts/Sign-AndroidRelease.ps1 -Keystore <owner-controlled-keystore>; it prompts for password, checks non-debuggability and verifies signature. Preserve the signing key securely. Use the same signing identity for normal in-place updates. Switching from debug to independent release requires uninstalling development package first and reprovisioning key; do not uninstall for ordinary updates.

1. Configure Razr dedicated tunnel ID/key if needed (below); open Remote Control MCP, grant notifications if requested, tap **Start session**. Owner may authorize the same Start action via existing ADB while unlocked; never bypass a lock screen.
2. While waiting for helper, app displays the exact current package-installed command. Copy it into any authorized ADB terminal:

   ~~~text
   adb shell <current nativeLibraryDir>/libandroid_helper.so
   ~~~

   No arguments, helper secret, run-as, checkout dependency or PC script needed. The path changes after app updates. Optional android/scripts/Start-AndroidHelper.ps1 discovers it from pm path org.remotecontrolmcp.android and targets the uniquely recognized Razr or explicitly supplied serial. Use adb -s <serial> for multiple devices.

3. Await **Connected** (authenticated helper and tunnel readiness). Local MCP can respond while Connecting to tunnel because health is sampled every five seconds. A successful external call may precede the next display update.
4. Stop in app or notification. Reboot, app update, explicit Stop or unrecoverable helper disconnection requires fresh Start and ADB bootstrap. Do not reuse an old helper across sessions. Normal Wi-Fi/mobile-data changes and lock do not require new helper if session survives.
5. Debug-only local regression: android/scripts/Test-AndroidMcp.ps1 -ExpectHelper -ExpectShell -ExpectParity -ExpectLineFiles. Optional -ExpectIcon verifies the exact embedded device badge. -ExpectMaxLineFiles and -ExpectSymlinkCheck test large edits and symlink rejection; -SkipParityProcessTests skips repeated job fixtures. This run-as test is not needed for production startup.

### ChatGPT connector permissions (owner preference)

Rob chose Always allow for all tools in the ChatGPT Remote Control MCP - Razr app on 29 December 2026, matching his existing Remote Control MCP - Manta tool permissions. This is a user-selected ChatGPT connector setting, not an Android permission, not a requirement for other installations, and not a replacement for the app's separate owner-controlled Start/Stop session or Binder helper bootstrap. The per-app Motorola battery exception is also separate.

### Battery management on Motorola / OEM Android

Before relying on unattended access, allow Remote Control MCP to run in the background. On Razr Fold Android 17: **Settings > Battery > Manage background apps > Background use > Smart use**, select Remote Control MCP and choose **Always allow**. If Battery Care has already restricted it, use the warning's Settings action or the restricted-app list and change this package to Always allow. Keep the global management and adaptive battery settings unchanged; apply the exception only to this app. [Motorola instructions](https://help.motorola.com/hc/5536/17/global/en-us/CGd0e521.html).

On 29 December 2026 Motorola Battery Care posted "High battery consumption" and explicitly stated that Remote Control MCP's background activity had been restricted. The foreground service/tunnel had stopped even though Android estimated just 6.85 mAh from the package over 12h35m on battery (about 0.12% of capacity), 2m17s attributed CPU, no app wake lock, and 11h4m foreground-service time. The precise OEM threshold is not exposed; do not infer a CPU or wake-lock leak from the notification. The owner selected Always allow; read-only ADB then verified RUN_ANY_IN_BACKGROUND: allow, standby bucket 5 and org.remotecontrolmcp.android in the user device-idle allowlist. On other vendors use the equivalent app-specific unrestricted background setting as needed. After a restriction interrupts a session, explicitly Start again and bootstrap the helper as usual; the exception does not auto-start a session. Check actual external ping and monitor battery performance after deployment.

## Device-specific instructions

The Android and desktop servers use the same Rust `src/instruction_catalog.rs` composition and startup loader: common embedded `instructions/GENERAL.md`, an embedded platform-specific document (`instructions/ANDROID.md` or `instructions/DESKTOP.md`), and a runtime `LOCAL.md` snapshot. Desktop keeps its existing checkout-local file and task-specific directory. Android reads its own app-private `/data/user/0/org.remotecontrolmcp.android/files/LOCAL.md` on Start session, independently of Manta. Missing, empty, invalid UTF-8 or over-64-KiB Android local files leave general Android guidance available, with a warning in the local diagnostics.

Rob's **master** Razr local instructions are maintained in his private Manta Sysadmin repository at `android/files/remote-control-mcp/LOCAL.md`; the phone is a deployed copy. Device-specific verified commands (volume, brightness, read-back caveats) belong there rather than a new compiled tool or hardcoded cookbook. No credentials, account data or private keys belong in this document.

For the existing debuggable installation, an authorised ADB host can stream the master directly into app-private storage, verify SHA-256 and mode 0600, and atomically replace only LOCAL.md. On Manta:

~~~powershell
cd D:\Programming\Internet\RemoteControlMCP
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\android\scripts\Deploy-AndroidLocalInstructions.ps1 -SourcePath D:\Sysadmin\WIN11\android\files\remote-control-mcp\LOCAL.md
~~~

Specify `-Serial <verified-device-serial>` when needed; the default selects a unique recognised Razr from authorised ADB devices. The script uses a temporary file inside the app's own files directory, checks exact bytes before rename, and removes any temporary copy. It never reads or writes the tunnel key or preferences and requires no APK rebuild. Non-debuggable releases do not support ordinary ADB run-as; this development deployment route is intentionally not a public-storage import mechanism.

Restart the Android session after editing (via the UI and fresh helper bootstrap, or the ADB session control wrapper below), then call `get_instructions` again. It returns the complete common, platform and local text (also as structured `instructions`) over the Razr MCP tunnel without needing Manta online. The shell tool description directs agents to `cmd -l`, `cmd <service> help`, the [official ADB guide](https://developer.android.com/tools/adb) and [dumpsys](https://developer.android.com/tools/dumpsys). Tool metadata changes require refresh of the relevant ChatGPT connector tools; local edits do not. On 29 December 2026 both existing connector registrations were refreshed successfully in the ChatGPT platform UI, retaining Rob's Allow all setting. An existing conversation can still hold cached tool descriptions; a fresh get_instructions call returns the active server snapshot.


### Headless session control from an authorised ADB host

Android v0.1.19 adds explicit Start and Stop broadcasts to the existing private foreground-service lifecycle. The receiver requires Android's DUMP permission (normally ADB shell/system), and the service remains non-exported. No new remote MCP tool, listener, automatic start, or tunnel key is introduced. ADB Start reads the existing saved tunnel configuration, uses the same notification, helper authentication and Stop cleanup as the UI, and rejects partial tunnel configuration. Stop is idempotent.

```sh
adb shell am broadcast --receiver-foreground -a org.remotecontrolmcp.android.START_SESSION -n org.remotecontrolmcp.android/.SessionReceiver
adb shell am broadcast --receiver-foreground -a org.remotecontrolmcp.android.STOP_SESSION -n org.remotecontrolmcp.android/.SessionReceiver
```

The broadcast result -1 acknowledges acceptance, not a ready session. After Start, wait for the private listener and run the current packaged helper as before. On the existing Windows development setup use the wrapper, which selects the uniquely recognised authorised Razr, verifies service state, starts the helper, and verifies its authentication when ADB run-as is available:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\android\scripts\Control-AndroidSession.ps1 -Action Restart
```

Use `-Action Start` or `-Action Stop` for individual operations and `-Serial` if needed. Verify actual external `ping` and `helper_status` after the tunnel reconnects. Android background restrictions or notification permission can still prevent Start; keep the per-app battery exception documented below. No unlocking or starting an activity is needed after the phone has been unlocked once since boot. ADB-authorised control does not bypass keyguard or secure surfaces.

30 December: in-place v0.1.19 install retained the existing credential and LOCAL.md byte-for-byte. ADB stop removed the service and socket; restart restored the helper and tunnel with the foreground activity unchanged and the phone dozing. An unrelated action and a START broadcast sent as the ordinary Waker app UID were refused. The Waker guidance was returned by the external get_instructions tool. v0.1.20 also guards the AttributionSource PID setter at its API 34 introduction (same Android 17 behavior); Android lint then passed, with only pre-existing warnings. Older Android versions remain untested.


## Dedicated tunnel and key

Use Razr-specific registration and restricted runtime credential, never Manta's. In Settings choose Enter Android tunnel key and paste directly into masked screenshot-protected dialog. Key saved only in final app-private mode-0600 file (normally files/tunnel.key), no temporary plaintext or secret argv/environment values. Document picker can import an existing key file.

For authorized debug development, android/scripts/Enter-AndroidTunnelKey.ps1 offers a masked PC prompt streaming directly over ADB stdin to final private file; android/scripts/Import-AndroidTunnelKey.ps1 -KeyFile <dedicated key file> handles an existing downloaded key. Both refuse overwrite or entry while active and verify final mode/size; neither starts session. Settings warn authorized ADB can extract debug APK private data via run-as; use dedicated revocable key. Non-debug release removes ordinary run-as extraction. Keep keys outside Git, sync, chat and logs. Forget removes local key; platform revocation invalidates credential.

App launches tunnel child as ordinary UID after private listener ready with these placeholders:

~~~text
run
--control-plane.tunnel-id=<dedicated Razr tunnel ID>
--control-plane.api-key=file:<private key file>
--mcp.server-url=channel=main,url=http://localhost/mcp,unix-socket=<private mcp.sock>
--health.unix-socket=<private health.sock>
--control-plane.poll-channel=main
--harpoon.hosts-include-loopback=false
--harpoon.hosts-include-private=false
--mcp.oauth-discovery=disabled
--log.http-raw-unsafe=false
--log.format=json
~~~

Parent-death signal supervises runtime; no raw tunnel logs or Harpoon targets retained. Runtime readiness /readyz (HTTP 200) differs from authenticated polling /health/control-plane (component JSON last successful poll, zero failures, poll age within deadline; no query parameter). Neither alone proves delivery; verify actual connector ping. If helper disconnects, Stop and Start again rather than launching duplicates.

## Tools (26)

| Capability | Tools | Scope / bounds |
|---|---|---|
| Local status | get_instructions, ping, device_info | Ordinary app APIs: Android release, active network transport, interactive state, device/keyguard lock; no network identifiers |
| Helper status | helper_status | Authenticated helper health |
| Screen/input | screenshot, tap, swipe, key, input_text | Screenshot PNG max 10 MiB; secure surfaces protected; coordinates 0–8192, swipe 1–3000 ms; fixed navigation/media keys; literal printable ASCII max 512 chars, reserved %s excluded |
| Apps | list_packages, launch_app | Third-party default (optional system packages); validated launcher activity |
| Process | shell, launch_process, process_status, stop_process | Shell UID 2000; short shell commands 1–30000 ms, 64 KiB each output; managed jobs below |
| File inspection | list_directory, file_info | Up to 500 immediate entries, type/size/time |
| Text files | read_file, write_file, insert_before_line, insert_after_line | Shared exact logical-line contract below |
| Native binary/transfer | read_binary_file, receive_file | Native MCP image or embedded resource max 10 MiB; staged ChatGPT upload max 100 MiB |
| Compatibility | list_shared_files, read_shared_file, create_shared_file | Existing shared-storage API retained; read chunk max 1 MiB and exclusive create max 8192 decoded bytes |

Android mutations restricted to shared storage (/sdcard or /storage/emulated/0), excluding Android/data and Android/obb; typed reads additionally allow staged uploads and known managed job logs. Canonical parent checks, final symlink rejection for text edits and no-follow opens protect path scope. Shell escape hatch separately bounded by shell UID/OS limits. Client policies govern tool invocation independently.

### Shared implementation and process behavior

Desktop and Android share src/protocol.rs, src/process_contract.rs, src/file_transfer.rs, src/binary_content.rs, src/request_log.rs, src/instruction_catalog.rs and src/file_core (schemas, path/range validation, line read, guarded replacement/insert, atomic staging, inspection). Desktop retains GUI/audit/timeouts and host path conventions; Android uses same algorithms inside authenticated shell worker with platform path policy and SELinux-compatible no-overwrite publish.

- Line tools use 1-based inclusive ranges up to 500 lines, 256 KiB limits for text/guard/replacement. Number prefixes are presentation only. Exact expected_text or expected_anchor_text guards reject stale content; untouched bytes, BOM, CRLF/LF and final newline conventions preserved. Creation requires create_if_missing=true, range 1–1 and empty expected_text; atomic publication refuses overwrite.
- receive_file uses OpenAI fileParams: connector rewrites available input into authorized HTTPS reference. Common code validates known OpenAI host, DNS, redirects and byte bound, streams SHA-256 without recording signed URLs. Android ordinary-UID download streams over Binder to mode-0700 shell-owned /data/local/tmp/remote-control-mcp-uploads; length/hash rechecked, final mode-0600 file atomically published by renameat2 RENAME_NOREPLACE. Supply safe basename or exact staging path. Explicit pm install or pm install -r can later install/update the correctly signed staged APK; Android package-manager rules apply.
- read_binary_file uses shared MIME/resource formatting: native images or embedded resources. Android max 10 MiB to fit base64 and JSON into 16 MiB PFD frame; desktop limit separate.
- launch_process uses literal executable/argument array, no implicit shell (choose /system/bin/sh with -c when needed). Shell UID, default /data/local/tmp, defined ordinary shell environment, null stdin. Foreground timeout 1–30000 ms (30 s default); timeout_action detach allows work to continue after return or stop cancels; detached jobs can set a stop timeout. process_status and stop_process address only PIDs managed in the active session.
- Native managed job supervisors hold inherited control pipes, cancel process groups on session/worker loss, deadline or explicit cancellation. Max 8 simultaneous and 32 launched jobs per session. Logs persist under /data/local/tmp/remote-control-mcp-jobs/session-.../<job>/stdout.log, stderr.log, status.json; each stream retains up to 8 MiB, excess drained. Inline tails default 16 KiB, max 64 KiB. Stop cannot undo completed changes; deliberately daemonised descendants may escape group cleanup.

### Shared request diagnostics

Version 0.1.16 introduced the common request-boundary JSONL logger. Android's lightweight UI audit remains in files/audit.log (with audit.old rotation); detailed requests are in files/request-log.jsonl and files/request-log.old.jsonl, app-private under the ordinary app UID with mode 0600. These are not helper or tunnel logs and are not shared storage. For authorized debug troubleshooting, use ADB run-as org.remotecontrolmcp.android to read only the needed records; do not read tunnel.key. Version 0.1.17 refined token recognition so ordinary managed-job output paths remain visible. See the [common logging contract](../README.md#shared-request-diagnostics-desktop-and-android) for fields, bounds, rotation, redaction and failure semantics.

### Razr Android 17 shell volume / brightness observations (29 December 2026)

These are device-specific observations from Rob's actual assistant trials, not general Android guarantees. Use read-back rather than trusting a successful shell exit code.

- Media volume is stream 3, observed range 0..15. `cmd media_session volume --stream 3 --set 8` returned exit 0 but `cmd media_session volume --stream 3 --get` still showed 5/15. `cmd audio set-volume 3 8` did change the value to 8, confirmed with the same read-back.
- Voice call volume is stream 0; the active call route observed a 1..15 range. `cmd audio set-volume 0 <n>` changed the active voice call volume, confirmed by `cmd media_session volume --stream 0 --get`. Do not assume the media stream controls call audio or that the range is identical for every route.
- `cmd display get-brightness --unit percentage` and the corresponding `cmd display set-brightness` command with `--unit percentage` were verified on this Razr. Read the same display value back after setting.


The `Test-AndroidMcp.ps1` smoke script also supports `-ExpectParity -ExpectLineFiles -InstructionsOnly -ExpectLocalInstructionsPath <master-file>` to inspect the live private MCP endpoint's exact tool list, shell description and complete common/platform/local response, without UI input or changing device state.

## Verified behavior and design history

- 29 December 2026, v0.1.18 shared instruction loader deployed in place on Razr and desktop; both actual external get_instructions calls include common, correct platform and machine-specific guidance. Razr master copied twice via atomic ADB run-as deployment; exact SHA-256/mode0600 and retained app data verified, no rebuild required for local-only edits. Live tools/list confirmed the updated shell metadata and unchanged 26-tool set. 159 desktop / 32 Android host tests and strict lint passed; signed debug and unsigned release APKs built.

- Physical Android 17 and actual external connector: all 26 tools discovered; device info, screenshot/tap/swipe/Back on own app, package launch and exact literal text, shell UID 2000, timeout/cancel, detached completion and native binary output verified. Earlier Stop and force-stop cleanup of Binder processes verified. Screen locked/off returns black screenshot; non-screen tools still work. Real mobile-data walk without ADB while using normal playback succeeded.
- Actual fileParams transfer on both devices: 1 MiB exact SHA-256 and mode0600 stage. v0.1.14 request PFD path reverified by 56-byte actual upload/hash and typed read. Connector-only APK deployment test passed using two same-signature disposable 8,538-byte APKs: pm install v1, pm install -r v2, package metadata, uninstall, without ADB or phone UI.
- Shared file-core external tests produced byte-identical 33-byte CRLF result on both devices from UTF-8 fixture; stale guard, replace/inserts, listing/metadata/native binary confirmed. Android local 256 KiB creation and one 512 KiB combined compare+replace passed; real out-of-scope symlink rejected by typed read/metadata tools. All synthetic fixtures removed. Latest 152 desktop and 25 Android-host tests, strict Clippy both targets, debug and unsigned release build passed.
- Design history: initial authenticated TCP/HMAC prototype retired. Actual enforcing Razr SELinux probe denied direct app↔shell Unix connectto both ways, Binder allowed; kernel identity checks removed shared helper tokens. Standalone shell provider attribution rejected until IActivityManager.getContentProviderExternal with true shell AttributionSource was used. Android shell-owned hardlink publication returned EACCES; RENAME_NOREPLACE fixed it without weakening exclusivity. Earlier versions are historical only.
- Future bootstrap option: on-device ADB client could intentionally pair through Android wireless debugging and invoke same bundled launcher. Not implemented; Binder does not need it after launch. Today after reboot/restart use established authorized ADB. Non-debug deployment and other Android versions remain unverified.