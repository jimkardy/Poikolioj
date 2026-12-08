#!/bin/bash
# build-rootfs.sh — build the guest rootfs image for dktx.
#
# Produces a single ext4 image containing:
#   Alpine base + containerd + dockerd + runc (UPSTREAM static binaries)
#   + guest/init + /etc/dktx-version
#
# Why upstream static binaries and not Termux packages: Termux's Go toolchain
# rewrites execve() into /system/bin/linker64, which destroys runc's
# /proc/self/exe re-exec. Never use a Termux-built runc.
#
# The image is written OUTSIDE the repo (default: /data/dktx) and is never
# committed. Keep the working copy lean.
#
# Usage: ./scripts/build-rootfs.sh [--out /data/dktx/dktx-rootfs.ext4] [--size 1G]
# Requires: root (or sudo) for losetup/mkfs/mount, or run on a Linux host/CI.
set -euo pipefail

cd "$(dirname "$0")/.."

OUT="${DKTX_ROOTFS_OUT:-/data/dktx/dktx-rootfs.ext4}"
SIZE="${DKTX_ROOTFS_SIZE:-1G}"
ALPINE_BRANCH="${ALPINE_BRANCH:-3.21}"
CONTAINERD_VER="${CONTAINERD_VER:-1.7.24}"
RUNC_VER="${RUNC_VER:-1.1.15}"
DOCKER_VER="${DOCKER_VER:-27.4.1}"
SUDO="${SUDO:-sudo}"

while [ $# -gt 0 ]; do
    case "$1" in
        --out)  shift; OUT="${1:?--out needs a path}" ;;
        --size) shift; SIZE="${1:?--size needs a value}" ;;
        -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

for t in curl tar sha256sum mkfs.ext4 mount umount; do
    command -v "$t" >/dev/null || { echo "missing tool: $t" >&2; exit 1; }
done

WORK="$(mktemp -d)"
cleanup() {
    "$SUDO" umount "$WORK/root" 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT

echo "==> alpine minirootfs ($ALPINE_BRANCH)"
MR="alpine-minirootfs-${ALPINE_BRANCH%.*}.0-aarch64.tar.gz"
# Alpine publishes a directory listing and .sha256 sidecars; versions move, so
# resolve at build time and record what we used.
curl -fsSL "https://dl-cdn.alpinelinux.org/alpine/v${ALPINE_BRANCH%.*}/releases/aarch64/latest-releases.yaml" \
    > "$WORK/releases.yaml"
mkdir -p "$WORK/root"
curl -fsSL -o "$WORK/alpine.tar.gz" \
    "https://dl-cdn.alpinelinux.org/alpine/v${ALPINE_BRANCH%.*}/releases/aarch64/$MR"
"$SUDO" tar -xzf "$WORK/alpine.tar.gz" -C "$WORK/root" --numeric-owner

echo "==> containerd $CONTAINERD_VER, runc $RUNC_VER, docker $DOCKER_VER (upstream static)"
curl -fsSL "https://github.com/containerd/containerd/releases/download/v${CONTAINERD_VER}/containerd-${CONTAINERD_VER}-linux-arm64.tar.gz" \
    | "$SUDO" tar -xz -C "$WORK/root" --strip-components=1
curl -fsSL -o "$WORK/runc" "https://github.com/opencontainers/runc/releases/download/v${RUNC_VER}/runc.arm64"
curl -fsSL -o "$WORK/docker.tgz" "https://download.docker.com/linux/static/stable/aarch64/docker-${DOCKER_VER}.tgz"
tar -xzf "$WORK/docker.tgz" -C "$WORK"
"$SUDO" install -Dm0755 "$WORK/docker/dockerd" "$WORK/root/usr/bin/dockerd"
"$SUDO" install -Dm0755 "$WORK/docker/docker"  "$WORK/root/usr/bin/docker"
"$SUDO" install -Dm0755 "$WORK/runc"           "$WORK/root/usr/bin/runc"

echo "==> guest init"
"$SUDO" install -Dm0755 guest/init "$WORK/root/init"
{ echo "alpine=$ALPINE_BRANCH"; echo "containerd=$CONTAINERD_VER";
  echo "runc=$RUNC_VER"; echo "docker=$DOCKER_VER"; } | "$SUDO" tee "$WORK/root/etc/dktx-version" >/dev/null

echo "==> mkfs.ext4 $OUT ($SIZE)"
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
truncate -s "$SIZE" "$OUT"
mkfs.ext4 -q -F -L dktx-rootfs "$OUT"
mkdir -p "$WORK/mnt"
"$SUDO" mount -o loop "$OUT" "$WORK/mnt"
"$SUDO" cp -a "$WORK/root/." "$WORK/mnt/"
# Docker's data-root lives on this image; the guest mounts it and dockerd uses it.
"$SUDO" mkdir -p "$WORK/mnt/var/lib/docker" "$WORK/mnt/var/lib/containerd"
"$SUDO" umount "$WORK/mnt"

echo "==> done: $OUT"
sha256sum "$OUT"
echo "    Sizes matter: report kernel+rootfs totals in docs/design.md §8."
