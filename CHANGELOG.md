# Changelog

All notable changes to `qcgc-linux` (and the shared `qcgc-core` / `qcgc-wx` clients) are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and releases use Semantic Versioning (with `-alpha.N` pre-release tags during early testing).

## [0.1.0-alpha.5] - 2026-12-28

### Fixed
- **Menu screen-reader announcements on `Up`/`Down`/`Home`/`End` (`crates/qcgc-ui-wx/src/main.rs`):** `wxGTK3`'s `wxListBox::SetSelection` did not move the `GtkTreeView` keyboard focus cursor, so Linda/Orca stayed silent until refocusing. Added `linux_a11y::sync_listbox_cursor` (`gtk_tree_view_set_cursor`), `linux_a11y::set_listbox_accessible_name` (`atk_object_set_name` on the inner `table`), and native arrow pass-through for normal single-column moves (`object:active-descendant-changed` + `state-changed:focused` verified live).
- **`Ctrl+F` (Friends), `Ctrl+Shift+F` (Forum), `Ctrl+R` (Reply), `Ctrl+Shift+O`, and `Ctrl+Shift+C` server shortcut conflicts (`crates/qcgc-core/src/keymap.rs`, `crates/qcgc-core/src/local_menus.rs`, `crates/qcgc-ui-wx/src/main.rs`):** moved ALL client-side enhancement letter shortcuts onto `Alt+Shift+` (`Alt+Shift+F` Search, `Alt+Shift+R` Reconnect, `Alt+Shift+C` Copy view, `Alt+Shift+M` Menu stack switcher, `Alt+Shift+O` Local settings; plus `Alt+U` Next unread), leaving every `Ctrl+<letter>` and `Ctrl+Shift+<letter>` shortcut free for `qcsalon.net`. Also suppressed GTK3 `GtkTreeView`'s built-in `start-interactive-search` popup on `Ctrl+F` in offline/local menus.
- **Ghidra decompiled-source parity fixes (`crates/qcgc-core/src/keymap.rs`, `crates/qcgc-ui-wx/src/main.rs`):**
  - Forward `FUN_14005f0b0` shortcuts (`Ctrl+F`, `Ctrl+Shift+F`, `Ctrl+R`, `F1..F4`, `F9..F11`, etc.) from **Chat** and **History**, not just Menu (`should_forward_text_key`).
  - Restore `Shift+F10` **History** context menu (`Copy`, `Select all`, `Clear history` — `FUN_140061ed0` / `FUN_140062280`).
  - Match `FUN_1400733f0` / `FUN_140073dc0` typeahead & `quickSelect`: stop leaking plain letters to the server when `!passKeys && (letterNavigation || quickSelect)`, and allow `quickSelect` (`1..9`) even when `letterNavigation` is false.
  - Guard `keyInMenu` on empty/out-of-range menus (`FUN_140028050` fallback to `key`).
  - Set Chat max length to `4095` (`FUN_1400665c0`) and select after the first space when recalling `#`/`/`/`@` messages (`chat_recall_selection`, `FUN_140061310`).
- **Main menu (`2800`) vs lobby/spectator menu (`2808`) on table exit (`crates/qcgc-ui-wx/src/main.rs`, `crates/qcgc-ui-gtk/src/ui/mod.rs`):** removed the 6-second `in_login_burst` restriction so `2800` (*Create/Join/Options*) stays on top after `closeMenu id=0` when exiting a table (not only at login); `Alt+Shift+M` still swaps to `2808`.
- **Negative `closeMenu` stack pops in `qcgc-wx` (`crates/qcgc-ui-wx/src/main.rs`):** synced `close_menu(id < 0)` semantics with `FUN_1405a5d80`.

## [0.1.0-alpha.4] - 2026-12-28

