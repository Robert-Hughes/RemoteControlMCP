#[cfg(target_os = "android")]
#[path = "../jobs.rs"]
mod jobs;
#[cfg(target_os = "android")]
use base64::{Engine, prelude::BASE64_STANDARD};
#[cfg(target_os = "android")]
use remote_control_android::*;
use std::io;
#[cfg(target_os = "android")]
use std::{
    io::Read,
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(target_os = "android")]
fn run_fixed(program: &str, args: &[&str], limit: usize) -> io::Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/system/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout.take((limit + 1) as u64).read_to_end(&mut output)?;
        if output.len() > limit {
            return Err(io::Error::other("output too large"));
        }
        Ok(output)
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(io::Error::other("Android command failed"));
            }
            return reader
                .join()
                .map_err(|_| io::Error::other("reader failed"))?;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Android command timeout"));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(target_os = "android")]
fn run_shell(command: &str, timeout_ms: u32, peer_fd: std::os::fd::RawFd) -> io::Result<String> {
    struct Group(std::process::Child);
    impl Drop for Group {
        fn drop(&mut self) {
            // Kill the supervised process group even when the leader already exited.
            // This is best effort: deliberately daemonised children can escape a group.
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
            let _ = self.0.wait();
        }
    }
    fn nonblocking(fd: i32) -> io::Result<()> {
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn drain(reader: &mut impl Read, result: &mut Vec<u8>, truncated: &mut bool) -> io::Result<()> {
        let mut chunk = [0u8; 8192];
        // Bound work per iteration, even for a producer continuously flooding stdout.
        for _ in 0..16 {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(65536usize.saturating_sub(result.len()));
                    result.extend_from_slice(&chunk[..take]);
                    *truncated |= take < n;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    let child = Command::new("/system/bin/sh")
        .args(["-c", command])
        .env_clear()
        .env("PATH", "/system/bin:/system/xbin")
        .current_dir("/data/local/tmp")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let mut group = Group(child);
    let mut stdout = group.0.stdout.take().unwrap();
    let mut stderr = group.0.stderr.take().unwrap();
    nonblocking(stdout.as_raw_fd())?;
    nonblocking(stderr.as_raw_fd())?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut out_truncated = false;
    let mut err_truncated = false;
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms as u64);
    let outcome = loop {
        drain(&mut stdout, &mut out, &mut out_truncated)?;
        drain(&mut stderr, &mut err, &mut err_truncated)?;
        if let Some(status) = group.0.try_wait()? {
            break format!(
                "Exit code: {}",
                status.code().map_or("signal".into(), |n| n.to_string())
            );
        }
        let mut pollfd = libc::pollfd {
            fd: peer_fd,
            events: libc::POLLIN | libc::POLLRDHUP,
            revents: 0,
        };
        // Shutdown/EOF cancels in-flight commands when the owner stops the app.
        if unsafe { libc::poll(&mut pollfd, 1, 20) } > 0 {
            return Err(io::Error::other(
                "Shell cancelled: session connection closed or unexpected data",
            ));
        }
        if std::time::Instant::now() >= deadline {
            break "Timed out; process group terminated".into();
        }
    };
    drop(group);
    drain(&mut stdout, &mut out, &mut out_truncated)?;
    drain(&mut stderr, &mut err, &mut err_truncated)?;
    Ok(format!(
        "{outcome}\nstdout{}:\n{}\nstderr{}:\n{}",
        if out_truncated { " (truncated)" } else { "" },
        String::from_utf8_lossy(&out),
        if err_truncated { " (truncated)" } else { "" },
        String::from_utf8_lossy(&err)
    ))
}
#[cfg(target_os = "android")]
fn shared_existing(path: &str) -> io::Result<std::path::PathBuf> {
    if !valid_shared_path(path) {
        return Err(io::Error::other("Path outside supported shared storage"));
    }
    let canonical = std::fs::canonicalize(path)?;
    if !canonical.to_str().is_some_and(valid_shared_path) {
        return Err(io::Error::other(
            "Path resolves outside supported shared storage",
        ));
    }
    Ok(canonical)
}
#[cfg(target_os = "android")]
fn list_shared_files(path: &str, limit: u32) -> io::Result<String> {
    let path = shared_existing(path)?;
    serde_json::to_string(&file_core::inspect::list_directory(&path, limit)?)
        .map_err(io::Error::other)
}
#[cfg(target_os = "android")]
fn read_shared_file(path: &str, offset: u64, max_bytes: u32) -> io::Result<String> {
    use std::io::{Seek, SeekFrom};
    use std::os::unix::fs::OpenOptionsExt;
    let path = shared_existing(path)?;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Not a regular file"));
    }
    if offset > metadata.len() {
        return Err(io::Error::other("Offset beyond file length"));
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(max_bytes as u64).read_to_end(&mut bytes)?;
    let next = offset + bytes.len() as u64;
    Ok(serde_json::json!({"offset":offset,"next_offset":next,"size":metadata.len(),"eof":next>=metadata.len(),"data_base64":BASE64_STANDARD.encode(bytes)}).to_string())
}
#[cfg(target_os = "android")]
fn read_binary_file(path: &str, limit: u64) -> io::Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    if !valid_binary_path(path) {
        return Err(io::Error::other("Invalid binary path"));
    }
    let path = std::fs::canonicalize(path)?;
    if !path.to_str().is_some_and(valid_binary_path) {
        return Err(io::Error::other("Path resolves outside supported storage"));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Not a regular file"));
    }
    if metadata.len() > limit {
        return Err(io::Error::other("File exceeds requested byte limit"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("File grew beyond requested byte limit"));
    }
    Ok(BASE64_STANDARD.encode(bytes))
}
#[cfg(target_os = "android")]
fn create_shared_file(path: &str, data: &str) -> io::Result<String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let data = BASE64_STANDARD
        .decode(data)
        .map_err(|_| io::Error::other("Invalid base64"))?;
    if data.len() > 8192 {
        return Err(io::Error::other("File data too large"));
    }
    let given = std::path::Path::new(path);
    let parent = given
        .parent()
        .and_then(|p| p.to_str())
        .ok_or_else(|| io::Error::other("Invalid parent"))?;
    let target = shared_existing(parent)?.join(
        given
            .file_name()
            .ok_or_else(|| io::Error::other("Invalid filename"))?,
    );
    if !target.to_str().is_some_and(valid_shared_path) {
        return Err(io::Error::other("Invalid destination"));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&target)?;
    if let Err(error) = file.write_all(&data) {
        drop(file);
        let _ = std::fs::remove_file(&target);
        return Err(error);
    }
    Ok(serde_json::json!({"bytes_created":data.len()}).to_string())
}
#[cfg(target_os = "android")]
fn list_packages(include_system: bool) -> io::Result<String> {
    let mut args = vec!["package", "list", "packages"];
    if !include_system {
        args.push("-3");
    }
    let raw = run_fixed("/system/bin/cmd", &args, 128 * 1024)?;
    let text = String::from_utf8_lossy(&raw);
    let mut packages: Vec<_> = text
        .lines()
        .filter_map(|s| s.trim().strip_prefix("package:"))
        .filter(|s| valid_package(s))
        .collect();
    packages.sort_unstable();
    serde_json::to_string(&packages).map_err(io::Error::other)
}
#[cfg(target_os = "android")]
fn launch_app(package: &str) -> io::Result<String> {
    let raw = run_fixed(
        "/system/bin/cmd",
        &[
            "package",
            "resolve-activity",
            "--brief",
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.LAUNCHER",
            package,
        ],
        4096,
    )?;
    let text = String::from_utf8_lossy(&raw);
    let component = text
        .lines()
        .rev()
        .find(|s| {
            s.split_once('/').is_some_and(|(p, c)| {
                p == package
                    && !c.is_empty()
                    && c.bytes()
                        .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'.' | b'_' | b'$'))
            })
        })
        .ok_or_else(|| io::Error::other("No launcher activity found"))?;
    run_fixed("/system/bin/am", &["start", "-n", component], 4096)
        .map(|v| String::from_utf8_lossy(&v).trim().to_owned())
}
#[cfg(target_os = "android")]
fn stage_upload(
    reader: &mut impl Read,
    name: &str,
    size: u64,
    expected_hash: &str,
) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::{
        io::Write,
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        path::Path,
    };
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let dir = Path::new(UPLOAD_DIRECTORY);
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    if !metadata.is_dir() || metadata.uid() != SHELL_UID || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::other("Unsafe staging directory"));
    }
    let destination = dir.join(name);
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temp = Temp(dir.join(format!(".incoming-{}-{unique}", std::process::id())));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&temp.0)?;
    let mut remaining = size;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    while remaining > 0 {
        let n = (remaining as usize).min(buffer.len());
        reader.read_exact(&mut buffer[..n])?;
        file.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
    }
    file.flush()?;
    let actual = format!("{:x}", hash.finalize());
    if actual != expected_hash {
        return Err(io::Error::other("Transfer SHA-256 mismatch"));
    }
    drop(file);
    file_core::write_file::commit_creation(&temp.0, &destination)?;
    Ok(serde_json::json!({"path":destination,"size":size,"sha256":actual}).to_string())
}
#[cfg(target_os = "android")]
fn insert_line(
    request: file_core::contract::InsertFileRequest,
    position: file_core::contract::InsertFilePosition,
) -> io::Result<String> {
    let path = file_core::file_path::resolve_android_file(&request.path, true, true)
        .map_err(io::Error::other)?;
    serde_json::to_string(&file_core::insert_file::insert_file_blocking(
        request, path, position,
    ))
    .map_err(io::Error::other)
}
#[cfg(target_os = "android")]
fn execute(request: Request, allow_shell: bool, peer_fd: std::os::fd::RawFd) -> Response {
    if !request.validate() {
        return Response::error("out-of-range input");
    }
    let result = match request {
        Request::Status => return Response::ok("shell helper connected"),
        Request::DeviceInfo => run_fixed("/system/bin/getprop", &["ro.build.version.release"], 256)
            .map(|v| format!("Android {}", String::from_utf8_lossy(&v).trim())),
        Request::Tap { x, y } => run_fixed(
            "/system/bin/input",
            &["tap", &x.to_string(), &y.to_string()],
            1024,
        )
        .map(|_| "ok".into()),
        Request::Swipe {
            x1,
            y1,
            x2,
            y2,
            duration_ms,
        } => run_fixed(
            "/system/bin/input",
            &[
                "swipe",
                &x1.to_string(),
                &y1.to_string(),
                &x2.to_string(),
                &y2.to_string(),
                &duration_ms.to_string(),
            ],
            1024,
        )
        .map(|_| "ok".into()),
        Request::Key { key } => {
            run_fixed("/system/bin/input", &["keyevent", key.code()], 1024).map(|_| "ok".into())
        }
        Request::Screenshot => run_fixed("/system/bin/screencap", &["-p"], 10 * 1024 * 1024)
            .and_then(|v| {
                let signature = b"\x89PNG\r\n\x1a\n";
                let start = v
                    .windows(signature.len())
                    .position(|bytes| bytes == signature)
                    .ok_or_else(|| io::Error::other("screencap did not return PNG"))?;
                Ok(BASE64_STANDARD.encode(&v[start..]))
            }),
        Request::ListPackages { include_system } => list_packages(include_system),
        Request::LaunchApp { package } => launch_app(&package),
        Request::InputText { text } => {
            run_fixed("/system/bin/input", &["text", &text], 1024).map(|_| "ok".into())
        }
        Request::ListSharedFiles { path, limit } => list_shared_files(&path, limit),
        Request::ReadSharedFile {
            path,
            offset,
            max_bytes,
        } => read_shared_file(&path, offset, max_bytes),
        Request::ListDirectory { request } => list_shared_files(&request.path, request.limit),
        Request::FileInfo { request } => {
            let path = if matches!(request.path.as_str(), "/sdcard" | "/storage/emulated/0") {
                shared_existing(&request.path)
            } else {
                file_core::file_path::resolve_android_file(&request.path, false, false)
                    .map_err(io::Error::other)
            };
            path.and_then(|path| {
                serde_json::to_string(&file_core::inspect::file_info(&path)?)
                    .map_err(io::Error::other)
            })
        }
        Request::ReadBinaryFile { path, max_bytes } => read_binary_file(&path, max_bytes),
        Request::ReadFile { request } => {
            file_core::file_path::resolve_android_file(&request.path, false, true)
                .map_err(io::Error::other)
                .and_then(|path| {
                    serde_json::to_string(&file_core::read_file::read_file_blocking(request, path))
                        .map_err(io::Error::other)
                })
        }
        Request::WriteFile { request } => {
            file_core::file_path::resolve_android_file(&request.path, true, true)
                .map_err(io::Error::other)
                .and_then(|path| {
                    serde_json::to_string(&file_core::write_file::write_file_blocking(
                        request, path,
                    ))
                    .map_err(io::Error::other)
                })
        }
        Request::InsertBeforeLine { request } => {
            insert_line(request, file_core::contract::InsertFilePosition::Before)
        }
        Request::InsertAfterLine { request } => {
            insert_line(request, file_core::contract::InsertFilePosition::After)
        }
        Request::CreateSharedFile { path, data_base64 } => create_shared_file(&path, &data_base64),
        Request::Shell {
            command,
            timeout_ms,
        } => {
            if !allow_shell {
                return Response::error("Shell not enabled for this helper.");
            }
            run_shell(&command, timeout_ms, peer_fd)
        }
        Request::LaunchProcess { .. }
        | Request::ProcessStatus { .. }
        | Request::StopProcess { .. } => return Response::error("Expected job manager"),
        Request::StageUpload { .. } => return Response::error("Expected staged transfer stream"),
        Request::Stop => return Response::ok("stopping"),
    };
    match result {
        Ok(v) => Response::ok(v),
        Err(e) => Response::error(e.to_string()),
    }
}
fn main() -> io::Result<()> {
    #[cfg(target_os = "android")]
    if unsafe { libc::getuid() } != SHELL_UID {
        return Err(io::Error::other("helper must run as Android shell UID"));
    }
    #[cfg(not(target_os = "android"))]
    return Err(io::Error::other("Android only"));
    #[cfg(target_os = "android")]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.len() == 1 || args.get(1).is_some_and(|s| s == "--binder-start") {
            // Installed ELF path is package-managed and read-only. Discover sibling base.apk
            // from our own executable path; nothing needs to be supplied by the PC.
            let path = std::env::current_exe()?;
            let apk = path
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.parent())
                .ok_or_else(|| io::Error::other("Installed APK path not found"))?
                .join("base.apk");
            if !apk.is_file() {
                return Err(io::Error::other("Installed APK missing"));
            }
            if !detach()? {
                return Ok(());
            }
            let error = Command::new("/system/bin/app_process")
                .arg(format!("-Djava.class.path={}", apk.display()))
                .arg("/system/bin")
                .arg("--nice-name=remotecontrolmcp-helper")
                .arg("org.remotecontrolmcp.android.ShellBootstrap")
                .exec();
            return Err(error);
        }
        if args.get(1).is_some_and(|s| s == "--job-supervisor") {
            return jobs::supervise(
                args.get(2)
                    .ok_or_else(|| io::Error::other("Missing job directory"))?,
            );
        }
        if !args.get(1).is_some_and(|s| s == "--binder-worker") {
            return Err(io::Error::other("Binder worker/launcher mode required"));
        }
        // Worker is a subprocess of the authenticated shell-side Java Binder broker.
        // It accepts framed requests only on inherited stdin/stdout, no listening socket.
        let parent = unsafe { libc::getppid() };
        if parent <= 1
            || unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) } != 0
            || unsafe { libc::getppid() } != parent
        {
            return Err(io::Error::other("Binder broker not supervising worker"));
        }
        let deadline =
            boot_seconds().ok_or_else(|| io::Error::other("clock unavailable"))? + 24 * 60 * 60;
        let mut jobs = jobs::Jobs::new()?;
        let mut input = io::stdin().lock();
        let mut output = io::stdout().lock();
        loop {
            let request: Request = match read_frame(&mut input) {
                Ok(r) => r,
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            };
            if boot_seconds().is_none_or(|now| now >= deadline) {
                break;
            }
            let stopping = matches!(request, Request::Stop);
            let reply = if let Request::StageUpload {
                ref name,
                size,
                ref sha256,
            } = request
            {
                if !request.validate() {
                    return Err(io::Error::other("Invalid staged transfer"));
                }
                // Do not desynchronise the command stream on an early staging failure
                // (e.g. existing destination). Drain exactly this bounded payload.
                let mut limited = (&mut input).take(size);
                let result = stage_upload(&mut limited, name, size, sha256);
                if limited.limit() != 0 {
                    io::copy(&mut limited, &mut io::sink())?;
                }
                if limited.limit() != 0 {
                    return Err(io::Error::other("Incomplete staged transfer"));
                }
                match result {
                    Ok(v) => Response::ok(v),
                    Err(e) => Response::error(e.to_string()),
                }
            } else if matches!(
                request,
                Request::LaunchProcess { .. }
                    | Request::ProcessStatus { .. }
                    | Request::StopProcess { .. }
            ) {
                jobs.execute(request, libc::STDIN_FILENO)
            } else {
                execute(request, true, libc::STDIN_FILENO)
            };
            write_frame(&mut output, &reply)?;
            std::io::Write::flush(&mut output)?;
            if stopping {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "android")]
fn detach() -> io::Result<bool> {
    // Only after mutual authentication; single-threaded at fork.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    if pid > 0 {
        return Ok(false);
    }
    if unsafe { libc::setsid() } < 0 {
        return Err(io::Error::last_os_error());
    }
    let null = unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR) };
    if null < 0 {
        return Err(io::Error::last_os_error());
    }
    for fd in 0..=2 {
        if unsafe { libc::dup2(null, fd) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    if null > 2 {
        unsafe {
            libc::close(null);
        }
    }
    Ok(true)
}
