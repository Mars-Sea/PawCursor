#!/usr/bin/env bash
set -euo pipefail

# Packages a compiled Linux PawCursor binary into both:
#   - PawCursor-linux-<arch>.deb
#   - PawCursor-linux-<arch>.AppImage
#
# Usage:
#   ./scripts/package-linux.sh <binary_path> <x86_64|arm64> <out_dir> [version]

if [ "$#" -lt 3 ] || [ "$#" -gt 4 ]; then
  echo "Usage: $0 <binary_path> <x86_64|arm64> <out_dir> [version]" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_PATH="$1"
ARCH_LABEL="$2"
OUT_DIR="$3"
VERSION="${4:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)}"
DEB_VERSION="${VERSION#v}"
MAX_GLIBC_VERSION="${MAX_GLIBC_VERSION:-2.28}"
SKIP_APPIMAGE="${SKIP_APPIMAGE:-0}"

ICON_PNG="$ROOT/assets/icon/pawcursor-256.png"
ICON_SVG="$ROOT/web/public/favicon.svg"

if [ ! -f "$BIN_PATH" ]; then
  echo "ERROR: binary not found: $BIN_PATH" >&2
  exit 1
fi
if [ ! -f "$ICON_PNG" ]; then
  echo "ERROR: Linux icon not found: $ICON_PNG" >&2
  exit 1
fi

check_max_glibc() {
  local bin="$1"
  local max_allowed="$2"
  local versions=""
  if command -v readelf >/dev/null 2>&1; then
    versions="$(readelf -V "$bin" 2>/dev/null | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sed 's/^GLIBC_//' | sort -uV || true)"
  elif command -v objdump >/dev/null 2>&1; then
    versions="$(objdump -T "$bin" 2>/dev/null | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sed 's/^GLIBC_//' | sort -uV || true)"
  else
    echo "WARNING: neither readelf nor objdump found; skipping GLIBC symbol check" >&2
    return 0
  fi
  if [ -z "$versions" ]; then
    return 0
  fi
  local highest
  highest="$(printf '%s\n' "$versions" | tail -n 1)"
  echo "Detected max GLIBC requirement in $(basename "$bin"): GLIBC_${highest} (limit: GLIBC_${max_allowed})"
  if [ "$(printf '%s\n%s\n' "$max_allowed" "$highest" | sort -V | tail -n 1)" != "$max_allowed" ]; then
    echo "ERROR: $bin requires GLIBC_${highest}, exceeding limit GLIBC_${max_allowed}!" >&2
    echo "All required GLIBC versions:" >&2
    printf '  GLIBC_%s\n' $versions >&2
    exit 1
  fi
}

if [ -n "$MAX_GLIBC_VERSION" ] && [ "$MAX_GLIBC_VERSION" != "none" ]; then
  check_max_glibc "$BIN_PATH" "$MAX_GLIBC_VERSION"
fi

case "$ARCH_LABEL" in
  x86_64)
    DEB_ARCH="amd64"
    APPIMAGE_ARCH="x86_64"
    ;;
  arm64)
    DEB_ARCH="arm64"
    APPIMAGE_ARCH="aarch64"
    ;;
  *)
    echo "ERROR: unsupported arch '$ARCH_LABEL' (expected x86_64 or arm64)" >&2
    exit 1
    ;;
esac

mkdir -p "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# ---------------------------------------------------------------------------
# 1. Build Debian package (.deb)
# ---------------------------------------------------------------------------
DEB_STAGE="$WORK/deb"
mkdir -p \
  "$DEB_STAGE/DEBIAN" \
  "$DEB_STAGE/usr/bin" \
  "$DEB_STAGE/usr/share/applications" \
  "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps" \
  "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "$BIN_PATH" "$DEB_STAGE/usr/bin/pawcursor"
ln -s pawcursor "$DEB_STAGE/usr/bin/cat-cursor"
install -m 0644 "$ICON_PNG" "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps/pawcursor.png"
if [ -f "$ICON_SVG" ]; then
  install -m 0644 "$ICON_SVG" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/pawcursor.svg"
fi

