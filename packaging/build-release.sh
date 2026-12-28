#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
PKG_TAG="${1:-${VERSION}}"
DEB_VERSION="$(echo "$VERSION" | sed 's/-/~/g')"
DIST="$ROOT/dist"
STAGE_TMP="$(mktemp -d)"
trap 'rm -rf "$STAGE_TMP"' EXIT
TAR_STAGE="$STAGE_TMP/qcgc-linux-${PKG_TAG}-linux-x86_64"
DEB_STAGE="$STAGE_TMP/deb-stage"

rm -rf "$DIST/qcgc-linux-${PKG_TAG}-linux-x86_64.tar.gz" "$DIST/qcgc-linux_${DEB_VERSION}-1_amd64.deb" "$DIST/qcgc-wx-${PKG_TAG}-x86_64-linux-gnu.tar.gz" "$DIST/SHA256SUMS.txt"
mkdir -p "$DIST" "$TAR_STAGE/lib" "$TAR_STAGE/icons" "$DEB_STAGE/DEBIAN" "$DEB_STAGE/opt/qcgc-linux/lib" "$DEB_STAGE/usr/bin" "$DEB_STAGE/usr/share/applications" "$DEB_STAGE/usr/share/doc/qcgc-linux"
chmod 755 "$DEB_STAGE/DEBIAN"

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  echo "==> Building release binary & running unit tests"
  cargo test --offline
  cargo build --release --offline
fi

BIN="$ROOT/target/release/qcgc-linux"
PRISM_SO="$ROOT/vendor/prism/lib/libprism.so"

echo "==> Extracting PNG icons from assets/logo.ico"
python3 - <<PY
from PIL import Image
import os
im = Image.open("$ROOT/assets/logo.ico")
for sz in (16, 32, 64, 128):
    out_dir = "$DEB_STAGE/usr/share/icons/hicolor/{}x{}/apps".format(sz, sz)
    tar_icon_dir = "$TAR_STAGE/icons/{}x{}".format(sz, sz)
    os.makedirs(out_dir, exist_ok=True)
    os.makedirs(tar_icon_dir, exist_ok=True)
    resized = im.resize((sz, sz), Image.LANCZOS)
    resized.save(os.path.join(out_dir, "qcgc-linux.png"))
    resized.save(os.path.join(tar_icon_dir, "qcgc-linux.png"))
im.resize((128, 128), Image.LANCZOS).save("$TAR_STAGE/icons/qcgc-linux.png")
PY

echo "==> Assembling portable tarball bundle"
cp "$BIN" "$TAR_STAGE/qcgc-linux"
chmod 755 "$TAR_STAGE/qcgc-linux"
cp "$PRISM_SO" "$TAR_STAGE/lib/libprism.so"
chmod 644 "$TAR_STAGE/lib/libprism.so"
cp -r "$ROOT/assets" "$TAR_STAGE/assets"
cp "$ROOT/packaging/qcgc-linux.desktop" "$TAR_STAGE/qcgc-linux.desktop"
cp "$ROOT/README.md" "$TAR_STAGE/README.md"
cp "$ROOT/CHANGELOG.md" "$TAR_STAGE/CHANGELOG.md"
cp "$ROOT/LICENSE" "$TAR_STAGE/LICENSE"
cp "$ROOT/vendor/prism/mpl-2.0.txt" "$TAR_STAGE/PRISM-MPL-2.0.txt"

cat > "$TAR_STAGE/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

SRC="$(cd "$(dirname "$0")" && pwd)"
MODE="auto"
for arg in "$@"; do
  case "$arg" in
    --system) MODE="system" ;;
    --user) MODE="user" ;;
    -h|--help)
      echo "Usage: ./install.sh [--user|--system]"
      echo "  --user    Install to ~/.local (no sudo required)"
      echo "  --system  Install to /opt/qcgc-linux and /usr/local/bin (requires root/sudo)"
      exit 0
      ;;
  esac
done

if [ "$MODE" = "auto" ]; then
  if [ "$(id -u)" -eq 0 ]; then MODE="system"; else MODE="user"; fi
fi

if [ "$MODE" = "system" ]; then
  APP_DIR="/opt/qcgc-linux"
  BIN_LINK="/usr/local/bin/qcgc-linux"
  DESKTOP_DIR="/usr/share/applications"
  ICON_ROOT="/usr/share/icons/hicolor"
