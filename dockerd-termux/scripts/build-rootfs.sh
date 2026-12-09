#!/bin/bash
# build-rootfs.sh — build the guest root filesystem for dktx.
#
# M2 packaging: a gzipped cpio initramfs that IS the guest root. The content is
# the same 224.5 MiB set measured in docs/m1.md (Alpine + upstream containerd,
# dockerd, runc, docker CLI) plus `guest/init` and the dktx binary that runs the
# serial relay inside the guest.
#
# Why an initramfs and not an ext4 image: UML's ubd device needs a block file and
# a mount, the initramfs path is already proven to boot in CI, and it removes two
# failure modes (ubd lock, sparse-image transfer). Cost: the root lives in guest
# RAM, so it is not persistent and it counts against `mem=`.
#
# Usage:
#   ./scripts/build-rootfs.sh [--out FILE] [--preload IMAGE.tar] [--no-preload]
#
# Requires: curl, tar, cpio, gzip, and root (sudo) only to set ownership inside
# the image. Runs on any aarch64 Linux host or CI runner.
set -euo pipefail

cd "$(dirname "$0")/.."

OUT="${DKTX_ROOTFS_OUT:-target/dktx-rootfs.cpio.gz}"
ALPINE_BRANCH="${ALPINE_BRANCH:-3.21}"
ALPINE_VER="${ALPINE_VER:-3.21.10}"
CONTAINERD_VER="${CONTAINERD_VER:-1.7.24}"
RUNC_VER="${RUNC_VER:-1.1.15}"
DOCKER_VER="${DOCKER_VER:-27.4.1}"
SUDO="${SUDO:-sudo}"
PRELOAD="${DKTX_PRELOAD:-}"
DKTXD_DST="${DKTXD_DST:-bin/dktx-aarch64}"

while [ $# -gt 0 ]; do
    case "$1" in
        --out)      shift; OUT="${1:?--out needs a path}" ;;
        --preload)  shift; PRELOAD="${1:?--preload needs a file}" ;;
        --no-preload) PRELOAD="" ;;
        -h|--help)  sed -n '2,22p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

for t in curl tar cpio gzip sha256sum; do
    command -v "$t" >/dev/null || { echo "missing tool: $t" >&2; exit 1; }
done

WORK="$(mktemp -d)"
# Files inside are root-owned (installed with sudo). A plain `rm -rf` as a
# non-root user fails, and with `set -e` that turns a SUCCESSFUL build into a
# non-zero exit -- which is exactly how the first dktx-m2 run failed at the end
# of this script. Retry with sudo, and never let cleanup decide the exit code.
cleanup() {
    rm -rf "$WORK" 2>/dev/null && return 0
    "$SUDO" rm -rf "$WORK" 2>/dev/null || true
    return 0
}
trap cleanup EXIT
ROOT="$WORK/root"
mkdir -p "$ROOT"

echo "==> alpine minirootfs $ALPINE_VER"
curl -fsSL -o "$WORK/alpine.tar.gz" \
    "https://dl-cdn.alpinelinux.org/alpine/v${ALPINE_BRANCH}/releases/aarch64/alpine-minirootfs-${ALPINE_VER}-aarch64.tar.gz"
"$SUDO" tar -xzf "$WORK/alpine.tar.gz" -C "$ROOT" --numeric-owner

echo "==> containerd $CONTAINERD_VER, runc $RUNC_VER, docker CLI+daemon $DOCKER_VER (upstream static)"
# The tarball holds its binaries under `bin/`. Extract WITHOUT stripping into
# $ROOT/usr, so they land at /usr/bin/containerd etc. Both wrong variants were
# tried and fail the same way in the guest (exec containerd not in $PATH):
# strip into $ROOT -> /containerd; strip into $ROOT/usr -> /usr/containerd.
# The binary check below catches either mistake at build time.
mkdir -p "$ROOT/usr/bin"
curl -fsSL "https://github.com/containerd/containerd/releases/download/v${CONTAINERD_VER}/containerd-${CONTAINERD_VER}-linux-arm64.tar.gz" \
    | "$SUDO" tar -xz -C "$ROOT/usr"
curl -fsSL -o "$WORK/runc" "https://github.com/opencontainers/runc/releases/download/v${RUNC_VER}/runc.arm64"
curl -fsSL -o "$WORK/docker.tgz" "https://download.docker.com/linux/static/stable/aarch64/docker-${DOCKER_VER}.tgz"
tar -xzf "$WORK/docker.tgz" -C "$WORK"
"$SUDO" install -Dm0755 "$WORK/docker/dockerd" "$ROOT/usr/bin/dockerd"
"$SUDO" install -Dm0755 "$WORK/docker/docker"  "$ROOT/usr/bin/docker"
"$SUDO" install -Dm0755 "$WORK/runc"           "$ROOT/usr/bin/runc"

