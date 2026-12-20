# Contributing to Fovea

Thank you for your interest in contributing to Fovea. This guide covers local setup, coding standards, and verification steps for Windows and macOS contributors.

## Prerequisites

- **Node.js** 20+ and **pnpm** 9+
- **Rust** stable toolchain (`rustup`, `cargo`)
- **Windows 11**: Visual Studio Build Tools (C++ workload), WebView2 Runtime, and Vulkan-capable GPU drivers.
- **macOS (Apple Silicon, macOS 13+)**: Xcode Command Line Tools (`xcode-select --install`) and Homebrew (`brew install ffmpeg`).

## Development Setup

1. Clone the repository and install JavaScript dependencies:

```bash
pnpm install
```

2. Fetch the pinned AI engines and BSD-3-Clause models:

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

3. Start the desktop application in development mode:

```bash
pnpm tauri dev
```

## Verification Checks

Before opening a pull request, run all local checks and confirm they pass with zero warnings or errors:

```bash
# TypeScript and Svelte type check
pnpm check

# Frontend unit tests (includes i18n parity checks)
pnpm test

# Production frontend bundle check
pnpm build
```

For the Rust backend:

```bash
cd src-tauri
cargo test --lib
cargo check --features custom-protocol
```

On macOS Apple Silicon, also verify the Apple Silicon target:

```bash
cd src-tauri
cargo check --target aarch64-apple-darwin --features custom-protocol
```

## Coding Rules

### Internationalization (i18n) Key Parity

Fovea supports English (`src/lib/i18n/en.json`) and Turkish (`src/lib/i18n/tr.json`) with instant runtime switching.

- Never hardcode user-facing strings in `.svelte` components; always use `t('key')`.
- Every key added, renamed, or removed in `en.json` **must** be updated identically in `tr.json`, including identical `{placeholder}` variable names.
- `pnpm test` (`src/lib/i18n/i18n.test.ts`) automatically enforces 100% key and placeholder parity and will fail CI if the two files diverge.

### License & Model Hygiene

- Do not commit binary engines, `.exe`/`.dll`/`.dylib` files, or model weights (`.bin`, `.param`, `.pth`, `.onnx`) to the repository.
- Non-commercial models (such as CC BY-NC-SA 4.0 weights) must never be bundled in the repository or installers; they may only be registered as opt-in user downloads.

### Pull Requests

- Keep pull requests focused on a single feature or bug fix.
- Include clear reproduction steps for bug fixes and note which operating systems you tested on.
- All contributions are licensed under the project's GNU AGPL-3.0 license.
