#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
PKG_TAG="${1:-v${VERSION}}"
DEB_VERSION="$(echo "$VERSION" | sed 's/-/~/g')"
DIST="$ROOT/dist"
STAGE_TMP="$(mktemp -d)"
trap 'rm -rf "$STAGE_TMP"' EXIT
PRISM_SO="$ROOT/vendor/prism/lib/libprism.so"

mkdir -p "$DIST"
rm -f \
  "$DIST/qcgc-wx-${PKG_TAG}-linux-x86_64.tar.gz" \
  "$DIST/qcgc-wx_${DEB_VERSION}-1_amd64.deb" \
  "$DIST/qcgc-linux-${PKG_TAG}-linux-x86_64.tar.gz" \
  "$DIST/qcgc-linux_${DEB_VERSION}-1_amd64.deb" \
  "$DIST/SHA256SUMS.txt"

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  echo "==> Running workspace tests & building default wxDragon client (qcgc-wx)"
  cargo test --offline --workspace
  cargo build --release --offline
fi

extract_icons() {
  local icon_name="$1"
  local tar_stage="$2"
  local deb_stage="$3"
  python3 - <<PY
from PIL import Image
import os
im = Image.open("$ROOT/assets/logo.ico")
for sz in (16, 32, 64, 128):
    out_dir = "$deb_stage/usr/share/icons/hicolor/{}x{}/apps".format(sz, sz)
    tar_icon_dir = "$tar_stage/icons/{}x{}".format(sz, sz)
    os.makedirs(out_dir, exist_ok=True)
    os.makedirs(tar_icon_dir, exist_ok=True)
    resized = im.resize((sz, sz), Image.LANCZOS)
    resized.save(os.path.join(out_dir, "${icon_name}.png"))
    resized.save(os.path.join(tar_icon_dir, "${icon_name}.png"))
im.resize((128, 128), Image.LANCZOS).save("$tar_stage/icons/${icon_name}.png")
PY
}

package_linux_client() {
  local pkg_name="$1"
  local bin_path="$2"
  local desktop_file="$3"
  local deb_depends="$4"
  local desc_line="$5"

  local tar_stage="$STAGE_TMP/${pkg_name}-${PKG_TAG}-linux-x86_64"
  local deb_stage="$STAGE_TMP/deb-${pkg_name}"
  mkdir -p "$tar_stage/lib" "$tar_stage/icons" \
    "$deb_stage/DEBIAN" "$deb_stage/opt/${pkg_name}/lib" "$deb_stage/usr/bin" \
    "$deb_stage/usr/share/applications" "$deb_stage/usr/share/doc/${pkg_name}"
  chmod 755 "$deb_stage/DEBIAN"

  echo "==> Extracting PNG icons for ${pkg_name}"
  extract_icons "$pkg_name" "$tar_stage" "$deb_stage"

  echo "==> Assembling portable tarball for ${pkg_name}"
  cp "$bin_path" "$tar_stage/${pkg_name}"
  chmod 755 "$tar_stage/${pkg_name}"
  cp "$PRISM_SO" "$tar_stage/lib/libprism.so"
  chmod 644 "$tar_stage/lib/libprism.so"
  cp -r "$ROOT/assets" "$tar_stage/assets"
  cp "$desktop_file" "$tar_stage/${pkg_name}.desktop"
  cp "$ROOT/README.md" "$tar_stage/README.md"
  cp "$ROOT/CHANGELOG.md" "$tar_stage/CHANGELOG.md"
  cp "$ROOT/LICENSE" "$tar_stage/LICENSE"
  cp "$ROOT/vendor/prism/mpl-2.0.txt" "$tar_stage/PRISM-MPL-2.0.txt"

  cat > "$tar_stage/install.sh" <<EOF
#!/usr/bin/env bash
set -euo pipefail

SRC="\$(cd "\$(dirname "\$0")" && pwd)"
MODE="auto"
for arg in "\$@"; do
  case "\$arg" in
    --system) MODE="system" ;;
    --user) MODE="user" ;;
    -h|--help)
      echo "Usage: ./install.sh [--user|--system]"
      echo "  --user    Install to ~/.local (no sudo required)"
      echo "  --system  Install to /opt/${pkg_name} and /usr/local/bin (requires root/sudo)"
      exit 0
      ;;
  esac
done

if [ "\$MODE" = "auto" ]; then
  if [ "\$(id -u)" -eq 0 ]; then MODE="system"; else MODE="user"; fi