else
  APP_DIR="$HOME/.local/opt/qcgc-linux"
  BIN_LINK="$HOME/.local/bin/qcgc-linux"
  DESKTOP_DIR="$HOME/.local/share/applications"
  ICON_ROOT="$HOME/.local/share/icons/hicolor"
fi

mkdir -p "$APP_DIR/lib" "$(dirname "$BIN_LINK")" "$DESKTOP_DIR"
rm -rf "$APP_DIR/assets"
cp "$SRC/qcgc-linux" "$APP_DIR/qcgc-linux"
chmod 755 "$APP_DIR/qcgc-linux"
cp "$SRC/lib/libprism.so" "$APP_DIR/lib/libprism.so"
chmod 644 "$APP_DIR/lib/libprism.so"
cp -r "$SRC/assets" "$APP_DIR/assets"
find "$APP_DIR/assets" -type d -exec chmod 755 {} +
find "$APP_DIR/assets" -type f -exec chmod 644 {} +
for sz in 16 32 64 128; do
  mkdir -p "$ICON_ROOT/${sz}x${sz}/apps"
  cp "$SRC/icons/${sz}x${sz}/qcgc-linux.png" "$ICON_ROOT/${sz}x${sz}/apps/qcgc-linux.png"
  chmod 644 "$ICON_ROOT/${sz}x${sz}/apps/qcgc-linux.png"
done
ln -sf "$APP_DIR/qcgc-linux" "$BIN_LINK"

sed "s|^Exec=.*|Exec=$BIN_LINK|" "$SRC/qcgc-linux.desktop" > "$DESKTOP_DIR/qcgc-linux.desktop"
chmod 644 "$DESKTOP_DIR/qcgc-linux.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$ICON_ROOT" >/dev/null 2>&1 || true
fi

echo "Installed qcgc-linux to $APP_DIR"
echo "Launcher linked at $BIN_LINK"
echo "Desktop entry at $DESKTOP_DIR/qcgc-linux.desktop"
if [ "$MODE" = "user" ]; then
  case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "Note: add \$HOME/.local/bin to your PATH to launch 'qcgc-linux' from terminal." ;;
  esac
fi
EOF
chmod 755 "$TAR_STAGE/install.sh"

cat > "$TAR_STAGE/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
MODE="auto"
for arg in "$@"; do
  case "$arg" in
    --system) MODE="system" ;;
    --user) MODE="user" ;;
  esac
done
if [ "$MODE" = "auto" ]; then
  if [ "$(id -u)" -eq 0 ]; then MODE="system"; else MODE="user"; fi
fi
if [ "$MODE" = "system" ]; then
  rm -rf /opt/qcgc-linux /usr/local/bin/qcgc-linux /usr/share/applications/qcgc-linux.desktop
  for sz in 16 32 64 128; do
    rm -f "/usr/share/icons/hicolor/${sz}x${sz}/apps/qcgc-linux.png"
  done
else
  rm -rf "$HOME/.local/opt/qcgc-linux" "$HOME/.local/bin/qcgc-linux" "$HOME/.local/share/applications/qcgc-linux.desktop"
  for sz in 16 32 64 128; do
    rm -f "$HOME/.local/share/icons/hicolor/${sz}x${sz}/apps/qcgc-linux.png"
  done
fi
echo "Uninstalled qcgc-linux ($MODE)."
echo "User config/logs in ~/.config/qcgc-linux and ~/.local/share/qcgc-linux were kept."
EOF
chmod 755 "$TAR_STAGE/uninstall.sh"

(cd "$STAGE_TMP" && tar -czf "$DIST/qcgc-linux-${PKG_TAG}-linux-x86_64.tar.gz" "qcgc-linux-${PKG_TAG}-linux-x86_64")

echo "==> Assembling Debian (.deb) package"
cp "$BIN" "$DEB_STAGE/opt/qcgc-linux/qcgc-linux"
chmod 755 "$DEB_STAGE/opt/qcgc-linux/qcgc-linux"
cp "$PRISM_SO" "$DEB_STAGE/opt/qcgc-linux/lib/libprism.so"
chmod 644 "$DEB_STAGE/opt/qcgc-linux/lib/libprism.so"
cp -r "$ROOT/assets" "$DEB_STAGE/opt/qcgc-linux/assets"
ln -s /opt/qcgc-linux/qcgc-linux "$DEB_STAGE/usr/bin/qcgc-linux"
sed 's|^Exec=.*|Exec=/usr/bin/qcgc-linux|' "$ROOT/packaging/qcgc-linux.desktop" > "$DEB_STAGE/usr/share/applications/qcgc-linux.desktop"
chmod 644 "$DEB_STAGE/usr/share/applications/qcgc-linux.desktop"
cp "$ROOT/README.md" "$ROOT/CHANGELOG.md" "$ROOT/LICENSE" "$DEB_STAGE/usr/share/doc/qcgc-linux/"
cp "$ROOT/vendor/prism/mpl-2.0.txt" "$DEB_STAGE/usr/share/doc/qcgc-linux/PRISM-MPL-2.0.txt"

