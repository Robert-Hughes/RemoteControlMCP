## Android-specific instructions

Android MCP tools only operate while the owner has enabled this session. `helper_status` checks that the authenticated ADB shell helper is attached. `device_info` reports Android version, active network transport and interactive/device/keyguard lock state through ordinary app APIs. Screen/input (`screenshot`, `tap`, `swipe`, `key`, `input_text`), `list_packages`, `launch_app`, process and file tools operate via the authenticated shell helper. Android protects secure surfaces and locked/off-screen content.

### Android shell and managed processes

- `shell` runs short Android commands as ADB shell UID 2000 (not root), subject to Android permissions and SELinux. Timeout is 1–30000 ms; stdout and stderr are bounded to 64 KiB per stream.
- Discover services with `cmd -l` and commands with `cmd <service> help`. Use [Android Debug Bridge (ADB)](https://developer.android.com/tools/adb) and [dumpsys](https://developer.android.com/tools/dumpsys) for official command guidance. Check machine-specific instructions below for verified device-specific usage.
- `launch_process` starts a literal executable and argument array (choose `/system/bin/sh` explicitly for shell syntax). Default working directory is `/data/local/tmp`. It supports detached work, a 1–30000 ms foreground timeout, and stop/detach timeout actions. `process_status` and `stop_process` address managed jobs within the active session only; up to 8 concurrent and 32 launched jobs per session.
- Managed job output files remain separately accessible. Each stream retains up to 8 MiB; inline tails default to 16 KiB, capped at 64 KiB. Session Stop cancels supervised process groups but cannot undo completed changes or guarantee termination of deliberately daemonised descendants.

### Android file behaviour

- Use absolute permitted paths under shared storage (`/sdcard` or `/storage/emulated/0`). Typed mutations cannot access Android/data or Android/obb, private app storage, or other protected paths. Typed reads also allow staged uploads and known managed job logs. Path checks and ordinary shell UID/SELinux permissions still apply.
- Line editing uses the common guarded line contract; each text/compare/insert field is limited to 256 KiB. `read_shared_file` remains the chunked compatibility tool (up to 1 MiB per read); `create_shared_file` exclusively creates a new file with at most 8192 decoded bytes.
- `read_binary_file` returns native image or embedded resource content with a hard platform limit of 10 MiB.
- `receive_file` downloads into the dedicated shell staging directory `/data/local/tmp/remote-control-mcp-uploads`; supply a safe basename or exact permitted staging path. This delivers a file, not an automatic APK deployment.

### Local device guidance

Machine-specific guidance, when configured, is appended below from the app-private LOCAL.md startup snapshot. It is returned by this tool even when Manta is offline; it is not located in Android public shared storage or a readable desktop checkout. A fresh Start session loads the current copy. Read the appended guidance once after restarting a session or updating the local instructions.
