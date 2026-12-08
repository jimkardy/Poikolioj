# dktx — a real Docker Engine for Termux

Paste this into Termux:

```sh
curl -fsSL https://raw.githubusercontent.com/jimkardy/Poikolioj/main/dockerd-termux/install.sh | bash
```

That is the whole install. No compiler, no root, no `sudo`, nothing to configure.
Re-running the same line upgrades in place. Install Termux from **F-Droid**, not
the Play Store build — arm64 only (every phone since ~2017).

Then:

```sh
dktx doctor          # what your phone can actually do
dktx up              # boot the engine
export DOCKER_HOST=unix://$PREFIX/var/run/docker.sock
docker run --rm hello-world
```

`dktx` gives you **genuine `containerd` + `dockerd` + `runc`** — real namespaces,
real cgroups, real `overlay2`, real bridge networking — with the **real `docker`
CLI** talking to it over a unix socket, exactly like a laptop. No root required:
it boots a real Linux kernel as an ordinary Termux app process (arm64
User-Mode Linux) and bridges that guest's Docker socket onto one in `$PREFIX`.

> **Status: M0 done, M1 in progress.** The installer works — it verifies and
> installs a prebuilt aarch64 binary (338 KB, static, no dependencies). The guest
> kernel and rootfs that `dktx up` needs are **not built yet**, so `dktx up`
> currently reports "not implemented". See [Status](#status) and
> [`docs/m1.md`](docs/m1.md).

---

## Why not udocker / proot-distro

Because they are not Docker, and the difference is not cosmetic. `proot` is path
translation under `ptrace`: no PID/net/IPC isolation, no cgroups, no seccomp
profiles, no iptables/NAT, and no `/dev/fuse` on Android so no `fuse-overlayfs`
either. The results are real but they are a compatibility illusion — `--net=host`
only, no `docker stats`, no real port publishing, classic builder with one
flattened layer. Podman's own maintainer declined the same idea: "the environment
created by proot is not powerful enough to run Podman".

A real kernel inside an app process gives the guest genuine kernel services, so
Docker's own isolation machinery works instead of being faked. The full
comparison, with measurements and sources, is in
[`docs/docker-on-termux/feasibility.md`](../docs/docker-on-termux/feasibility.md).

## Requirements

| | |
|---|---|
| OS | Android 11+ (API 30); Android 15/16's 16 KB pages supported |
| CPU | arm64 / aarch64 |
| Termux | from **F-Droid** (the Play Store build is deprecated and restricted) |
| Root | **not required** |
| Disk | ~230 MB for the guest rootfs, plus images you pull |
| RAM | 1 GB free is the working point; the guest is one app process |

## Install

**One line** (above). What it actually does, in order:

1. refuses to run if you are not on Termux/arm64, or if you are root;
2. downloads `bin/SHA256SUMS` and `bin/dktx-aarch64` from this repo;
3. verifies the sha256 and refuses to install on a mismatch;
4. installs atomically to `$PREFIX/bin/dktx` — a re-run with the same checksum
   is a no-op, a re-run with a new one is an upgrade;
5. prints the binary path, version and the next commands to run.

Useful knobs: `DKTX_VERSION=0.1.0` to pin a release instead of the branch tip.

**Manual**, if you prefer to see everything:

```sh
curl -fsSL -o dktx https://raw.githubusercontent.com/jimkardy/Poikolioj/main/dockerd-termux/bin/dktx-aarch64
curl -fsSL https://raw.githubusercontent.com/jimkardy/Poikolioj/main/dockerd-termux/bin/SHA256SUMS
sha256sum dktx                      # compare with the dktx-aarch64 line
install -m0755 dktx "$PREFIX/bin/dktx"
```

There is also a `.deb` built by CI. It is for Debian-in-proot users; Termux does
not use it.

## Commands

```
dktx up [--mem 1024M] [--cpus 4] [--foreground]   boot the engine
dktx down                                         stop it cleanly
dktx status [--json]                              state, pid, socket path
dktx doctor [--json]                              device capability matrix
dktx shell                                        shell inside the guest
dktx docker <args...>                             run the docker CLI against our socket
```

Exit codes: `0` ok, `1` failure, `2` usage, `3` unsupported device, `4` artifacts.

## Status

| | Deliverable | State |
|---|---|---|
| M0 | feasibility study, design, compat matrix, CLI skeleton | **done** |
| M0 | prebuilt aarch64 binary + one-line installer | **done** |
| M0 | vendored kernel series (56 patches, base `v7.2-rc4`) | **done** |
| M1 | CI kernel build, guest boot to `DKTX_GUEST_READY`, size numbers | workflow written, **not yet run** — see [`docs/m1.md`](docs/m1.md) |
| M2 | `docker run hello-world` inside the guest | not started |
| M3 | host-side `docker run` over `unix://$PREFIX/var/run/docker.sock` | not started |
| M4 | persistent store on `/data`, `compose up/down` | not started |
| M5 | rooted backend behind the same CLI; full `doctor` matrix | not started |
| M6 | wakelock/LMK lifecycle hardening | not started |

Measured so far: guest rootfs **224 MiB** uncompressed (235,363,419 bytes),
~114 MB of downloads, `dktx` binary **338 KB**. Kernel size is pending the first
CI build — the doc says so rather than guessing.

The installer has been run twice end-to-end against the live URL, plus a guard
refusal and a tampered-payload refusal; the transcript is in
[`docs/install-test.log`](docs/install-test.log). That run was on x86_64 Linux,
so it proves the installer's logic, **not** that dktx works on Android. The
arm64 run happens in `.github/workflows/install-test.yml`.

## What is real, and what is not

Read [`docs/compat-matrix.md`](docs/compat-matrix.md) before relying on anything.
The short version:

* **Real:** the engine, the API, `runc`, `overlay2`, namespaces, cgroups,
  bridge networking, port publishing, `docker stats`, seccomp profiles.
* **Degraded:** boot takes 13–36 s; container *start* is slow (syscall- and
  fault-bound, ~8 s for `alpine true`); one CPU unless `seccomp=on`;
  Prefer Compose inside the guest — host Compose v2 has a Termux aarch64 crash.
* **Absent:** 32-bit images, swap accounting, systemd-based images, USB/GPU
  passthrough, and `--net=host` is not different from the default in proot-land.
* **Never claimed:** rootless Docker. `dockerd` runs as guest root; that is not
  host root, and it is not rootless.

## Security

* The Termux-side socket is `0600` and owned by you. `DOCKER_HOST` points at it
  explicitly.
* Guest `dockerd` listens on loopback / a unix socket only, never `0.0.0.0`.
* Any TCP leg uses TLS with generated client certificates, because every app on
  the phone can reach loopback ports and the Docker API has no auth of its own.
* **UML is not a hypervisor.** The guest kernel runs with your Termux process's
  privileges. A guest-kernel bug escapes into Termux, not into a sandbox. Do not
  run untrusted images expecting VM-grade isolation. This is the honest trade for
  needing no root.
* Full threat model: [`docs/design.md`](docs/design.md) §3.

## Licensing

* **dktx is MIT** — see [`../LICENSE`](../LICENSE).
* **The vendored kernel patches are GPL-2.0**, because they are Linux kernel
  changes. They stay GPL-2.0 in `kernel/patches/`, keep their `Signed-off-by`
  lines, and produce a GPL-2.0 kernel binary. dktx never links against them; it
  only boots the kernel. Details: [`LICENSE`](LICENSE) and
  [`kernel/README.md`](kernel/README.md).
* containerd, Docker Engine and runc are Apache-2.0; Alpine has its own free
  licences. None of them are vendored here.

## How it works

One process, one kernel, one engine:

```
docker CLI ──unix──▶ $PREFIX/var/run/docker.sock (0600)
                          ▲ dktx proxy
      dktx (Rust) ────────┘  boots + supervises ↓
    UML process = guest kernel (aarch64, native instructions)
      /init → cgroup2 → containerd → dockerd → runc → your containers
```

Design, socket bridge, lifecycle and threat model: [`docs/design.md`](docs/design.md).

## Layout

```
dockerd-termux/
  README.md              this file
  install.sh             the one-liner
  LICENSE                MIT for dktx, GPL-2.0 note for the kernel patches
  bin/dktx-aarch64       prebuilt static binary (what install.sh installs)
  bin/SHA256SUMS         its checksum, verified by install.sh
  src/main.rs            CLI: up | down | status | doctor | shell | docker
  guest/init             guest PID 1
  kernel/patches/        56 vendored GPL-2.0 arm64 UML patches
  kernel/PINNED          pinned sha, base tag, what was excluded and why
  docs/design.md         architecture and threat model
  docs/compat-matrix.md  what is real on which backend
  docs/m1.md             measured sizes; what is still pending
  docs/install-test.log  installer test runs (see the caveat in the file)
  scripts/               vendor-kernel.sh, build-rootfs.sh, smoke.sh
```

Kernel CI lives at the repo root in `.github/workflows/` because GitHub only
reads workflows there. `mobile/` is an unrelated Expo app and is not touched.

## Building from source

You do not need this to install. For development on a Linux box:

```sh
cd dockerd-termux
cargo build --release --target aarch64-unknown-linux-musl   # what CI builds
cargo build --release                                       # for your own arch
./scripts/smoke.sh                                          # marker-based checks
```

The `.deb` and the release assets are produced by
`.github/workflows/dktx-build.yml`; the installer tests by
`.github/workflows/install-test.yml`. Both are free GitHub Actions on public
repos.

## What is needed next

1. **One kernel build fix.** The stub now links (needs
   `STUB_EXE_LDFLAGS="-static -no-pie"` with `LLVM=1`); the build then stops in
   `scripts/Makefile.vmlinux_a` with `No rule to make target 'built-in.a'`.
   Evidence and every attempt so far are in [`docs/m1.md`](docs/m1.md).
2. **A real phone test.** Nothing here has run on Android. The pasteable
   seccomp-capability probe in [`docs/m1.md`](docs/m1.md) settles the one
   question that decides whether the fast path (multi-CPU) works on your device.
3. **Optional:** Settings → Actions → General → Workflow permissions → *Read and
   write* would let the convenience commit-backs land. Logs no longer need it —
   they are published to the `ci-m1-logs` release.

## Non-goals

Reimplementing the Docker Engine API (we run the real engine), rootless Docker,
VM-grade isolation, GUI apps, USB passthrough, and anything to do with `mobile/`.