fi

if [ "\$MODE" = "system" ]; then
  APP_DIR="/opt/${pkg_name}"
  BIN_LINK="/usr/local/bin/${pkg_name}"
  DESKTOP_DIR="/usr/share/applications"
  ICON_ROOT="/usr/share/icons/hicolor"
else
  APP_DIR="\$HOME/.local/opt/${pkg_name}"
  BIN_LINK="\$HOME/.local/bin/${pkg_name}"
  DESKTOP_DIR="\$HOME/.local/share/applications"
  ICON_ROOT="\$HOME/.local/share/icons/hicolor"
fi

mkdir -p "\$APP_DIR/lib" "\$(dirname "\$BIN_LINK")" "\$DESKTOP_DIR"
rm -rf "\$APP_DIR/assets"
cp "\$SRC/${pkg_name}" "\$APP_DIR/${pkg_name}"
chmod 755 "\$APP_DIR/${pkg_name}"
cp "\$SRC/lib/libprism.so" "\$APP_DIR/lib/libprism.so"
chmod 644 "\$APP_DIR/lib/libprism.so"
cp -r "\$SRC/assets" "\$APP_DIR/assets"
find "\$APP_DIR/assets" -type d -exec chmod 755 {} +
find "\$APP_DIR/assets" -type f -exec chmod 644 {} +
for sz in 16 32 64 128; do
  mkdir -p "\$ICON_ROOT/\${sz}x\${sz}/apps"
  cp "\$SRC/icons/\${sz}x\${sz}/${pkg_name}.png" "\$ICON_ROOT/\${sz}x\${sz}/apps/${pkg_name}.png"
  chmod 644 "\$ICON_ROOT/\${sz}x\${sz}/apps/${pkg_name}.png"
done
ln -sf "\$APP_DIR/${pkg_name}" "\$BIN_LINK"

sed "s|^Exec=.*|Exec=\$BIN_LINK|" "\$SRC/${pkg_name}.desktop" > "\$DESKTOP_DIR/${pkg_name}.desktop"
chmod 644 "\$DESKTOP_DIR/${pkg_name}.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "\$DESKTOP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "\$ICON_ROOT" >/dev/null 2>&1 || true
fi

echo "Installed ${pkg_name} to \$APP_DIR"
echo "Launcher linked at \$BIN_LINK"
echo "Desktop entry at \$DESKTOP_DIR/${pkg_name}.desktop"
if [ "\$MODE" = "user" ]; then
  case ":\$PATH:" in
    *":\$HOME/.local/bin:"*) ;;
    *) echo "Note: add \\\$HOME/.local/bin to your PATH to launch '${pkg_name}' from terminal." ;;
  esac
fi
EOF
  chmod 755 "$tar_stage/install.sh"

  cat > "$tar_stage/uninstall.sh" <<EOF
#!/usr/bin/env bash
set -euo pipefail
MODE="auto"
for arg in "\$@"; do
  case "\$arg" in
    --system) MODE="system" ;;
    --user) MODE="user" ;;
  esac
done
if [ "\$MODE" = "auto" ]; then
  if [ "\$(id -u)" -eq 0 ]; then MODE="system"; else MODE="user"; fi
fi
if [ "\$MODE" = "system" ]; then
  rm -rf "/opt/${pkg_name}" "/usr/local/bin/${pkg_name}" "/usr/share/applications/${pkg_name}.desktop"
  for sz in 16 32 64 128; do
    rm -f "/usr/share/icons/hicolor/\${sz}x\${sz}/apps/${pkg_name}.png"
  done
else
  rm -rf "\$HOME/.local/opt/${pkg_name}" "\$HOME/.local/bin/${pkg_name}" "\$HOME/.local/share/applications/${pkg_name}.desktop"
  for sz in 16 32 64 128; do
    rm -f "\$HOME/.local/share/icons/hicolor/\${sz}x\${sz}/apps/${pkg_name}.png"
  done
