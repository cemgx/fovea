# Security Policy

## Supported Versions

Security fixes are applied to the latest release of Fovea.

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes |

## Reporting a Vulnerability

If you discover a security vulnerability in Fovea (such as command injection in FFmpeg/engine arguments, path traversal in file handling, archive extraction flaws, or unsafe Tauri IPC permissions), please report it responsibly:

1. **Do not** open a public GitHub issue for undisclosed security vulnerabilities.
2. Use GitHub's **Private Vulnerability Reporting** feature on the repository's **Security** tab ("Report a vulnerability").
3. Include as much detail as possible:
   - Fovea version and operating system (Windows 11 / macOS version)
   - Steps to reproduce or a minimal proof of concept
   - Potential impact and any suggested remediation

You can expect an acknowledgment within 72 hours and regular updates as the issue is investigated and patched.

## Scope & Local Execution Model

Fovea runs entirely offline on your local machine and does not send media files or telemetry to external servers. Network connections occur only when you explicitly download optional AI models from upstream repositories or run the engine fetcher scripts, both of which verify downloaded archives against pinned SHA-256 digests.
