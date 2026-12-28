#[cfg(target_os = "android")]
use base64::{Engine, prelude::BASE64_STANDARD};
#[cfg(target_os = "android")]
use remote_control_android::*;
use std::io;
#[cfg(target_os = "android")]
use std::{
    io::{BufRead, Read},
    net::{SocketAddr, TcpStream},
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
fn execute(request: Request) -> Response {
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
        let mut secret = String::new();
        io::stdin().lock().read_line(&mut secret)?;
        let secret = secret.trim();
        if !valid_secret(secret) {
            return Err(io::Error::other("invalid setup secret"));
        }
        let mut socket = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], IPC_PORT)),
            Duration::from_secs(3),
        )?;
        socket.set_write_timeout(Some(Duration::from_secs(8)))?;
        socket.set_read_timeout(Some(Duration::from_secs(25 * 60 * 60)))?;
        authenticate_server(&mut socket, secret)?;
        let deadline =
            boot_seconds().ok_or_else(|| io::Error::other("clock unavailable"))? + 24 * 60 * 60;
        if std::env::args().any(|a| a == "--detach") && !detach()? {
            return Ok(());
        }
        loop {
            let request: Request = read_frame(&mut socket)?;
            if boot_seconds().is_none_or(|now| now >= deadline) {
                break;
            }
            let stopping = matches!(request, Request::Stop);
            let reply = execute(request);
            write_frame(&mut socket, &reply)?;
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