# Fail the build here, not in CI's guest: dockerd execs `containerd` from $PATH.
# containerd (upstream, unlike the static shim) is glibc-dynamic: interp
# /lib/ld-linux-aarch64.so.1, NEEDED libc.so.6/libpthread.so.0/libdl.so.2/
# libresolv.so.2/ld-linux-aarch64.so.1. Alpine ships musl only, and musl
# cannot stand in for glibc (`fork/exec ... no such file or directory`,
# then `__vfprintf_chk/__fprintf_chk/__res_search: symbol not found`).
# Vendor the glibc runtime for arm64 from Debian bookworm and put it under
# /lib/aarch64-linux-gnu/, the loader's default search path.
GLIBC_DEB="${GLIBC_DEB:-https://deb.debian.org/debian/pool/main/g/glibc/libc6_2.36-9+deb12u14_arm64.deb}"
curl -fsSL -o "$WORK/libc6.deb" "$GLIBC_DEB"
mkdir -p "$WORK/glibc/data"
( cd "$WORK/glibc/data" && ar x "$WORK/libc6.deb" && tar -xJf data.tar.xz -C .. ./lib/aarch64-linux-gnu )
"$SUDO" install -Dm0755 "$WORK/glibc/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1" "$ROOT/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1"
for so in libc.so.6 libpthread.so.0 libdl.so.2 libresolv.so.2 libm.so.6 librt.so.1 libutil.so.1; do
    "$SUDO" install -Dm0755 "$WORK/glibc/lib/aarch64-linux-gnu/$so" "$ROOT/lib/aarch64-linux-gnu/$so"
done
"$SUDO" ln -sf aarch64-linux-gnu/ld-linux-aarch64.so.1 "$ROOT/lib/ld-linux-aarch64.so.1"

for b in /usr/bin/containerd /usr/bin/containerd-shim-runc-v2 /usr/bin/runc \
         /usr/bin/dockerd /usr/bin/docker /usr/bin/docker-init \
         /lib/ld-linux-aarch64.so.1 /lib/aarch64-linux-gnu/libc.so.6; do
    [ -e "$ROOT$b" ] || { echo "ERROR: missing engine binary in rootfs: $b" >&2; exit 1; }
done

echo "==> guest init + relay binary"
"$SUDO" install -Dm0755 guest/init "$ROOT/init"

# docker-init: dockerd needs it in PATH as the container PID-1 reaper.
# Run 28 proved the cost of its absence: a warning per API call and a ~60 s
# DNS stall before the shim started, past the prove script's kill. Built
# from guest/docker-init.rs (static, std-only) by .github/workflows/dktx-m2.yml
# into target/docker-init before this script runs; also buildable locally:
echo "==> docker-init"
if [ -x target/docker-init ]; then
    "$SUDO" install -Dm0755 target/docker-init "$ROOT/usr/bin/docker-init"
else
    echo "WARNING: target/docker-init missing; containers will stall on start" >&2
    exit 1
fi
if [ -x "$DKTXD_DST" ]; then
    "$SUDO" install -Dm0755 "$DKTXD_DST" "$ROOT/usr/bin/dktx"
else
    echo "WARNING: $DKTXD_DST missing; the guest will have no serial relay" >&2
fi

if [ -n "$PRELOAD" ] && [ -f "$PRELOAD" ]; then
    echo "==> preloaded image: $PRELOAD ($(stat -c%s "$PRELOAD") bytes)"
    "$SUDO" install -Dm0644 "$PRELOAD" "$ROOT/opt/dktx-preload.tar"
fi

{ echo "alpine=$ALPINE_VER"; echo "containerd=$CONTAINERD_VER";
  echo "runc=$RUNC_VER"; echo "docker=$DOCKER_VER";
  echo "dktx=$(cd "$(dirname "$DKTXD_DST")" && cat SHA256SUMS 2>/dev/null | head -1 || true)"; } \
    | "$SUDO" tee "$ROOT/etc/dktx-version" >/dev/null

mkdir -p "$(dirname "$OUT")"
echo "==> packing initramfs"
# Pack as root: the image contains /root (mode 0700, root-owned), which a
# non-root `find` cannot read -- that made the first attempt produce a truncated
# cpio and exit non-zero ("find: './root': Permission denied").
"$SUDO" sh -c 'cd "$1" && find . -print0 | cpio --null -o --format=newc 2>/dev/null | gzip -1' \
    _ "$ROOT" > "$OUT"

echo "==> done: $OUT"
stat -c '    %s bytes' "$OUT"
sha256sum "$OUT"
