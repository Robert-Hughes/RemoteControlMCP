// Session-owned process supervisor. Its control pipe closes when the authenticated worker
// exits (even on SIGKILL), so it can terminate the process group independently of that worker.
use remote_control_android::{process_contract::*, *};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::fd::AsRawFd,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_JOBS: usize = 32;
const MAX_RUNNING: usize = 8;
fn result(status: LaunchProcessStatus, error: Option<String>) -> LaunchProcessResult {
    LaunchProcessResult {
        status,
        error,
        pid: None,
        exit_code: None,
        stdout: None,
        stderr: None,
        stdout_file: None,
        stderr_file: None,
    }
}
fn response(value: LaunchProcessResult) -> Response {
    match serde_json::to_string(&value) {
        Ok(s) => Response::ok(s),
        Err(_) => Response::error("Could not serialize process status"),
    }
}
fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder.create(path)
}
fn verify_private_dir(path: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != SHELL_UID || m.mode() & 0o077 != 0 {
        return Err(io::Error::other("Job directory not shell-owned/private"));
    }
    Ok(())
}
fn open_new(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}
fn save_status(path: &Path, status: &LaunchProcessResult) -> io::Result<()> {
    let temp = path.join("status.new");
    let mut file = open_new(&temp)?;
    serde_json::to_writer(&mut file, status).map_err(io::Error::other)?;
    file.flush()?;
    fs::rename(temp, path.join("status.json"))
}
fn load_status(path: &Path) -> io::Result<LaunchProcessResult> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path.join("status.json"))?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Invalid job status"));
    }
    serde_json::from_reader(file.take(16 * 1024)).map_err(io::Error::other)
}
fn tail(path: Option<&str>, limit: u64) -> Option<String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path?)
        .ok()?;
    let m = file.metadata().ok()?;
    if !m.is_file() {
        return None;
    }
    file.seek(SeekFrom::Start(m.len().saturating_sub(limit)))
        .ok()?;
    let mut buf = Vec::new();
    file.take(limit).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}
