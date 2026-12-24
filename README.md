# Aether VPN

<p align="center">
  <img src="assets/icon.png" width="110" alt="Aether VPN icon" />
</p>

<h3 align="center">AETHER — Private Tunnel</h3>

<p align="center">
  <a href="https://github.com/cptmehdi/aethertunnel/releases/latest"><img alt="Latest release" src="https://img.shields.io/badge/release-v1.0.0-8B7CFF?style=for-the-badge" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2F6FED?style=for-the-badge&logo=windows11&logoColor=white" />
  <img alt="Android 10+" src="https://img.shields.io/badge/Android-10%2B-3DDC84?style=for-the-badge&logo=android&logoColor=white" />
  <img alt="Rust + egui" src="https://img.shields.io/badge/Rust-egui-000000?style=for-the-badge&logo=rust&logoColor=white" />
</p>

<p align="center">
  A minimal, fast and good-looking <b>Aether VPN</b> client for <b>Windows</b> and <b>Android</b>, built with Rust and a native <code>egui</code> interface.<br/>
  One tap connects you to Cloudflare's WARP network through the Aether core — no bloat, no accounts, no telemetry.
</p>

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="screenshots/windows-dark.png" width="290" alt="Aether VPN for Windows — dark theme" /><br/>
      <sub><b>Windows</b> — dark theme</sub>
    </td>
    <td align="center" width="50%">
      <img src="screenshots/windows-light.png" width="290" alt="Aether VPN for Windows — light theme" /><br/>
      <sub><b>Windows</b> — light theme</sub>
    </td>
  </tr>
 </table>

---

## Download

