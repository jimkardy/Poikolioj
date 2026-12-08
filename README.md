# dktx — real Docker on Android/Termux (no root, arm64)

```sh
curl -fsSL https://raw.githubusercontent.com/jimkardy/dktx/main/dockerd-termux/install.sh | bash
```

That one line downloads a prebuilt binary, checks its checksum and installs `dktx`
into Termux. No compiler, no root, no `sudo`, nothing to configure, and re-running
it upgrades in place.

> **Status: early, pre-release.** The installer is finished and tested on arm64,
> and the guest kernel is real: it is built from our own pinned source in CI
> (8.9 MiB stripped) and boots to `DKTX_GUEST_READY` in `SECCOMP` mode on an arm64
> Linux runner. What is missing is the wiring — `dktx up` does not yet launch that
> kernel or expose the Docker socket, so it still stops with "not implemented".
> Nothing has been run on a phone. See [Limitations](#limitations) and
> [`docs/m1.md`](dockerd-termux/docs/m1.md) for the exact state, in numbers.

## What it is

dktx runs a real Linux virtual machine on your phone — not an emulator, not a
container runtime reimplementation — and inside it runs the ordinary
`containerd`, `dockerd` and `runc`. Your normal `docker` CLI talks to that engine
over a unix socket, so `docker run`, `docker ps`, `docker compose` and images from
Docker Hub behave the way they do on a laptop. It needs no root, no custom kernel,
no proot and no udocker: the guest kernel runs as an ordinary app process.

## Why not udocker or proot-distro

They are useful, and they are not Docker. `udocker` and `proot-distro` fake a
container with `ptrace` path translation, so there are no real PID, network or IPC
namespaces, no cgroups (so no memory or CPU limits), no seccomp profiles, and
`iptables`/NAT and `docker network` do not work. Because their emulation is at the
syscall level, they are also slow and break on software that does its own
namespaces or mounts, which on Android means `fuse-overlayfs` — root-only there —
is out too. dktx does not emulate: it boots a real kernel and lets the real engine
do real container isolation.

## How it works

1. `dktx` boots an arm64 **User-Mode Linux** kernel. UML is a Linux kernel built to
   run as a normal userspace process, so it needs no root, no `/dev/kvm` and no
   bootloader — it is just an executable your app is allowed to run.
2. Inside that guest is a small rootfs with the genuine upstream `containerd`,
   `dockerd` and `runc`, plus the real `docker` CLI.
3. `dktx` bridges the guest's Docker socket onto `$PREFIX/var/run/docker.sock`, so
   `export DOCKER_HOST=unix://$PREFIX/var/run/docker.sock` makes the stock `docker`
   client speak to a stock engine.

A rooted phone is a second backend behind the same CLI later on (`dktx doctor`
prints which backends your device supports). The unrooted path is the primary one,
because that is most Termux users.

## Requirements

- **arm64 / aarch64** — essentially every phone since ~2017, plus most Android
  tablets and Chromebooks.
- **Termux from F-Droid.** The Play Store build is deprecated and behaves
  differently; the installer refuses to run outside a real Termux.
- **Android with a 5.3-or-newer kernel** for the fast path. Older kernels only have
  the slow `ptrace` path, which also limits the guest to one CPU.
- **A seccomp caveat you should know about up front.** dktx wants to install a
  seccomp filter, which is what gives the guest more than one CPU. Some Android
  builds do not allow an app to do that. The probe at the end of this README tells
  you in one paste whether your phone does.
- **Disk:** the base rootfs is 224.5 MiB (measured), before any images you pull —
  allow a few GB for a comfortable working set. Images live on your phone, so a
  `node:20` image plus build cache is the usual space hog, same as on a laptop.
- **RAM:** not measured on a device yet, so no number is claimed here. The engine
  itself is `dockerd` 68 MB + `containerd` ~32 MB + `runc` 11 MB on disk, which is
  a disk figure, not a resident-memory promise.
- **No compiler needed on the phone.** That is the point of the prebuilt binary.

## Limitations

Honest list, at v0.1.0 pre-release:

- **The engine does not run yet.** The installer, the CLI, the rootfs build and the
  kernel build are real and CI-checked, and the guest kernel boots to its ready
  marker in CI — but `dktx up` does not launch it yet, so it still says "not
  implemented".
- **One CPU unless seccomp is available.** UML's fast path needs a seccomp filter;
  without it the guest runs single-CPU and slower per syscall.
- **No cpusets.** UML is uniprocessor, so `docker info` reports no cpuset support.
  Containers still start; there is nothing to pin them to. The CI boot ran with
  one CPU (`CPUs=1`) because no `ncpus=` was passed.
- **Not wired up yet.** The kernel boots and the rootfs builds, but nothing
  connects them to `dktx up` or to `$PREFIX/var/run/docker.sock` yet.
- **Slow first boot and no true suspend.** The guest boots on demand; treat it like
  a small VM, not a daemon that is always instant.
- **Rooted mode is designed, not built** (M5).
- **Not tested on any physical Android device yet.** All results so far come from
  arm64 Linux CI runners, which are not phones.

## FAQ

**Does it need root?**
No. That is the whole design constraint: the guest kernel is a normal app process.
The installer actively refuses to run as root. A rooted-phone backend that skips
the VM is planned as an option, behind the same CLI.

**Is it real Docker?**
Yes. Genuine upstream `dockerd`, `containerd` and `runc` binaries, and the genuine
`docker` CLI, talking over a unix socket. It is not a reimplementation of Docker's
API, and it is not `podman`/`udocker` wearing a `docker` alias.

**Why is it a virtual machine instead of containers on Android directly?**
Android's app sandbox denies the namespaces, cgroups and mounts a container runtime
needs. A userspace-booted kernel gives the engine a normal Linux environment, which
is the only way to run the real thing without root.

**How big is it?**
Three measured pieces: the installer downloads a 338 KB static binary (338,528
bytes, sha256 in [`bin/SHA256SUMS`](dockerd-termux/bin/SHA256SUMS)); the guest
kernel is 8.9 MiB stripped (9,256,960 bytes); the guest rootfs is 224.5 MiB. The
boot initramfs used in CI is 3.9 MiB.

**Which Termux?**
F-Droid, on arm64. The installer checks both and refuses politely if either is wrong.

**Can I use the normal `docker` command?**
That is the intent — `export DOCKER_HOST=unix://$PREFIX/var/run/docker.sock` and use
whatever `docker` client you like. Note that Docker's official CLI is not packaged in
Termux today, so a client is still something you supply.

## Check your phone in one paste

This prints your host kernel and page size and tries to install a seccomp filter that
allows everything — exactly what the guest needs for more than one CPU.

```sh
pkg install -y python && python - <<'PY'
import ctypes, os, platform
libc = ctypes.CDLL(None, use_errno=True)
class F(ctypes.Structure):
    _fields_=[("code",ctypes.c_ushort),("jt",ctypes.c_ubyte),("jf",ctypes.c_ubyte),("k",ctypes.c_uint)]
class P(ctypes.Structure):
    _fields_=[("len",ctypes.c_ushort),("filter",ctypes.POINTER(F))]
insn=F(0x06|0x00,0,0,0x7fff0000)              # BPF_RET|BPF_K -> SECCOMP_RET_ALLOW
prog=P(1,ctypes.pointer(insn))
print("arch      :", platform.machine())
print("kernel    :", platform.release(), "(need >= 5.3 for PTRACE_SYSEMU)")
print("page size :", os.sysconf("SC_PAGE_SIZE"), "(4096 or 16384 both supported)")
print("no_new_privs:", libc.prctl(38,1,0,0,0), ctypes.get_errno())
print("seccomp install:", libc.prctl(22,2,ctypes.byref(prog),0,0), ctypes.get_errno())
PY
```

`seccomp install: 0` means the fast path is available. `EPERM`/`EINVAL` means that
phone is ptrace-only.

## Documentation

- [`docs/docker-on-termux/feasibility.md`](docs/docker-on-termux/feasibility.md) — the
  research this is built on, fully sourced: what Android denies, and why each
  alternative fails.
- [`dockerd-termux/docs/design.md`](dockerd-termux/docs/design.md) — architecture,
  backends, socket bridging, security model.
- [`dockerd-termux/docs/m1.md`](dockerd-termux/docs/m1.md) — measured numbers and
  current CI state: rootfs size, binary size, kernel build status.
- [`dockerd-termux/docs/compat-matrix.md`](dockerd-termux/docs/compat-matrix.md) — what
  maps to what, and what `docker info` will say.
- [`dockerd-termux/kernel/README.md`](dockerd-termux/kernel/README.md) — the vendored
  arm64 UML kernel series, how to build it, known build issues.

## Licensing

dktx itself is **MIT** (see [`LICENSE`](LICENSE)).

The vendored kernel patch series in
[`dockerd-termux/kernel/patches/`](dockerd-termux/kernel/patches/) is **GPL-2.0**,
derived from Linux and from the arm64 UML port; that is stated in
[`dockerd-termux/LICENSE`](dockerd-termux/LICENSE) and
[`dockerd-termux/kernel/README.md`](dockerd-termux/kernel/README.md). Kernel patches
stay under GPL-2.0; nothing here re-licenses them.