### Changed
- **`wxDragon` (`qcgc-wx`) is now the default client** across the Cargo workspace (`default-members = ["crates/qcgc-ui-wx"]`), `packaging/build-release.sh` (builds `qcgc-wx` `.tar.gz` + `.deb` by default; pass `BUILD_GTK=1` for optional legacy GTK4 `qcgc-linux`), desktop entry (`packaging/qcgc-wx.desktop`), and self-auto-updater (`crates/qcgc-core/src/updater.rs`).
- Unified `crates/qcgc-ui-wx` into the root Cargo workspace (`version.workspace = true`, single `Cargo.lock`).
- **`qcgc-wx` Windows release builds** now use `windows_subsystem = "windows"` so launching from Start Menu / Desktop opens cleanly without a background console window.

### Added
- **Windows Inno Setup 6 installer (`packaging/windows/qcgc-setup.iss`)** producing `qcgc-setup-v<version>-windows-x86_64.exe` (non-admin per-user or optional admin install, Start Menu + optional Desktop shortcut, Add/Remove Programs uninstaller, bundled `prism.dll` + companion Prism DLLs + `OpenAL32.dll` + `assets/` + docs).
- **Automated Windows MSVC + Inno Setup GitHub Actions pipeline (`.github/workflows/build-wx.yml`):** downloads official `ethindp/prism` v0.18.4 `prism-windows-x64.zip` and `kcat/openal-soft` 1.25.2 Win64 DLL, builds native `qcgc-wx.exe`, inspects PE dependencies with `dumpbin`, builds both `qcgc-setup-v<version>-windows-x86_64.exe` and portable `qcgc-wx-<tag>-windows-x86_64.zip`, generates `WIN-SHA256SUMS.txt`, uploads artifacts, and attaches them to GitHub Releases on `v*` tag pushes.

### Fixed
- **Auto-updater Windows & `qcgc-wx` default support (`crates/qcgc-core/src/updater.rs`):** prefers `qcgc-wx` artifacts on Linux (falling back to `qcgc-linux` on older releases), prefers `qcgc-setup-*.exe` on Windows (falling back to portable `.zip`), fixes Windows asset selection so it never falls back to a Linux `.deb`, and accepts either `qcgc-wx` or `qcgc-linux` during Linux self-replace.
- Removed 4 unused imports in `crates/qcgc-ui-gtk/src/ui/local_menus.rs` for warning-free workspace builds.
- Added full `ldd`-verified runtime dependencies to the `qcgc-wx` Debian package (`libgtk-3-0t64 | libgtk-3-0`, `libayatana-appindicator3-1`, `libnotify4`, `libxkbcommon0`, `libxtst6`, `libsm6`, `libpng16-16t64`, `libjpeg8`, `libtiff6`, `libgl1`, `libegl1`, etc.).

## [0.1.0-alpha.3] - 2026-12-28

### Added
- **Cross-platform `wxDragon` (wxWidgets) preview client (`crates/qcgc-ui-wx`, binary `qcgc-wx`)** targeting Linux (GTK3), Windows (Win32), and macOS (Cocoa) over the shared GTK-free `qcgc-core` library.
  - Full Ghidra-matched `FUN_1400665c0` widget hierarchy and localized labels with `&` mnemonics (`&History`, `&Menu`, `&Chat :`), `AutoUrl` + `ProcessEnter` History box, and Chat edit box accessible labelling (`labelled-by=['Chat :']`).
  - Full `FUN_1400733f0` server key routing (`passKeys` → `keyInMenu`, `Alt+H/M/C` pass-through, empty menu stack → `ClientMsg::Key`, 500ms typeahead + `quick_select`), inline local Settings menu adjustments (`Left`/`Right` volume ±1%, tooltip delay ±0.1s, speech ±5%, channel modes, view reorder/`Delete`), and `SingleInstanceChecker`.
  - Native `wxDragon` dialogs (`ConnectDialog`, `messageBox` exact `2/4/8/16` codes, `prompt`, `promptNumber` with `SpinCtrlStyle::ProcessEnter` + `Enter`/`Escape`, `ReadOnlyTextDialog`, `AboutDialog`, `UpdateDialog`, `DirDialog`, `FontDialog`).
  - Built-in GitHub Releases self-auto-updater (matching `qcgc-linux` — startup check toggle, on-demand menu item, `--check-update` CLI flag, strict `SHA256SUMS.txt` verification).
