// docker-init -- a minimal tini for the guest rootfs.
//
// dockerd looks for `docker-init` in PATH when a container needs a PID-1
// reaper. Run 28: the binary was missing, dockerd warned on every API call
// and spent ~60 s in DNS setup before starting the shim, past the prove
// script's 60 s kill. Ship a real one: reap zombies, forward signals.
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

static CHILD: AtomicI32 = AtomicI32::new(-1);
static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_signal(sig: i32) {
    SIGNAL.store(sig, Ordering::SeqCst);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("docker-init: usage: docker-init <command> [args...]");
        std::process::exit(2);
    }
    // Install handlers for the signals a container init must forward.
    unsafe {
        extern "C" {
            fn signal(signum: i32, handler: usize) -> usize;
        }
        for &sig in &[1i32, 2, 3, 6, 12, 15, 17] {
            // 17 = SIGCHLD: handled by the waitpid loop below, handler just
            // records it so waitpid wakes via EINTR either way.
            signal(sig, on_signal as usize);
        }
    }
    let mut cmd = Command::new(&args[1]);
    cmd.args(&args[2..]);
    let mut child: Child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("docker-init: cannot run {}: {e}", args[1]);
            std::process::exit(127);
        }
    };
    CHILD.store(child.id() as i32, Ordering::SeqCst);

    // Reap loop: wait for any child (ours or reparented), forward signals.
    let mut status: Option<i32> = None;
    loop {
        // Forward a pending signal to the main child.
        let sig = SIGNAL.swap(0, Ordering::SeqCst);
        if sig != 0 && sig != 17 {
            unsafe {
                extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
                kill(child.id() as i32, sig);
            }
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                if status.is_none() {
                    status = st.code().or_else(|| st.signal().map(|s| 128 + s));
                }
                // Drain any reparented zombies before exiting.
                loop {
                    unsafe {
                        extern "C" { fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32; }
                        let mut st: i32 = 0;
                        match waitpid(-1, &mut st, 1 /*WNOHANG*/) {
                            -1 | 0 => break,
                            _ => continue,
                        }
                    }
                }
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    std::process::exit(status.unwrap_or(1));
}