INSTALLED_KB="$(du -sk "$DEB_STAGE" | cut -f1)"
cat > "$DEB_STAGE/DEBIAN/control" <<EOF
Package: qcgc-linux
Version: ${DEB_VERSION}-1
Section: games
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Maintainer: BeyondSight Tech <https://github.com/beyondsighttech/qcgc-linux>
Depends: libc6, libstdc++6, libgtk-4-1, libopenal1, libdbus-1-3
Recommends: orca, speech-dispatcher, libnotify-bin, stockfish, gnugo
Homepage: https://github.com/beyondsighttech/qcgc-linux
Description: Unofficial native Linux client for QuentinC's Playroom (qcsalon.net)
 Early testing release built in Rust with GTK4 + AT-SPI2 accessibility and
 ethindp/prism screen reader integration. Feedback and bug reports welcome!
EOF

cat > "$DEB_STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 755 "$DEB_STAGE/DEBIAN/postinst"

cat > "$DEB_STAGE/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 755 "$DEB_STAGE/DEBIAN/postrm"

find "$DEB_STAGE" -type d -exec chmod 755 {} +
find "$DEB_STAGE/opt/qcgc-linux/assets" -type f -exec chmod 644 {} +
find "$DEB_STAGE/usr/share/doc/qcgc-linux" -type f -exec chmod 644 {} +
chmod 644 "$DEB_STAGE/DEBIAN/control"
chmod 755 "$DEB_STAGE/DEBIAN/postinst" "$DEB_STAGE/DEBIAN/postrm"
dpkg-deb --build --root-owner-group "$DEB_STAGE" "$DIST/qcgc-linux_${DEB_VERSION}-1_amd64.deb"

CHECK_FILES=("qcgc-linux-${PKG_TAG}-linux-x86_64.tar.gz" "qcgc-linux_${DEB_VERSION}-1_amd64.deb")

if [ "${BUILD_WX:-0}" = "1" ]; then
  echo "==> Building & packaging cross-platform wxDragon preview (qcgc-wx)"
  if [ "${SKIP_BUILD:-0}" != "1" ]; then
    cargo build --release --offline --manifest-path "$ROOT/crates/qcgc-ui-wx/Cargo.toml"
  fi
  WX_BIN="$ROOT/crates/qcgc-ui-wx/target/release/qcgc-wx"
  WX_STAGE="$STAGE_TMP/qcgc-wx-${PKG_TAG}-x86_64-linux-gnu"
  mkdir -p "$WX_STAGE/lib"
  cp "$WX_BIN" "$WX_STAGE/qcgc-wx"
  chmod 755 "$WX_STAGE/qcgc-wx"
  cp "$PRISM_SO" "$WX_STAGE/lib/libprism.so"
  chmod 644 "$WX_STAGE/lib/libprism.so"
  cp -r "$ROOT/assets" "$WX_STAGE/assets"
  cp "$ROOT/README.md" "$WX_STAGE/README.md"
  cp "$ROOT/CHANGELOG.md" "$WX_STAGE/CHANGELOG.md"
  cp "$ROOT/LICENSE" "$WX_STAGE/LICENSE"
  cp "$ROOT/vendor/prism/mpl-2.0.txt" "$WX_STAGE/PRISM-MPL-2.0.txt"
  (cd "$STAGE_TMP" && tar -czf "$DIST/qcgc-wx-${PKG_TAG}-x86_64-linux-gnu.tar.gz" "qcgc-wx-${PKG_TAG}-x86_64-linux-gnu")
  CHECK_FILES+=("qcgc-wx-${PKG_TAG}-x86_64-linux-gnu.tar.gz")
fi

(cd "$DIST" && sha256sum "${CHECK_FILES[@]}" > SHA256SUMS.txt)
ls -lh "$DIST"
cat "$DIST/SHA256SUMS.txt"
