# Fovea

Fovea is an offline desktop application for upscaling videos and photos locally on Windows 11 and macOS (Apple Silicon). All processing runs on your own GPU and CPU without cloud uploads, accounts, or subscriptions.

![Fovea Home (Dark Mode)](docs/screenshots/home-dark.png)

| Light Mode | Settings & Appearance |
| :---: | :---: |
| ![Fovea Home (Light Mode)](docs/screenshots/home-light.png) | ![Fovea Settings](docs/screenshots/settings-dark.png) |

---

## Installation and Running

### Option 1: Prebuilt Releases (End Users)

1. Open the **Releases** page and download the installer for your platform:
   - **Windows 11 (x64):** `.exe` (NSIS) or `.msi` installer
   - **macOS (Apple Silicon, macOS 13+):** `.dmg` disk image
2. Run the installer (on macOS, drag **Fovea.app** into **Applications**).
3. Launch Fovea.

**Note on unsigned builds:** Release builds are currently not code-signed with paid developer certificates, so your operating system may show a warning on first launch:
- **Windows SmartScreen:** Click **More info**, then click **Run anyway**.
- **macOS Gatekeeper:** Right-click **Fovea.app**, choose **Open**, and confirm in the dialog (or allow it under **System Settings -> Privacy & Security**).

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
