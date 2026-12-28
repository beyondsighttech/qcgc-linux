## Early Testing Release (`v0.1.0-alpha.3`)

> **This build is currently in testing — feedback and bug reports are very welcome!**
> Full history of changes is now tracked in [CHANGELOG.md](https://github.com/beyondsighttech/qcgc-linux/blob/main/CHANGELOG.md). Please report bugs, screen-reader quirks, or game issues here: https://github.com/beyondsighttech/qcgc-linux/issues

### Downloads

#### Recommended: `qcgc-linux` (GTK4 + AT-SPI2, Auto-Updater Included)
- **Debian / Ubuntu / Linux Mint:** `qcgc-linux_0.1.0.alpha.3-1_amd64.deb` *(uploaded from `0.1.0~alpha.3-1`; GitHub rewrites `~` to `.`)*
  ```bash
  sudo apt install ./qcgc-linux_0.1.0.alpha.3-1_amd64.deb
  ```
- **Portable Linux x86_64 Installer (any distro):** `qcgc-linux-v0.1.0-alpha.3-linux-x86_64.tar.gz`
  ```bash
  tar -xzf qcgc-linux-v0.1.0-alpha.3-linux-x86_64.tar.gz
  cd qcgc-linux-v0.1.0-alpha.3-linux-x86_64
  ./install.sh                  # user install (~/.local, no sudo; supports in-app auto-update!)
  # or: sudo ./install.sh --system   # system install (/opt/qcgc-linux)
  ```

#### Preview: `qcgc-wx` (Cross-Platform `wxDragon` / wxWidgets UI, Auto-Updater Included)
- **Portable Linux x86_64 preview:** `qcgc-wx-v0.1.0-alpha.3-x86_64-linux-gnu.tar.gz`
  ```bash
  tar -xzf qcgc-wx-v0.1.0-alpha.3-x86_64-linux-gnu.tar.gz
  cd qcgc-wx-v0.1.0-alpha.3-x86_64-linux-gnu
  ./qcgc-wx
  ```
- **Checksums:** `SHA256SUMS.txt`

### Built-In Self-Auto-Updater

Both `qcgc-linux` and `qcgc-wx` include the GitHub Releases auto-updater:
- Checks automatically at startup (`Shift+F10` → **Client enhancements** → *Check for updates on startup*) or on demand (*Check for client updates*), or from CLI via `--check-update`.
- Strictly verifies `SHA256SUMS.txt` (including `~` ↔ `.` `.deb` normalization) before installing.
- Automatically updates portable / `~/.local` `qcgc-linux` installs in place and prompts to restart; for `/opt` `.deb` installs, downloads the verified `.deb` and shows the exact `apt install` command.

### Highlights in `v0.1.0-alpha.3`

- **Workspace split:** shared GTK-free `qcgc-core` + `qcgc-ui-gtk` (`qcgc-linux`) + `qcgc-ui-wx` (`qcgc-wx`) + `.github/workflows/build-wx.yml`.
- **Major `qcgc-wx` fixes verified live with XTest + AT-SPI2:**
  - Fixed exe-relative `assets/` discovery and `primary_dir()` so localized labels (`History — General`, `Menu — Offline menu`, `Chat :`), `QuentinC Gameroom 2025.9.16`, and `ConnectDialog` load cleanly from any working directory.
  - Fixed `wxDragon`'s default `event.Skip(true)` behavior with explicit `kev.event.skip(!consumed)` so `Tab`/`Shift+Tab`, arrows, `Alt+H/M/C`, `Shift+F6/F7/F8/F10`, `F6/F7/F8`, `Left`/`Right` ±1%, and all shortcuts fire exactly once.
  - Added incremental `O(1)` History rendering, exact wrapped-line cursor offsets, translated view announcements, `SpinCtrl` `Enter`/`Escape`, and remaining local Settings menu handlers (`DirDialog`, `FontDialog`, colours, profiles, tooltips).
- **Auto-updater improvements:** `~` ↔ `.` `.deb` checksum normalization and ignoring `qcgc-wx-*` preview archives when resolving `qcgc-linux` self-update assets.
- **Added `CHANGELOG.md`** (bundled inside release archives and docs).

### Known Testing Notes

- On Linux desktops running **Linda** (NVDA for Linux) over AT-SPI2 (`NO_AT_BRIDGE=0`), Linda's `table` single-letter navigation intercepts plain letters in `qcgc-wx`'s Menu `table` via `linda-keyd` + D-Bus (`gtk_tree_view_set_cursor_on_cell`). Use Linda's pass-through/focus mode when you need Playroom single-letter keys or multi-char typeahead.
- Please report screen-reader behavior (Linda, Orca, Speech Dispatcher, braille), full turn-by-turn games, and Windows/Linux `qcgc-wx` feedback!

Runtime requirements:
- `qcgc-linux`: `libgtk-4-1`, `libopenal1`, `libdbus-1-3`, `libstdc++6`
- `qcgc-wx`: `libgtk-3-0`, `libopenal1`, `libdbus-1-3`, `libstdc++6`
- Optional: `orca`, `speech-dispatcher`, `libnotify-bin`, `stockfish`, `gnugo`
