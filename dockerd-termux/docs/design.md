# dktx — design

Companion to [`../README.md`](../README.md) and
[`../../docs/docker-on-termux/feasibility.md`](../../docs/docker-on-termux/feasibility.md).
Backend capabilities: [`compat-matrix.md`](compat-matrix.md).

Thesis: **do not reimplement Docker.** Boot a real kernel, run the real engine in
it, and make the socket appear on the Termux side where a real `docker` CLI
expects it.

---

## 1. Layers

```
 Termux host (UID of com.termux, CapEff=0, read-only /, no /dev/fuse)
 ┌──────────────────────────────────────────────────────────────────────────┐
 │  docker CLI  ──unix──▶  $PREFIX/var/run/docker.sock  (0600)              │
 │                              ▲                                           │
 │                              │ bridge (dktx proxy)                        │
 │  dktx  (Rust, single binary) │                                           │
 │   ├─ artifact manager   fetch + sha256 + stage kernel/rootfs             │
 │   ├─ supervisor         boot UML, readiness markers, restarts, shutdown   │
 │   ├─ proxy              unix socket ◀─▶ guest API leg                    │
 │   └─ doctor             probe host + guest, print capability matrix       │
 └──────────────────────────────┬───────────────────────────────────────────┘
                                │ UML process = the guest kernel
 ┌──────────────────────────────▼───────────────────────────────────────────┐
 │ GUEST (real kernel, guest root)                                          │
 │   /init ─▶ mount cgroup2, tmpfs /run, lo+vec0 ─▶ containerd ─▶ dockerd    │
 │   dockerd: unix:///run/docker.sock  [+ tcp 127.0.0.1:2376 TLS if needed]  │
 │   runc containers: real namespaces, real cgroup v2, real overlay2,        │
 │   real docker0 bridge + netfilter                                        │
 └──────────────────────────────────────────────────────────────────────────┘
```

Three properties fall out of this, and they are the whole design:

1. **Fidelity** comes free. `dockerd` is `dockerd`; `runc` is `runc`.
2. **Root is not required**, because the guest kernel implements the privileged
   operations itself against ordinary syscalls the app may make.
3. **The user experience is a unix socket**, so `docker`, Compose, `docker-py`
   and anything else speaking the Engine API work unmodified.

## 2. Components

### 2.1 `dktx` — host supervisor (Rust, one binary)

Single static-ish aarch64 binary, `pkg install rust` to build. No async runtime
in M1: one thread per concern is enough, and fewer deps means faster, more
auditable cold starts on a phone. Responsibilities:

* **Artifacts.** `dktx up` verifies pinned kernel + rootfs by SHA-256 into
  `$PREFIX/var/lib/dktx/artifacts/<version>/`. Never executes an unverified
  binary; never downloads in the background.
* **Boot.** Spawns the UML process with a fixed command line: `mem=`, `ncpus=`,
  `seccomp=on`, `stub_exe=<path>`, console spec (`con=null con0=null,fd:1` for
  headless, PTY for `dktx shell`). Readiness is a **marker string on the console
  stream**, not an exit code and not "the port opened" — a truncated log is
  indistinguishable from a kernel that stopped.
* **Supervision.** Guest dies → restart or fail with a classified reason
  (`state=failed detail=ubd-attach`, `oom`, `marker-missing`). Supervises the
  userspace-network helper (must run per guest), holds a wakelock, and releases
  it on `down`.
* **Proxy.** Owns the host socket. `chmod 0600`, refuses to start if another
  `dktx` owns it, unlinks stale sockets whose owner is gone.
* **Doctor.** Probes host kernel features, UML execution (`seccomp=on`
  permitted?), page size, free RAM, phantom-process setting, and prints the
  matrix. It must not print a green check it did not measure.

### 2.2 Guest image (`guest/`)

Alpine base + `containerd`, `dockerd`, `runc` — **upstream static binaries**, never
Termux's Go-built `runc` (its `execve` rewrite breaks `/proc/self/exe` re-exec).
Plus:

* `/init`: minimal, non-interactive, deterministic. `mount -t cgroup2 none
  /sys/fs/cgroup` **before** `dockerd`, mount `tmpfs /run`, bring up `lo` and
  `vec0`, start `containerd`, then `dockerd`, then print the readiness marker and
  keep the guest alive. Never `exit`. Shutdown is `poweroff -f`.
* Data-root at `/var/lib/docker` inside the image; on the host the image is a
  file on `/data`, not in `$PREFIX` (overlayfs misbehaves under `/data/data`).
* No distribution init as PID 1: OpenRC as PID 1 hangs under the arm64 port
  ([uml4termux ARCHITECTURE] §7). `switch_root` into a minimal init.

### 2.3 Socket bridge

Target: **`$PREFIX/var/run/docker.sock` reachable by the real CLI with only
`DOCKER_HOST` set** (or a `docker context` created by `dktx up --context`).

