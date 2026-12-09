//! dktx — a real Docker Engine for Termux.
//!
//! M2: boot the arm64 UML guest that CI proved, start the real engine inside it,
//! and bridge the guest's Docker socket onto `$PREFIX/var/run/docker.sock`.
//!
//! Design: ../docs/design.md          Milestones: ../docs/m1.md, ../docs/m2.md
//!
//! std-only, dependency-free on purpose: no async runtime, no TLS stack, no HTTP
//! client. Anything that needs a network or a hash shells out to the tools Termux
//! already ships (`curl`, `sha256sum`), which is also what `install.sh` does.
//!
//! ---------------------------------------------------------------------------
//! The socket bridge (M3b in the design): no TCP, no forwarded port.
//!
//!   docker CLI ──unix──▶ $PREFIX/var/run/docker.sock
//!                                 ▲  this process
//!                                 │  frames
//!                         socketpair end (child stdin)
//!                                 │
//!                    UML process ─┴─ kernel arg `ssl0=fd:0`
//!                                 │
//!                          /dev/ttyS0 in the guest
//!                                 │
//!                     `dktx relay` inside the guest
//!                                 │
//!                        /run/docker.sock (real dockerd)
//!
//! Frames are `[kind: u8][len: u32 be][payload]`, kind 1=START 2=DATA 3=END, so
//! one connection at a time crosses the serial line without ambiguity. The host
//! holds a mutex per session: concurrent CLI calls queue rather than interleave.
//! ---------------------------------------------------------------------------

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Exit codes are part of the CLI contract (docs/design.md §6).
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_ARTIFACTS: u8 = 4;

/// Where the runtime artifacts are published. Built by
/// `.github/workflows/dktx-m2.yml`; fetched and sha256-verified by `up`.
const RUNTIME_RELEASE: &str =
    "https://github.com/jimkardy/dktx/releases/download/dktx-runtime";

