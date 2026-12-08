#!/data/data/com.termux/files/usr/bin/bash
# dktx installer — a real Docker Engine for Termux.
#
#   curl -fsSL https://raw.githubusercontent.com/jimkardy/Poikolioj/main/dockerd-termux/install.sh | bash
#
# Installs a prebuilt aarch64 binary into $PREFIX/bin. No compiler, no root,
# no sudo. Re-running upgrades in place. Every download is checked against the
# SHA256SUMS file committed next to this script.
#
# Env knobs (all optional):
#   DKTX_VERSION=0.1.0        install a tagged release instead of the branch tip
#   DKTX_ALLOW_NON_TERMUX=1   test-only escape hatch; refuses nothing
#   DKTX_PREFIX=/path         install prefix (default $PREFIX)

set -euo pipefail

REPO="jimkardy/Poikolioj"
REF="${DKTX_VERSION:+v$DKTX_VERSION}"; REF="${REF:-main}"
BASE="https://raw.githubusercontent.com/$REPO/$REF/dockerd-termux"
PREFIX="${DKTX_PREFIX:-${PREFIX:-}}"
BIN_DIR="${PREFIX%/}/bin"
ART_DIR="${PREFIX%/}/var/lib/dktx/artifacts"

die()  { printf '\033[1;31mdktx:\033[0m %s\n' "$*" >&2; exit 1; }
note() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
ok()   { printf '\033[1;32m  ok\033[0m %s\n' "$*"; }

# --- 1. Is this a phone we support? -----------------------------------------
if [ -z "${DKTX_ALLOW_NON_TERMUX:-}" ]; then
    if [ -z "${TERMUX_VERSION:-}" ] && [ ! -d /data/data/com.termux/files/usr ]; then
        die "this is not Termux. Install Termux from F-Droid (not the Play Store build), then re-run."
    fi
    case "$(uname -m)" in
        aarch64|arm64) ;;
        *) die "unsupported CPU: $(uname -m). dktx needs arm64/aarch64 (most phones since 2017)." ;;
    esac
    if [ "$(id -u)" = "0" ]; then
        die "do not run this as root. dktx needs no root; running as root here breaks your Termux install."
    fi
fi
[ -n "$PREFIX" ] || die "PREFIX is not set (expected in Termux)."
command -v curl >/dev/null || die "curl is missing: pkg install curl"
command -v sha256sum >/dev/null || die "sha256sum is missing: pkg install coreutils"
mkdir -p "$BIN_DIR" "$ART_DIR"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/dktx-install.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

fetch() { # fetch <remote-path> <local-name>
    curl -fsSL --retry 3 --max-time 300 "$BASE/$1" -o "$TMP/$2" \
        || die "download failed: $BASE/$1 (check your connection, or pass DKTX_VERSION)"
}

# --- 2. Fetch and verify before touching anything installed -----------------
note "fetching manifests from $REPO@$REF"
fetch bin/SHA256SUMS SHA256SUMS
grep -q 'dktx-aarch64' "$TMP/SHA256SUMS" || die "SHA256SUMS has no dktx-aarch64 entry; repo looks broken."

verify() { # verify <file-name>
    local want got
    want="$(awk -v f="$1" '$2==f {print $1}' "$TMP/SHA256SUMS")"
    [ -n "$want" ] || die "no checksum published for $1"
    got="$(sha256sum "$TMP/$1" | awk '{print $1}')"
    [ "$want" = "$got" ] || die "checksum mismatch for $1 (expected ${want:0:12}…, got ${got:0:12}…). Refusing to install."
    ok "$1 sha256 ${got:0:16}…"
}

note "fetching dktx binary"
fetch bin/dktx-aarch64 dktx-aarch64
verify dktx-aarch64
chmod 0755 "$TMP/dktx-aarch64"

NEW_VER="$("$TMP/dktx-aarch64" --version 2>/dev/null | awk '{print $2}' || true)"
NEW_VER="${NEW_VER:-unknown}"

# --- 3. Install (or upgrade) atomically -------------------------------------
if [ -x "$BIN_DIR/dktx" ]; then
    OLD_VER="$("$BIN_DIR/dktx" --version 2>/dev/null | awk '{print $2}' || true)"
    if [ "$(sha256sum "$BIN_DIR/dktx" | awk '{print $1}')" = "$(sha256sum "$TMP/dktx-aarch64" | awk '{print $1}')" ]; then
        ok "dktx $NEW_VER already installed — nothing to do"
        ALREADY=1
    else
        note "upgrading dktx ${OLD_VER:-unknown} -> $NEW_VER"
    fi
fi
if [ -z "${ALREADY:-}" ]; then
    install -m 0755 "$TMP/dktx-aarch64" "$BIN_DIR/.dktx.new"
    mv -f "$BIN_DIR/.dktx.new" "$BIN_DIR/dktx"      # atomic replace, never a half-written binary
    ok "installed $BIN_DIR/dktx ($NEW_VER)"
fi

# --- 4. Guest artifacts, if this release ships them -------------------------
# The kernel and guest rootfs are large and versioned separately. They are only
# downloaded when the release's SHA256SUMS lists them; otherwise `dktx up`
# fetches them on first use. This keeps the installer usable before M1 lands.
if grep -qE '^[0-9a-f]{64} +dktx-(kernel|rootfs)' "$TMP/SHA256SUMS"; then
    note "guest artifacts listed in this release — downloading"
    mkdir -p "$ART_DIR/$NEW_VER"
    for f in $(awk '$2 ~ /^dktx-(kernel|rootfs)/ {print $2}' "$TMP/SHA256SUMS"); do
        fetch "bin/$f" "$f"
        verify "$f"
        install -m 0644 "$TMP/$f" "$ART_DIR/$NEW_VER/$f"
        ok "$f -> $ART_DIR/$NEW_VER/$f"
    done
else
    note "no guest artifacts in this build yet (kernel/rootfs land in M1) — \`dktx up\` will fetch them"
fi

# --- 5. Say exactly what happened, and what to run next ---------------------
cat <<EOF

 dktx $NEW_VER installed.

   binary   $BIN_DIR/dktx
   prefix   $PREFIX

 Next:
   dktx doctor                     # what this phone can actually do
   dktx up                         # boot the engine (needs the M1 kernel+rootfs)
   export DOCKER_HOST=unix://$PREFIX/var/run/docker.sock
   docker run --rm hello-world

 Read this first: every Docker feature that is not real on Android is listed in
 docs/compat-matrix.md. UML is not a hypervisor — do not run untrusted images
 expecting VM-grade isolation.
EOF
