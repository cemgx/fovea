<img src="src-tauri/icons/128x128@2x.png" alt="Fovea" width="72" height="72" />

# Fovea

Fovea is an offline desktop application for upscaling videos and photos locally on Windows 11 and macOS (Apple Silicon). All processing runs on your own GPU and CPU without cloud uploads, accounts, or subscriptions.

**[Download for Windows 11 (.exe)](https://github.com/cemgx/fovea/releases/download/v0.1.0/Fovea_0.1.0_x64-setup.exe)** · **[Download for macOS Apple Silicon (.dmg)](https://github.com/cemgx/fovea/releases/download/v0.1.0/Fovea_0.1.0_aarch64.dmg)** · **[All Releases](https://github.com/cemgx/fovea/releases/latest)**

![Fovea Home (Dark Mode)](docs/screenshots/home-dark.png)

| Light Mode | Settings & Appearance |
| :---: | :---: |
| ![Fovea Home (Light Mode)](docs/screenshots/home-light.png) | ![Fovea Settings](docs/screenshots/settings-dark.png) |

---

## Installation and Running

### Option 1: Install the Ready-to-Use App (Recommended)

You do not need to download the source code zip. Use the installer for your operating system:

#### Windows 11 (x64)
1. Download the installer: **[Fovea_0.1.0_x64-setup.exe](https://github.com/cemgx/fovea/releases/download/v0.1.0/Fovea_0.1.0_x64-setup.exe)** (or `.msi` from the [Releases page](https://github.com/cemgx/fovea/releases/latest)).
2. Double-click the downloaded `.exe` file to install Fovea.
   - Because this is an unsigned open-source build, Windows SmartScreen may show a blue warning. Click **More info**, then **Run anyway**.
3. Install the local AI engines and FFmpeg (one-time setup, ~250 MB) by running these two commands in PowerShell:

```powershell
winget install Gyan.FFmpeg
irm https://raw.githubusercontent.com/cemgx/fovea/main/scripts/fetch-engines.ps1 -OutFile fetch-engines.ps1; .\fetch-engines.ps1 -AddToUserPath
```

4. Open **Fovea** from the Start menu, drop a video or photo, choose your target resolution (720p, 1080p, 1440p, or 4K), and click **Upscale**.

#### macOS (Apple Silicon, macOS 13+)
1. Download the disk image: **[Fovea_0.1.0_aarch64.dmg](https://github.com/cemgx/fovea/releases/download/v0.1.0/Fovea_0.1.0_aarch64.dmg)**.
2. Open the `.dmg` file and drag **Fovea.app** into your **Applications** folder.
   - On first launch, macOS Gatekeeper may block unsigned apps. Right-click **Fovea.app**, choose **Open**, and confirm (or allow it in **System Settings -> Privacy & Security**).
3. Install FFmpeg and the local AI engine (one-time setup) in Terminal:

```bash
brew install ffmpeg
curl -fsSL https://raw.githubusercontent.com/cemgx/fovea/main/scripts/fetch-engines-macos.sh -o fetch-engines-macos.sh && chmod +x fetch-engines-macos.sh && ./fetch-engines-macos.sh
```

4. Open **Fovea** from Applications.

### Option 2: Build and Run from Source

#### Prerequisites

- [Node.js](https://nodejs.org/) 20+ and [pnpm](https://pnpm.io/) 9+
- [Rust](https://www.rust-lang.org/tools/install) (stable toolchain)
- **Windows 11:** Visual Studio Build Tools (Desktop development with C++), WebView2 Runtime, and up-to-date Vulkan GPU drivers
- **macOS (Apple Silicon):** Xcode Command Line Tools (`xcode-select --install`) and Homebrew (`brew install ffmpeg`)

#### Steps

1. Clone the repository and install frontend dependencies:

```bash
git clone https://github.com/cemgx/fovea.git
cd fovea
pnpm install
```

2. Download and SHA-256 verify the local AI engines and BSD-3-Clause Real-ESRGAN models:

**Windows (PowerShell):**

```powershell
.\scripts\fetch-engines.ps1
```

**macOS (Apple Silicon):**

```bash
chmod +x ./scripts/fetch-engines-macos.sh
./scripts/fetch-engines-macos.sh
brew install ffmpeg
```

3. Start Fovea in development mode:

```bash
pnpm tauri dev
```

4. Build a production installer when ready:

```bash
pnpm tauri build
```

---

## Architecture and How It Works

Fovea is built with **Tauri 2**, a **Rust** backend, and a **Svelte 5** + **TypeScript** frontend. The desktop shell stays lightweight while delegating all media analysis, scheduling, and process supervision to native Rust code.

- **Local AI Upscaling Engines:** On Windows, Fovea runs **Video2X 6.4.0** (Real-ESRGAN, Real-CUGAN, and optional RIFE 2x frame interpolation) for video and **upscayl-bin** (ncnn Vulkan) for photos, with **FFmpeg** for probing, encoding (NVENC, QSV, AMF, or software), and stream remuxing. On macOS Apple Silicon, Fovea combines **upscayl-bin** (Metal via MoltenVK) with **FFmpeg** and Apple VideoToolbox (`hevc_videotoolbox`) hardware encoding.
- **Segmented Processing and Crash Recovery:** Long videos are split into bounded segments rather than processed as a single fragile run. Each completed segment is hashed with **BLAKE3** and recorded in a local **SQLite** database (`rusqlite`). If a job is paused, interrupted, or crashes, Fovea detects the checkpoint on next launch and resumes from the last verified segment.
- **Hardware Telemetry and Thermal Safety:** A live GPU and CPU monitor reports usage, memory, and temperature during upscaling. Optional Quiet / Thermal Mode lowers worker priority and pauses between segments when GPU temperature crosses your configured threshold.
- **Interface, Themes, and Localization:** Fovea includes Light, Dark, and System modes across 5 color palettes (Modern, Spectrum, Cadmium, Neon Lime, and Mono), along with instant English and Turkish (`EN` / `TR`) language switching.
- **Model Licensing:** Default Real-ESRGAN models (BSD-3-Clause) are fetched via the setup scripts. Optional community models (4x-UltraSharp and 4x-Remacri under CC BY-NC-SA 4.0, and GFPGAN v1.4 under Apache-2.0) are not bundled in this repository and are downloaded only after explicit user consent inside Settings.

## License and Contributing

Fovea is free software licensed under the [GNU AGPL-3.0](LICENSE). Third-party attributions are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). See [CONTRIBUTING.md](CONTRIBUTING.md) for development guidelines and [SECURITY.md](SECURITY.md) for reporting vulnerabilities.