- **Workspace architecture split** into `crates/qcgc-core` (shared protocol, audio, Prism speech, Lua 5.4 sandbox, game AI, `local_menus`, updater), `crates/qcgc-ui-gtk` (`qcgc-linux`), and `crates/qcgc-ui-wx` (`qcgc-wx`), plus `.github/workflows/build-wx.yml` CI workflow.
- **Persistent `CHANGELOG.md`** included in release packages and documentation.

### Fixed
- **`qcgc-wx` asset discovery (`crates/qcgc-core/src/assets.rs`):** added `p.join("../../../../assets")` for nested crate builds, moved exe-dir fallback after `assets/` and system dirs, and updated `primary_dir()` to pick the first directory containing `lang/` or `sounds.dat`. Fixes raw translation keys (`history`, `view0`, `menulbl`, `chat`, `winTitle1`, `login`, `password`) when launched outside the repo root.
- **`qcgc-wx` keyboard / shortcut double-firing (`crates/qcgc-ui-wx/src/main.rs`):** `wxDragon` resets `event.Skip(true)` before invoking callbacks; `frame.on_char_hook` now explicitly calls `kev.event.skip(!consumed)` (and `raw.skip(false)` on close veto). Verified live via XTest + AT-SPI2 for `Tab`/`Shift+Tab` strict 3-pane cycling, single-step `Up`/`Down`/`Home`/`End`, `Alt+H/M/C`, `Shift+F6`/`F7`/`F8`/`F10`, `F6`/`F7`/`F8`, `Left`/`Right` ±1%, `Alt+Left/Right/1/2`, `Alt+Shift+M`, `Ctrl+F`, `Ctrl+R`, `Ctrl+Space`, `Ctrl+Shift+Space`, `Ctrl+Return`, `Ctrl+Shift+Delete`, `Alt+U`, `Ctrl+Shift+C`, `Menu` key, and Chat typing.
- **`qcgc-wx` incremental History rendering & cursor parity:** added `O(1)` `append_text` fast-path for new messages, exact `line_char_offset()` cursor/search positioning with `WordWrap`, translated view announcements on `Alt+Left/Right/0..9/U`, and `chat_label` refresh on language change.
- **`qcgc-wx` local Settings menu parity:** ported `logfolder`, `font`, `usedsound`, `usetooltips`, `tooltipdelay`, `usesaytooltips`, `saytooltipdelay`, `usewebview`, `predefcol:*`, `fgcolor`/`bgcolor`/`fgselcolor`/`bgselcolor`/`grayedcolor`, `renProfile`, `delProfile`, `menujoypad`, 3-bus `duke`, `visualTheme` palette sync, and `c_color` refresh.
- **GitHub Releases `.deb` checksum normalization (`crates/qcgc-core/src/updater.rs`):** normalizes `~` ↔ `.` when matching uploaded `.deb` asset names against `SHA256SUMS.txt` (GitHub rewrites `~` to `.`).
- **Auto-updater asset matching (`crates/qcgc-core/src/updater.rs`):** ignores `qcgc-wx-*` preview bundles when selecting `qcgc-linux` self-update artifacts.