cat > "$DEB_STAGE/usr/share/applications/pawcursor.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=PawCursor
GenericName=Desktop Pet Cursor
Comment=A living pet companion that replaces the mouse arrow
Exec=/usr/bin/pawcursor
Icon=pawcursor
Terminal=false
Categories=Utility;Amusement;
StartupNotify=false
EOF
chmod 0644 "$DEB_STAGE/usr/share/applications/pawcursor.desktop"

INSTALLED_KB="$(du -sk "$DEB_STAGE/usr" | awk '{print $1}')"
LIBC_DEP="libc6"
if [ -n "$MAX_GLIBC_VERSION" ] && [ "$MAX_GLIBC_VERSION" != "none" ]; then
  LIBC_DEP="libc6 (>= ${MAX_GLIBC_VERSION})"
fi
cat > "$DEB_STAGE/DEBIAN/control" <<EOF
Package: pawcursor
Version: ${DEB_VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: PawCursor <https://github.com/Mars-Sea/PawCursor>
Depends: ${LIBC_DEP}, libx11-6
Recommends: xdg-utils, pulseaudio-utils | pipewire-bin, xclip | xsel, libvulkan1 | libegl1, libgles2
Homepage: https://github.com/Mars-Sea/PawCursor
Description: Living desktop pet companion that replaces your mouse arrow
 PawCursor follows your pointer, reacts to clicks, drags, scroll, shake,
 and system volume changes, and supports custom procedural skeletal
 pet packs. Full desktop overlay features require an X11 / Xorg session.
EOF
chmod 0644 "$DEB_STAGE/DEBIAN/control"

DEB_OUT="$OUT_DIR/PawCursor-linux-${ARCH_LABEL}.deb"
# Use xz instead of Ubuntu 22.04+'s default zstd so older dpkg (Kylin V10, UOS, Debian 10/11) installs cleanly.
dpkg-deb -Zxz --root-owner-group --build "$DEB_STAGE" "$DEB_OUT"
echo "Built $DEB_OUT"

if [ "$SKIP_APPIMAGE" = "1" ]; then
  exit 0
fi

# ---------------------------------------------------------------------------
# 2. Build portable AppImage (.AppImage)
# ---------------------------------------------------------------------------
APPDIR="$WORK/PawCursor.AppDir"
mkdir -p \
  "$APPDIR/usr/bin" \
  "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$BIN_PATH" "$APPDIR/usr/bin/pawcursor"
ln -s pawcursor "$APPDIR/usr/bin/cat-cursor"
install -m 0644 "$ICON_PNG" "$APPDIR/usr/share/icons/hicolor/256x256/apps/pawcursor.png"
install -m 0644 "$ICON_PNG" "$APPDIR/pawcursor.png"
ln -s pawcursor.png "$APPDIR/.DirIcon"

cat > "$APPDIR/pawcursor.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=PawCursor
GenericName=Desktop Pet Cursor
Comment=A living pet companion that replaces the mouse arrow
Exec=pawcursor
Icon=pawcursor
Terminal=false
Categories=Utility;Amusement;
StartupNotify=false
X-AppImage-Version=${DEB_VERSION}
EOF
cp -f "$APPDIR/pawcursor.desktop" "$APPDIR/usr/share/applications/pawcursor.desktop"

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/pawcursor" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

APPIMAGETOOL="${APPIMAGETOOL:-}"
if [ -z "$APPIMAGETOOL" ]; then
  if command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL="$(command -v appimagetool)"
  else
    APPIMAGETOOL="$WORK/appimagetool-${APPIMAGE_ARCH}.AppImage"
    TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage"
    echo "Downloading appimagetool (${APPIMAGE_ARCH})..."
    curl -fsSL "$TOOL_URL" -o "$APPIMAGETOOL"
    chmod +x "$APPIMAGETOOL"
  fi
fi

APPIMAGE_OUT="$OUT_DIR/PawCursor-linux-${ARCH_LABEL}.AppImage"
if [[ "$APPIMAGETOOL" == *.AppImage ]]; then
  ARCH="$APPIMAGE_ARCH" "$APPIMAGETOOL" --appimage-extract-and-run --no-appstream "$APPDIR" "$APPIMAGE_OUT"
else
  ARCH="$APPIMAGE_ARCH" "$APPIMAGETOOL" --no-appstream "$APPDIR" "$APPIMAGE_OUT"
fi
chmod 0755 "$APPIMAGE_OUT"
echo "Built $APPIMAGE_OUT"
