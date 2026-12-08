#!/bin/bash
# smoke.sh — end-to-end smoke test for dktx.
#
# The verdict is the MARKER, never an exit status. A guest that dies mid-boot
# and a guest that never started are indistinguishable from an exit code, and a
# truncated log looks like a kernel that stopped. That rule is inherited from
# the arm64 UML port's own harness, and it is why this test greps for strings.
#
# Milestones this is meant to cover as they land:
#   M1  DKTX_GUEST_READY appears, guest shell answers
#   M2  docker run hello-world works INSIDE the guest
#   M3  host `docker version` and `docker run --rm busybox echo hi` over
#       unix://$PREFIX/var/run/docker.sock
#
# Nothing is implemented yet: with no artifacts present this exits 4 and says so.
#
# Usage: ./scripts/smoke.sh [--stage m1|m2|m3]
set -uo pipefail

cd "$(dirname "$0")/.."

STAGE="m1"
while [ $# -gt 0 ]; do
    case "$1" in
        --stage) shift; STAGE="${1:-}"; [ -n "$STAGE" ] || { echo "--stage needs a value" >&2; exit 2; } ;;
        -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

LOG="$(mktemp)"
FAIL=0

pass() { printf '  ✓ %s\n' "$1"; }
fail() { printf '  ✗ %s\n' "$1"; FAIL=1; }
note() { printf '  - %s\n' "$1"; }

BIN="./target/release/dktx"
[ -x "$BIN" ] || BIN="./target/debug/dktx"

echo "dktx smoke (stage $STAGE)"

if [ ! -x "$BIN" ]; then
    echo "  ! no dktx binary; nothing to smoke-test yet (M0 skeleton)."
    echo "    build it with: cargo build --release"
    exit 4
fi

case "$STAGE" in
m1)
    echo "== M1: guest boots and reports readiness"
    timeout 180 "$BIN" up --foreground >"$LOG" 2>&1
    grep -q 'DKTX_GUEST_READY' "$LOG" && pass "readiness marker seen" \
        || fail "no DKTX_GUEST_READY marker (state=marker-missing)"
    grep -q 'DKTX_GUEST_FAIL' "$LOG" && fail "guest reported a classified failure"
    ;;
m2)
    echo "== M2: hello-world inside the guest"
    "$BIN" docker version >"$LOG" 2>&1
    "$BIN" docker run --rm hello-world >>"$LOG" 2>&1
    grep -q 'Hello from Docker' "$LOG" && pass "hello-world ran in guest" \
        || fail "hello-world did not run"
    ;;
m3)
    echo "== M3: the real CLI on the Termux side"
    export DOCKER_HOST="unix://${PREFIX:-/data/data/com.termux/files/usr}/var/run/docker.sock"
    docker version >>"$LOG" 2>&1 && pass "docker CLI reached the engine" \
        || fail "docker version failed against \$DOCKER_HOST"
    docker run --rm busybox echo hi >>"$LOG" 2>&1 \
        && pass "docker run --rm busybox echo hi" \
        || fail "docker run failed"
    ;;
*) echo "unknown stage: $STAGE" >&2; exit 2 ;;
esac

if [ "$FAIL" -ne 0 ]; then
    echo
    echo "--- captured output ---"
    tail -n 80 "$LOG"
    rm -f "$LOG"
    exit 1
fi

rm -f "$LOG"
echo "smoke: OK"
