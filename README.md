# Aether VPN

<p align="center">
  <img src="assets/icon.png" width="110" alt="Aether VPN icon" />
</p>

<h3 align="center">AETHER — Private Tunnel</h3>

<p align="center">
  <a href="https://github.com/cptmehdi/aethertunnel/releases/latest"><img alt="Latest release" src="https://img.shields.io/badge/release-v2.0.3-8B7CFF?style=for-the-badge" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2F6FED?style=for-the-badge&logo=windows11&logoColor=white" />
  <img alt="Android 10+" src="https://img.shields.io/badge/Android-10%2B-3DDC84?style=for-the-badge&logo=android&logoColor=white" />
  <img alt="Rust + egui" src="https://img.shields.io/badge/Rust-egui-000000?style=for-the-badge&logo=rust&logoColor=white" />
</p>

<p align="center">
  A minimal, fast and good-looking <b>Aether VPN</b> client for <b>Windows</b> and <b>Android</b>, built with Rust and a native <code>egui</code> interface.<br/>
  Connect to Cloudflare's WARP network through the Aether core — or switch to <b>Firefox</b> mode and route through Mozilla's servers with a Firefox Account.<br/>
  No bloat, no ads, no telemetry.
</p>

---

## What's new in v2.0.3

- **Android in-place upgrade** — same package name and signing key as v2.0.0–v2.0.2, version code bumped from `6` to `7` and version name to `2.0.3`, so the new APKs install straight over earlier releases and keep accounts and settings.
- **Maintenance release** — same features and fixes as v2.0.2, rebuilt from source with refreshed release artifacts and checksums.

### v2.0.2 highlights

- **Android keyboard fix** — in the Firefox sign-in page, dismissing the keyboard with Back or the keyboard's hide key no longer blocks it from opening again. Tapping an input field requests the keyboard with a forced request and a short retry, and Back with the keyboard visible closes only the keyboard without leaving the sign-in page.
- **Windows server dropdown scrollbar** — the scrollbar in the Firefox server list is now interactive: drag the thumb, click the track to jump, or use the mouse wheel over the list. Clicking or dragging the scrollbar no longer selects the item underneath.
- **Android in-place upgrade** — same package name and signing key as v2.0.0/v2.0.1, version code bumped from `5` to `6` and version name to `2.0.2`, so the new APKs install straight over earlier releases and keep accounts and settings.

### v2.0.1 highlights

- **Fixed on networks that block WARP** — Firefox mode no longer forces Mozilla traffic through Cloudflare WARP. The Arman core now reaches Mozilla's Fastly servers directly first (exactly like the standalone Arman VPN app) and uses WARP only as its automatic fallback when the direct route fails.
- **Android upgrade** — same package name and signing key as v2.0.0, version code bumped to `5` so the APKs install straight over v2.0.0.
- **Windows** — extract the zip over your existing folder; `%APPDATA%\AetherVPN` settings and accounts are reused automatically.

### v2.0.0 highlights

- **Firefox mode** — a second VPN engine built into both apps. It runs the bundled Arman VPN core, signs in with a Firefox Account, and tunnels traffic to Mozilla's Fastly servers with Firefox's TLS fingerprint.
- **Engine switch** — choose between **Aether** (WARP, no account) and **Firefox** (Firefox Account) from the main screen.
- **Firefox options** — server location, transport (`HTTP/1.1`, `HTTP/2`, `HTTP/3`), IP preference (`Auto`, `Dual`, `IPv6 first`, `IPv4`, `IPv6`) and direct-bypass regions (`Iran`, `China`, `Russia`, `Afghanistan`, `Turkey`, `Indonesia`, `Brazil`).
- **Fox animation** — Firefox mode brings its own accent theme and an animated fox around the power button while connecting.
- **Stable sign-in form** — the keyboard no longer rescales or re-centres the Firefox sign-in page; on short screens the page pans up just enough to keep the active field and main button visible.
- **In-app CAPTCHA** — Mozilla's Fastly bot check sends a JPEG CAPTCHA; the Android build now renders it so the sign-in can be completed instead of timing out.
- **Account check before connecting** — pressing connect in Firefox mode without a signed-in account opens the sign-in page immediately with a clear message instead of waiting for the core to time out.

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="screenshots/windows-dark.png" width="250" alt="Aether VPN for Windows — dark theme" /><br/>
      <sub><b>Windows</b> — dark theme</sub>
    </td>
    <td align="center" width="50%">
      <img src="screenshots/windows-light.png" width="250" alt="Aether VPN for Windows — light theme" /><br/>
      <sub><b>Windows</b> — light theme</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="screenshots/android-home.png" width="250" alt="Aether VPN for Android — home" /><br/>
      <sub><b>Android</b> — home</sub>
    </td>
    <td align="center" width="50%">
      <img src="screenshots/android-connected.png" width="250" alt="Aether VPN for Android — connected" /><br/>
      <sub><b>Android</b> — connected</sub>
    </td>
  </tr>
