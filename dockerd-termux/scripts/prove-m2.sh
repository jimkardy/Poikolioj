#!/usr/bin/env bash
# prove-m2.sh — end-to-end proof that dktx is a Docker engine.
#
# Runs on an arm64 Linux box (CI: ubuntu-24.04-arm). NOT Android: no app sandbox,
# no Termux prefix layout, no LMK, no Doze. It proves the kernel boots, dockerd
# starts, the serial bridge carries the Engine API, and a container runs.
#
# Expects: dktx on PATH (installed by install.sh), the stock `docker` CLI, and
# the `dktx-runtime` release to exist.
#
# Everything is printed, because the CI job log needs auth and this is the
# evidence channel: `dktx up`'s own log, the guest console, and a raw
# `curl --unix-socket` request that does not involve the docker CLI at all.
set -uo pipefail

: "${PREFIX_TMP:?set PREFIX_TMP to the install prefix}"
export PATH="$PREFIX_TMP/bin:$PATH"
export DOCKER_HOST="unix://$PREFIX_TMP/var/run/docker.sock"
export DKTX_STATE_DIR="$PREFIX_TMP/var/lib/dktx"
export DKTX_SOCKET="$PREFIX_TMP/var/run/docker.sock"
mkdir -p "$DKTX_STATE_DIR"

CONSOLE="$DKTX_STATE_DIR/instances/default/console.log"
FAIL=0

echo "===== environment ====="
uname -m; uname -r; dktx --version
echo "DOCKER_HOST=$DOCKER_HOST"
echo "DKTX_STATE_DIR=$DKTX_STATE_DIR"

echo
echo "===== dktx up (cold boot, measured) ====="
START=$(date +%s%N)
setsid dktx up > up.log 2>&1 &
RUNNING=0
for _ in $(seq 1 240); do
    if dktx status --json 2>/dev/null | grep -q '"running":true'; then RUNNING=1; break; fi
    sleep 1
done
BOOT_MS=$(( ($(date +%s%N) - START) / 1000000 ))
echo "cold boot to ready: ${BOOT_MS} ms"
echo "boot_ms=$BOOT_MS"
cat up.log

if [ "$RUNNING" != 1 ]; then
    echo "RESULT: dktx up never reported running"
    echo "--- console tail ---"
    tail -40 "$CONSOLE" 2>/dev/null || echo "(no console log)"
    exit 1
fi

echo
echo "===== dktx status ====="
dktx status || FAIL=1

echo
echo "===== guest console (bridge and serial evidence) ====="
grep -E 'DKTX_(BOOT|SERIAL|GUEST|PRELOAD)|ttyS|ssl' "$CONSOLE" 2>/dev/null | head -20 || true

echo
echo "===== raw Engine API over the host socket (no docker CLI) ====="
echo "--- /version ---"
curl -sS --max-time 20 --unix-socket "$DKTX_SOCKET" http://localhost/version; echo " <- rc=$?"
echo "--- /_ping ---"
curl -sS --max-time 20 --unix-socket "$DKTX_SOCKET" http://localhost/_ping; echo " <- rc=$?"

echo
echo "===== docker load through the bridge ====="
docker pull hello-world >/dev/null 2>&1 || true
docker save hello-world -o /tmp/hello.tar 2>/dev/null || true
if [ -s /tmp/hello.tar ]; then
    timeout 120 docker load -i /tmp/hello.tar || echo "(load failed; the rootfs has a preloaded copy)"
fi

echo
echo "===== stock docker CLI: version ====="
timeout 120 docker version || FAIL=1

echo
echo "===== docker run --rm --network none hello-world ====="
OUT=$(timeout 180 docker run --rm --network none hello-world 2>&1)
RC=$?
echo "$OUT"
if [ "$RC" != 0 ] || ! echo "$OUT" | grep -q 'Hello from Docker'; then
    echo "RESULT: hello-world did not print its message (rc=$RC)"
    FAIL=1
else
    echo "RESULT: hello-world printed its message"
fi

echo
echo "===== dktx down ====="
dktx down || true
dktx status || true

echo
echo "===== summary ====="
echo "boot_ms=$BOOT_MS fail=$FAIL"
exit "$FAIL"
