## Early Testing Release (`v0.1.0-alpha.5`)

> **Recommended alpha build for both Windows and Linux!** Next release will follow once major gameplay/accessibility bugs are collected and fixed — please report issues here: https://github.com/beyondsighttech/qcgc-linux/issues
> Full changelog: [CHANGELOG.md](https://github.com/beyondsighttech/qcgc-linux/blob/main/CHANGELOG.md)

### Downloads

#### Windows x64 (`qcgc-wx` — Native Win32 + NVDA/JAWS via Prism)
*(Built & attached automatically via GitHub Actions `windows-latest`)*
- **Setup Installer (recommended, Inno Setup):** `qcgc-setup-v0.1.0-alpha.5-windows-x86_64.exe`
  - Works per-user without admin rights (or system-wide). Includes Start Menu shortcut, optional Desktop shortcut, uninstaller, `prism.dll`, `OpenAL32.dll`, and all game assets.
- **Portable Zip:** `qcgc-wx-v0.1.0-alpha.5-windows-x86_64.zip`
  - Extract anywhere and run `qcgc-wx.exe`.

#### Linux x86_64 (`qcgc-wx` — Default GTK3 + Orca/Linda/AT-SPI2 via Prism)
- **Debian / Ubuntu / Linux Mint:** `qcgc-wx_0.1.0.alpha.5-1_amd64.deb` *(uploaded from `0.1.0~alpha.5-1`; GitHub rewrites `~` to `.`)*
  ```bash
  sudo apt install ./qcgc-wx_0.1.0.alpha.5-1_amd64.deb
  qcgc-wx
  ```
- **Portable Linux x86_64 Installer (any distro):** `qcgc-wx-v0.1.0-alpha.5-linux-x86_64.tar.gz`
  ```bash
  tar -xzf qcgc-wx-v0.1.0-alpha.5-linux-x86_64.tar.gz
  cd qcgc-wx-v0.1.0-alpha.5-linux-x86_64
  ./install.sh                  # user install (~/.local, no sudo; supports in-app auto-update!)
  # or: sudo ./install.sh --system   # system install (/opt/qcgc-wx)
  ```
- **Checksums:** `SHA256SUMS.txt`

### Fixes in `v0.1.0-alpha.5`

- **Linda / Orca menu reading on `Up`/`Down`/`Home`/`End`:** added `linux_a11y::sync_listbox_cursor` (`gtk_tree_view_set_cursor`), `atk_object_set_name` on the inner `table`, and native arrow pass-through for single-column menus so AT-SPI2 emits genuine `active-descendant-changed` and cell focus events on every move.
- **Restored `Ctrl+F` (Friends), `Ctrl+Shift+F` (Forum), `Ctrl+R` (Reply), `Ctrl+Shift+O`, and all `Ctrl`/`Ctrl+Shift` letter keys for `qcsalon.net`:** moved client-side enhancements onto **`Alt+Shift+`** (`Alt+Shift+F` Search, `Alt+Shift+R` Reconnect, `Alt+Shift+C` Copy view, `Alt+Shift+M` Menu stack switcher, `Alt+Shift+O` Local settings; plus `Alt+U` Next unread). Also suppressed GTK3 `GtkTreeView`'s built-in `start-interactive-search` popup on `Ctrl+F` when offline or inside local Settings menus.
- **Ghidra decompiled-source parity fixes (`qcgc-wx`):**
  - Forward `FUN_14005f0b0` shortcuts (`Ctrl+F`, `Ctrl+Shift+F`, `Ctrl+R`, `F1..F4`, `F9..F11`, etc.) from **Chat** and **History**, not just Menu.
  - Restore `Shift+F10` **History** context menu (`Copy`, `Select all`, `Clear history` — `FUN_140061ed0`).
  - Match `FUN_1400733f0` typeahead & `quickSelect`: stop leaking plain letters to the server when `!passKeys && (letterNavigation || quickSelect)`.
  - Guard `keyInMenu` on empty/out-of-range menus (`FUN_140028050` fallback to `key`).
  - Set Chat max length to `4095` (`FUN_1400665c0`) and select after the first space when recalling `#`/`/`/`@` messages (`FUN_140061310`).
- **Main menu (`2800`) on table exit:** removed the 6-second `in_login_burst` limit so `2800` (*Create a new table, Join a table, Options*) stays on top after `closeMenu id=0` when exiting a table (not only at login); `Alt+Shift+M` swaps to `2808`.
- **Negative `closeMenu` stack pops in `qcgc-wx`:** synced `close_menu(id < 0)` semantics with `FUN_1405a5d80`.

### Built-In Self-Auto-Updater

- Checks GitHub Releases at startup (`Shift+F10` → **Client enhancements** → *Check for updates on startup*), on demand (*Check for client updates*), or via `--check-update`.
- Strictly verifies `SHA256SUMS.txt` (including `~` ↔ `.` `.deb` normalization).
- Linux `~/.local` / portable installs replace in place and prompt to restart; `.deb` installs and Windows `qcgc-setup-*.exe` download the verified installer package for you.

### Known Testing Notes

- On Linux desktops running **Linda** (NVDA for Linux) over AT-SPI2 (`NO_AT_BRIDGE=0`), Linda's `table` single-letter navigation intercepts plain letters in `qcgc-wx`'s Menu pane via `linda-keyd` + D-Bus. Use Linda's pass-through/focus mode when you need Playroom single-letter keys or multi-char menu typeahead.
- On Windows, please report NVDA/JAWS/Narrator announcements, SmartScreen, OpenAL audio, and gameplay feedback on [GitHub Issues](https://github.com/beyondsighttech/qcgc-linux/issues).
