# qcgc-linux — Unofficial Linux Client for QuentinC's Playroom (qcsalon.net)

> **Status: Early Testing (Alpha)** — This client is currently in active testing. More menu and behavior refinements are planned. Please try it out and report any bugs, screen-reader quirks, or game issues via [GitHub Issues](https://github.com/beyondsighttech/qcgc-linux/issues)!

A native Rust cross-platform client for [qcsalon.net](https://qcsalon.net/) built to match the official Windows `qcgc.exe` (v2025.9.16) keyboard-first and screen-reader workflow using **[ethindp/prism](https://github.com/ethindp/prism)** (v0.18.4), sharing a single core engine (`crates/qcgc-core`):

- **`qcgc-wx`** (`crates/qcgc-ui-wx`) — **default client** using **`wxDragon` (wxWidgets)** targeting **Windows (Win32 + NVDA/JAWS)**, **Linux (GTK3 + Orca/Linda/AT-SPI2)**, and **macOS (Cocoa + VoiceOver)**.
- **`qcgc-linux`** (`crates/qcgc-ui-gtk`) — optional legacy Linux client using **GTK4 + AT-SPI2**.

## Download & Install (Pre-built Release Packages)

Grab the latest packages directly from the [**GitHub Releases**](https://github.com/beyondsighttech/qcgc-linux/releases) page:

### Option A: Windows x64 — Setup Installer (Inno Setup, Recommended)

Download and run **`qcgc-setup-v0.1.0-alpha.5-windows-x86_64.exe`** (works per-user without admin rights, or system-wide; bundles `prism.dll`, `OpenAL32.dll`, assets, Start Menu shortcut, optional Desktop shortcut, and uninstaller). Or extract **`qcgc-wx-v0.1.0-alpha.5-windows-x86_64.zip`** and run `qcgc-wx.exe`.

### Option B: Linux — Debian / Ubuntu / Linux Mint (`.deb`)

```bash
sudo apt install ./qcgc-wx_0.1.0.alpha.5-1_amd64.deb
qcgc-wx
```

### Option C: Linux — Portable Tarball + Installer (`.tar.gz`, any x86_64 Linux)

```bash
tar -xzf qcgc-wx-v0.1.0-alpha.5-linux-x86_64.tar.gz
cd qcgc-wx-v0.1.0-alpha.5-linux-x86_64
./install.sh          # Installs to ~/.local (no sudo required)
# or:
sudo ./install.sh --system   # Installs to /opt/qcgc-wx + /usr/local/bin
```

See [CHANGELOG.md](CHANGELOG.md) for release-by-release changes.

To uninstall on Linux:

```bash
./uninstall.sh         # or: sudo ./uninstall.sh --system
# For .deb:
sudo apt remove qcgc-wx
```

User config and logs live in `~/.config/qcgc-linux/` and `~/.local/share/qcgc-linux/` (or next to the binary when a `.portable` file is present).

## Features

- **Screen Reader & Braille (`ethindp/prism` v0.18.4)**
  - Direct FFI wrapper (`crates/qcgc-core/src/speech.rs`) over bundled `libprism.so` supporting Orca, Speech Dispatcher, Spiel, and other Prism backends.
  - **Single-announcement speech output (`output_mode = "auto"`):** uses Prism alone when an active speaking backend is detected (falling back to AT-SPI2 `GtkAccessible::announce` otherwise), preventing double announcements in Orca / Linda.
  - Menu focus events rely on AT-SPI2 only (`speak_menus_via_prism = false` by default), matching Windows QCGC.
  - Reports active Prism backend & version (`srn`/`srv`) during authentication.
- **Exact Windows QCGC Behavior & Window Titles**
  - **Dynamic original window titles:** `QuentinC Gameroom 2025.9.16` when offline/disconnected; `QuentinC Gameroom [username]` (plus localized `alternate connection`, `(non-secure)`, and `Local gameroom` variants) when connecting/connected.
  - Empty menu list while connecting; clean `Tab` / `Shift+Tab` cycling strictly across the 3 panes (`History` ↔ `Menu` ↔ `Chat`).
  - Full in-pane local Settings menu stack (`1013..1019`, `1036`, `1100+i`, `1190+i`) matching Windows QCGC.
  - 500ms multi-character menu typeahead, exact Light/Dark palettes, 10 default channel colors/flags, 7 default history views/bitmasks.
- **Full Keyboard Shortcuts (`crates/qcgc-core/src/keymap.rs`)**
  - **Stock QCGC accelerators (31 entries):**
    - `PageUp` / `PageDown` — previous / next history message
    - `Ctrl+PageUp` / `Shift+PageUp` / `Ctrl+PageDown` / `Shift+PageDown` — first / last history message
    - `Alt+Left` / `Alt+Right` — previous / next view
    - `Alt+1`..`Alt+9`, `Alt+0` — jump to view 1..10
    - `Ctrl+Space` — copy current history line
    - `Ctrl+Shift+Space` — send `historyLineAction`
    - `Ctrl+Return` — open URL in current history line
    - `F6` — cycle active volume bus (`sound` / `notifications` / `streams`)
    - `F7` / `F8` — decrease / increase active volume bus by 1%
    - `Shift+F6` — open Audio options menu
    - `Shift+F7` — stop all playing audio & streams
    - `Shift+F8` — toggle speech ON/OFF
    - `Alt+H` / `Alt+M` / `Alt+C` — focus History / Menu / Chat (or pass key when `passKeys` is active)
    - `Ctrl+Shift+Delete` — clear current view history
    - `Menu` / `Shift+F10` / `Ctrl+Shift+O` — open local Settings menu
  - **Client-side enhancements (`Shift+F10` → Client enhancements):**
    - `Alt+Shift+M` — Menu stack switcher (`2800` Main menu ↔ `2808` Playroom actions / local menus)
    - `Alt+Shift+F` (`F3` / `Shift+F3` when a query is active) — search History or Menu *(all `Ctrl+<letter>` and `Ctrl+Shift+<letter>` keys stay free for `qcsalon.net`: `Ctrl+F` Friends, `Ctrl+Shift+F` Forum, `Ctrl+R` Reply, etc.!)*
    - `Alt+U` — jump to next unread view/buffer
    - `Alt+Shift+C` — copy active history view
    - `Alt+Shift+R` — reconnect when disconnected
    - `Alt+Shift+O` / `Apps`/`Menu` / `Shift+F10` (outside History) — open local Settings menu (inside History, `Shift+F10` opens `Copy` / `Select all` / `Clear history`)
    - Main menu (`2800`: Create/Join/Options) placed on top at login and on table exit by default (`prefer_main_menu_on_login`, toggleable)
    - Separate toggles for `connecting`, `connected`, and `disconnect` sounds (`connecting` and `connected` default **OFF**)
    - `Output mode` (`auto`/`prism`/`atspi`/`both`), `Speak menu moves via Prism`, `View debug log`, and `Copy last error`
    - **Built-in GitHub Releases Self-Auto-Updater:** checks for newer releases (including alpha pre-releases) on startup (`auto_check_updates`, toggleable) or on demand via `Check for client updates`, verifies `SHA256SUMS.txt` strictly, atomically replaces portable/`~/.local` installs with a restart prompt, and downloads verified `.deb` packages with the exact install command for `/opt` system installs (`--check-update` CLI flag also available).
- **Protocol, Audio, Assets, AI & Lua 5.4**
  - Server list fetching (`http://qcsalon.org/serverlist.php`) with built-in TLS/clear fallbacks, strict Rustls verification (with bundled public Let's Encrypt / ISRG intermediates for `qcsalon.net:443`), JWT expiry caching, and 45s initial handshake wait.
  - Parses both string and JSON-object `playSound` payloads, `showMenu`/`updateMenu`/`updateMenuItem`/`deleteMenuItem`/`moveToMenuItem`/`closeMenu`, `prompt`/`promptNumber`/`messageBox`, `requestAttention`, `requestSoundState`, `webTip`, `localCommand`, binary frames, and legacy commands.
  - Empty-stack & `passKeys` keyboard forwarding matching `FUN_1400733f0`.
  - 3-bus OpenAL + Symphonia audio engine (OGG, MP3, FLAC, WAV, AAC/M4A) with FX DSL.
  - 8 languages (EN, FR, ES, DE, IT, PT, RU, SR), encrypted `sounds.dat`/`gfx.dat`/`lang/*.tm`/`luaglib.game`.
  - Built-in Connect4 & Reversi AI, external Chess (`stockfish`) & Go (`gnugo`) drivers, and vendored Lua 5.4 runtime.

## Testing & Feedback Wanted

This is an early testing release. Feedback on the following is especially helpful:

- Screen reader experience (Orca, Linda, Speech Dispatcher, braille displays)
- Full turn-by-turn games (`Uno`, `1000 miles`, `2048`, `Blackjack`, `Yahtzee`, `Chess`, `Go`, etc.)
- Menu ordering, shortcut behavior, and Windows QCGC parity differences
- Audio balance, effects, and device switching
- Installation on Debian/Ubuntu, Fedora, Arch, and other Linux distros

Please open an issue at <https://github.com/beyondsighttech/qcgc-linux/issues> with steps to reproduce and (if helpful) the tail of `~/.local/share/qcgc-linux/debug.log` (it never records passwords or auth tokens).

## Known Testing Notes

- On Linux desktops running **Linda** (NVDA for Linux) over AT-SPI2 (`NO_AT_BRIDGE=0`), Linda's `table` single-letter navigation intercepts plain letters in `qcgc-wx`'s Menu pane via `linda-keyd` + D-Bus (`gtk_tree_view_set_cursor_on_cell`). Use Linda's pass-through/focus mode when you need Playroom single-letter keys or multi-char menu typeahead.

## Build from Source

```bash
# Workspace layout:
#   crates/qcgc-core    — shared protocol, audio, Prism speech, Lua 5.4, AI, local_menus, updater
#   crates/qcgc-ui-wx   — DEFAULT cross-platform wxDragon client (qcgc-wx)
#   crates/qcgc-ui-gtk  — optional legacy GTK4 Linux client (qcgc-linux)

# Default cross-platform wxDragon client (requires cmake, libclang-dev, libgtk-3-dev, libssl-dev, etc. on Linux)
cargo test --offline --workspace
cargo build --release --offline
./target/release/qcgc-wx

# Optional legacy GTK4 client (Linux)
cargo build --release --offline -p qcgc-linux
./target/release/qcgc-linux
```

To build release packages:

```bash
# Linux qcgc-wx (.tar.gz, .deb, and SHA256SUMS.txt)
./packaging/build-release.sh v0.1.0-alpha.5
# Include optional legacy GTK4 packages too:
BUILD_GTK=1 ./packaging/build-release.sh v0.1.0-alpha.5
```

Windows installers (`qcgc-setup-v<version>-windows-x86_64.exe` via Inno Setup 6 in `packaging/windows/qcgc-setup.iss` and `qcgc-wx-<tag>-windows-x86_64.zip`) are built natively on `windows-latest` via `.github/workflows/build-wx.yml` on every `v*` tag push or manual workflow dispatch.

## Runtime Dependencies

- **`qcgc-wx` (default, Linux):** `libgtk-3-0t64` / `libgtk-3-0`, `libopenal1`, `libdbus-1-3`, `libstdc++6`, `libayatana-appindicator3-1`, `libnotify4`, `libxkbcommon0`, `libxtst6`, `libsm6`, `libpng16-16t64`, `libjpeg8`, `libtiff6`, `libgl1`, `libegl1`
- **`qcgc-wx` (default, Windows):** self-contained installer/zip bundles `prism.dll` + `OpenAL32.dll`
- **`qcgc-linux` (optional legacy GTK4):** `libgtk-4-1`, `libopenal1`, `libdbus-1-3`, `libstdc++6`
- **Optional:** `orca`, `speech-dispatcher`, `libnotify-bin`, `stockfish` (Chess AI), `gnugo` (Go AI)

## License & Disclaimer

- `qcgc-linux` source code is MIT-licensed (see [LICENSE](LICENSE)).
- Bundled Prism screen reader library (`vendor/prism/`) is MPL-2.0 licensed (see [vendor/prism/mpl-2.0.txt](vendor/prism/mpl-2.0.txt)).
- `qcgc-linux` is an **unofficial community client** and is not affiliated with QuentinC or qcsalon.net.
