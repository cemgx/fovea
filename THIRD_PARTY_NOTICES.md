# Third-Party Notices

Fovea is licensed under the GNU Affero General Public License v3.0 (AGPL-3.0). It relies on the following open-source projects, engines, fonts, and AI models.

## Bundled & Core Dependencies

| Component | Version | License | Source |
| :--- | :--- | :--- | :--- |
| **Video2X** | `6.4.0` | AGPL-3.0 | https://github.com/k4yt3x/video2x |
| **upscayl-ncnn (`upscayl-bin`)** | `20251207-174704` | AGPL-3.0 / MIT | https://github.com/upscayl/upscayl-ncnn |
| **Real-ESRGAN ncnn models** | `v0.2.5.0` | BSD-3-Clause | https://github.com/xinntao/Real-ESRGAN |
| **FFmpeg / FFprobe** | System / Bundled | LGPL-2.1+ / GPL-2.0+ | https://ffmpeg.org/ |
| **Inter Variable Font** (`@fontsource-variable/inter`) | Latest | OFL-1.1 | https://rsms.me/inter/ |
| **Montserrat Variable Font** (`@fontsource-variable/montserrat`) | Latest | OFL-1.1 | https://github.com/JulietaUla/Montserrat |
| **Tauri** | `2.x` | Apache-2.0 / MIT | https://tauri.app/ |
| **Svelte** | `5.x` | MIT | https://svelte.dev/ |
| **Lucide Icons** (`lucide-svelte`) | Latest | ISC | https://lucide.dev/ |
| **rusqlite / SQLite** | `0.32` (bundled SQLite) | MIT / Public Domain | https://github.com/rusqlite/rusqlite |
| **BLAKE3** (`blake3`) | `1.x` | CC0-1.0 / Apache-2.0 | https://github.com/BLAKE3-team/BLAKE3 |

### Default Real-ESRGAN Models (BSD-3-Clause)

The helper scripts (`scripts/fetch-engines.ps1` and `scripts/fetch-engines-macos.sh`) fetch only the following BSD-3-Clause model files from Real-ESRGAN `v0.2.5.0`:

- `realesrgan-x4plus` (`.bin` / `.param`)
- `realesrgan-x4plus-anime` (`.bin` / `.param`)
- `realesr-animevideov3-x2`, `x3`, `x4` (`.bin` / `.param`)

## Optional User-Downloaded Models (Not Bundled)

The following optional community and restoration models are **NOT bundled in this repository** and are **NOT distributed in Fovea releases**. They are downloaded directly by the user from their upstream sources inside the application only after explicit user consent and license acknowledgment:

| Model | License | Commercial Use | Distribution Policy |
| :--- | :--- | :--- | :--- |
| **4x-UltraSharp** | CC BY-NC-SA 4.0 | Non-commercial only | Not bundled; user-initiated download only |
| **4x-Remacri** | CC BY-NC-SA 4.0 | Non-commercial only | Not bundled; user-initiated download only |
| **GFPGAN v1.4** | Apache-2.0 | Permitted under Apache-2.0 | Not bundled; user-initiated download only |

## FFmpeg Notice

FFmpeg is a trademark of Fabrice Bellard. Depending on the platform and FFmpeg build installed (for example, Video2X's bundled FFmpeg on Windows or Homebrew's `ffmpeg` on macOS), FFmpeg may be compiled under LGPL-2.1+ or GPL-2.0+. Fovea invokes `ffmpeg` and `ffprobe` as external child processes.

## Engine Binaries & Repository Policy

Prebuilt binary engines (`video2x`, `upscayl-bin`, `ffmpeg`) and AI model weights (`.bin`, `.param`, `.pth`, `.onnx`, `.safetensors`) are excluded from this Git repository via `.gitignore`. Developers fetch verified binaries locally using `scripts/fetch-engines.ps1` (Windows) or `scripts/fetch-engines-macos.sh` (macOS).
