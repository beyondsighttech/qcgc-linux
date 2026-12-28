# qcgc-ui-wx (wxDragon Cross-Platform PoC)

Cross-platform UI frontend using **`wxDragon`** (`AllenDang/wxDragon`) over shared **`qcgc-core`**.
Target platforms: **Windows** (Win32 native controls + NVDA/JAWS via Prism), **Linux** (GTK3), and **macOS** (Cocoa + VoiceOver via Prism).

> Note: Excluded from the default workspace build so `qcgc-linux` (GTK4) continues building cleanly on machines without `libgtk-3-dev` / `libclang-dev` / `cmake`.

## Build on Linux

```bash
sudo apt install cmake libclang-dev pkg-config libgtk-3-dev \
  libssl-dev libnotify-dev libayatana-appindicator3-dev \
  libpng-dev libjpeg-dev libgl1-mesa-dev libglu1-mesa-dev \
  libxkbcommon-dev libexpat1-dev libtiff-dev

cargo build --manifest-path crates/qcgc-ui-wx/Cargo.toml
./crates/qcgc-ui-wx/target/debug/qcgc-wx
```

## Build on Windows

Place Windows `prism.lib` + `prism.dll` (from `ethindp/prism` releases) into `vendor/prism/lib/` (or set `PRISM_LIB_DIR`), then:

```powershell
cargo build --release --manifest-path crates/qcgc-ui-wx/Cargo.toml
```

Or trigger the **Build Cross-Platform Clients (GTK4 + wxDragon)** workflow in `.github/workflows/build-wx.yml`.