fi
echo "Uninstalled ${pkg_name} (\$MODE)."
echo "User config/logs in ~/.config/qcgc-linux and ~/.local/share/qcgc-linux were kept."
EOF
  chmod 755 "$tar_stage/uninstall.sh"

  (cd "$STAGE_TMP" && tar -czf "$DIST/${pkg_name}-${PKG_TAG}-linux-x86_64.tar.gz" "${pkg_name}-${PKG_TAG}-linux-x86_64")

  echo "==> Assembling Debian (.deb) package for ${pkg_name}"
  cp "$bin_path" "$deb_stage/opt/${pkg_name}/${pkg_name}"
  chmod 755 "$deb_stage/opt/${pkg_name}/${pkg_name}"
  cp "$PRISM_SO" "$deb_stage/opt/${pkg_name}/lib/libprism.so"
  chmod 644 "$deb_stage/opt/${pkg_name}/lib/libprism.so"
  cp -r "$ROOT/assets" "$deb_stage/opt/${pkg_name}/assets"
  ln -s "/opt/${pkg_name}/${pkg_name}" "$deb_stage/usr/bin/${pkg_name}"
  sed "s|^Exec=.*|Exec=/usr/bin/${pkg_name}|" "$desktop_file" > "$deb_stage/usr/share/applications/${pkg_name}.desktop"
  chmod 644 "$deb_stage/usr/share/applications/${pkg_name}.desktop"
  cp "$ROOT/README.md" "$ROOT/CHANGELOG.md" "$ROOT/LICENSE" "$deb_stage/usr/share/doc/${pkg_name}/"
  cp "$ROOT/vendor/prism/mpl-2.0.txt" "$deb_stage/usr/share/doc/${pkg_name}/PRISM-MPL-2.0.txt"

  local installed_kb
  installed_kb="$(du -sk "$deb_stage" | cut -f1)"
  cat > "$deb_stage/DEBIAN/control" <<EOF
Package: ${pkg_name}
Version: ${DEB_VERSION}-1
Section: games
Priority: optional
Architecture: amd64
Installed-Size: ${installed_kb}
Maintainer: BeyondSight Tech <https://github.com/beyondsighttech/qcgc-linux>
Depends: ${deb_depends}
Recommends: orca, speech-dispatcher, libnotify-bin, stockfish, gnugo
Homepage: https://github.com/beyondsighttech/qcgc-linux
Description: Unofficial native Linux client for QuentinC's Playroom (qcsalon.net)
 ${desc_line}
EOF

  for script in postinst postrm; do
    cat > "$deb_stage/DEBIAN/${script}" <<'EOF'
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
    chmod 755 "$deb_stage/DEBIAN/${script}"
  done

  find "$deb_stage" -type d -exec chmod 755 {} +
  find "$deb_stage/opt/${pkg_name}/assets" -type f -exec chmod 644 {} +
  find "$deb_stage/usr/share/doc/${pkg_name}" -type f -exec chmod 644 {} +
  chmod 644 "$deb_stage/DEBIAN/control"
  chmod 755 "$deb_stage/DEBIAN/postinst" "$deb_stage/DEBIAN/postrm"
  dpkg-deb --build --root-owner-group "$deb_stage" "$DIST/${pkg_name}_${DEB_VERSION}-1_amd64.deb"

  CHECK_FILES+=("${pkg_name}-${PKG_TAG}-linux-x86_64.tar.gz" "${pkg_name}_${DEB_VERSION}-1_amd64.deb")
}

CHECK_FILES=()

package_linux_client \
  "qcgc-wx" \
  "$ROOT/target/release/qcgc-wx" \
  "$ROOT/packaging/qcgc-wx.desktop" \
  "libc6, libstdc++6, libgtk-3-0t64 | libgtk-3-0, libopenal1, libdbus-1-3, libayatana-appindicator3-1 | libappindicator3-1, libnotify4, libxkbcommon0, libxtst6, libsm6, libpng16-16t64 | libpng16-16, libjpeg8, libtiff6, libgl1, libegl1" \
  "Default cross-platform wxDragon (wxWidgets) client with Prism screen reader support."

if [ "${BUILD_GTK:-0}" = "1" ]; then
  if [ "${SKIP_BUILD:-0}" != "1" ]; then
    echo "==> Building optional legacy GTK4 client (qcgc-linux)"
    cargo build --release --offline -p qcgc-linux
  fi
  package_linux_client \
    "qcgc-linux" \
    "$ROOT/target/release/qcgc-linux" \
    "$ROOT/packaging/qcgc-linux.desktop" \
    "libc6, libstdc++6, libgtk-4-1, libopenal1, libdbus-1-3" \
    "Optional legacy GTK4 + AT-SPI2 client with Prism screen reader support."
fi

(cd "$DIST" && sha256sum "${CHECK_FILES[@]}" > SHA256SUMS.txt)
ls -lh "$DIST"
cat "$DIST/SHA256SUMS.txt"
