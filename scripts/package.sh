#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="$ROOT/dist"
ICON_ICNS="$ROOT/assets/icon/AppIcon.icns"
WIN_TARGET="x86_64-pc-windows-gnu"
WIN_IMAGE="cat-cursor-win-builder:latest"
WIN_CACHE_VOL="cat-cursor-win-cache"
LINUX_IMAGE="cat-cursor-linux-builder:latest"
LINUX_CACHE_VOL="cat-cursor-linux-cache"
LINUX_GLIBC="2.28"

BUILD_MACOS=true
BUILD_WINDOWS=true
BUILD_LINUX_X86_64=false
BUILD_LINUX_ARM64=false
case "${1:-all}" in
  --macos) BUILD_WINDOWS=false ;;
  --windows) BUILD_MACOS=false ;;
  --linux|--linux-x86_64)
    BUILD_MACOS=false
    BUILD_WINDOWS=false
    BUILD_LINUX_X86_64=true
    ;;
  --linux-arm64)
    BUILD_MACOS=false
    BUILD_WINDOWS=false
    BUILD_LINUX_ARM64=true
    ;;
  --linux-all)
    BUILD_MACOS=false
    BUILD_WINDOWS=false
    BUILD_LINUX_X86_64=true
    BUILD_LINUX_ARM64=true
    ;;
  all|--all) ;;
  *)
    echo "Usage: $0 [--macos | --windows | --linux | --linux-x86_64 | --linux-arm64 | --linux-all | --all]" >&2
    exit 1
    ;;
esac

cd "$ROOT"
mkdir -p "$DIST"

build_macos_app_and_dmg() {
  local bin_path="$1"
  local arch_label="$2"
  local version
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
  local bundle_version="${version%%-*}"

  local stage
  stage="$(mktemp -d)"
  local app="$stage/PawCursor.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp -f "$bin_path" "$app/Contents/MacOS/PawCursor"
  chmod +x "$app/Contents/MacOS/PawCursor"
  if [ -f "$ICON_ICNS" ]; then
    cp -f "$ICON_ICNS" "$app/Contents/Resources/AppIcon.icns"
  fi
  cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>PawCursor</string>
  <key>CFBundleDisplayName</key>
  <string>PawCursor</string>
  <key>CFBundleIdentifier</key>
  <string>local.pawcursor</string>
  <key>CFBundleVersion</key>
  <string>${bundle_version}</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleExecutable</key>
  <string>PawCursor</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF
  if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$app" >/dev/null 2>&1 || true
  fi

  # Copy .app directly to dist/ for local testing
  rm -rf "$DIST/PawCursor.app"
  cp -R "$app" "$DIST/PawCursor.app"

  # Build styled compressed .dmg with Retina background and Applications drop target
  local dmg="$DIST/PawCursor-macos-${arch_label}.dmg"
  "$ROOT/scripts/build-dmg.sh" "$DIST/PawCursor.app" "$dmg" "PawCursor"
  rm -rf "$stage"
}

if [ "$BUILD_MACOS" = true ]; then
  ARCH="$(uname -m)"
  if [ "$ARCH" = "arm64" ]; then
    MAC_ARCH="arm64"
  else
    MAC_ARCH="x86_64"
  fi
  echo "==> Building macOS ($MAC_ARCH) release + DMG..."
  cargo build --release
  cp -f "$ROOT/target/release/cat-cursor" "$DIST/pawcursor-macos-${MAC_ARCH}"
  chmod +x "$DIST/pawcursor-macos-${MAC_ARCH}"
  build_macos_app_and_dmg "$ROOT/target/release/cat-cursor" "$MAC_ARCH"
fi

if [ "$BUILD_WINDOWS" = true ]; then
  echo "==> Building Windows ($WIN_TARGET) release..."
  SYSROOT="$(rustc --print sysroot)"
  if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 && [ -d "$SYSROOT/lib/rustlib/$WIN_TARGET" ]; then
    echo "    Using native mingw-w64 toolchain..."
    cargo build --release --target "$WIN_TARGET"
    cp -f "$ROOT/target/$WIN_TARGET/release/cat-cursor.exe" "$DIST/PawCursor-windows-x86_64.exe"
  elif command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    echo "    Using Docker builder ($WIN_IMAGE)..."
    if ! docker image inspect "$WIN_IMAGE" >/dev/null 2>&1; then
      echo "    First-time build of $WIN_IMAGE (cached for future runs)..."
      docker build -f "$ROOT/scripts/Dockerfile.windows" -t "$WIN_IMAGE" "$ROOT/scripts"
    fi
    docker run --rm \
      -v "$ROOT:/work" \
      -v "$WIN_CACHE_VOL:/cache" \
      -e CARGO_HOME=/cache/cargo \
      -e CARGO_TARGET_DIR=/cache/target \
      "$WIN_IMAGE" \
      bash -c "cargo build --release --target $WIN_TARGET && cp -f /cache/target/$WIN_TARGET/release/cat-cursor.exe /work/dist/PawCursor-windows-x86_64.exe"
  else
    echo "ERROR: Windows cross-compilation requires either:" >&2
    echo "  1. Native toolchain: rustup target add $WIN_TARGET + mingw-w64" >&2
    echo "  2. Running Docker / OrbStack daemon" >&2
    exit 1
  fi
fi

build_linux_arch() {
  local arch_label="$1"
  local rust_target="$2"
  echo "==> Building Linux ($arch_label, glibc ${LINUX_GLIBC}) .deb..."
  if ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then
    echo "ERROR: Linux cross-compilation requires a running Docker / OrbStack daemon." >&2
    exit 1
  fi
  if ! docker image inspect "$LINUX_IMAGE" >/dev/null 2>&1; then
    echo "    First-time build of $LINUX_IMAGE (cached for future runs)..."
    docker build -f "$ROOT/scripts/Dockerfile.linux" -t "$LINUX_IMAGE" "$ROOT/scripts"
  fi
  docker run --rm \
    -v "$ROOT:/work" \
    -v "$LINUX_CACHE_VOL:/cache" \
    -e CARGO_HOME=/cache/cargo \
    -e CARGO_TARGET_DIR=/cache/target \
    -e ZIG_GLOBAL_CACHE_DIR=/cache/zig \
    -e MAX_GLIBC_VERSION="$LINUX_GLIBC" \
    -e SKIP_APPIMAGE="${SKIP_APPIMAGE:-1}" \
    "$LINUX_IMAGE" \
    bash -c "cargo zigbuild --release --locked --target ${rust_target}.${LINUX_GLIBC} && ./scripts/package-linux.sh /cache/target/${rust_target}/release/cat-cursor ${arch_label} /work/dist"
}

if [ "$BUILD_LINUX_X86_64" = true ]; then
  build_linux_arch "x86_64" "x86_64-unknown-linux-gnu"
fi

if [ "$BUILD_LINUX_ARM64" = true ]; then
  build_linux_arch "arm64" "aarch64-unknown-linux-gnu"
fi

echo ""
echo "==> Packaged outputs in dist/:"
ls -lh "$DIST"