| Milestone | Transport | Notes |
|---|---|---|
| M2 | none — commands run *inside* the guest | proves the engine before the plumbing |
| M3a | host unix socket ◀─▶ guest `dockerd` on `127.0.0.1:2376` **with `--tlsverify`**, certs generated per install | TLS is mandatory on any TCP leg: loopback is shared with every app on the phone |
| M3b | host unix socket ◀─▶ UML channel (no TCP, no forwarded port) | preferred end state; removes the port entirely |

The proxy is a byte pump with no protocol awareness. It must not buffer
whole requests (streaming `docker logs`/`attach` must stay streaming) and must
propagate half-close, or `docker exec -it` hangs.

## 3. Security

### 3.1 Requirements

* Host socket `0600`, owned by the Termux user, under `$PREFIX/var/run/`.
* Guest `dockerd` bound to a unix socket and/or `127.0.0.1` only — never
  `0.0.0.0`, never a forwarded port without TLS.
* No secrets, tokens or certs in the repo; generated per install under
  `$PREFIX/var/lib/dktx/tls/` with `0600`.
* `hostfs` is not published to the guest by default, ever. Rootfs is an image.

### 3.2 Threat model, stated plainly

* **UML is not a hypervisor.** The guest kernel runs with the app's privileges. A
  guest-kernel bug escapes into *your Termux process*, not into the hypervisor,
  because there is no hypervisor. Do not run untrusted images expecting VM-grade
  isolation. This is in the README, `doctor` output, and docs on purpose.
* **Guest root is not phone root.** `dockerd` is root *inside* the guest. It
  cannot touch system files, other apps, or `/data` outside the paths the app may
  already write. Conversely, do not call this rootless Docker.
* **Loopback is shared.** Any app can connect to `127.0.0.1:<port>`. Hence TLS on
  the TCP leg and a `0600` unix socket on the host side — the Docker API has no
  authentication of its own, so the transport must provide it.
* **Container escape == app compromise.** A container escape lands in the guest,
  which is the same privilege as Termux. That is a *lower* bar than a real host,
  and must be documented rather than glossed.
* **The userspace-network control socket is trusted.** Anything that can reach
  it can open listeners on phone loopback. Never expose it to other apps.

## 4. Lifecycle and Android realities

| Hazard | Behaviour | Mitigation |
|---|---|---|
| LMK / memory pressure | whole guest is one process; guest RAM is phone RAM | default `mem=1024M`, refuse to start if free RAM < budget, document overcommit = death |
| Doze / screen off | guest frozen without a wakelock | acquire while up, release on down; `doctor` warns |
| Phantom process killer (Android 12+) | 32 *host* child processes for a background app | guest processes live in UML threads, so container density is fine; keep host-side helpers few; document the Developer-options toggle |
| Excessive-CPU kill | background CPU-heavy guest can be killed outright | foreground-service/notification guidance; detect and report |
| `dockerd` restart in a live guest | stale `/run/containerd`, `/run/docker`, `docker.pid` | clear before start; never start twice without cleanup |
| `exit` in guest | hangs the UML process | `poweroff -f` only |
| ubd lock (`F_SETLK`) | one guest per backing image; a second boot silently degrades to RAM | one image per instance; strict mode turns silent degradation into `state=failed detail=ubd-attach` |
| Network handover (wifi→cell) | untested upstream | do not promise; surface as `doctor` note |

## 5. State and paths

```
$PREFIX/var/lib/dktx/
  artifacts/<ver>/          kernel, rootfs (sha256-pinned, git-ignored)
  instances/default/        per-instance image + logs
  tls/                      generated certs, 0600
  state.json                last known state, pid, socket path
$PREFIX/var/run/docker.sock host-side Docker API socket, 0600
/data/dktx/                 backing images + docker data-root (persistent, off-prefix)
```

Nothing here is committed. `.gitignore` covers artifacts, images, `target/`, and
kernel build output.

## 6. CLI contract

```
dktx up [--mem 1024M] [--cpus 4] [--foreground]
dktx down
dktx status [--json]
dktx doctor [--json]
dktx shell
dktx docker <args...>        # convenience: exec docker CLI with DOCKER_HOST set
```

Exit codes: `0` success, `1` failure, `2` usage error, `3` unsupported device,
`4` artifacts missing/unverified. `doctor --json` is the machine-readable
capability matrix that the compat table is generated from — no hand-written
green ticks.

## 7. Failure classification

Every failure must name a cause the user can act on:

`unsupported-page-size`, `seccomp-denied` (→ one CPU, or device unsupported),
`oom-killed`, `ubd-lock`, `marker-missing` (kernel booted but guest init died),
`net-helper-dead`, `socket-in-use`, `artifact-checksum`.

A generic "it failed" is a bug in the supervisor, not an acceptable state.

## 8. Open questions for M1

1. Kernel: vendored series + which defconfig? Size after strip?
2. Guest libc: Alpine/musl vs Debian/glibc for `dockerd` compatibility.
3. Does `seccomp=on` work on a stock unpatched Android 13–15 device? (Biggest
   single risk to real-world performance.)
4. M3a TLS leg vs going straight to M3b channel — depends on whether the arm64
   port carries a usable channel transport.
5. Compose on the host: current Compose builds on Termux aarch64 or guest-only.
