//! dktx — a real Docker Engine for Termux.
//!
//! M0 skeleton: the CLI surface exists so the design can be reviewed and the
//! argument contract is fixed. Every subcommand body is unimplemented and says
//! so, pointing at the milestone that will fill it in.
//!
//! Design: ../docs/design.md          Milestones: ../README.md
//!
//! NOTE: this file has never been compiled (no Rust toolchain in the
//! environment it was written in). It is std-only, dependency-free Rust and is
//! meant to `cargo build` cleanly — but treat the first build as a real task.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Exit codes are part of the CLI contract (docs/design.md §6).
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_UNSUPPORTED: u8 = 3;
const EXIT_ARTIFACTS: u8 = 4;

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
// Subcommands. Bodies land in the milestone named in each stub.
// ---------------------------------------------------------------------------

/// Bring the engine up: verify artifacts, boot the guest, bridge the socket.
/// M1 (boot) / M3 (socket bridge).
fn cmd_up(args: &[String]) -> Result<(), u8> {
    let _opts = UpOptions::parse(args)?;
    not_implemented("up", "M1 (boot guest) and M3 (socket bridge)")
}

/// Stop the guest cleanly: `poweroff -f`, release the wakelock, unlink the socket.
/// M1.
fn cmd_down(args: &[String]) -> Result<(), u8> {
    reject_extra(args, "down")?;
    not_implemented("down", "M1")
}

/// Report state: running/stopped, pid, socket path, memory budget.
/// M1. `--json` is machine-readable and is what the tests assert on.
fn cmd_status(args: &[String]) -> Result<(), u8> {
    let json = args.iter().any(|a| a == "--json");
    for a in args {
        if a != "--json" {
            return Err(unexpected_flag("status", a));
        }
    }
    let _ = json;
    not_implemented("status", "M1")
}

/// Probe this device and print the capability matrix.
/// M5. Must never print a green result it did not measure.
fn cmd_doctor(args: &[String]) -> Result<(), u8> {
    let json = args.iter().any(|a| a == "--json");
    for a in args {
        if a != "--json" {
            return Err(unexpected_flag("doctor", a));
        }
    }
    let _ = json;
    not_implemented("doctor", "M5")
}

/// Open an interactive shell in the guest for debugging.
/// M1.
fn cmd_shell(args: &[String]) -> Result<(), u8> {
    reject_extra(args, "shell")?;
    not_implemented("shell", "M1")
}

/// Convenience wrapper: run the real `docker` CLI with DOCKER_HOST pointed at
/// our socket. Arguments after `docker` are forwarded verbatim.
/// M3.
fn cmd_docker(args: &[String]) -> Result<(), u8> {
    if args.is_empty() {
        eprintln!("dktx docker: expected a docker command, e.g. `dktx docker ps`");
        return Err(EXIT_USAGE);
    }
    not_implemented("docker", "M3")
}

// ---------------------------------------------------------------------------
// Options and helpers
// ---------------------------------------------------------------------------

/// `dktx up` options, fixed now so scripts and docs do not churn later.
struct UpOptions {
    mem: String,
    cpus: u32,
    foreground: bool,
}

impl UpOptions {
    const DEFAULT_MEM: &'static str = "1024M";
    const DEFAULT_CPUS: u32 = 4;

    fn parse(args: &[String]) -> Result<Self, u8> {
        let mut opts = UpOptions {
            mem: Self::DEFAULT_MEM.to_string(),
            cpus: Self::DEFAULT_CPUS,
            foreground: false,
        };

        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--foreground" => opts.foreground = true,
                "--mem" => {
                    i += 1;
                    let value = args.get(i).ok_or_else(|| {
                        eprintln!("dktx up: --mem needs a value, e.g. --mem 1024M");
                        EXIT_USAGE
                    })?;
                    opts.mem = value.clone();
                }
                "--cpus" => {
                    i += 1;
                    let value = args.get(i).ok_or_else(|| {
                        eprintln!("dktx up: --cpus needs a value, e.g. --cpus 4");
                        EXIT_USAGE
                    })?;
                    opts.cpus = value.parse().map_err(|_| {
                        eprintln!("dktx up: --cpus expects a positive integer, got `{value}`");
                        EXIT_USAGE
                    })?;
                    if opts.cpus == 0 {
                        eprintln!("dktx up: --cpus must be at least 1");
                        return Err(EXIT_USAGE);
                    }
                }
                other => return Err(unexpected_flag("up", other)),
            }
            i += 1;
        }

        Ok(opts)
    }
}

fn not_implemented(what: &str, milestone: &str) -> Result<(), u8> {
    eprintln!("dktx {what}: not implemented yet (planned in {milestone}).");
    eprintln!("This is the M0 skeleton; see dockerd-termux/README.md for the plan.");
    Err(EXIT_FAILURE)
}

fn reject_extra(args: &[String], cmd: &str) -> Result<(), u8> {
    match args.first() {
        None => Ok(()),
        Some(flag) => Err(unexpected_flag(cmd, flag)),
    }
}

fn unexpected_flag(cmd: &str, flag: &str) -> u8 {
    eprintln!("dktx {cmd}: unexpected argument `{flag}`");
    eprintln!("Try `dktx {cmd} --help`.");
    EXIT_USAGE
}

/// Reserved for M1: the on-disk state root, kept in one place so paths do not
/// drift between components (docs/design.md §5).
#[allow(dead_code)]
fn state_root() -> Option<PathBuf> {
    env::var_os("PREFIX").map(|prefix| PathBuf::from(prefix).join("var/lib/dktx"))
}

fn print_usage() {
    println!(
        "dktx {VERSION} — a real Docker Engine for Termux (M0 skeleton)

USAGE:
    dktx <command> [options]

COMMANDS:
    up        Boot the engine (real dockerd inside an arm64 UML guest)
    down      Stop the engine
    status    Show engine state        [--json]
    doctor    Device capability matrix [--json]
    shell     Interactive shell in the guest
    docker    Run the docker CLI against our socket: dktx docker <args...>
    help      Show this help

UP OPTIONS:
    --mem <size>     Guest RAM (default 1024M)
    --cpus <n>       Guest CPUs (default 4; requires seccomp userspace mode)
    --foreground     Stay attached; print guest console output

EXIT CODES:
    0 success   1 failure   2 usage   3 unsupported device   4 artifacts

Nothing is implemented yet. Docs: docs/design.md, ../docs/docker-on-termux/feasibility.md"
    );
}

// Keep the unused-constant warnings honest: these are reserved for the code
// paths that will consume them.
#[allow(dead_code)]
const EXIT_UNSUPPORTED_RESERVED: u8 = EXIT_UNSUPPORTED;
#[allow(dead_code)]
const EXIT_ARTIFACTS_RESERVED: u8 = EXIT_ARTIFACTS;
