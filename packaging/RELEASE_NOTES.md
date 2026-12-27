## Early Testing Release (`v0.1.0-alpha.1`)

> **This build is currently in testing — feedback and bug reports are very welcome!**
> More menu and behavior refinements are still in progress. Please open an issue with any bugs, accessibility quirks, or game compatibility reports: https://github.com/beyondsighttech/qcgc-linux/issues

### Downloads

- **Debian / Ubuntu / Linux Mint:** `qcgc-linux_0.1.0-1_amd64.deb`
  ```bash
  sudo apt install ./qcgc-linux_0.1.0-1_amd64.deb
  ```
- **Portable Linux x86_64 Installer (any distro):** `qcgc-linux-v0.1.0-alpha.1-linux-x86_64.tar.gz`
  ```bash
  tar -xzf qcgc-linux-v0.1.0-alpha.1-linux-x86_64.tar.gz
  cd qcgc-linux-v0.1.0-alpha.1-linux-x86_64
  ./install.sh                  # user install (~/.local, no sudo)
  # or: sudo ./install.sh --system   # system install (/opt/qcgc-linux)
  ```
- Checksums: `SHA256SUMS.txt`

### Highlights in This Build

- Native Rust + GTK4 + AT-SPI2 + bundled `ethindp/prism` v0.18.4 (Orca, Speech Dispatcher, Spiel, braille).
- Original Windows QCGC dynamic window titles (`QuentinC Gameroom 2025.9.16` offline, `QuentinC Gameroom [<username>]` + alternate/non-secure/local variants when connecting/connected).
- Fixed double speech announcements in History (single Prism output when a speaking backend is active; AT-SPI2 fallback otherwise; menu moves via AT-SPI2 only).
- Empty menu list while connecting; `2800` main menu (`Create a new table`, `Join a table`, `Options`, etc.) shown on top at login with `Alt+Shift+M` menu stack switcher to flip to `2808` (`Who is online?`, `Friends list`, etc.).
- Fixed `playSound` JSON object parsing (`name`, `volume`, `pan`, `semitones`/`pitch`, `speed`, `count`); `connecting` and `connected` sounds default **OFF**.
- Exact empty-stack and `passKeys` keyboard forwarding (`FUN_1400733f0`), `Tab`/`Shift+Tab` 3-pane cycling (`History` ↔ `Menu` ↔ `Chat`), `Escape` to cancel `ConnectDialog`.
- Client-side enhancements in `Shift+F10` → **Client enhancements**: `Alt+Shift+M` stack switcher, `Ctrl+F` (`F3`/`Shift+F3`) search, `Alt+U` next unread view, `Ctrl+Shift+C` copy view, `Ctrl+R` reconnect, `View debug log`, `Copy last error`.
- Exact 31-entry accelerator table, 8 languages, 10 channels / 7 views, Light/Dark palettes, 3-bus OpenAL + Symphonia audio, Connect4/Reversi/Chess/Go AI hooks, Lua 5.4 runtime.

### What to Test & Report

- Full turn-by-turn matches (`Uno`, `1000 miles`, `2048`, `Blackjack`, `Yahtzee`, `Chess`, `Go`, etc.)
- Screen reader behavior (Linda, Orca, Speech Dispatcher, braille)
- Menu navigation, edge cases, and sound effects
- Installer behavior across Linux distributions

Runtime requirements: `libgtk-4-1`, `libopenal1`, `libdbus-1-3` (optional: `orca`, `speech-dispatcher`, `libnotify-bin`, `stockfish`, `gnugo`).
