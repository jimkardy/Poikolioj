#!/bin/bash
# vendor-kernel.sh — import the pinned arm64 User-Mode Linux patch series.
#
# WHY WE VENDOR: the arm64 UML port is downstream and explicitly unmaintained.
# If our floor is someone else's abandoned branch, we cannot fix a kernel bug
# that breaks a phone. So we keep the series as patches in this repo (GPL-2.0)
# and rebuild from a pinned upstream tag in CI. See kernel/README.md.
#
# This script only IMPORTS TEXT. It does not build, and it never writes kernel
# images, object files or upstream checkouts into the repo.
#
# Usage:  ./scripts/vendor-kernel.sh [--ref <sha-or-branch>]
# Env:    UML_REMOTE (default https://github.com/zalexdev/linux-um-arm64.git)
#
set -euo pipefail

cd "$(dirname "$0")/.."

UML_REMOTE="${UML_REMOTE:-https://github.com/zalexdev/linux-um-arm64.git}"
UML_REF="${UML_REF:-um-arm64}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

while [ $# -gt 0 ]; do
    case "$1" in
        --ref) shift; UML_REF="${1:-}"; [ -n "$UML_REF" ] || { echo "--ref needs a value" >&2; exit 2; } ;;
        -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

command -v git >/dev/null || { echo "git is required" >&2; exit 1; }

echo "==> fetching $UML_REMOTE ($UML_REF)"
# The kernel tree has >1.4M commits; never clone it fully on a phone.
git init -q "$WORK/um"
git -C "$WORK/um" remote add origin "$UML_REMOTE"
git -C "$WORK/um" fetch -q --depth 64 origin "$UML_REF"

SHA="$(git -C "$WORK/um" rev-parse FETCH_HEAD)"
BASE="$(git -C "$WORK/um" describe --abbrev=0 --tags FETCH_HEAD 2>/dev/null || true)"
echo "==> pinned $SHA${BASE:+ (base $BASE)}"

mkdir -p kernel/patches
rm -f kernel/patches/*.patch

# One patch per commit: reviewable, rebasable, and it names the base commit the
# series applies to.
git -C "$WORK/um" format-patch --no-signature -o "$PWD/kernel/patches" \
    --numbered --zero-commit --no-cover-letter FETCH_HEAD

COUNT="$(ls -1 kernel/patches/*.patch 2>/dev/null | wc -l | tr -d ' ')"
{
    echo "pinned_remote=$UML_REMOTE"
    echo "pinned_ref=$UML_REF"
    echo "pinned_sha=$SHA"
    echo "pinned_base=${BASE:-unknown}"
    echo "patch_count=$COUNT"
    echo "imported_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
} > kernel/PINNED

echo "==> imported $COUNT patches into kernel/patches (see kernel/PINNED)"
echo "    Next: review, then commit kernel/patches/*.patch and kernel/PINNED."
