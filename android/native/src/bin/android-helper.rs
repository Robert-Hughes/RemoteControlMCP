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
        Request::Shell {
            command,
            timeout_ms,
        } => {
            if !allow_shell {
                return Response::error("Shell not enabled for this helper.");
            }
            run_shell(&command, timeout_ms, peer_fd)
        }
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
            let reply = execute(request, true, libc::STDIN_FILENO);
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