</table>

---

## Download

| Platform | File | Notes |
| :--- | :--- | :--- |
| **Windows 10/11 (x64)** | [`aether-vpn-2.0.3-windows-x64.zip`](https://github.com/cptmehdi/aethertunnel/releases/download/v2.0.3/aether-vpn-2.0.3-windows-x64.zip) | Portable app — extract and run `aether-vpn.exe` |
| **Android — 64-bit** | [`aether-vpn-2.0.3-arm64-v8a.apk`](https://github.com/cptmehdi/aethertunnel/releases/download/v2.0.3/aether-vpn-2.0.3-arm64-v8a.apk) | For almost all modern phones (64-bit ARM / `arm64-v8a`) |
| **Android — 32-bit** | [`aether-vpn-2.0.3-armeabi-v7a.apk`](https://github.com/cptmehdi/aethertunnel/releases/download/v2.0.3/aether-vpn-2.0.3-armeabi-v7a.apk) | For older 32-bit devices (`armeabi-v7a`) |

The files are attached on the [**Releases**](https://github.com/cptmehdi/aethertunnel/releases) page together with [`SHA256SUMS.txt`](https://github.com/cptmehdi/aethertunnel/releases/download/v2.0.3/SHA256SUMS.txt).

> **Which Android APK do I need?**
> Use **`arm64-v8a`** on any modern 64-bit phone (recommended). Use **`armeabi-v7a`** only on older 32-bit devices. Both require **Android 10 (API 29) or newer**.

---

## Features

- **Two VPN engines** — **Aether** (Cloudflare WARP, no account) and **Firefox** (Mozilla's Fastly servers, Firefox Account).
- **One-tap connect** — tap the power button and you are online. The UI shows the live state, uptime, and real-time download / upload speeds.
- **Multiple tunnel protocols** — **WireGuard**, **MASQUE**, **Gool** (WireGuard inside MASQUE) and **MIM**.
- **Smart endpoint scanning** — five scan profiles: **Turbo**, **Balanced**, **Thorough**, **Verified** and **Ironclad**.
- **IPv4 / IPv6 / Dual-stack** support.
- **Obfuscation profiles** — Auto, Off, Light, Balanced, Firewall, GFW and Aggressive, powered by Aether Noize.
- **Firefox transport and routing** — HTTP/1.1, HTTP/2 and HTTP/3 upstreams; upstream IP preference; optional direct bypass for selected regions.
- **Quick reconnect** — instantly reuses the last working gateway or scans for a fresh one.
- **Beautiful native UI** — system, dark and light appearance modes in a compact 390 × 568 design.
- **Windows extras** — system tray icon, automatic UAC elevation, TUN via `sing-box` + `wintun`, persistent settings.
- **Android extras** — real `VpnService` tunnel, foreground notification with connect/disconnect control, smooth opening animation, dedicated `arm64-v8a` and `armeabi-v7a` builds.
- **Clean by design** — no ads, no analytics; no VPN identity is bundled in the release packages.

### Tunnel options

| Option | Values |
| :--- | :--- |
| Engine | `Aether`, `Firefox` |
| Protocol (Aether) | `WireGuard`, `MASQUE`, `Gool`, `MIM` |
| Scan mode (Aether) | `Turbo`, `Balanced`, `Thorough`, `Verified`, `Ironclad` |
| IP version (Aether) | `IPv4`, `IPv6`, `Dual` |
| Obfuscation (Aether) | `Auto`, `Off`, `Light`, `Balanced`, `Firewall`, `GFW`, `Aggressive` |
| Firefox location | Any country offered by the Firefox core |
| Firefox transport | `HTTP/1.1`, `HTTP/2`, `HTTP/3` |
| Firefox IP | `Auto`, `Dual`, `IPv6 first`, `IPv4`, `IPv6` |
| Firefox bypass | `Off`, `Iran`, `China`, `Russia`, `Afghanistan`, `Turkey`, `Indonesia`, `Brazil` |
| Quick reconnect | On / Off |
| Appearance | `System`, `Dark`, `Light` |

---

## Installation

### Windows

1. Download [`aether-vpn-2.0.3-windows-x64.zip`](https://github.com/cptmehdi/aethertunnel/releases/download/v2.0.3/aether-vpn-2.0.3-windows-x64.zip) and extract it anywhere.
2. Run **`aether-vpn.exe`**. Windows will ask for administrator permission (UAC) — this is required to create the TUN interface.
3. Pick **Aether** or **Firefox** and press the power button. Aether mode registers a WARP identity on first use; Firefox mode asks you to sign in with a Firefox Account.

The zip contains `aether-vpn.exe` and the runtime `assets/` (`aether.exe`, `sing-box.exe`, `wintun.dll`, `aether-lastconn.toml`, and `firefox/arman-vpn-core.exe` + `firefox/aether.exe`). Keep the `assets` folder next to the executable.

### Android

1. Copy the APK that matches your phone to the device:
   - `aether-vpn-2.0.3-arm64-v8a.apk` for 64-bit phones,
   - `aether-vpn-2.0.3-armeabi-v7a.apk` for 32-bit phones.
2. Allow installation from unknown sources and open the APK.
3. Launch **Aether VPN**, pick a mode, tap the power button and accept the Android VPN permission dialog. Aether mode may take a few extra seconds on the first connect while the core registers a device identity. Firefox mode needs a **Firefox Account**: tap **Firefox account → Sign in**, complete the form (including Mozilla's CAPTCHA if it asks), then connect.

APKs are self-signed (debug certificate), so Android will warn about installing an app from an unknown source — this is normal for sideloaded builds.

> **Why Firefox mode may not connect:** Firefox mode cannot connect without an enabled, signed-in Firefox Account; the app now detects this and opens the sign-in page right away. If Mozilla's Fastly bot check shows a CAPTCHA, type the characters from the image and press Continue. If a connection still fails, the app shows the core's reason (for example a blocked network or an expired account that needs **Sign in again**).

### Privacy

- Only the VPN core's **loopback** API (`127.0.0.1` / `localhost`) may use cleartext HTTP; all other traffic is HTTPS-only via `network_security_config.xml`.
- Android cloud backup is disabled (`allowBackup="false"`), the sign-in page sets `FLAG_SECURE` so credentials never appear in screenshots or the recent-apps thumbnail, and the release APK is not debuggable.
- Both IPv4 and IPv6 are routed into the VPN, the system DNS servers are the in-tunnel resolvers (Cloudflare / Google for Aether, the core's synthetic DNS for Firefox), and Firefox mode follows the phone's non-VPN underlying network so traffic does not fall back outside the tunnel when the network changes.
- No pre-registered VPN identity or browsing data is bundled in the source or release files; Aether creates a fresh WARP identity on first connect and Firefox credentials stay in the app's private data folder.

> **Privacy note:** No pre-registered VPN identity is bundled. The Aether core provisions a fresh Cloudflare WARP identity on first connect and keeps it in the app's private data folder (`%APPDATA%\AetherVPN` on Windows, the app's private files directory on Android). Firefox account data lives in the `firefox` subfolder of the same data directory.

---

## Upgrading

**Windows** — extract the v2.0.3 zip over your existing folder (replace `aether-vpn.exe` and `assets/`) or into a new folder. Your settings, Aether identity and Firefox data stay in `%APPDATA%\AetherVPN` and are reused automatically. Any system proxy value left behind by older versions is restored at startup.

**Android from v2.0.0–v2.0.2** — install `aether-vpn-2.0.3-*.apk` directly over the previous version. The package name (`com.aethertunnel.vpn`), debug signing key and settings JSON are unchanged, and the version code is bumped to `7` (higher = newer), so Android accepts the in-place update and keeps your data and Firefox account.

For users still on the original published **v1.0.0** APK, that build was signed with a different debug key, so Android rejects an in-place update with a signature mismatch: uninstall v1.0.0 once, then install v2.0.3.

APK releases are signed with `android/keystore/aether-debug.keystore`. Keep that keystore in the repository so future versions (v2.x and later) can upgrade in place.

---

## How it works

```text
Windows
┌────────────────────────────┐      ┌──────────────────────────┐      ┌────────────────────┐
│  Aether VPN UI (Rust/egui) │ ───► │  Aether core             │ ───► │  Cloudflare WARP   │
│  tray · UAC · live stats   │      │  SOCKS5 127.0.0.1:1819   │      │  MASQUE/WireGuard  │
└─────────────┬──────────────┘      └──────────────────────────┘      └────────────────────┘
              │                     ┌──────────────────────────┐      ┌────────────────────┐
              ├───────────────────► │  Firefox core (Arman)    │ ───► │  Mozilla / Fastly  │
              │                     │  SOCKS5 127.0.0.1:10819  │      │  HTTP/1.1·2·3      │
              ▼                     └──────────────────────────┘      └────────────────────┘
┌────────────────────────────┐
│  sing-box TUN + wintun.dll │  Routes system traffic to the local SOCKS5 hop
└────────────────────────────┘

Android
┌────────────────────────────┐      ┌──────────────────────────────┐
│  egui UI (Rust, NativeActivity + OpenGL)  ⇄  AetherVpnService     │
└────────────────────────────┘      │  VpnService TUN              │
                                    │  hev-socks5-tunnel (tun→socks)│ ──► Aether core (SOCKS5) ──► WARP
                                    │  foreground notification      │ ──► Firefox core, in-process via libgojni.so
                                    └──────────────────────────────┘
```

- **Aether mode** discovers a reachable WARP gateway, builds an encrypted tunnel and exposes it as a local SOCKS5 proxy.
- **Firefox mode** runs the Arman VPN core (in a bundled process on Windows, in-process on Android) and talks to its loopback dashboard API; the core signs in with a Firefox Account and serves a local SOCKS5 proxy with UDP ASSOCIATE.
- **Windows** uses `sing-box` with `wintun.dll` to turn the active SOCKS5 proxy into a system TUN interface, managed from a native Rust/egui window with a system tray icon.
- **Android** uses the native `VpnService` API plus `hev-socks5-tunnel` to carry the TUN traffic into the active core, with a foreground service notification and a fully native Rust/egui UI rendered through `NativeActivity` and OpenGL.

---

## Project structure

```text
aethertunnel/
├── Cargo.toml              # Windows app (Rust + eframe/egui), version 2.0.3
├── src/                    # Windows UI, tunnel session, Firefox bridge, settings, tray, system helpers
├── assets/                 # Icons, wintun.dll and seed peer list; large runtime binaries are fetched
├── vendor.zip              # Patched crates for the Windows build (extracted to vendor/ by build.ps1)
├── build.ps1               # Builds the Windows zip + separate Android APKs into release/
├── tools/                  # fetch_assets.ps1, Android build/setup scripts, icon helpers
├── android/                # Android app source (Rust UI + VpnService + Gradle project)
│   ├── Cargo.toml          # Native Rust UI for Android (egui + glow + winit)
│   ├── src/                # Android Rust UI, JNI bridge, Firefox bridge
│   ├── vendor.zip          # Patched egui_glow / eframe / winit for Android (extracted by build.ps1)
│   ├── keystore/           # Shared debug signing key (keeps APK updates compatible)
│   └── app/                # AndroidManifest, Java services, resources, libs (prebuilt libraries are fetched)
├── screenshots/            # App screenshots used in this README
├── release/                # Local build output (ignored by git; attach to GitHub Releases)
└── README.md
```

### Repository size & GitHub limits

The source tree is kept lightweight so the repository can be uploaded through the GitHub website (at most **100 files per upload** and **25 MiB per file**) as well as with git: the tracked source is fewer than 100 files and under 3 MB in total, and every file is well below 25 MiB.

- The large Windows runtime binaries (`assets/aether.exe`, `assets/sing-box.exe`, `assets/firefox/*`) and the prebuilt Android libraries (`android/app/libs/core.aar`, `android/app/src/main/jniLibs/*/*.so`) are **not committed**. They stay in the release assets.
- `tools/fetch_assets.ps1` restores those binaries from `release/aether-vpn-2.0.3-windows-x64.zip` and `release/aether-vpn-2.0.3-android-prebuilt.zip`, or downloads them from the GitHub release, when you want to build locally.
- The patched crates are committed as `vendor.zip` and `android/vendor.zip` so the tree stays under the website's 100-file upload limit; `build.ps1` and `tools/android_build.sh` extract them automatically on first build.
- `android/app/libs/core.aar` ships only the two phone ABIs (`arm64-v8a`, `armeabi-v7a`), not the emulator x86 libraries.

---

## Building from source

### Requirements

- **Rust** (stable) with targets `aarch64-linux-android` and `armv7-linux-androideabi` for Android:
  ```sh
  rustup target add aarch64-linux-android armv7-linux-androideabi
  ```
- **Windows build:** Windows 10/11 with Rust (`cargo build --release`), Python (used by `tools/set_exe_icon.py`).
- **Android build:** Android SDK (platform 34, build-tools 34.0.0), NDK, JDK 17, Gradle 8.7, and linker wrappers `cc-armv7.cmd` / `cc-aarch64.cmd` (see `tools/android_setup.sh` and `tools/android_build.sh`). The build script looks for JDK 17, Gradle 8.7 and the wrappers under `%LOCALAPPDATA%\Android\`; adjust the paths at the top of `build.ps1` / `tools/android_build.sh` if yours live elsewhere. Gradle uses `android/local.properties` (`sdk.dir=...`) when present.

### Build everything

```powershell
.\tools\fetch_assets.ps1   # restore Windows + Android prebuilt binaries from the release assets
.\build.ps1                # Windows zip + both Android APKs
.\build.ps1 -SkipWindows   # Android APKs only
.\build.ps1 -SkipAndroid   # Windows zip only
```

Outputs go to `release/`:

```text
release/aether-vpn-2.0.3-windows-x64.zip
release/aether-vpn-2.0.3-arm64-v8a.apk
release/aether-vpn-2.0.3-armeabi-v7a.apk
release/SHA256SUMS.txt
```

The versions come from `Cargo.toml` (Windows and Android `APP_VERSION`) and `android/app/build.gradle.kts` (Android `versionName` / `versionCode`). The Android build compiles `libaether_android.so` for `arm64-v8a` and `armeabi-v7a`, copies it into `android/app/src/main/jniLibs/`, and Gradle packages **separate APKs per ABI**. `tools/android_build.sh` does the same from Git Bash.

### Publishing a release

1. Push the source (fewer than 100 tracked files, each well under GitHub's 25 MiB browser-upload limit; `release/` is ignored).
2. Create a tag/release `v2.0.3`.
3. Attach the four files from `release/` (the Windows zip, both APKs and `aether-vpn-2.0.3-android-prebuilt.zip`) plus `SHA256SUMS.txt` as release assets.

### Notes on prebuilt components

The release ships a few prebuilt third-party binaries needed to run and build the client. The Android prebuilt libraries are bundled in `aether-vpn-2.0.3-android-prebuilt.zip` and restored by `tools/fetch_assets.ps1`; the Windows runtime files are restored from the release zip:

- `assets/aether.exe`, `android/app/src/main/jniLibs/*/libaether.so` — [Aether](https://github.com/CluvexStudio/Aether) core (Windows v2.4.0; Android official v2.5.0 builds: `armv7` and `arm64`).
- `assets/sing-box.exe` — [sing-box](https://github.com/SagerNet/sing-box) TUN front end for Windows.
- `assets/wintun.dll` — [Wintun](https://www.wintun.net/) virtual network adapter driver.
- `assets/firefox/arman-vpn-core.exe`, `assets/firefox/aether.exe`, `android/app/libs/core.aar` (`libgojni.so` for `arm64-v8a` and `armeabi-v7a`) — Firefox-mode engine from [Arman VPN](https://github.com/armanlife/arman-vpn-client).
- `android/app/libs/hev-htproxy.jar`, `android/app/src/main/jniLibs/*/libhev-socks5-tunnel.so` — [hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel) 2.21.0 and its Android proxy helper.
- `assets/aether-lastconn.toml` — seed list of known-good peer candidates (not a credential).

---

## Credits

- **[CluvexStudio / Aether](https://github.com/CluvexStudio/Aether)** — the Aether core that powers the WARP tunnel.
- **[Arman VPN](https://github.com/armanlife/arman-vpn-client)** — the Firefox Account core used in Firefox mode (unofficial project, not affiliated with Mozilla).
- **[SagerNet / sing-box](https://github.com/SagerNet/sing-box)** — TUN engine on Windows.
- **[heiher / hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel)** — TUN ↔ SOCKS5 bridge on Android.
- **[Wintun](https://www.wintun.net/)** — Windows TUN driver.
- **[egui / eframe / winit / glow](https://github.com/emilk/egui)** — native Rust UI toolkit.

Made with Rust and a lot of care for small, fast, native interfaces.

---

## Disclaimer

Aether VPN is a personal client for the Aether core, Cloudflare WARP and Firefox VPN mode. It is provided **as is**, without warranty of any kind. Use it only in compliance with the laws and network policies that apply to you. Cloudflare WARP, Aether, Arman VPN, Mozilla, sing-box, hev-socks5-tunnel and Wintun are separate projects with their own licenses and terms of service.
