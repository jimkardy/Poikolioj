# Vendored kernel series

## Why this directory exists

`dktx` needs an **arm64 User-Mode Linux** kernel. There is no such thing upstream:
the official UML tree maintains the generic and x86/x86_64 implementations, and
arm64 UML is a **downstream 38-commit port** on a Linux 7.2-rc4 base. Its author
states plainly that he is not maintaining it and will not shepherd it through
kernel review.

That is an unacceptable floor for a product: if the port breaks on a phone, we
must be able to fix it. So:

* the series is **vendored here as patches** — reviewable, rebasable, ours;
* it is **built in CI** from a **pinned upstream tag** (see
  `.github/workflows/kernel-um-arm64.yml`), never a moving branch;
* **no kernel binaries are committed.** A built `linux` image is ~130 MB
  unstripped and has no business in a git repo or in this project's lean disk
  budget. Build output goes to `kernel/out/`, which is git-ignored.

## Layout

```
kernel/
  README.md        this file
  PINNED           remote, ref, sha, base, patch count, import timestamp
  patches/         NNNN-*.patch, one per commit, written by scripts/vendor-kernel.sh
```

`kernel/patches/` and `kernel/PINNED` are **not yet populated** — running
`./scripts/vendor-kernel.sh` imports them on a machine with network access. The
import is deliberately not done blind: the series must be reviewed before the
first CI build, because we are taking ownership of it.

## Licensing

The Linux kernel and the arm64 UML port are **GPL-2.0**. Vendored patches stay
GPL-2.0 and carry their original `Signed-off-by` lines; `dktx`'s own code is
Apache-2.0 and stays a separate program that merely boots a GPL kernel. Any
binary distribution of the kernel must ship the corresponding source — the
vendored series plus the pinned base tag is exactly that.

Provenance chain, for the record:

```
upstream UML (kernel.org, x86-centric)
   └─ zalexdev/linux-um-arm64   — arm64 downstream port, 38 commits, Linux 7.2-rc4
        └─ Raymer8639/linux-um-arm64 — packaging fork (prebuilt kernels, harness)
             └─ dktx (this repo)     — vendored series, own CI build, own artifacts
```

## Building

CI applies `kernel/patches/*.patch` onto the pinned base tag and builds with the
arm64 UML defconfig. Locally (no toolchain is installed in this skeleton):

```sh
# 1. import or refresh the series
./scripts/vendor-kernel.sh --ref um-arm64

# 2. build (needs clang + a kernel tree checkout, ~GB of scratch space)
#    CI does exactly this; see .github/workflows/kernel-um-arm64.yml
```

## Known kernel-level gaps (from the port's own documentation)

`CONFIG_COMPAT` off → no 32-bit userspace; no swap accounting; no cgroup v1;
guest vDSO time unmerged; `cpuset` depends on SMP, and SMP requires seccomp
userspace mode. These are inherited, must be re-verified against *our* build,
and belong in `docs/compat-matrix.md` when they change.
