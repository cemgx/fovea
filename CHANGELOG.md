# Changelog

All notable changes to Fovea are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.2] - 2026-12-23

### Fixed

- **Windows NSIS Installer Icon**: Configured `bundle.windows.nsis.installerIcon` so the Windows setup executable displays the Fovea optical lens icon instead of the default NSIS icon.

## [0.1.1] - 2026-12-22

### Changed

- **Redesigned App Icon & Brand Mark**: Replaced the app icon across Windows (`.ico`), macOS (`.icns`), titlebar SVG, and favicon with a new Leica/Apple-inspired optical lens focal mark that adapts to all 5 color palettes.
- **Montserrat Brand Wordmark**: Bundled `@fontsource-variable/montserrat` offline and applied Montserrat to the Fovea brand title across the app.

## [0.1.0] - 2026-12-20

Initial open-source release of Fovea, an offline local AI video and photo upscaler for Windows 11 and macOS Apple Silicon.

### Added

- **Desktop Application Shell**: Tauri 2 + Rust backend with Svelte 5 + TypeScript frontend, custom frameless window chrome, drag-and-drop input, and clipboard support.
- **Cross-Platform AI Upscaling Engines**:
  - Windows: Video2X `6.4.0` (Real-ESRGAN / Real-CUGAN / RIFE) for video and `upscayl-bin` for still photos, with NVENC / QSV / AMF / software encoding.
  - macOS (Apple Silicon): `upscayl-bin` (Metal / MoltenVK) frame upscaling combined with FFmpeg and Apple VideoToolbox (`hevc_videotoolbox`) hardware encoding.
- **Segmented Video Pipeline & Crash Recovery**: Automatic segment chunking for long videos, BLAKE3 integrity verification, SQLite job history and checkpointing, and resume support after interruption.
- **Studio & Comparison Tools**: Preset-driven workflow (720p, 1080p, 1440p, 4K), 3-model frame comparison modal with synchronized zoom and pan, interactive before/after comparison slider, batch queue, and RIFE 2x frame interpolation option.
- **Hardware Telemetry & Quiet Mode**: Live GPU/CPU usage and temperature monitoring, VRAM/disk space preflight checks, and optional quiet/thermal pause mode.
- **Model Manager**: Built-in BSD-3-Clause Real-ESRGAN models plus opt-in user-consent downloads for optional models (4x-UltraSharp, 4x-Remacri, GFPGAN v1.4).
- **Theming & Localization**: Light, Dark, and System modes across 5 color palettes (Modern, Spectrum, Cadmium, Neon Lime, Mono) and instant English/Turkish language switching.
- **Diagnostics & Packaging**: One-click "Copy System Report" diagnostics in Settings, reproducible engine fetch scripts (`scripts/fetch-engines.ps1` and `scripts/fetch-engines-macos.sh`), and GitHub Actions CI and release workflows.
