# dktx — a real Docker Engine for Termux

`dktx` gives Termux users a **real Docker Engine**: genuine `containerd` +
`dockerd` + `runc`, with real namespaces, real cgroups, real `overlay2` and real
bridge networking — and the genuine `docker` CLI talking to it over a unix
socket, exactly like a laptop.

It does that **without root** by running a real Linux kernel as an ordinary
Termux app process (arm64 **User-Mode Linux**), and by bridging that guest's
Docker socket back onto a socket in `$PREFIX`. You type `docker`, you get
Docker.

> **Status: M0 — skeleton only.** The documentation, the CLI surface and the
> build scaffolding are here; nothing runs yet. See [Milestones](#milestones).

Research and the reasoning behind all of this:
[`docs/docker-on-termux/feasibility.md`](../docs/docker-on-termux/feasibility.md).
Design: [`docs/design.md`](docs/design.md). Feature truth table:
[`docs/compat-matrix.md`](docs/compat-matrix.md).

---

## Why not `udocker` / `proot-distro`

Because they are not Docker. `proot` is path translation under `ptrace`: no PID,
network or IPC isolation, no cgroups, no seccomp profiles, no iptables/NAT, and
no `/dev/fuse` on Android so no `fuse-overlayfs`. Podman's own maintainer
declined the same idea as not possible ("the environment created by proot is not
powerful enough"). The results are real but they are a compatibility illusion:
`--net=host` only, no `docker stats`, no real port publishing, classic builder
with one flattened layer.

A real kernel inside a userspace process gives the guest genuine kernel
services, so Docker's own isolation machinery works instead of being faked. See
the feasibility document for measurements and citations.

## How it works (one paragraph)

`dktx` boots a pinned, checksummed arm64 UML kernel with a lean rootfs image;
inside that guest a minimal init mounts cgroup2 and starts `containerd` and
`dockerd`; `dktx` waits for a readiness marker, then opens a bridge so that
`$PREFIX/var/run/docker.sock` on the Termux side reaches the guest's Docker API.
Guest `dockerd` only ever listens on loopback or a unix socket. Any TCP leg is
TLS with generated client certificates, because other apps on the phone can
reach loopback ports. `dktx doctor` tells you what *your* device can actually do.

## Layout

```
dockerd-termux/
  README.md              this file
  Cargo.toml             workspace-free single crate, std-only
  src/main.rs            dktx CLI: up | down | status | doctor | shell | docker
  docs/design.md         architecture, socket bridge, lifecycle, threat model
  docs/compat-matrix.md  which Docker features are real on which backend
  guest/init             guest PID 1 script (stub)
  kernel/README.md       how the vendored arm64 UML series is laid out
  scripts/
    vendor-kernel.sh     import the pinned UML patch series (GPL-2.0)
    build-rootfs.sh      build the guest rootfs image
    smoke.sh             marker-based end-to-end smoke test
```

Kernel CI lives at the repository root, `.github/workflows/kernel-um-arm64.yml`,
because GitHub only reads workflows there. It applies the vendored series onto a
pinned upstream tag and builds it; it does not touch `mobile/`.

`mobile/` at the repository root is an unrelated Expo app and is not touched.

## Quickstart (planned — does not work yet)

```sh
pkg install rust git curl tar
git clone <this repo> && cd dockerd-termux
cargo build --release
./target/release/dktx doctor      # capability matrix for this device
./target/release/dktx up          # fetch kernel+rootfs, boot guest, bridge socket
export DOCKER_HOST=unix://$PREFIX/var/run/docker.sock
docker run --rm hello-world
```

Not yet available as a Termux package.

## Milestones

| | Deliverable | State |
|---|---|---|
| M0 | feasibility doc, design, compat matrix, CLI skeleton, scaffolding | **this commit** |
| M1 | vendor + CI-build the kernel; boot guest to a shell with a readiness marker; measure sizes | next |
| M2 | `docker run hello-world` **inside** the guest | |
| M3 | **the demo:** host-side `docker version` and `docker run --rm busybox echo hi` over `unix://$PREFIX/var/run/docker.sock` | |
| M4 | persistent store on `/data`, `pull/ps/logs/exec`, `compose up/down` | |
| M5 | rooted backend behind the same CLI; `dktx doctor` capability matrix | |
| M6 | lifecycle hardening: wakelock, phantom-process guidance, auto-restart, clean shutdown ≤15 s | |

## Design decisions already taken

* **Unrooted first.** UML-hosted real engine is the primary path, not a
  fallback. Most Termux users are unrooted or lack a privileged kernel.
* **Rooted real `dockerd` is backend #2**, behind the same CLI, at M5.
* **Vendor the kernel series (GPL-2.0) and build it in CI.** The arm64 UML port
  is downstream and unmaintained; we own the floor.
* **Security is part of the design:** `0600` socket, guest daemon on loopback
  only, TLS + generated certs on any TCP leg, threat model written down.

## Non-goals

* Reimplementing the Docker Engine API. We run the real engine; if you want a
  proot shim, `udockerd` exists and is honest about its limits.
* Rootless Docker. The guest's `dockerd` runs as **guest root**; that is not
  host root, and it is not rootless Docker. We will not call it that.
* Running untrusted code with VM-grade isolation. UML is not a hypervisor
  boundary — a guest-kernel bug is a bug in your Termux process.
* Desktop GUI apps, Waydroid-style Android-in-container, USB passthrough.
* Anything to do with `mobile/`.

## Build note (please read)

**The Rust stubs are unbuilt.** There is no Rust toolchain in the environment
this skeleton was written in, and installing one (hundreds of MB of compiler
plus a target directory) contradicts the project's lean-disk constraint. So
`src/main.rs` is written to compile as std-only Rust with no dependencies, but
it has **not** been compiled or `cargo check`ed. Treat the first `cargo build` as
a real task, not a formality. Nothing in this repo claims otherwise.

Likewise: no kernel binaries, no rootfs images and no build output are committed
here, by design. `kernel/` holds a *recipe*, not 130 MB of vmlinux.