/// Frame kinds for the serial bridge.
const F_START: u8 = 1;
const F_DATA: u8 = 2;
const F_END: u8 = 3;

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().skip(1).collect();

    let first = match argv.first() {
        Some(a) => a.as_str(),
        None => {
            print_usage();
            return ExitCode::from(EXIT_USAGE);
        }
    };

    match first {
        "-h" | "--help" | "help" => {
            print_usage();
            ExitCode::SUCCESS
        }
        "-V" | "--version" | "version" => {
            println!("dktx {VERSION}");
            ExitCode::SUCCESS
        }
        cmd => {
            let rest = &argv[1..];
            let result = match cmd {
                "up" => cmd_up(rest),
                "down" => cmd_down(rest),
                "status" => cmd_status(rest),
                "doctor" => cmd_doctor(rest),
                "shell" => cmd_shell(rest),
                "docker" => cmd_docker(rest),
                // Internal: runs inside the guest, started by /init.
                "relay" => cmd_relay(rest),
                other => {
                    eprintln!("dktx: unknown command `{other}`");
                    eprintln!();
                    print_usage();
                    return ExitCode::from(EXIT_USAGE);
                }
            };
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(code) => ExitCode::from(code),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

fn prefix() -> PathBuf {
    if let Some(p) = env::var_os("PREFIX") {
        return PathBuf::from(p);
    }
    // Termux always sets PREFIX; this fallback keeps CI and a plain Linux box
    // working without pretending to be Termux.
    PathBuf::from("/data/data/com.termux/files/usr")
}

fn state_root() -> PathBuf {
    if let Some(p) = env::var_os("DKTX_STATE_DIR") {
        return PathBuf::from(p);
    }
    prefix().join("var/lib/dktx")
}

fn run_dir() -> PathBuf {
    state_root().join("instances/default")
}

fn socket_path() -> PathBuf {
    if let Some(p) = env::var_os("DKTX_SOCKET") {
        return PathBuf::from(p);
    }
    prefix().join("var/run/docker.sock")
}

fn artifacts_dir() -> PathBuf {
    state_root().join("artifacts")
}

// ---------------------------------------------------------------------------
// up
// ---------------------------------------------------------------------------

struct UpOptions {
    mem: String,
    cpus: u32,
    foreground: bool,
    boot_timeout: u64,
    kernel: Option<PathBuf>,
    rootfs: Option<PathBuf>,
    stub: Option<PathBuf>,
}

impl UpOptions {
    const DEFAULT_MEM: &'static str = "1024M";
    /// The kernel we build reports `CPUs=1`; pass more only if asked.
    const DEFAULT_CPUS: u32 = 1;

    fn parse(args: &[String]) -> Result<Self, u8> {
        let mut opts = UpOptions {
            mem: Self::DEFAULT_MEM.to_string(),
            cpus: Self::DEFAULT_CPUS,
            foreground: false,
            boot_timeout: 300,
            kernel: None,
            rootfs: None,
            stub: None,
        };

        let mut i = 0;
        while i < args.len() {
            let take = |i: &mut usize, what: &str| -> Result<String, u8> {
                *i += 1;
                args.get(*i).cloned().ok_or_else(|| {
                    eprintln!("dktx up: {what} needs a value");
                    EXIT_USAGE
                })
            };
            match args[i].as_str() {
                "--foreground" => opts.foreground = true,
                "--mem" => opts.mem = take(&mut i, "--mem")?,
                "--cpus" => {
                    let v = take(&mut i, "--cpus")?;
                    opts.cpus = v.parse().map_err(|_| {
                        eprintln!("dktx up: --cpus expects a positive integer, got `{v}`");
                        EXIT_USAGE
                    })?;
                    if opts.cpus == 0 {
                        eprintln!("dktx up: --cpus must be at least 1");
                        return Err(EXIT_USAGE);
                    }
                }
                "--boot-timeout" => {
                    let v = take(&mut i, "--boot-timeout")?;
                    opts.boot_timeout = v.parse().map_err(|_| {
                        eprintln!("dktx up: --boot-timeout expects seconds");
                        EXIT_USAGE
                    })?;
                }
                "--kernel" => opts.kernel = Some(PathBuf::from(take(&mut i, "--kernel")?)),
                "--rootfs" => opts.rootfs = Some(PathBuf::from(take(&mut i, "--rootfs")?)),
                "--stub" => opts.stub = Some(PathBuf::from(take(&mut i, "--stub")?)),
                other => return Err(unexpected_flag("up", other)),
            }
            i += 1;
        }
        Ok(opts)
    }
}

fn cmd_up(args: &[String]) -> Result<(), u8> {
    let opts = UpOptions::parse(args)?;

    fs::create_dir_all(run_dir()).map_err(|e| fail(&format!("cannot create {}: {e}", run_dir().display())))?;

    // Already running? Refuse rather than start a second guest on the same state.
    if let Some(pid) = read_pid() {
        if pid_alive(pid) {
            eprintln!("dktx up: already running (pid {pid}). Use `dktx down` first.");
            return Err(EXIT_FAILURE);
        }
        note(&format!("clearing stale state from pid {pid}"));
        let _ = fs::remove_file(pid_file());
    }

    let (kernel, rootfs, stub) = match (opts.kernel, opts.rootfs, opts.stub) {
        (Some(k), Some(r), s) => {
            note("using local artifacts (sha256 not verified: --kernel/--rootfs given)");
            (k, r, s)
        }
        _ => ensure_artifacts()?,
    };

    // A stale socket must never shadow a live one.
    let sock = socket_path();
    if let Some(parent) = sock.parent() {
        fs::create_dir_all(parent).map_err(|e| fail(&format!("cannot create {parent:?}: {e}")))?;
    }
    if sock.exists() {
        match UnixStream::connect(&sock) {
            Ok(_) => {
                eprintln!("dktx up: {} is already served by something else", sock.display());
                eprintln!("dktx up: stop it, or set DKTX_SOCKET to another path.");
                return Err(EXIT_FAILURE);
            }
            Err(_) => {
                note(&format!("removing stale socket {}", sock.display()));
                let _ = fs::remove_file(&sock);
            }
        }
    }

    // The serial link: one end to the guest (as its stdin), one to us.
    let (host_end, guest_end) = UnixStream::pair()
        .map_err(|e| fail(&format!("socketpair failed: {e}")))?;

    let console_path = run_dir().join("console.log");
    let console = File::create(&console_path).map_err(|e| fail(&format!("console log: {e}")))?;
    let console_err = console
        .try_clone()
        .map_err(|e| fail(&format!("console log: {e}")))?;

    // Kernel command line. `ssl0=fd:0` puts the serial line on stdin, which is
    // the socketpair end above; `con0=null,fd:1` keeps the console on stdout
    // (the log), so the readiness marker is a byte stream we can tail.
    let mut cmdline: Vec<String> = vec![
        format!("mem={}", opts.mem),
        "panic=1".to_string(),
        "root=/dev/ram0".to_string(),
        "rw".to_string(),
        format!("initrd={}", rootfs.display()),
        "init=/init".to_string(),
        "con=null".to_string(),
        "con0=null,fd:1".to_string(),
        "ssl0=fd:0".to_string(),
        // UML needs the userspace stub at runtime; it is part of the artifact set.
        format!("stub_exe={}", stub.unwrap_or_else(default_stub).display()),
    ];
    if opts.cpus > 1 {
        cmdline.push(format!("ncpus={}", opts.cpus));
    }

    note(&format!(
        "booting kernel {} ({}), rootfs {} ({})",
        kernel.display(),
        human_size(fs::metadata(&kernel).map(|m| m.len()).unwrap_or(0)),
        rootfs.display(),
        human_size(fs::metadata(&rootfs).map(|m| m.len()).unwrap_or(0)),
    ));
    let started = Instant::now();

    let child = Command::new(&kernel)
        .args(&cmdline)
        .stdin(Stdio::from(std::os::fd::OwnedFd::from(guest_end)))
        .stdout(Stdio::from(console))
        .stderr(Stdio::from(console_err))
        .spawn();

    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            eprintln!("dktx up: cannot execute {}: {e}", kernel.display());
            return Err(EXIT_FAILURE);
        }
    };
    let pid = child.id();
    let _ = fs::write(pid_file(), format!("{pid}\n"));
    write_state(pid, "booting");

    // Readiness is the marker on the console, never an exit code: a truncated
    // log and a kernel that stopped look identical from the outside.
    match wait_for_marker(&console_path, opts.boot_timeout, opts.foreground) {
        Ok(()) => {}
        Err(why) => {
            eprintln!("dktx up: {why}");
            let _ = tail_console(&console_path, 40);
            let _ = kill_pid(pid);
            write_state(pid, "failed");
            return Err(EXIT_FAILURE);
        }
    }
    let boot_ms = started.elapsed().as_millis();
    note(&format!("guest ready in {boot_ms} ms"));

    // Publish the bridge. `running` is written only AFTER the listener exists,
    // otherwise `status` calls a booting guest ready -- which is exactly what
    // made the first M2 proof race (3 s after launch, still unpacking 86 MiB).
    let listener = UnixListener::bind(&sock)
        .map_err(|e| fail(&format!("cannot bind {}: {e}", sock.display())))?;
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));
    write_state(pid, "running");
    note(&format!("docker API socket: {}", sock.display()));

    let serial = Arc::new(Mutex::new(host_end));
    for stream in listener.incoming() {
        match stream {
            Ok(cli) => {
                let serial = Arc::clone(&serial);
                thread::spawn(move || {
                    if let Err(e) = serve_session(cli, serial) {
                        eprintln!("dktx: session ended: {e}");
                    }
                });
            }
            Err(e) => eprintln!("dktx: accept failed: {e}"),
        }
        // If the guest dies, stop pretending the socket works.
        if let Ok(Some(status)) = child.try_wait() {
            eprintln!("dktx: guest exited ({status}); shutting the bridge down");
            cleanup_runtime();
            return Err(EXIT_FAILURE);
        }
    }

    let _ = child.wait();
    cleanup_runtime();
    Ok(())
}