| Platform | File | Notes |
| :--- | :--- | :--- |
| **Windows 10/11 (x64)** | [`aether-vpn-1.0.0-windows-x64.zip`](https://github.com/cptmehdi/aethertunnel/releases/download/v1.0.0/aether-vpn-1.0.0-windows-x64.zip) | Portable app — extract and run `aether-vpn.exe` |
| **Android — 64-bit** | [`aether-vpn-1.0.0-arm64-v8a.apk`](https://github.com/cptmehdi/aethertunnel/releases/download/v1.0.0/aether-vpn-1.0.0-arm64-v8a.apk) | For almost all modern phones (64-bit ARM / `arm64-v8a`) |
| **Android — 32-bit** | [`aether-vpn-1.0.0-armeabi-v7a.apk`](https://github.com/cptmehdi/aethertunnel/releases/download/v1.0.0/aether-vpn-1.0.0-armeabi-v7a.apk) | For older 32-bit devices (`armeabi-v7a`) |

All files are also attached on the [**Releases**](https://github.com/cptmehdi/aethertunnel/releases) page and stored inside [`release/`](release/) together with [`SHA256SUMS.txt`](release/SHA256SUMS.txt).

> **Which Android APK do I need?**
> Use **`arm64-v8a`** on any modern 64-bit phone (recommended). Use **`armeabi-v7a`** only on older 32-bit devices. Both require **Android 10 (API 29) or newer**.

---

## Features

- **One-tap connect** — tap the power button and you are online. The UI shows the live state, uptime, and real-time download / upload speeds.
- **Multiple tunnel protocols** — **WireGuard**, **MASQUE**, **Gool** (WireGuard inside MASQUE) and **MIM**.
- **Smart endpoint scanning** — five scan profiles: **Turbo**, **Balanced**, **Thorough**, **Verified** and **Ironclad**.
- **IPv4 / IPv6 / Dual-stack** support.
- **Obfuscation profiles** — Auto, Off, Light, Balanced, Firewall, GFW and Aggressive, powered by Aether Noize.
- **Quick reconnect** — instantly reuses the last working gateway or scans for a fresh one.
- **Beautiful native UI** — system, dark and light appearance modes in a compact 390 × 568 design.
- **Windows extras** — system tray icon, automatic UAC elevation, TUN via `sing-box` + `wintun`, persistent settings.
- **Android extras** — real `VpnService` tunnel, foreground notification with connect/disconnect control, smooth opening animation, dedicated `arm64-v8a` and `armeabi-v7a` builds.
- **Clean by design** — no accounts, no ads, no analytics; your Aether identity is stored only on your device.

### Tunnel options

| Option | Values |
| :--- | :--- |
| Protocol | `WireGuard`, `MASQUE`, `Gool`, `MIM` |
| Scan mode | `Turbo`, `Balanced`, `Thorough`, `Verified`, `Ironclad` |
| IP version | `IPv4`, `IPv6`, `Dual` |
| Obfuscation | `Auto`, `Off`, `Light`, `Balanced`, `Firewall`, `GFW`, `Aggressive` |
| Quick reconnect | On / Off |
| Appearance | `System`, `Dark`, `Light` |

---

## Installation

### Windows

1. Download [`aether-vpn-1.0.0-windows-x64.zip`](https://github.com/cptmehdi/aethertunnel/releases/download/v1.0.0/aether-vpn-1.0.0-windows-x64.zip) and extract it anywhere.
2. Run **`aether-vpn.exe`**. Windows will ask for administrator permission (UAC) — this is required to create the TUN interface.
3. Press the power button. Aether registers a WARP identity on first use, finds a working gateway, and connects.

The zip contains `aether-vpn.exe` and the runtime `assets/` (`aether.exe`, `sing-box.exe`, `wintun.dll`, `aether-lastconn.toml`). Keep the `assets` folder next to the executable.

### Android

1. Copy the APK that matches your phone to the device:
   - `aether-vpn-1.0.0-arm64-v8a.apk` for 64-bit phones,
   - `aether-vpn-1.0.0-armeabi-v7a.apk` for 32-bit phones.
2. Allow installation from unknown sources and open the APK.
3. Launch **Aether VPN**, tap the power button and accept the Android VPN permission dialog. The first connect may take a few extra seconds while the Aether core registers a device identity.

APKs are self-signed (debug certificate), so Android will warn about installing an app from an unknown source — this is normal for sideloaded builds.

> **Privacy note:** No pre-registered VPN identity is bundled. The Aether core provisions a fresh Cloudflare WARP identity on first connect and keeps it in the app's private data folder (`%APPDATA%\AetherVPN` on Windows, the app's private files directory on Android).

---

## How it works

```text
Windows
┌────────────────────────────┐      ┌──────────────────────┐      ┌────────────────────┐
│  Aether VPN UI (Rust/egui) │ ───► │  Aether core          │ ───► │  Cloudflare WARP   │
│  tray · UAC · live stats   │      │  SOCKS5 127.0.0.1:1819│      │  MASQUE/WireGuard  │
└─────────────┬──────────────┘      └──────────────────────┘      └────────────────────┘
              │
              ▼
┌────────────────────────────┐
│  sing-box TUN + wintun.dll │  Routes system traffic to the local SOCKS5 hop
└────────────────────────────┘

Android
┌────────────────────────────┐      ┌──────────────────────────────┐
│  egui UI (Rust, NativeActivity + OpenGL)  ⇄  AetherVpnService     │
└────────────────────────────┘      │  VpnService TUN              │
                                    │  hev-socks5-tunnel (tun→socks)│ ──► Aether core (SOCKS5) ──► WARP
                                    │  foreground notification      │
                                    └──────────────────────────────┘
```

- **Aether core** discovers a reachable WARP gateway, builds an encrypted tunnel and exposes it as a local SOCKS5 proxy.
- **Windows** uses `sing-box` with `wintun.dll` to turn that SOCKS5 proxy into a system TUN interface, managed from a native Rust/egui window with a system tray icon.
- **Android** uses the native `VpnService` API plus `hev-socks5-tunnel` to carry the TUN traffic into the Aether core, with a foreground service notification and a fully native Rust/egui UI rendered through `NativeActivity` and OpenGL.

---

## Project structure

```text
aethertunnel/
├── Cargo.toml              # Windows app (Rust + eframe/egui)
├── src/                    # Windows UI, tunnel session, settings, tray, system helpers
├── assets/                 # Aether core, sing-box, wintun, icons and seed peer cache
├── vendor/                 # Small patched copies of crates used by the Windows build
├── build.ps1               # Builds Windows zip + separate Android APKs
├── tools/                  # Android build/setup scripts, icon helpers
├── android/                # Android app source (Rust UI + VpnService + Gradle project)
│   ├── src/                # Native Rust UI for Android (egui + glow + winit)
│   ├── vendor/             # Patched egui_glow / eframe / winit for Android
│   └── app/                # AndroidManifest, Java service, resources, jniLibs
├── screenshots/            # App screenshots used in this README
├── release/                # Built v1.0.0 APKs, Windows zip and SHA256SUMS.txt
└── README.md
```

---

## Building from source

### Requirements

- **Rust** (stable) with targets `aarch64-linux-android` and `armv7-linux-androideabi` for Android:
  ```sh
  rustup target add aarch64-linux-android armv7-linux-androideabi
  ```
- **Windows build:** Windows 10/11 with Rust (`cargo build --release`), Python (used by `tools/set_exe_icon.py`).
- **Android build:** Android SDK (platform 34, build-tools), NDK, JDK 17, Gradle 8.7, and linker wrappers `cc-armv7.cmd` / `cc-aarch64.cmd` (see `tools/android_setup.sh` and `tools/android_build.sh`). The build script looks for JDK 17, Gradle 8.7 and the wrappers under `%LOCALAPPDATA%\Android\`; adjust the paths at the top of `build.ps1` / `tools/android_build.sh` if yours live elsewhere.

### Build everything

```powershell
.\build.ps1                # Windows zip + both Android APKs
.\build.ps1 -SkipWindows   # Android APKs only
.\build.ps1 -SkipAndroid   # Windows zip only
```

Outputs go to `dist/`:

```text
dist/aether-vpn-1.0.0-windows-x64.zip
dist/aether-vpn-1.0.0-arm64-v8a.apk
dist/aether-vpn-1.0.0-armeabi-v7a.apk
```

The versions come from `Cargo.toml` (Windows) and `android/app/build.gradle.kts` (Android `versionName` / `versionCode`). The Android build compiles `libaether_android.so` for `arm64-v8a` and `armeabi-v7a`, copies it into `android/app/src/main/jniLibs/`, and Gradle packages **separate APKs per ABI**. `tools/android_build.sh` does the same from Git Bash.

### Notes on prebuilt components

The repository ships a few prebuilt third-party binaries needed to run and build the client:

- `assets/aether.exe`, `android/app/src/main/jniLibs/*/libaether.so` — [Aether](https://github.com/CluvexStudio/Aether) core (Windows v2.4.0; Android official v2.5.0 builds: `armv7` and `arm64`).
- `assets/sing-box.exe` — [sing-box](https://github.com/SagerNet/sing-box) TUN front end for Windows.
- `assets/wintun.dll` — [Wintun](https://www.wintun.net/) virtual network adapter driver.
- `android/app/libs/hev-htproxy.jar`, `android/app/src/main/jniLibs/*/libhev-socks5-tunnel.so` — [hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel) 2.21.0 and its Android proxy helper.
- `assets/aether-lastconn.toml` — seed list of known-good peer candidates (not a credential).

---

## Credits

- **[CluvexStudio / Aether](https://github.com/CluvexStudio/Aether)** — the Aether core that powers the tunnel.
- **[SagerNet / sing-box](https://github.com/SagerNet/sing-box)** — TUN engine on Windows.
- **[heiher / hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel)** — TUN ↔ SOCKS5 bridge on Android.
- **[Wintun](https://www.wintun.net/)** — Windows TUN driver.
- **[egui / eframe / winit / glow](https://github.com/emilk/egui)** — native Rust UI toolkit.

Made with Rust and a lot of care for small, fast, native interfaces.

---

## Disclaimer

Aether VPN is a personal client for the Aether core and Cloudflare WARP. It is provided **as is**, without warranty of any kind. Use it only in compliance with the laws and network policies that apply to you. Cloudflare WARP, Aether, sing-box, hev-socks5-tunnel and Wintun are separate projects with their own licenses and terms of service.
