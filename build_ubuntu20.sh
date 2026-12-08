#!/usr/bin/env bash
# Build keepassxc-lock-monitor on Ubuntu 20.04 (WSL included).
# Static musl build by default: no glibc or .so dependency, runs across distros.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DIST_DIR="$PROJECT_DIR/dist"
TARGET="x86_64-unknown-linux-musl"
OFFLINE=0
if [[ "${1:-}" == "--offline" ]]; then
  OFFLINE=1
fi

log() { printf '[build] %s\n' "$*"; }

SUDO=""
if [[ "$(id -u)" -ne 0 ]]; then
  SUDO=sudo
fi

# Reuse the Windows proxy under WSL; override the port with PROXY_PORT, disable with SKIP_PROXY=1
if [[ -z "${HTTPS_PROXY:-}" && -z "${https_proxy:-}" && "${SKIP_PROXY:-0}" != "1" ]]; then
  gateway="$(ip route show default 2>/dev/null | awk '{print $3; exit}')"
  if [[ -n "$gateway" ]]; then
    proxy="http://$gateway:${PROXY_PORT:-7897}"
    export HTTPS_PROXY="$proxy" HTTP_PROXY="$proxy" ALL_PROXY="$proxy"
    log "proxy: $proxy"
  fi
fi

if grep -q 'Ubuntu 20.04' /etc/os-release 2>/dev/null; then
  log "OS: Ubuntu 20.04"
else
  log "WARNING: not Ubuntu 20.04, continue anyway"
fi

# Ubuntu 20.04 ships rustc 1.41, too old for zbus 6; rustup is required
if ! command -v rustup >/dev/null 2>&1; then
  log "installing build deps and rustup"
  $SUDO apt-get update -y
  $SUDO apt-get install -y --no-install-recommends \
    build-essential curl ca-certificates pkg-config
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi

# Do not use musl-gcc as the linker: it produces a dynamic ELF needing
# /lib/ld-musl-x86_64.so.1, which fails with "No such file or directory" on
# systems without musl. Keep rustc's default self-contained static linking.
# shellcheck disable=SC1091
source "$HOME/.cargo/env"
rustup toolchain install stable --profile minimal
rustup default stable
log "toolchain: $(rustc --version)"

log "adding target: $TARGET"
rustup target add "$TARGET"

# Require static linking explicitly; drop any stale musl-gcc linker setting
unset CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER
export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"

cd "$PROJECT_DIR"
BUILD_ARGS=(--release --target "$TARGET")
if [[ "$OFFLINE" == "1" ]]; then
  BUILD_ARGS+=(--offline)
fi
log "cargo build ${BUILD_ARGS[*]}"
cargo build "${BUILD_ARGS[@]}"

BIN="target/$TARGET/release/keepassxc-lock-monitor"
mkdir -p "$DIST_DIR"
install -m 0755 "$BIN" "$DIST_DIR/keepassxc-lock-monitor"

cat > "$DIST_DIR/keepassxc-lock-monitor.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=KeePassXC lock monitor
Exec=keepassxc-lock-monitor
Terminal=false
NoDisplay=true
DESKTOP

log "verifying binary"
file "$DIST_DIR/keepassxc-lock-monitor"
if readelf -l "$DIST_DIR/keepassxc-lock-monitor" 2>/dev/null | grep -q 'INTERP'; then
  log "ERROR: binary still has an ELF interpreter, it will fail on systems without musl"
  log "       make sure no musl-gcc linker override is active"
  exit 1
fi
log "OK: no ELF interpreter, fully static"
ls -lh "$DIST_DIR/keepassxc-lock-monitor"

log "output: $DIST_DIR/"
ls -1 "$DIST_DIR"
log "next: put the binary in ~/.local/bin/ and the .desktop in ~/.config/autostart/"
