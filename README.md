# qcgc-linux — Unofficial Linux Client for QuentinC's Playroom (qcsalon.net)

> **Status: Early Testing (Alpha)** — This client is currently in active testing. More menu and behavior refinements are planned. Please try it out and report any bugs, screen-reader quirks, or game issues via [GitHub Issues](https://github.com/beyondsighttech/qcgc-linux/issues)!

A native Rust Linux client for [qcsalon.net](https://qcsalon.net/) built to match the official Windows `qcgc.exe` (v2025.9.16) keyboard-first and screen-reader workflow using **GTK4 + AT-SPI2** and **[ethindp/prism](https://github.com/ethindp/prism)** (v0.18.4).

## Download & Install (Pre-built Release Packages)

Grab the latest packages directly from the [**GitHub Releases**](https://github.com/beyondsighttech/qcgc-linux/releases) page:

### Option A: Debian / Ubuntu / Linux Mint (`.deb`)

```bash
sudo apt install ./qcgc-linux_0.1.0.alpha.3-1_amd64.deb
qcgc-linux
```

### Option B: Portable Tarball + Installer (`.tar.gz`, any x86_64 Linux)

```bash
tar -xzf qcgc-linux-v0.1.0-alpha.3-linux-x86_64.tar.gz
cd qcgc-linux-v0.1.0-alpha.3-linux-x86_64
./install.sh          # Installs to ~/.local (no sudo required)
# or:
sudo ./install.sh --system   # Installs to /opt/qcgc-linux + /usr/local/bin
```

### Option C: Preview Cross-Platform `wxDragon` Client (`qcgc-wx`)

```bash
tar -xzf qcgc-wx-v0.1.0-alpha.3-x86_64-linux-gnu.tar.gz
cd qcgc-wx-v0.1.0-alpha.3-x86_64-linux-gnu
./qcgc-wx
```

See [CHANGELOG.md](CHANGELOG.md) for release-by-release changes.

To uninstall:

```bash
./uninstall.sh         # or: sudo ./uninstall.sh --system
# For .deb:
sudo apt remove qcgc-linux
```

User config and logs live in `~/.config/qcgc-linux/` and `~/.local/share/qcgc-linux/` (or next to the binary when a `.portable` file is present).

## Features

- **Screen Reader & Braille (`ethindp/prism` v0.18.4)**
  - Direct FFI wrapper (`src/speech.rs`) over bundled `libprism.so` supporting Orca, Speech Dispatcher, Spiel, and other Prism backends.
  - **Single-announcement speech output (`output_mode = "auto"`):** uses Prism alone when an active speaking backend is detected (falling back to AT-SPI2 `GtkAccessible::announce` otherwise), preventing double announcements in Orca / Linda.
  - Menu focus events rely on AT-SPI2 only (`speak_menus_via_prism = false` by default), matching Windows QCGC.
  - Reports active Prism backend & version (`srn`/`srv`) during authentication.
- **Exact Windows QCGC Behavior & Window Titles**
  - **Dynamic original window titles:** `QuentinC Gameroom 2025.9.16` when offline/disconnected; `QuentinC Gameroom [username]` (plus localized `alternate connection`, `(non-secure)`, and `Local gameroom` variants) when connecting/connected.
  - Empty menu list while connecting; clean `Tab` / `Shift+Tab` cycling strictly across the 3 panes (`History` ↔ `Menu` ↔ `Chat`).
  - Full in-pane local Settings menu stack (`1013..1019`, `1036`, `1100+i`, `1190+i`) matching Windows QCGC.
  - 500ms multi-character menu typeahead, exact Light/Dark palettes, 10 default channel colors/flags, 7 default history views/bitmasks.
- **Full Keyboard Shortcuts (`src/keymap.rs`)**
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
    - `Ctrl+F` (`F3` / `Shift+F3` when a query is active) — search History or Menu
    - `Alt+U` — jump to next unread view/buffer
    - `Ctrl+Shift+C` — copy active history view
    - `Ctrl+R` — reconnect when disconnected
    - Main menu (`2800`: Create/Join/Options) placed on top at login by default (`prefer_main_menu_on_login`, toggleable)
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

## Build from Source

```bash
cargo test --offline
cargo build --release --offline
./target/release/qcgc-linux
```

To build release packages (`.tar.gz`, `.deb`, and `SHA256SUMS.txt`):

```bash
./packaging/build-release.sh v0.1.0-alpha.3
# Include cross-platform wxDragon preview tarball as well:
BUILD_WX=1 ./packaging/build-release.sh v0.1.0-alpha.3
```

## Runtime Dependencies

- Required: `libgtk-4-1`, `libopenal1`, `libdbus-1-3`, `libstdc++6`
- Optional: `orca`, `speech-dispatcher`, `libnotify-bin`, `stockfish` (Chess AI), `gnugo` (Go AI)

## License & Disclaimer

- `qcgc-linux` source code is MIT-licensed (see [LICENSE](LICENSE)).
- Bundled Prism screen reader library (`vendor/prism/`) is MPL-2.0 licensed (see [vendor/prism/mpl-2.0.txt](vendor/prism/mpl-2.0.txt)).
- `qcgc-linux` is an **unofficial community client** and is not affiliated with QuentinC or qcsalon.net.
