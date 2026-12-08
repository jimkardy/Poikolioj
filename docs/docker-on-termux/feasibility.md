# Docker Engine on Android / Termux — feasibility assessment

Status: research + design, 2026-12-08. Companion documents:
`dockerd-termux/README.md`, `dockerd-termux/docs/design.md`,
`dockerd-termux/docs/compat-matrix.md`.

Audience: Termux from **F-Droid**, **arm64**, **no Play Store**, most users
**unrooted** and without a privileged/container-capable kernel. A rooted device
with a container-capable kernel is supported as a second backend, not as an
assumption.

Goal: something as close to real Docker as possible — ideally the genuine
`docker` CLI (and Compose) talking to a Docker Engine API daemon over a unix
socket, not another `udocker`-style wrapper.

---

## TL;DR

1. **A real `dockerd` cannot run directly inside Termux**, rooted or not, in the
   ordinary sense — and the reason is not that "Android lacks namespaces and
   cgroups". Android *is* Linux and uses both constantly. The barrier is
   **access**: an app has `CapEff=0`, no `CAP_SYS_ADMIN` / `CAP_NET_ADMIN`, no
   writable `/proc/sys`, no `/dev/net/tun`, and `/dev/fuse` is root-only. See
   [§2](#2-what-android-actually-gives) and [§3](#3-the-four-architectures).
2. **The closest thing to real Docker on an unrooted phone is a real Linux
   kernel running as an ordinary app process — arm64 User-Mode Linux (UML)** —
   with the genuine `containerd` + `dockerd` + `runc` inside it. Reported
   working: `overlay2` on cgroup v2, `docker run hello-world`, BuildKit builds,
   Compose v2.29.7 stacks. Sources: [zalexdev/linux-um-arm64], [uml4termux],
   [Podroid v1.3.0].
3. **A proot-based OCI shim is not close enough**, and the niche is already
   occupied by [`udockerd`](https://pypi.org/project/udockerd/). proot is path
   translation under `ptrace`, not kernel isolation: no PID/net/IPC isolation,
   no cgroups, no seccomp profiles, no iptables/NAT, no `/dev/fuse` so no
   `fuse-overlayfs`. Podman's maintainer closed the equivalent request as *not
   planned* — "the environment created by proot is not powerful enough to run
   Podman" ([podman#26186]).
4. **Decided:** unrooted-first, UML-hosted **real** engine as the primary
   backend, rooted real-`dockerd` as backend #2 behind the same CLI, and
   `dktx doctor` prints the device capability matrix. Security posture is part
   of the design, not an afterthought: [§6](#6-security-posture).
5. **Biggest risks, stated up front:** the arm64 UML port is a downstream,
   explicitly unmaintained 38-commit series on a Linux 7.2-rc4 base; it is not
   in the Termux repos; networking is a userspace TCP/IP stack; and Android's
   app lifecycle (LMK, Doze, phantom-process killer) can kill a good guest.
   See [§5](#5-hard-blockers).

---

## 1. What a real Docker Engine needs

Requirements below are Moby's own, from
[`contrib/check-config.sh`](https://github.com/moby/moby/blob/master/contrib/check-config.sh)
("Generally Necessary" list), plus the daemon's non-kernel prerequisites.

| Requirement | Why `dockerd` needs it | Unrooted Termux app | Rooted Android |
|---|---|---|---|
| `NAMESPACES`, `NET_NS`, `PID_NS`, `IPC_NS`, `UTS_NS`, mount ns | container isolation via `clone()`/`unshare()` | Supported by the kernel, but **creating them is denied** to an app | Works — *if* the kernel enables them and SELinux allows the domain |
| cgroup v2 (`cpu io memory pids cpuset`) | limits, `docker stats`, OOM kill, `--pids-limit` | Hierarchy visible at `/sys/fs/cgroup` but **read-only** for apps | Needs a **writable delegated subtree**; do not fight Android's own hierarchy |
| `VETH`, `BRIDGE`, `BRIDGE_NETFILTER`, `IP_NF_NAT`, `NETFILTER_XT_MATCH_*`, `NF_TABLES` / `NFT_*` | `docker0`, port publishing, outbound NAT | **No `CAP_NET_ADMIN`** → cannot create links or netfilter rules at all | Works if the vendor kernel kept the symbols (many trim them) |
| `OVERLAY_FS` + `mount` privilege | `overlay2` image layering | **Cannot mount**; and no `fuse-overlayfs` fallback because `/dev/fuse` is `crw------- root` ([termux-app#807]) | Works, but **not on `/data/data`** — the data-root must live elsewhere, e.g. `/data/docker` ([FreddieOliveira gist]) |
| `SECCOMP`, `SECCOMP_FILTER` | Docker's default seccomp profile | Filter *installation* is fine; there is no real mount/pid ns for it to protect | Works |
| `POSIX_MQUEUE` (+ `/dev/mqueue`) | standard container mounts | Partial | Partial |
| Writable `/run`, `/var`, pidfile | `dockerd` hardcodes `mkdir /run/docker/plugins` | `/` is read-only; needs a **private mount namespace + synthetic root**, not a `/system` remount ([Android 16 gist]) | Same trick required |
| `KEYS`, `CGROUP_BPF`, `CGROUP_PIDS` | keys, device BPF, pid limits | Denied | Usually present |
| **Privilege to write the above** | — | **This is the blocker** | Root + SELinux handling |

Verdict on this section: the kernel features are mostly *there* on a modern
arm64 Android kernel; the **ability to use them from an unprivileged app is
not**, and that is the platform's security model working as intended.

---

## 2. What Android actually gives

### Unrooted (the primary audience)

* App sandbox: own UID, `untrusted_app` SELinux domain, app seccomp filter,
  `CapEff=0`, unreadable `/proc/sys`, read-only `/` and `/system`.
* No `/dev/net/tun`, no `CAP_NET_ADMIN`, no `CAP_SYS_ADMIN`, no mount.
* `/dev/fuse` is root-only on Android (unlike a normal Linux distro, where it is
  world-writable) — so `fuse-overlayfs` **cannot** substitute for `overlayfs`.
  Evidence: [termux-app#807].
* `/sdcard` is FUSE and mounted `noexec`; anything executable must live on
  `/data` ([raphael-docker-kernel notes]).
* `/data/data/<pkg>` has mount options that break `overlayfs` even with
  privilege — the classic failure mode when putting a Docker data-root inside
  the Termux prefix ([FreddieOliveira gist]).
* Android 11+ (API 30) is the practical floor for a modern static userspace: the
  bionic UML builds need `statx(30)` and `getrandom(28)`; there is a report of
  Android 10 dying with `SIGSYS` ([uml4termux KNOWN-LIMITS]).
* Android 12+ limits a *background* app to 32 child processes system-wide
  (phantom process killer), plus LMK and Doze/screen-off freezing. Without a
  wakelock and without disabling child-process restrictions, long-lived guests
  get killed ([Podroid v1.3.0], [uml4termux KNOWN-LIMITS]).
* Android 15+ devices may ship **16 KB page** kernels; the arm64 UML guest is
  built for 16 KB pages, which works on both 4 KB and 16 KB hosts, but 16 KB
  hosts are the least-tested case ([uml4termux FAQ]).

### Rooted (backend #2)

Root removes the privilege wall but adds its own work: a container-capable
kernel, a writable cgroup subtree, a private mount namespace with synthetic
`/run` and `/var`, data-root on `/data`, and SELinux policy. Two live traps:

* **Termux's Go toolchain rewrites `execve()` into `/system/bin/linker64`**, which
  breaks `runc`'s `/proc/self/exe` re-exec; use upstream static binaries
  ([Android 16 gist]).
* Termux's `root-repo` docker has historically been pinned to 20.10.12
  ([cosyra]) while current guides report 24.x+ ([Docker-On-Android]) — versions
  must be verified per device, not assumed.

A stock-ish Android 4.19 kernel can already carry namespaces, cgroup2,
overlayfs, veth and netfilter ([Android 16 gist]); older/trimmed vendor kernels
need a rebuild ([raphael-docker-kernel], [android-linux-server]).

---

## 3. The four architectures

### (a) Real `dockerd` + `containerd` on a rooted device

**What it is.** Install upstream static `dockerd`/`containerd`/`runc`, provide a
private mount namespace with synthetic `/run`/`/var`, point the data-root at
`/data`, let it use the existing cgroup2 mount.

* **Pros:** this *is* Docker — full Engine API, BuildKit, Compose, `docker0`
  bridge, published ports, volumes, `stats`. Least code: fix plumbing, don't
  reimplement an engine.
* **Cons:** root required → outside most of the audience. Device- and
  kernel-dependent; may need a custom kernel. SELinux and cgroup delegation
  work. Historical package/version and Go-`execve` traps above.
* **Verdict:** maximum fidelity, minimum reachability. Keep as backend #2.

### (b) A real Linux kernel in user mode, unrooted — arm64 UML

**What it is.** `ARCH=um SUBARCH=arm64`: the Linux kernel compiled to run as an
ordinary aarch64 process. Guest instructions execute **natively**; only syscalls
are intercepted and serviced by the guest kernel. Inside the guest, `mount`,
`unshare`, cgroups, `iptables`, overlayfs and `runc` are *real kernel
operations* implemented by a real kernel — Android only sees the ordinary
syscalls the guest kernel makes for itself, all of which an unprivileged app may
make ([uml4termux ARCHITECTURE]).

* **Status (tested, not asserted):** boots Alpine and Debian 12, 4 KB and 16 KB
  guest pages; `PTRACE_SYSEMU` plus cancellation/substitution fallbacks on
  Android kernels older than 5.3; `SECCOMP` and `ptrace` userspace modes;
  modules; userspace TCP/IP; **`dockerd` with `overlay2` on cgroup v2 and
  `docker run hello-world` pulls and runs** ([zalexdev/linux-um-arm64]).
  `uml4termux` additionally reports Compose v2.29.7 and BuildKit builds
  ([uml4termux KNOWN-LIMITS]).
* **Costs measured:** ~2.0 µs/syscall in-app for the seccomp fast path vs ~0.08 µs
  native and ~25 µs for the ptrace fallback; page faults ~1.77× native per byte
  at 16 KB guest pages; `forkexec` ≈ 1.2 ms vs 3.2 ms native in `adb shell`
  conditions ([zalexdev benchmarks]). Independent app-side numbers: boot to
  ready 13–18 s (QEMU 33–41 s), Node CPU loop 4.0× faster than QEMU,
  `npm install` ~2× faster, but **`docker run --rm alpine true` is not faster
  than QEMU** (8.2 s vs 7.6 s) — container start is dominated by things UML does
  not accelerate ([Podroid v1.3.0]).
* **Multicore:** ptrace mode is single-CPU ("SMP is not supported with ptrace
  userspace"). `seccomp=on` is required for `ncpus=4`, and only if the Android
  seccomp policy lets UML install its filter ([uml4termux ARCHITECTURE]).
* **Size:** the shipped UML kernel artifact is ~130 MB unstripped
  ([uml-transport]); the reference Debian+Docker rootfs is ~1.2 GiB as shipped
  ([uml4termux KNOWN-LIMITS]). A stripped kernel plus a lean Alpine + dockerd
  rootfs is far smaller — **to be measured**, not assumed, in M1.
* **Networking:** no tap device, no `CAP_NET_ADMIN`, so the guest's `vec0`
  device is a *userspace* transport. `passt` works outbound but not inbound as
  shipped; `gvproxy` + BESS gives outbound **and** inbound port forwarding
  ([uml4termux ARCHITECTURE]).
* **Cons:** downstream port, explicitly unmaintained, RC base kernel, not
  packaged upstream; single tested device for the reference project (plus two
  phones for Podroid); 32-bit userspace absent (`CONFIG_COMPAT` off, needs
  `qemu-user-static` + `binfmt_misc`); no swap accounting; no cgroup v1; guest
  vDSO time unmerged; **not a security boundary** — the guest kernel is the
  app's own privileges; RAM is phone RAM (`mem=1024M` was the working point).
* **Verdict:** the only unrooted path that gives genuine namespaces, cgroups,
  overlayfs and netfilter — i.e. the only unrooted path where the thing
  answering the socket *is* `dockerd`.

### (c) OCI runtime shim on proot + a Docker-API daemon

**What it is.** A daemon speaking the Engine API, driving `crun`/`runc` under
`proot` and `fuse-overlayfs`. This is what most people reach for.

* **Already built:** [`udockerd`](https://pypi.org/project/udockerd/) is a
  Docker-Engine-API-compatible daemon backed by `udocker`, "built for running
  containers on Termux (Android) without any extra privileges". Also
  `proot-distro` now pulls OCI images and builds Dockerfiles without a daemon
  ([proot-distro]).
* **What structurally breaks:**
  * **No namespaces:** proot cannot synthesize PID/net/IPC/user namespaces.
    `podman` fails with `cannot clone: Invalid argument` / `cannot re-exec
    process`; maintainers declined it ([podman#26186]).
  * **No cgroups:** `--memory`, `--cpus`, `--pids-limit`, `docker stats` are
    fiction or unimplemented.
  * **No seccomp profiles** — the isolation story Docker actually relies on.
  * **No netfilter/NAT:** `--net=host` only, no per-container IPs, no real port
    publishing. `udockerd` says this plainly: "Networking is always effectively
    `--net=host` … API responses report this honestly".
  * **No `/dev/fuse`** → no `fuse-overlayfs` → each container needs a full
    rootfs copy, which is what makes the approach disk-hungry.
  * proot cannot nest, and it refuses to run inside another proot ([proot-distro]).
  * `docker build` is the classic builder, one flattened layer per build, no
    cache; no BuildKit ([udockerd]).
* **Verdict:** a compatibility illusion that is honest about being one. Good for
  "give me an image rootfs and run a command"; not "the closest to real".

### (d) Alternatives worth naming

* **AVF / "Linux development environment" (Android 15 QPR1+, Android 16):** a
  real Debian VM on pKVM, enabled in Developer options, ~567 MB image
  ([Android 15 release notes], [AOSP use cases], [Android Authority]). A real
  kernel means Docker works properly inside it. But it requires *non-protected
  VM* support: Tensor, Exynos 2500/2600 and some MediaTek — **Qualcomm Snapdragon
  generally cannot** ([Android Authority on Snapdragon]). It is a separate app
  and VM, not a Termux daemon, and Termux cannot drive it directly. Best
  experience *where supported*; zero help for the rest of the audience.
* **Podroid:** already ships AVF, QEMU and (experimental) UML backends, with UML
  adding only ~13 MB to the APK ([Podroid v1.3.0]). An existence proof, and a
  warning: it uses the same downstream kernel port.
* **QEMU-TCG in Termux:** viable but every guest instruction is interpreted;
  2.5–4× slower than UML on compute and slower to boot ([Podroid v1.3.0]). USB
  passthrough works there and not in UML. Keep as a possible future backend, not
  the primary.
* **gVisor / `runsc`:** panics on Android (`/proc/sys/vm/mmap_min_addr`
  unreadable) and has no plans to support Android without namespace support
  ([gvisor#12544] as reported in [android-docker-qemu PLAYBOOK]).
* **Doki:** claims a Docker/Podman-compatible rootless engine on Termux, but its
  own docs say `dokid` "depend[s] on Linux namespaces, cgroups v2, and overlayfs
  syscalls" ([Doki]). Treat as unverified until reproduced on a stock phone.
* **Rootless Docker inside the guest:** not what UML gives us — `dockerd` runs as
  **guest root** there. Do not describe it as rootless Docker.

---

## 4. Ranking, and the recommendation

**Fidelity order:** (a) rooted real `dockerd` > **(b) UML-hosted real `dockerd`,
unrooted** > (d) AVF Debian VM where supported > (c) proot API shim.

**Recommendation: (b) as the primary backend, with (a) as backend #2 behind the
same CLI.** Rationale: it is the only unrooted route where the process answering
the socket over the unix socket *is* `dockerd`, with real `runc`, real
`overlay2`, real bridge networking and real BuildKit — and it needs no root, no
`/dev/kvm`, no adb grant and no special permission.

The interesting engineering is therefore **not** "reimplement Docker". It is:

1. making a real kernel boot reliably inside an Android app and staying alive
   under LMK/Doze/phantom-process pressure;
2. **bridging the guest's Docker socket onto a Termux unix socket**, so the user
   runs `docker` and never learns a VM is involved;
3. being honest, in `dktx doctor` and in the docs, about exactly which Docker
   features are real, which are degraded, and which are absent on *this* device.

---

## 5. Hard blockers

| # | Blocker | Impact | Mitigation |
|---|---|---|---|
| 1 | arm64 UML is a **downstream, unmaintained** 38-commit series on Linux 7.2-rc4; its author says he will not shepherd it upstream ([zalexdev]) | Our floor is someone else's abandoned branch; kernel bugs are ours | **Vendor the patch series (GPL-2.0) and build it in CI** — decided |
| 2 | Not in the Termux repos (`pkg install` won't get it) ([uml4termux FAQ]) | Manual/script install only | Ship our own installer + checksummed artifacts |
| 3 | Userspace networking (`gvproxy`/BESS, `passt`) | Extra moving part; `gvproxy` dies with the peer and must run per guest | Supervisor owns its lifecycle; restart on reconnect |
| 4 | Android lifecycle: 32-child background limit, LMK, Doze | A good guest can be killed | Wakelock, foreground service guidance, `dktx doctor` checks, documented Developer-options toggle |
| 5 | Not a security boundary; `hostfs` exposes host storage | Guest code == app privileges | Never publish `hostfs` to untrusted code; rootfs image instead |
| 6 | ptrace mode = 1 CPU, ~10× syscall cost | "Docker is slow" reports | Force `seccomp=on`; refuse ptrace mode by default |
| 7 | No 32-bit userspace (`CONFIG_COMPAT` off) | armv7/i386 images fail | Document; optional `qemu-user-static` + `binfmt_misc` inside the guest |
| 8 | `docker compose` v2 has a closed-not-planned crash on Termux aarch64 ([compose#10511]) | Compose on the host may be unusable | Prefer Compose *inside* the guest; retest on current versions |
| 9 | Size: 130 MB kernel artifact, ~1.2 GiB reference rootfs | Disk-hungry on a phone | Strip the kernel, lean Alpine rootfs, measure in M1, never commit binaries |
| 10 | One tested device for the reference port | Generalising is unsafe | `dktx doctor` records the capability matrix per device; collect reports |

---

## 6. Security posture

Required by the product decision ("as secure and reliable as possible"):

* **Socket permissions:** the Termux-side socket is `0600`, owned by the Termux
  user, in `$PREFIX/var/run/`; no group, no world access. `DOCKER_HOST` points at
  it explicitly — we do not claim `/var/run/docker.sock`.
* **Guest daemon bound to loopback only.** `dockerd` in the guest listens on a
  unix socket and, if a TCP leg is needed for the bridge, on `127.0.0.1` — never
  `0.0.0.0`.
* **Any TCP leg is TLS with generated certs** (`--tlsverify`, client cert in
  `~/.docker`), because *any* app on the phone can connect to host loopback
  ports. A bare `tcp://127.0.0.1:2375` is unacceptable: the Docker API has no
  authentication of its own.
* **Prefer removing the TCP leg entirely** (M3 milestone): carry the API over a
  UML channel instead of a forwarded port.
* **Documented threat model**, because UML is *not* a hypervisor boundary: a
  guest-kernel bug is a bug in the app's process. `hostfs` is off-limits for
  untrusted code. The `gvnet.sock` control channel is trusted and must not be
  handed to other apps ([uml4termux ARCHITECTURE] §8).
* **Data-root outside the Termux prefix**, on `/data` (e.g.
  `/data/docker-dktx`), both because overlayfs misbehaves under `/data/data` and
  because it is the storage users actually want to keep.

---

## 7. What must be measured before claiming anything (M1)

1. Stripped UML kernel size and stripped rootfs size (target: kernel ≤ 40 MB,
   rootfs ≤ 250 MB with `dockerd`+`runc`+`containerd`).
2. Boot-to-ready and `docker run --rm busybox echo hi` latency on at least two
   SoCs, with `seccomp=on`.
3. Whether `seccomp=on` (and therefore >1 CPU) works on a stock, unpatched
   Android 13/14/15 device — the single biggest unknown for real-world use.
4. Whether `docker compose up` works on the host with a current Compose build, or
   only inside the guest.
5. Guest stability across screen-off/Doze with a wakelock held.

---

## Sources

Kernel / platform requirements
* Moby `check-config.sh` — https://github.com/moby/moby/blob/master/contrib/check-config.sh
* `dockerd` CLI reference (sockets, cgroup driver) — https://docs.docker.com/reference/cli/dockerd
* Android 15 release notes, Linux development environment — https://developer.android.com/about/versions/15/release-notes
* AOSP virtualization use cases — https://source.android.com/docs/core/virtualization/usecases
* Android Authority, Linux Terminal + Snapdragon — https://www.androidauthority.com/snapdragon-chips-android-linux-terminal-3608648/
* Termux `/dev/fuse` is root-only — https://github.com/termux/termux-app/issues/807

arm64 UML
* zalexdev/linux-um-arm64 (port, status, benchmarks) — https://github.com/zalexdev/linux-um-arm64
* Raymer8639/linux-um-arm64 (packaging fork) — https://github.com/Raymer8639/linux-um-arm64
* uml4termux (architecture, known limits, FAQ, upstream position) — https://github.com/michaelamoetoevsky/uml4termux
  * https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/ARCHITECTURE.md
  * https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/KNOWN-LIMITS.md
  * https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/FAQ.md
  * https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/UPSTREAM.md
* uml-transport release artifact sizes — https://github.com/GlassOnTin/uml-transport
* Podroid v1.3.0 release notes (backends, measured speeds, UML caveats) — https://github.com/ExTV/Podroid/releases/tag/v1.3.0

Rooted Android
* FreddieOliveira, "Docker natively on Android" gist — https://gist.github.com/FreddieOliveira/efe850df7ff3951cb62d74bd770dce27
* Android 16 rooted notes (Go execve rewrite, synthetic root) — https://gist.github.com/adrijshikhar/73483c71084d90523b170b0539b0cda4
* OshekharO/Docker-On-Android (root-repo packages, kernel requirements) — https://github.com/OshekharO/Docker-On-Android
* raphael-docker-kernel Android notes — https://github.com/xiziphus/raphael-docker-kernel/blob/main/docs/ANDROID-NOTES.md
* android-linux-server (custom kernel build account) — https://github.com/mhndt/android-linux-server

proot / shim approaches
* udockerd (Docker Engine API over udocker, for Termux) — https://pypi.org/project/udockerd/
* proot-distro limitations — https://github.com/termux/proot-distro
* podman#26186 "how can I run podman in termux with proot?" — https://github.com/podman-container-tools/podman/issues/26186
* docker/compose#10511 (compose plugin on Termux) — https://github.com/docker/compose/issues/10511
* Doki (claims Docker/Podman API on Termux) — https://github.com/OpceanAI/Doki
* android-docker-qemu playbook (gVisor / proot findings) — https://github.com/sulthonzh/android-docker-qemu/blob/main/PLAYBOOK.md
* cosyra, "Run Docker on Termux: what actually works" — https://cosyra.com/guides/run-docker-on-termux.html

[zalexdev]: https://github.com/zalexdev/linux-um-arm64
[zalexdev benchmarks]: https://github.com/zalexdev/linux-um-arm64
[uml4termux]: https://github.com/michaelamoetoevsky/uml4termux
[uml4termux ARCHITECTURE]: https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/ARCHITECTURE.md
[uml4termux KNOWN-LIMITS]: https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/KNOWN-LIMITS.md
[uml4termux FAQ]: https://github.com/michaelamoetoevsky/uml4termux/blob/main/docs/FAQ.md
[uml-transport]: https://github.com/GlassOnTin/uml-transport
[Podroid v1.3.0]: https://github.com/ExTV/Podroid/releases/tag/v1.3.0
[termux-app#807]: https://github.com/termux/termux-app/issues/807
[FreddieOliveira gist]: https://gist.github.com/FreddieOliveira/efe850df7ff3951cb62d74bd770dce27
[Android 16 gist]: https://gist.github.com/adrijshikhar/73483c71084d90523b170b0539b0cda4
[raphael-docker-kernel]: https://github.com/xiziphus/raphael-docker-kernel
[android-linux-server]: https://github.com/mhndt/android-linux-server
[Android 15 release notes]: https://developer.android.com/about/versions/15/release-notes
[AOSP use cases]: https://source.android.com/docs/core/virtualization/usecases
[Android Authority]: https://www.androidauthority.com/android-linux-terminal-app-available-3532999
[Android Authority on Snapdragon]: https://www.androidauthority.com/snapdragon-chips-android-linux-terminal-3608648/
[podman#26186]: https://github.com/podman-container-tools/podman/issues/26186
[proot-distro]: https://github.com/termux/proot-distro
[udockerd]: https://pypi.org/project/udockerd/
[compose#10511]: https://github.com/docker/compose/issues/10511
[Doki]: https://github.com/OpceanAI/Doki
[gvisor#12544]: https://github.com/google/gvisor/issues/12544
[android-docker-qemu PLAYBOOK]: https://github.com/sulthonzh/android-docker-qemu/blob/main/PLAYBOOK.md
[cosyra]: https://cosyra.com/guides/run-docker-on-termux.html
[Docker-On-Android]: https://github.com/OshekharO/Docker-On-Android