fn default_stub() -> PathBuf {
    artifacts_dir().join("dktx-stub")
}

/// One CLI connection at a time crosses the serial line. Read timeouts (not
/// non-blocking `read_exact`) keep frames in sync: a partial header stays in the
/// buffered reader instead of being lost.
fn serve_session(mut cli: UnixStream, serial: Arc<Mutex<UnixStream>>) -> io::Result<()> {
    let mut ser = serial.lock().unwrap_or_else(|e| e.into_inner());

    cli.set_read_timeout(Some(Duration::from_millis(20)))?;
    ser.set_read_timeout(Some(Duration::from_millis(20)))?;
    // The serial lock is held for the whole session. A session that goes
    // silent in BOTH directions must not wedge every later client behind it
    // (runs 19-20: a held-open session starved docker run of the lock for
    // 180 s). Writes get timeouts too, so a full tty cannot park the loop.
    let _ = cli.set_write_timeout(Some(Duration::from_millis(100)));
    let _ = ser.set_write_timeout(Some(Duration::from_millis(100)));
    // Polling budget per direction: reads and writes must alternate, so cap
    // bytes in flight per iteration and never let one write_all park.
    let _ = ();
    // Small buffers on purpose: the loop must alternate read/write so neither
    // direction starves the other on long transfers (docker load).
    write_frame(&mut *ser, F_START, &[])?;

    let mut fr = FrameReader::new();
    // UML's serial input is edge-triggered epoll feeding a byte-at-a-time
    // interrupt. Feeding it 4 KiB bursts loses edges when the guest flip
    // buffer stalls (runs 22-25 always died right after container start).
    // Pace the host: 1 KiB frames, 1 ms between writes.
    let mut buf = [0u8; 1024];
    let mut ours_closed = false;
    let mut last_rx = Instant::now();
    let mut last_activity = Instant::now();
    let (mut sent, mut recv) = (0u64, 0u64);
    let deadline = Instant::now() + Duration::from_secs(3600);
    let mut result = Ok(());

    'session: while Instant::now() < deadline {
        // CLI -> guest
        if !ours_closed {
            match cli.read(&mut buf) {
                Ok(0) => {
                    write_frame(&mut *ser, F_END, &[])?;
                    ours_closed = true;
                }
                Ok(n) => {
                    sent += n as u64;
                    last_activity = Instant::now();
                    if sent == n as u64 {
                        eprintln!("dktx: session first write {n} bytes -> guest");
                    }
                    match write_frame(&mut *ser, F_DATA, &buf[..n]) {
                        Ok(()) => {}
                        Err(e) => {
                            eprintln!("dktx: write to guest failed after {sent} bytes: {e}");
                            result = Err(e);
                            break 'session;
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(ref e) if is_timeout(e) => {}
                Err(e) => {
                    let _ = write_frame(&mut *ser, F_END, &[]);
                    result = Err(e);
                    break 'session;
                }
            }
        }

        // guest -> CLI
        match ser.read(&mut buf) {
            Ok(0) => break 'session,
            Ok(n) => {
                last_rx = Instant::now();
                last_activity = Instant::now();
                recv += n as u64;
                fr.feed(&buf[..n]);
            }
            Err(ref e) if is_timeout(e) => {}
            Err(e) => {
                result = Err(e);
                break 'session;
            }
        }

        while let Some((kind, payload)) = fr.next() {
            match kind {
                F_DATA => cli.write_all(&payload)?,
                F_END => break 'session,
                _ => {}
            }
        }

        // Release the serial lock after a short idle gap. Docker clients can
        // keep an HTTP/1.1 socket open after answering (for example status
        // asks for /version and then exits without a clean close). Without
        // this, one answered request would block every later session.
        if ours_closed && last_rx.elapsed() > Duration::from_millis(250) {
            break 'session;
        }
        // A session silent in both directions for 60 s is finished, whatever
        // the client thinks. One wedged client must never starve the rest of
        // the engine behind the serial lock -- but 3 s was far too short:
        // container create/start legitimately goes quiet for longer, and
        // releasing then sent a second START into a guest session that was
        // still open, so the guest dropped it and docker run saw EOF.
        // Always send END first so the guest closes its side cleanly.
        if last_activity.elapsed() > Duration::from_secs(60) {
            eprintln!("dktx: session idle 60s (sent {sent}, recv {recv}); releasing serial lock");
            let _ = write_frame(&mut *ser, F_END, &[]);
            break 'session;
        }
    }

    eprintln!("dktx: session done: sent {sent} bytes to guest, recv {recv} bytes from guest");
    let _ = ser.set_read_timeout(None);
    result
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

fn wait_for_marker(log: &Path, timeout_s: u64, echo: bool) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_s);
    let mut pos = 0u64;
    let mut tail = String::new();

    loop {
        if let Ok(mut f) = File::open(log) {
            let _ = f.seek(SeekFrom::Start(pos));
            let mut chunk = String::new();
            if f.read_to_string(&mut chunk).is_ok() {
                pos += chunk.len() as u64;
                if echo {
                    print!("{chunk}");
                    let _ = io::stdout().flush();
                }
                tail.push_str(&chunk);
                if tail.len() > 8192 {
                    let cut = tail.len() - 8192;
                    let cut = tail.as_str().char_indices().map(|(i, _)| i).find(|i| *i >= cut).unwrap_or(0);
                    tail = tail[cut..].to_string();
                }
                if tail.contains("DKTX_GUEST_READY") {
                    return Ok(());
                }
                if tail.contains("DKTX_GUEST_FAIL") {
                    let line = tail
                        .lines()
                        .find(|l| l.contains("DKTX_GUEST_FAIL"))
                        .unwrap_or("DKTX_GUEST_FAIL");
                    return Err(format!("guest reported failure: {line}"));
                }
            }
        }
        if Instant::now() > deadline {
            return Err(format!(
                "no DKTX_GUEST_READY after {timeout_s}s (state=marker-missing)"
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
}

fn tail_console(log: &Path, lines: usize) -> io::Result<()> {
    let text = fs::read_to_string(log).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    eprintln!("--- guest console (last {lines} lines) ---");
    for l in &all[start..] {
        eprintln!("{l}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Artifacts
// ---------------------------------------------------------------------------

/// Fetch and verify kernel + rootfs + stub. Never runs an unverified binary.
fn ensure_artifacts() -> Result<(PathBuf, PathBuf, Option<PathBuf>), u8> {
    let dir = artifacts_dir();
    fs::create_dir_all(&dir).map_err(|e| fail(&format!("cannot create {}: {e}", dir.display())))?;

    let manifest_path = dir.join("SHA256SUMS");
    note("fetching artifact manifest");
    curl_to(&format!("{RUNTIME_RELEASE}/SHA256SUMS"), &manifest_path)?;
    let manifest = fs::read_to_string(&manifest_path)
        .map_err(|e| fail(&format!("cannot read manifest: {e}")))?;

    let mut out: Vec<PathBuf> = Vec::new();
    for name in ["dktx-kernel", "dktx-rootfs.cpio.gz", "dktx-stub"] {
        let want = manifest
            .lines()
            .find(|l| l.ends_with(name))
            .and_then(|l| l.split_whitespace().next())
            .ok_or_else(|| {
                eprintln!("dktx up: manifest has no entry for {name}");
                EXIT_ARTIFACTS
            })?
            .to_string();

        let dest = dir.join(name);
        let ok = dest.exists() && sha256(&dest).ok().as_deref() == Some(want.as_str());
        if !ok {
            note(&format!("fetching {name}"));
            curl_to(&format!("{RUNTIME_RELEASE}/{name}"), &dest)?;
            let got = sha256(&dest).unwrap_or_default();
            if got != want {
                let _ = fs::remove_file(&dest);
                eprintln!("dktx up: checksum mismatch for {name} (expected {want}, got {got})");
                return Err(EXIT_ARTIFACTS);
            }
        }
        out.push(dest);
    }

    let stub = out.pop().unwrap();
    let rootfs = out.pop().unwrap();
    let kernel = out.pop().unwrap();
    let _ = fs::set_permissions(&kernel, fs::Permissions::from_mode(0o755));
    let _ = fs::set_permissions(&stub, fs::Permissions::from_mode(0o755));
    Ok((kernel, rootfs, Some(stub)))
}

fn curl_to(url: &str, dest: &Path) -> Result<(), u8> {
    let status = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| fail(&format!("cannot run curl: {e}")))?;
    if !status.success() {
        eprintln!("dktx up: download failed: {url}");
        return Err(EXIT_ARTIFACTS);
    }
    Ok(())
}

fn sha256(path: &Path) -> io::Result<String> {
    let out = Command::new("sha256sum").arg(path).output()?;
    if !out.status.success() {
        return Err(io::Error::new(io::ErrorKind::Other, "sha256sum failed"));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    Ok(s.split_whitespace().next().unwrap_or_default().to_string())
}

// ---------------------------------------------------------------------------
// down / status / doctor / shell / docker
// ---------------------------------------------------------------------------

fn cmd_down(args: &[String]) -> Result<(), u8> {
    reject_extra(args, "down")?;
    let pid = match read_pid() {
        Some(p) => p,
        None => {
            note("not running");
            return Ok(());
        }
    };
    if !pid_alive(pid) {
        note(&format!("pid {pid} is gone; cleaning up"));
        cleanup_runtime();
        return Ok(());
    }
    note(&format!("stopping guest (pid {pid})"));
    let _ = kill_pid(pid);
    for _ in 0..100 {
        if !pid_alive(pid) {
            cleanup_runtime();
            note("stopped");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    eprintln!("dktx down: guest did not exit within 10s");
    Err(EXIT_FAILURE)
}

fn cmd_status(args: &[String]) -> Result<(), u8> {
    let json = args.iter().any(|a| a == "--json");
    for a in args {
        if a != "--json" {
            return Err(unexpected_flag("status", a));
        }
    }

    let pid = read_pid();
    let state = read_state();
    // A live pid is not a ready engine. The guest spends several seconds
    // unpacking and starting dockerd, so readiness is: the supervisor wrote
    // `running` (after binding the socket) AND the pid is still there.
    let running = pid.map(pid_alive).unwrap_or(false) && state == "running";
    let sock = socket_path();
    let socket_live = running && UnixStream::connect(&sock).is_ok();
    let version = if socket_live { api_version(&sock).ok() } else { None };

    if json {
        println!(
            "{{\"running\":{},\"state\":\"{}\",\"pid\":{},\"socket\":\"{}\",\"socket_live\":{},\"docker_version\":{}}}",
            running,
            if state.is_empty() { "stopped" } else { state.as_str() },
            pid.map(|p| p.to_string()).unwrap_or_else(|| "null".into()),
            sock.display(),
            socket_live,
            version
                .as_ref()
                .map(|v| format!("\"{v}\""))
                .unwrap_or_else(|| "null".into()),
        );
    } else if let Some(p) = pid.filter(|p| pid_alive(*p)) {
        println!("{state} (pid {p})");
        println!("  socket   {}", sock.display());
        if socket_live {
            println!("  docker   {}", version.unwrap_or_else(|| "reachable".into()));
        } else {
            println!("  docker   not reachable yet");
        }
    } else {
        println!("not running");
    }
    Ok(())
}

/// Minimal HTTP/1.0 ask so `status` reports a version it actually read from the
/// engine, not a guess.
fn api_version(sock: &Path) -> io::Result<String> {
    let mut s = UnixStream::connect(sock)?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(b"GET /version HTTP/1.1\r\nHost: docker\r\nConnection: close\r\n\r\n")?;
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    Ok(extract_json_str(&out, "Version").unwrap_or_else(|| "unknown".into()))
}

fn extract_json_str(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = body.find(&pat)? + pat.len();
    let rest = &body[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn cmd_doctor(args: &[String]) -> Result<(), u8> {
    let json = args.iter().any(|a| a == "--json");
    for a in args {
        if a != "--json" {
            return Err(unexpected_flag("doctor", a));
        }
    }
    let _ = json;
    eprintln!("dktx doctor: not implemented yet (planned in M5).");
    Err(EXIT_FAILURE)
}

fn cmd_shell(args: &[String]) -> Result<(), u8> {
    reject_extra(args, "shell")?;
    eprintln!("dktx shell: not implemented yet (planned in M4).");
    Err(EXIT_FAILURE)
}

fn cmd_docker(args: &[String]) -> Result<(), u8> {
    if args.is_empty() {
        eprintln!("dktx docker: expected a docker command, e.g. `dktx docker ps`");
        return Err(EXIT_USAGE);
    }
    let docker = which("docker").unwrap_or_else(|| PathBuf::from("docker"));
    let sock = socket_path();
    let err = Command::new(docker)
        .args(args)
        .env("DOCKER_HOST", format!("unix://{}", sock.display()))
        .status()
        .map_err(|e| fail(&format!("cannot run docker: {e}")))?
        .code()
        .unwrap_or(1);
    if err != 0 {
        return Err(EXIT_FAILURE);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Guest side: `dktx relay --device /dev/ttyS0 --socket /run/docker.sock`
// ---------------------------------------------------------------------------

fn cmd_relay(args: &[String]) -> Result<(), u8> {
    let mut device = PathBuf::from("/dev/ttyS0");
    let mut sock = PathBuf::from("/run/docker.sock");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--device" => {
                i += 1;
                device = PathBuf::from(args.get(i).ok_or(EXIT_USAGE).map_err(|_| EXIT_USAGE)?);
            }
            "--socket" => {
                i += 1;
                sock = PathBuf::from(args.get(i).ok_or(EXIT_USAGE).map_err(|_| EXIT_USAGE)?);
            }
            other => return Err(unexpected_flag("relay", other)),
        }
        i += 1;
    }

    let mut tty = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&device)
        .map_err(|e| fail(&format!("relay: cannot open {}: {e}", device.display())))?;

    // Set raw mode AFTER open, from here, and prove it. /init tries the same
    // thing minutes earlier; a tty open can reset termios, and silent
    // failures hid that. Run 16 stalled docker load after 4096 bytes --
    // canonical mode's buffer size -- so the mode must be evidence, not hope.
    let dev_s = device.to_string_lossy().to_string();
    let _ = Command::new("stty")
        .args(["-F", &dev_s, "raw", "-echo", "-ixon", "-ixoff", "-crtscts"])
        .status();
    if let Ok(out) = Command::new("stty").args(["-F", &dev_s, "-a"]).output() {
        for l in String::from_utf8_lossy(&out.stdout).lines() {
            eprintln!("relay tty: {l}");
        }
    }

    // Reads go in their own thread: a blocking read on the UML serial-line
    // tty never woke again after the container-start session (run 24: main
    // loop alive, reader silent in read(), later frames never delivered --
    // the channel's SIGIO wakeup is lost once runc runs in the guest).
    // Poll a SEPARATE non-blocking open instead; delivery then needs no
    // wakeup at all. Writes stay blocking on the first fd.
    use std::os::unix::fs::OpenOptionsExt;
    let mut tty_r = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc_flags_o_nonblock())
        .open(&device)
        .map_err(|e| fail(&format!("relay: cannot open reader {}: {e}", device.display())))?;
    let (tx, rx) = std::sync::mpsc::channel::<(u8, Vec<u8>)>();
    thread::spawn(move || {
        let mut fr = FrameReader::new();
        // Bigger than MAX_FRAME: a frame must arrive whole in few reads.
        let mut buf = [0u8; 16384];
        // Run 22: after the container-start request the guest went silent --
        // no END, no later START, no panic. The reader thread either died,
        // blocked in read, or spins on Ok(0)/Err without delivering frames.
        // Count everything so the next console shows which.
        let (mut reads, mut bytes, mut frames) = (0u64, 0u64, 0u64);
        let mut dry = 0u64; // consecutive Ok(0) / Err reads
        loop {
            match tty_r.read(&mut buf) {
                Ok(0) => {
                    dry += 1;
                    if dry == 1 || dry % 200 == 0 {
                        eprintln!("relay reader: Ok(0) x{dry} (reads={reads} bytes={bytes} frames={frames})");
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(n) => {
                    dry = 0;
                    reads += 1;
                    bytes += n as u64;
                    fr.feed(&buf[..n]);
                    while let Some(f) = fr.next() {
                        frames += 1;
                        if tx.send(f).is_err() {
                            eprintln!("relay reader: channel closed after {frames} frames; exiting");
                            return;
                        }
                    }
                    if reads % 200 == 0 {
                        eprintln!("relay reader: {reads} reads, {bytes} bytes, {frames} frames delivered");
                    }
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(ref e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    dry += 1;
                    if dry == 1 || dry % 200 == 0 {
                        eprintln!("relay reader: read error x{dry}: {e} (reads={reads} bytes={bytes} frames={frames})");
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    let mut current: Option<UnixStream> = None;
    let mut buf = [0u8; 1024];
    let mut frames_to_host: u64 = 0;
    let mut frames_from_host: u64 = 0;
    let mut loops: u64 = 0;

    loop {
        // host -> docker: ONE frame per iteration, then back to the docker
        // read below. Draining the whole channel first starves docker ->
        // host on long transfers (docker load), and a stalled host then
        // stops reading, which stops the guest writing.
        if let Ok((kind, payload)) = rx.try_recv() {
            match kind {
                F_START => {
                    if current.is_some() {
                        eprintln!("relay: START while session open; closing previous docker side");
                        let _ = write_frame(&mut tty, F_END, &[]);
                    }
                    frames_from_host = 0;
                    frames_to_host = 0;
                    current = match UnixStream::connect(&sock) {
                        Ok(s) => {
                            eprintln!("relay: START -> connected {sock:?}");
                            let _ = s.set_read_timeout(Some(Duration::from_millis(20)));
                            Some(s)
                        }
                        Err(e) => {
                            eprintln!("relay: START -> cannot connect {sock:?}: {e}");
                            None
                        }
                    };
                }
                F_DATA => {
                    frames_from_host += 1;
                    if frames_from_host <= 6 || frames_from_host % 100 == 0 {
                        eprintln!("relay: DATA {}b -> docker (frame #{frames_from_host})", payload.len());
                    }
                    if let Some(s) = current.as_mut() {
                        let _ = s.write_all(&payload);
                    }
                }
                F_END => {
                    eprintln!("relay: END (host closed its side)");
                    current = None;
                }
                _ => {}
            }
        }

        // docker -> host
        match current.as_mut() {
            Some(s) => match s.read(&mut buf) {
                Ok(0) => {
                    eprintln!("relay: docker closed its side -> END to host");
                    let _ = write_frame(&mut tty, F_END, &[]);
                    current = None;
                }
                Ok(n) => {
                    // frames_to_host counts whole frames, not bytes, so the
                    // 200-frame log cap below cannot flood the console.
                    frames_to_host += 1;
                    let _ = write_frame(&mut tty, F_DATA, &buf[..n]);
                }
                Err(ref e) if is_timeout(e) => {}
                Err(_) => current = None,
            },
            None => thread::sleep(Duration::from_millis(2)),
        }
        loops += 1;
        if loops % 3000 == 0 {
            eprintln!("relay main alive: loops={loops} session_open={} frames_from_host={frames_from_host} frames_to_host={frames_to_host}", current.is_some());
        }
        if frames_to_host % 200 == 0 && frames_to_host > 0 {
            eprintln!("relay: progress host->docker frames={frames_from_host} docker->host frames={frames_to_host}");
            frames_to_host += 1; // only log once per 200
        }
    }
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

const MAX_FRAME: usize = 8192;

fn write_frame<W: Write>(w: &mut W, kind: u8, payload: &[u8]) -> io::Result<()> {
    // One frame per write, never more than MAX_FRAME. A 16 MiB one-shot
    // write blocks the single thread in the guest relay while the host is
    // also blocked writing the other way; both sides stop, so docker
    // load (the only big transfer) froze at its first 16 KiB chunk.
    if payload.is_empty() {
        let mut hdr = [0u8; 5];
        hdr[0] = kind;
        w.write_all(&hdr)?;
        return w.flush();
    }
    let mut off = 0usize;
    loop {
        let n = (payload.len() - off).min(MAX_FRAME);
        let mut hdr = [0u8; 5];
        hdr[0] = if off == 0 { kind } else { F_DATA };
        hdr[1..5].copy_from_slice(&(n as u32).to_be_bytes());
        w.write_all(&hdr)?;
        w.write_all(&payload[off..off + n])?;
        w.flush()?;
        off += n;
        if off >= payload.len() {
            break;
        }
    }
    Ok(())
}

/// O_NONBLOCK on Linux (asm-generic): avoids a libc dependency.
fn libc_flags_o_nonblock() -> i32 {
    0o4000
}

/// Buffered frame parser. Bytes that arrive mid-header are kept, so a read
/// timeout can never shift the stream out of sync.
struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }

    fn feed(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        if self.buf.len() < 5 {
            return None;
        }
        let kind = self.buf[0];
        let len = u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]]) as usize;
        if self.buf.len() < 5 + len {
            return None;
        }
        let payload = self.buf[5..5 + len].to_vec();
        self.buf.drain(..5 + len);
        Some((kind, payload))
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn pid_file() -> PathBuf {
    run_dir().join("dktx.pid")
}

fn state_file() -> PathBuf {
    run_dir().join("state.json")
}

fn read_pid() -> Option<u32> {
    fs::read_to_string(pid_file()).ok()?.trim().parse().ok()
}

fn read_state() -> String {
    let raw = fs::read_to_string(state_file()).unwrap_or_default();
    extract_json_str(&raw, "state").unwrap_or_default()
}

fn write_state(pid: u32, state: &str) {
    let _ = fs::write(
        state_file(),
        format!("{{\"state\":\"{state}\",\"pid\":{pid}}}\n"),
    );
}

fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn kill_pid(pid: u32) -> io::Result<()> {
    let _ = Command::new("kill").arg(pid.to_string()).status();
    thread::sleep(Duration::from_millis(300));
    if pid_alive(pid) {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
    Ok(())
}

fn cleanup_runtime() {
    let _ = fs::remove_file(socket_path());
    let _ = fs::remove_file(pid_file());
    let _ = fs::remove_file(state_file());
}

fn which(bin: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|d| d.join(bin))
        .find(|p| p.is_file())
}

fn human_size(bytes: u64) -> String {
    let mut v = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB"] {
        if v < 1024.0 || unit == "GiB" {
            return format!("{v:.1} {unit}");
        }
        v /= 1024.0;
    }
    format!("{bytes} B")
}

fn note(msg: &str) {
    println!("==> {msg}");
}

fn fail(msg: &str) -> u8 {
    eprintln!("dktx: {msg}");
    EXIT_FAILURE
}

fn reject_extra(args: &[String], cmd: &str) -> Result<(), u8> {
    match args.first() {
        None => Ok(()),
        Some(flag) => Err(unexpected_flag(cmd, flag)),
    }
}

fn unexpected_flag(cmd: &str, flag: &str) -> u8 {
    eprintln!("dktx {cmd}: unexpected argument `{flag}`");
    eprintln!("Try `dktx --help`.");
    EXIT_USAGE
}

fn print_usage() {
    println!(
        "dktx {VERSION} — a real Docker Engine for Termux

USAGE:
    dktx <command> [options]

COMMANDS:
    up        Boot the engine (real dockerd inside an arm64 UML guest)
    down      Stop the engine
    status    Show engine state        [--json]
    docker    Run the docker CLI against our socket: dktx docker <args...>
    doctor    Device capability matrix [--json]  (M5)
    shell     Interactive shell in the guest     (M4)
    help      Show this help

UP OPTIONS:
    --mem <size>        Guest RAM (default 1024M)
    --cpus <n>          Guest CPUs (default 1; the built kernel reports CPUs=1)
    --boot-timeout <s>  Seconds to wait for DKTX_GUEST_READY (default 300)
    --foreground        Echo the guest console while booting
    --kernel/--rootfs/--stub <path>   Use local artifacts instead of downloading

ENVIRONMENT:
    DOCKER_HOST         Point the CLI at unix://$PREFIX/var/run/docker.sock
    DKTX_STATE_DIR      Override $PREFIX/var/lib/dktx
    DKTX_SOCKET         Override $PREFIX/var/run/docker.sock

EXIT CODES:
    0 success   1 failure   2 usage   3 unsupported device   4 artifacts"
    );
}
