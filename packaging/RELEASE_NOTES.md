## Early Testing Release (`v0.1.0-alpha.4`)

> **`wxDragon` (`qcgc-wx`) is now the default client on both Windows and Linux!**
> Full history of changes is tracked in [CHANGELOG.md](https://github.com/beyondsighttech/qcgc-linux/blob/main/CHANGELOG.md). Please report bugs, screen-reader quirks, or game issues here: https://github.com/beyondsighttech/qcgc-linux/issues

### Downloads

#### Windows x64 (`qcgc-wx` — Native Win32 + NVDA/JAWS via Prism)
*(Built & attached automatically via GitHub Actions `windows-latest`)*
- **Setup Installer (recommended, Inno Setup):** `qcgc-setup-v0.1.0-alpha.4-windows-x86_64.exe`
  - Run the installer (works without admin rights for per-user install, or choose system-wide install). Includes Start Menu shortcut, optional Desktop shortcut, uninstaller, `prism.dll`, `OpenAL32.dll`, and all game assets.
- **Portable Zip:** `qcgc-wx-v0.1.0-alpha.4-windows-x86_64.zip`
  - Extract anywhere and run `qcgc-wx.exe`.

#### Linux x86_64 (`qcgc-wx` — Default GTK3 + Orca/Linda/AT-SPI2 via Prism)
- **Debian / Ubuntu / Linux Mint:** `qcgc-wx_0.1.0.alpha.4-1_amd64.deb` *(uploaded from `0.1.0~alpha.4-1`; GitHub rewrites `~` to `.`)*
  ```bash
  sudo apt install ./qcgc-wx_0.1.0.alpha.4-1_amd64.deb
  qcgc-wx
  ```
- **Portable Linux x86_64 Installer (any distro):** `qcgc-wx-v0.1.0-alpha.4-linux-x86_64.tar.gz`
  ```bash
  tar -xzf qcgc-wx-v0.1.0-alpha.4-linux-x86_64.tar.gz
  cd qcgc-wx-v0.1.0-alpha.4-linux-x86_64
  ./install.sh                  # user install (~/.local, no sudo; supports in-app auto-update!)
  # or: sudo ./install.sh --system   # system install (/opt/qcgc-wx)
  ```
- **Checksums:** `SHA256SUMS.txt`

*(Optional legacy GTK4 client `qcgc-linux` remains in the repository and can still be built with `cargo build --release -p qcgc-linux` or `BUILD_GTK=1 ./packaging/build-release.sh`.)*

### Built-In Self-Auto-Updater

- Checks GitHub Releases at startup (`Shift+F10` → **Client enhancements** → *Check for updates on startup*), on demand (*Check for client updates*), or via `--check-update`.
- Strictly verifies `SHA256SUMS.txt` (including `~` ↔ `.` `.deb` normalization).
- Linux `~/.local` / portable installs replace in place and prompt to restart; `.deb` installs and Windows `qcgc-setup-*.exe` download the verified installer package for you.

### Highlights in `v0.1.0-alpha.4`

- Promoted **`qcgc-wx` (`wxDragon`)** to default workspace member, default Linux package (`qcgc-wx` `.tar.gz` + `.deb`), and default auto-updater target.
- Added **Inno Setup 6 Windows installer** (`packaging/windows/qcgc-setup.iss`) and automated native MSVC GitHub Actions build bundling official `ethindp/prism` v0.18.4 + OpenAL Soft 1.25.2 (`OpenAL32.dll`).
- Windows release GUI uses `windows_subsystem = "windows"` (no background console window).
- Fixed Windows auto-updater asset selection (no longer falls back to Linux `.deb`).
- Added full `ldd`-verified runtime dependencies to the `qcgc-wx` `.deb` package and cleared all unused-import warnings in `qcgc-ui-gtk`.

### Known Testing Notes

- On Linux desktops running **Linda** (NVDA for Linux) over AT-SPI2 (`NO_AT_BRIDGE=0`), Linda's `table` single-letter navigation intercepts plain letters in `qcgc-wx`'s Menu pane via `linda-keyd` + D-Bus (`gtk_tree_view_set_cursor_on_cell`). Use Linda's pass-through/focus mode when you need Playroom single-letter keys or multi-char menu typeahead.
- On Windows, please report NVDA/JAWS/Narrator announcement feedback and SmartScreen / OpenAL / installer experience in [GitHub Issues](https://github.com/beyondsighttech/qcgc-linux/issues).
