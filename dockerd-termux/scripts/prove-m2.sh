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
UP_PID=$!
RUNNING=0
# Ready means the supervisor bound the socket (state=running) AND it answers.
# A live pid alone is not ready: the guest unpacks ~86 MiB and starts dockerd.
for _ in $(seq 1 240); do
    S=$(dktx status --json 2>/dev/null)
    if echo "$S" | grep -q '"socket_live":true'; then RUNNING=1; break; fi
    # Stop waiting as soon as the supervisor has given up: a dead `dktx up`
    # will never bind the socket, and 240 s of silence hides its reason.
    kill -0 "$UP_PID" 2>/dev/null || break
    sleep 1
done
BOOT_MS=$(( ($(date +%s%N) - START) / 1000000 ))
echo "cold boot to a live socket: ${BOOT_MS} ms"
echo "boot_ms=$BOOT_MS"
cat up.log
dktx status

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
grep -aE 'DKTX_(BOOT|SERIAL|GUEST|PRELOAD)|Run /init|Unpacking initramfs|ttyS' "$CONSOLE" 2>/dev/null | head -20 || true
if ! grep -qa 'DKTX_GUEST_READY' "$CONSOLE" 2>/dev/null; then
    echo "(no DKTX_GUEST_READY in the guest console; tail below)"
    tail -25 "$CONSOLE" 2>/dev/null || true
fi

echo
echo "===== raw Engine API over the host socket (no docker CLI) ====="
echo "--- /version ---"
curl -sS --max-time 20 --unix-socket "$DKTX_SOCKET" http://localhost/version; echo " <- rc=$?"
echo "--- /_ping ---"
curl -sS --max-time 20 --unix-socket "$DKTX_SOCKET" http://localhost/_ping; echo " <- rc=$?"

echo
echo "===== docker load through the bridge ====="
# The guest has no networking (M2 scope) and the rootfs preloads
# hello-world (DKTX_PRELOAD_LOG above proves it). Skip straight to `run`
# against the preloaded copy: no pull, no save, no load through the bridge.
echo "(skipped: using the preloaded image in the guest rootfs)" 

echo
echo "===== stock docker CLI: version ====="
timeout --signal=KILL 30 docker version || FAIL=1

echo
echo "===== docker run --rm --network none hello-world ====="
OUT=$(timeout --signal=KILL 60 docker run --rm --network none hello-world 2>&1)
RC=$?
echo "$OUT"
if [ "$RC" != 0 ] || ! echo "$OUT" | grep -q 'Hello from Docker'; then
    echo "RESULT: hello-world did not print its message (rc=$RC)"
    FAIL=1
else
    echo "RESULT: hello-world printed its message"
fi

# Evidence when the run fails: what state is the container in, and what did
# it log? Run 26 died here -- guest relay alive, dockerd silent on the
# attach stream -- so ask the daemon directly before tearing down.
echo
echo "===== container state after run ====="
timeout --signal=KILL 15 docker ps -a 2>&1 || true
CID=$(timeout --signal=KILL 15 docker ps -aq --latest 2>/dev/null || true)
if [ -n "$CID" ]; then
    echo "--- inspect (State, exit code, error) ---"
    timeout --signal=KILL 15 docker inspect -f 'state={{.State.Status}} running={{.State.Running}} exit={{.State.ExitCode}} error={{.State.Error}} started={{.State.StartedAt}} finished={{.State.FinishedAt}}' "$CID" 2>&1 || true
    echo "--- logs ---"
    timeout --signal=KILL 15 docker logs "$CID" 2>&1 || true
fi

echo
echo "===== dktx down ====="
dktx down || true
sleep 2
echo
echo "===== host bridge log (sessions) ====="
tail -60 up.log 2>/dev/null || true
dktx status || true

echo
echo "===== summary ====="
echo "boot_ms=$BOOT_MS fail=$FAIL"
exit "$FAIL"