fn poll(fd: i32, millis: i32) -> bool {
    let mut descriptor = libc::pollfd {
        fd,
        events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
        revents: 0,
    };
    let result = unsafe { libc::poll(&mut descriptor, 1, millis) };
    result > 0 || (result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted)
}
struct Group(Child);
impl Drop for Group {
    fn drop(&mut self) {
        // Includes descendants that stay in the process group; deliberately daemonised
        // children may escape, just as for the immediate shell tool.
        unsafe {
            libc::kill(-(self.0.id() as i32), libc::SIGKILL);
        }
        let _ = self.0.wait();
    }
}
struct Capture<R> {
    pipe: R,
    file: File,
    written: u64,
    truncated: bool,
}
impl<R: Read + AsRawFd> Capture<R> {
    fn new(pipe: R, file: File) -> io::Result<Self> {
        let fd = pipe.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            pipe,
            file,
            written: 0,
            truncated: false,
        })
    }
    fn drain(&mut self) -> io::Result<()> {
        let mut buf = [0u8; 8192];
        for _ in 0..32 {
            match self.pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let keep = n.min(MAX_JOB_OUTPUT.saturating_sub(self.written) as usize);
                    self.file.write_all(&buf[..keep])?;
                    self.written += keep as u64;
                    self.truncated |= keep < n;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
/// Invoked by the worker as a subprocess with private inherited control pipe.
pub fn supervise(directory: &str) -> io::Result<()> {
    let path = Path::new(directory);
    verify_private_dir(path)?;
    let mut control = io::stdin().lock();
    let request: LaunchProcessRequest = read_frame(&mut control)?;
    if !valid_launch_request(&request) {
        return Err(io::Error::other("Invalid process request"));
    }
    let stdout = path.join("stdout.log");
    let stderr = path.join("stderr.log");
    let out = open_new(&stdout)?;
    let err = open_new(&stderr)?;
    // The supervisor caps only captured output; the child retains its normal filesystem limits.
    let mut cmd = Command::new(&request.process_name);
    cmd.args(request.arguments.as_deref().unwrap_or_default())
        .env_clear()
        .current_dir(
            request
                .working_directory
                .as_deref()
                .unwrap_or("/data/local/tmp"),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if request.environment.inherit {
        // Deliberately expose a defined shell environment, never app/tunnel credentials.
        cmd.env("PATH", "/system/bin:/system/xbin")
            .env("HOME", "/data/local/tmp")
            .env("TMPDIR", "/data/local/tmp");
    }
    for (key, value) in &request.environment.variables {
        if let Some(v) = value {
            cmd.env(key, v);
        } else {
            cmd.env_remove(key);
        }
    }
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            save_status(
                path,
                &result(
                    LaunchProcessStatus::LaunchProcessFailed,
                    Some(e.to_string()),
                ),
            )?;
            return Ok(());
        }
    };
    let mut group = Group(child);
    let mut out = Capture::new(group.0.stdout.take().unwrap(), out)?;
    let mut err = Capture::new(group.0.stderr.take().unwrap(), err)?;
    let mut state = result(LaunchProcessStatus::Detached, None);
    state.pid = Some(group.0.id());
    state.stdout_file = Some(stdout.to_string_lossy().into_owned());
    state.stderr_file = Some(stderr.to_string_lossy().into_owned());
    save_status(path, &state)?;
    // Independent per-job safety ceiling, not an owner-session expiry.
    let deadline = boot_seconds().unwrap_or(0) + 24 * 60 * 60;
    let timeout = if request.detached && request.timeout_action == Some(TimeoutAction::Stop) {
        request
            .timeout_ms
            .map(|n| Instant::now() + Duration::from_millis(n))
    } else {
        None
    };
    loop {
        out.drain()?;
        err.drain()?;
        if let Some(exit) = group.0.try_wait()? {
            state.status = LaunchProcessStatus::Completed;
            state.exit_code = exit.code();
            break;
        }
        if poll(libc::STDIN_FILENO, 25)
            || boot_seconds().is_none_or(|now| now >= deadline)
            || timeout.is_some_and(|end| Instant::now() >= end)
        {
            state.status = LaunchProcessStatus::TimedOutStopped;
            break;
        }
    }
    drop(group);
    out.drain()?;
    err.drain()?;
    if out.truncated || err.truncated {
        state.error = Some(format!(
            "Captured output capped at {} bytes per stream (stdout truncated: {}, stderr truncated: {})",
            MAX_JOB_OUTPUT, out.truncated, err.truncated
        ));
    }
    save_status(path, &state)
}
struct Job {
    supervisor: Child,
    control: Option<ChildStdin>,
    path: PathBuf,
}
impl Job {
    fn status(&mut self, limit: u64) -> io::Result<LaunchProcessResult> {
        let supervisor_finished = self.supervisor.try_wait()?.is_some();
        let mut state = load_status(&self.path)?;
        if supervisor_finished && state.status == LaunchProcessStatus::Detached {
            state.status = LaunchProcessStatus::WaitFailed;
            state.error = Some("Job supervisor exited before final status".into());
        }
        state.stdout = tail(state.stdout_file.as_deref(), limit);
        state.stderr = tail(state.stderr_file.as_deref(), limit);
        Ok(state)
    }
    fn cancel(&mut self) {
        self.control.take();
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}
pub struct Jobs {
    root: PathBuf,
    jobs: HashMap<u32, Job>,
    count: usize,
}
impl Jobs {
    pub fn new() -> io::Result<Self> {
        let base = Path::new(JOB_DIRECTORY);
        match create_private_dir(base) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
        verify_private_dir(base)?;
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let root = base.join(format!("session-{unique}-{}", std::process::id()));
        create_private_dir(&root)?;
        Ok(Self {
            root,
            jobs: HashMap::new(),
            count: 0,
        })
    }
    pub fn execute(&mut self, request: Request, peer: i32) -> Response {
        if !request.validate() {
            return Response::error("Invalid process arguments or limits");
        }
        let outcome = match request {
            Request::LaunchProcess { request } => self.launch(request, peer),
            Request::ProcessStatus { pid } => self
                .jobs
                .get_mut(&pid)
                .ok_or_else(|| io::Error::other("Unknown process in this session"))
                .and_then(|job| job.status(16384)),
            Request::StopProcess { pid } => self
                .jobs
                .get_mut(&pid)
                .ok_or_else(|| io::Error::other("Unknown process in this session"))
                .and_then(|job| {
                    job.cancel();
                    let deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        let state = job.status(16384)?;
                        if state.status != LaunchProcessStatus::Detached
                            || Instant::now() >= deadline
                        {
                            break Ok(state);
                        }
                        thread::sleep(Duration::from_millis(25));
                    }
                }),
            _ => Err(io::Error::other("Not a process request")),
        };
        match outcome {
            Ok(v) => response(v),
            Err(e) => Response::error(e.to_string()),
        }
    }
    fn launch(
        &mut self,
        request: LaunchProcessRequest,
        peer: i32,
    ) -> io::Result<LaunchProcessResult> {
        let running = self
            .jobs
            .values_mut()
            .filter_map(|j| j.supervisor.try_wait().ok())
            .filter(Option::is_none)
            .count();
        if self.count >= MAX_JOBS || running >= MAX_RUNNING {
            return Err(io::Error::other("Session job limit reached"));
        }
        self.count += 1;
        let path = self.root.join(self.count.to_string());
        create_private_dir(&path)?;
        let mut supervisor = Command::new(std::env::current_exe()?)
            .arg("--job-supervisor")
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let control = supervisor
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Process pipe unavailable"))?;
        let mut job = Job {
            supervisor,
            control: Some(control),
            path,
        };
        let pipe = job.control.as_mut().unwrap();
        write_frame(pipe, &request)?;
        pipe.flush()?;
        let ready = Instant::now() + Duration::from_secs(3);
        let mut state = loop {
            if let Ok(state) = job.status(request.max_output_bytes.unwrap_or(16384)) {
                break state;
            }
            if poll(peer, 20) || Instant::now() >= ready || job.supervisor.try_wait()?.is_some() {
                return Err(io::Error::other("Job supervisor startup failed"));
            }
        };
        let Some(pid) = state.pid else {
            return Ok(state);
        };
        if self.jobs.contains_key(&pid) {
            return Err(io::Error::other("Process ID collision in this session"));
        }
        if !request.detached && state.status == LaunchProcessStatus::Detached {
            let end = Instant::now() + Duration::from_millis(request.timeout_ms.unwrap_or(30_000));
            loop {
                state = job.status(request.max_output_bytes.unwrap_or(16384))?;
                if state.status != LaunchProcessStatus::Detached {
                    break;
                }
                if poll(peer, 20) {
                    return Err(io::Error::other("Process interrupted by session shutdown"));
                }
                if Instant::now() >= end {
                    if request.timeout_action == Some(TimeoutAction::Detach) {
                        state.status = LaunchProcessStatus::TimedOutDetached;
                    } else {
                        job.cancel();
                        state.status = LaunchProcessStatus::TimedOutStopped;
                    }
                    break;
                }
            }
        } else if request.detached
            && request.timeout_action == Some(TimeoutAction::Stop)
            && request.timeout_ms.is_some()
        {
            state.status = LaunchProcessStatus::DetachedWithStopTimeout;
        }
        self.jobs.insert(pid, job);
        Ok(state)
    }
}
