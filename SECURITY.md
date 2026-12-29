# Security Policy

## Local-First Security Model

- All document conversion, OCR (bundled Tesseract 5.5.6), PDF rendering (bundled PDFium), tokenization, chunking, and SQLite storage happen locally on your machine.
- MD Forge makes **no network requests**, includes **no telemetry**, requires **no account**, and never uploads documents.
- Tauri 2 runs with a strict Content Security Policy (`img-src 'self' data:`) and least-privilege capabilities ([`src-tauri/capabilities/default.json`](src-tauri/capabilities/default.json)). No Tauri shell plugin or unrestricted frontend filesystem plugin is enabled.
- Document macros (`.docm`, `.xlsm`) and embedded scripts/HTML are never executed.
- ZIP archive extraction enforces path-traversal (Zip Slip) protection and decompression safety limits.

## Release Signing Status

Windows release binaries in `v1.1.0` are currently **unsigned**. Windows SmartScreen may display an "Unknown publisher" prompt when first launching the installer or portable executable. Always verify downloaded files against the `SHA256SUMS.txt` attached to the official GitHub Release:

```powershell
Get-FileHash .\MD-Forge_1.1.0_x64-setup.exe -Algorithm SHA256
Get-FileHash .\md-forge.exe -Algorithm SHA256
```

## Reporting a Vulnerability

If you discover a security vulnerability (for example: path traversal, Zip Slip bypass, archive bomb handling, unsafe HTML rendering, or IPC validation issue):

- Please **do not** open a public issue with exploit details.
- Report it privately via **GitHub Security Advisories** on this repository (`https://github.com/ziadkarem00/md-forge/security/advisories/new`).
- Include a minimal **synthetic** reproduction case (no confidential or personal documents).

I will acknowledge reports as quickly as possible and coordinate a fix before public disclosure.
