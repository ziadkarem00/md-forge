# Contributing to MD Forge

Contributions, bug reports, and format-compatibility fixtures are welcome.

## Design Principles

- **100% local-first:** No cloud conversion, no paid API dependencies, no telemetry, no Python or Node.js runtime requirements for end users.
- **Honest claims:** Never advertise a format, OCR language, or token count accuracy that is not backed by real code and tests.
- **Security by default:** Maintain Tauri least-privilege capabilities, strict CSP, Zip Slip protection, and never execute document macros or embedded scripts.

## Prerequisites (Windows)

- **Rust** (stable, `x86_64-pc-windows-msvc`) with MSVC Build Tools
- **Node.js** (20+ LTS) and `npm` (frontend build time only)
- **Microsoft Edge WebView2 Runtime** (included on Windows 11 and modern Windows 10)
- **NSIS** (auto-managed by Tauri CLI during `npm run tauri build`)

## Local Setup & Testing

```powershell
# 1. Install frontend dependencies
npm ci

# 2. (Optional, required for OCR/PDFium tests & release builds)
#    Stage local Tesseract 5.5.6, eng/ara traineddata, and PDFium
powershell -ExecutionPolicy Bypass -File .\scripts\fetch-local-ocr-assets.ps1

# 3. Optional: keep Rust build artifacts on another drive
$env:CARGO_TARGET_DIR = 'E:\ForgeBuildCache\md-forge'

# 4. Typecheck & build frontend
npm run build

# 5. Run Rust tests
cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture

# 6. Build desktop app & NSIS installer
npm run tauri build
```

## Submitting Changes

1. Open an issue describing the bug, feature, or document format compatibility gap (use **synthetic** sample files only — never attach private documents).
2. Keep pull requests focused and include regression tests for conversion, chunking, OCR, or security fixes.
3. Run `npm run build` and `cargo test --manifest-path src-tauri/Cargo.toml` before opening a PR.
4. Do not commit binaries (`.exe`, `.dll`, `.traineddata`, `.zip`), local databases, or private documents.
