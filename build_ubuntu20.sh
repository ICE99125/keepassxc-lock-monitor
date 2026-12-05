#!/usr/bin/env bash
# 在 Ubuntu 20.04（含 WSL）上编译 keepassxc-lock-monitor
# 默认 musl 静态链接：产物不依赖 glibc / 任何 .so，可跨发行版运行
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

# WSL 下继承 Windows 代理；端口可用 PROXY_PORT 覆盖，SKIP_PROXY=1 可关闭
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

# Ubuntu 20.04 自带的 rustc 1.41 太旧，zbus 4 需要新版，必须用 rustup
if ! command -v rustup >/dev/null 2>&1; then
  log "installing build deps and rustup"
  $SUDO apt-get update -y
  $SUDO apt-get install -y --no-install-recommends \
    build-essential curl ca-certificates pkg-config
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi

# 不要用 musl-gcc 作为 linker：它会把产物链成依赖 /lib/ld-musl-x86_64.so.1 的动态 ELF，
# 在没有 musl 动态链接器的系统上会报 "没有那个文件或目录"。
# 让 rustc 使用默认的 self-contained 静态链接。
# shellcheck disable=SC1091
source "$HOME/.cargo/env"
rustup toolchain install stable --profile minimal
rustup default stable
log "toolchain: $(rustc --version)"

log "adding target: $TARGET"
rustup target add "$TARGET"

# 显式要求静态链接；清除可能残留的 musl-gcc linker 设置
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