### Known Testing Notes
- When running `qcgc-wx` on Linux with `linda` (NVDA for Linux) active over AT-SPI2 (`NO_AT_BRIDGE=0`), Linda's `table` single-letter navigation intercepts plain letters via `linda-keyd` + D-Bus (`gtk_tree_view_set_cursor_on_cell`). Use Linda's pass-through/focus mode if you want Playroom single-letter keys or multi-char menu typeahead inside the menu pane.
- In wxGTK3 ATK, `wxListBox`'s outer `scroll pane` exposes `labelled-by=['Menu — ...']` while its inner `table` currently leaves `name=''` (`wxdragon::set_accessible` is Windows-only). Please report Orca/Linda announcement feedback in [GitHub Issues](https://github.com/beyondsighttech/qcgc-linux/issues).

## [0.1.0-alpha.2] - 2026-12-28

### Added
- **Built-in GitHub Releases self-auto-updater** (`updater.rs`, `show_update_dialog`, `Shift+F10` → **Client enhancements** → *Check for updates on startup* / *Check for client updates*, and `--check-update` CLI flag) with mandatory `SHA256SUMS.txt` verification, streaming byte caps, and atomic replacement for `~/.local` / portable installs (plus verified `.deb` download with exact `apt install` command for `/opt` system installs).

### Fixed
- **Security & sandboxing:** stripped `io`/`debug`/`dofile`/`loadfile`/`package.loadlib` from Lua 5.4 sandbox (read-only `os` time helpers, text-only `load()`, stop hook), sanitized AI engine inputs (`sanitize_fen`, `sanitize_gtp_color`, `sanitize_gtp_coord`, `ChildGuard`, timeouts, Stockfish `readyok`), strict 16-byte AES key/IV checks, bundled TLS + streaming caps on `autodl` and audio URLs, zip-bomb cap (32 MB) and `sanitize_rel_path`, private per-user IPC socket (`0700`/`0600`) with 4 KB cap, mode `0600` temp file for `config.json` and `open_browser_html`, HTTP(S)-only `open_browser_url`, relative-only binary `RUNPATH`.
- **Parity & accessibility:** fixed swapped `speak_mode` labels (`Never` / `Active only` / `Inactive only` / `Always`), focus-gated `HistoryManager::should_play_sound` + `no_arcade`, fixed `"prompt"`/`"value"` mismatch in local menus & dialogs, added `dialog_speech()` double-speech/mute guard, `Escape` close and `promptNumber` `Enter`, `amp_to_underscore` whitespace handling, Lua input gating away from Chat/local menus, `ToggleSpeech` respecting `output_mode`, `SoundSpec::parse` URL `" fx "` fix, `audio.stop()` bus stop, and Connect4 draw / Reversi double-pass scoring.
- **Packaging:** Debian `Version: 0.1.0~alpha.2-1`, `libstdc++6` dependency, `postrm` icon cache refresh, and all 4 icon sizes in `install.sh` / `uninstall.sh`.

## [0.1.0-alpha.1] - 2026-12-27

### Added
- Initial native Rust + GTK4 + AT-SPI2 Linux client with bundled `ethindp/prism` v0.18.4 (Orca, Speech Dispatcher, Spiel, braille).
- Exact Windows `qcgc.exe` v2025.9.16 dynamic window titles, 31-entry accelerator table, empty menu list while connecting, `2800` main menu preference on login, `Tab`/`Shift+Tab` 3-pane cycling, `FUN_1400733f0` key forwarding, 8 languages, 10 channels / 7 views, Light/Dark palettes, 3-bus OpenAL + Symphonia audio, encrypted `.dat`/`.tm`/`.game` assets, Connect4/Reversi/Chess/Go AI hooks, and Lua 5.4 runtime.
- Single-announcement History speech (`output_mode = "auto"`), `connecting` / `connected` sounds default **OFF**, and client-side enhancements (`Alt+Shift+M` menu stack switcher, `Ctrl+F` search, `Alt+U` next unread, `Ctrl+Shift+C` copy view, `Ctrl+R` reconnect, debug log viewer, copy last error).
- Portable `.tar.gz` installer (`install.sh` / `uninstall.sh`), Debian `.deb` package, and `SHA256SUMS.txt`.
