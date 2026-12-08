# dktx — implementation notes

This directory holds the `dktx` implementation. The user-facing README, including
the install line, requirements, limitations and FAQ, is the
[repository README](../README.md) — start there.

What is in here:

| path | what it is |
|---|---|
| `install.sh` | the installer the one-line `curl … | bash` runs |
| `src/main.rs` | the `dktx` CLI (std-only Rust, no dependencies) |
| `bin/` | the canonical prebuilt aarch64 binary and its `SHA256SUMS` |
| `guest/init` | the guest's PID 1, which prints `DKTX_GUEST_READY` when it is up |
| `scripts/` | `vendor-kernel.sh`, `build-rootfs.sh`, `smoke.sh` |
| `kernel/` | the vendored arm64 UML kernel series, the pin, and its build notes |
| `docs/` | `design.md`, `m1.md` (measured numbers and CI state), `compat-matrix.md` |

```sh
dktx doctor    # capability matrix for this device
dktx up        # boot the engine
```

**Status:** pre-release. Installer verified on arm64 CI; the guest does not boot end
to end yet, and nothing has been run on a physical phone. Real numbers live in
[`docs/m1.md`](docs/m1.md) and are not repeated here, so there is one place to keep
them true.

Licensing: `dktx` is MIT (see [`LICENSE`](LICENSE)); the vendored kernel patches in
`kernel/patches/` are GPL-2.0 (see [`kernel/README.md`](kernel/README.md)).
