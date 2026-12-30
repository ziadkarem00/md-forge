<p align="center">
  <img src="assets/logo.svg" alt="MD Forge Logo" width="80" height="80" />
</p>

<h1 align="center">MD Forge</h1>

<p align="center">
  <strong>Turn supported documents into readable Markdown, ready for your notes or AI tools.</strong>
</p>

<p align="center">
  <a href="https://github.com/ziadkarem00/md-forge/releases/tag/v1.1.0">
    <img src="https://img.shields.io/badge/Download-Windows%20x64%20(v1.1.0)-003366?style=for-the-badge&logo=windows&logoColor=white" alt="Download Windows x64 v1.1.0" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-1b5e3a?style=for-the-badge" alt="MIT License" />
  </a>
  <img src="https://img.shields.io/badge/100%25-Local%20%26%20Offline-1d1d1f?style=for-the-badge" alt="100% Local and Offline" />
  <img src="https://img.shields.io/badge/Core-Rust%20%2B%20Tauri%202-1d1d1f?style=for-the-badge" alt="Rust and Tauri 2" />
</p>

<p align="center">
  <a href="https://github.com/ziadkarem00/md-forge/releases/tag/v1.1.0"><strong>Download v1.1.0 →</strong></a>
  &nbsp;·&nbsp;
  <a href="#quick-start">Quick Start</a>
  &nbsp;·&nbsp;
  <a href="#supported-formats">Supported Formats</a>
  &nbsp;·&nbsp;
  <a href="#build-from-source">Build from Source</a>
  &nbsp;·&nbsp;
  <a href="#known-limitations">Limitations</a>
</p>

---

<p align="center">
  <img src="docs/screenshots/md-forge-converter.png" alt="MD Forge v1.1.0 Batch Converter showing conversion profiles, tokenizer selector, visual preservation modes, and opt-in Local OCR controls" width="960" />
</p>

## Download for Windows (x64)

Download the verified **v1.1.0** release from [**GitHub Releases**](https://github.com/ziadkarem00/md-forge/releases/tag/v1.1.0):

| Artifact | Size | Notes |
| --- | --- | --- |
| **`MD-Forge_1.1.0_x64-setup.exe`** *(recommended)* | 32.67 MiB | Windows x64 NSIS installer (current user, no admin rights required). Includes bundled **Tesseract OCR `5.5.6`** (`eng` + `ara`) and **PDFium** runtime files. |
| **`md-forge.exe`** | 32.55 MiB | Standalone Windows x64 executable. Runs native conversions immediately; **local OCR and PDF page rendering require the `resources/` folder** installed by the setup executable. |
| **`SHA256SUMS.txt`** | — | SHA-256 checksums computed from the final release binaries. |

**Requirements:** Windows 10/11 (x64) with **Microsoft Edge WebView2 Runtime** (pre-installed on Windows 11 and modern Windows 10). No Python, Rust, or Node.js runtime is required on end-user machines.

> **Unsigned build notice:** `v1.1.0` binaries are not code-signed, so Windows SmartScreen may display an "Unknown publisher" warning on first launch. Verify checksums against `SHA256SUMS.txt` before running:
>
> ```powershell
> Get-FileHash .\MD-Forge_1.1.0_x64-setup.exe -Algorithm SHA256
> Get-FileHash .\md-forge.exe -Algorithm SHA256
> ```

---

## Quick Start

1. **Install & launch** `MD-Forge_1.1.0_x64-setup.exe` (or open MD Forge from the Start Menu).
2. **Import documents** by dragging files into the window, clicking **Add Files**, or selecting **Import Folder**. Choose a profile (**Faithful**, **Clean**, or **AI-Ready**), tokenizer, visual mode, and optional **Local OCR** (`eng`, `ara`, or `eng+ara`).
3. **Inspect & export** inside **Markdown Studio** (edit, search, check page warnings/assets) or bundle selected documents into chunked, token-budgeted folders/ZIPs in the **AI Context Packager**.

---

## Supported Formats

| Category | Input Extensions | Engine | Resulting Output | Limitations |
| --- | --- | --- | --- | --- |
| **PDF** | `.pdf` | `pdf-inspector` `1.27` + `lopdf` `0.45` + optional `pdfium` / Tesseract `5.5.6` | Structured Markdown with `<!-- page N -->` markers, optional extracted/rendered images | Scanned/image-only pages require enabling opt-in **Local OCR**; complex multi-column layouts are best-effort; encrypted PDFs are rejected. |
| **Word & Rich Text** | `.docx`, `.doc`, `.docm`, `.rtf`, `.odt` | `firecrawl/anydoc` `0.2.5` | Headings, paragraphs, lists, tables, optional embedded images | VBA macros in `.docm` are never executed. Complex Word drawing objects/smart-art may not transfer. |
| **Spreadsheets** | `.xlsx`, `.xls`, `.xlsm`, `.xlsb`, `.ods`, `.csv` | `firecrawl/anydoc` `0.2.5` | Markdown tables grouped by sheet | Formulas are not evaluated; macros in `.xlsm` are ignored. Very wide sheets produce wide Markdown tables. |
| **Presentations** | `.pptx`, `.ppt`, `.odp` | `firecrawl/anydoc` `0.2.5` | Slide-ordered Markdown text and optional embedded images | Visual slide layouts, animations, and vector charts are simplified to extracted text/images. |
| **E-Books** | `.epub` | `firecrawl/anydoc` `0.2.5` | Reading-order chapter Markdown | DRM-protected EPUBs are unsupported. |
| **Images (opt-in OCR)** | `.png`, `.jpg`, `.jpeg`, `.tif`, `.tiff` | `image` `0.25` + bundled Tesseract `5.5.6` | Heading + OCR text block (when OCR is enabled) + optional image asset | OCR is **off by default**. Handwritten text, skewed photos, or low-resolution scans reduce accuracy. |
| **Text & Markup** | `.html`, `.htm`, `.xhtml`, `.txt`, `.md`, `.markdown`, `.json`, `.xml` | `htmd` `0.8`, `chardetng` + `encoding_rs`, `serde_json`, `quick-xml` | Clean Markdown (`<script>`/`<style>` stripped from HTML) | Large inputs are bounded by memory; malformed XML/JSON returns explicit errors. |
| **Archives** | `.zip` | `zip` `9` (safe extraction) | Combined Markdown from supported entries | Enforces Zip Slip path-traversal protection and decompression limits; nested unsupported entries are skipped with warnings. |

> **OCR languages bundled:** English (`eng`) and Arabic (`ara`) from `tessdata_fast` (`Apache-2.0`). Additional `.traineddata` files can be placed in your user `tessdata` directory via **Settings → Open User tessdata Folder**. Only installed models appear in the UI.

---

## Representative Conversion Example

Synthetic CSV input (`sample.csv`, 82 bytes):

```csv
Quarter,Service,LatencyMs,Status
Q1,Parser,14,OK
Q2,OCR,3828,OK
Q3,Packager,41,OK
```

Markdown output produced by MD Forge (`clean` profile):

```markdown
| Quarter | Service | LatencyMs | Status |
| --- | --- | --- | --- |
| Q1 | Parser | 14 | OK |
| Q2 | OCR | 3828 | OK |
| Q3 | Packager | 41 | OK |
```

### Reproduce this conversion

[Download sample.csv](src-tauri/tests/fixtures/sample.csv) or run the [pipeline test](src-tauri/tests/readme_csv.rs) from the repo root after the build prerequisites below.

```powershell
$env:TAURI_CONFIG = '{"bundle":{"resources":[]}}'
cargo test --manifest-path src-tauri/Cargo.toml --test readme_csv -- --nocapture
```

In [Windows CI](https://github.com/ziadkarem00/md-forge/actions/workflows/ci.yml), expand **Verify and measure README conversion** for CPU, Rust version and raw timings. Each call checks the entire table after normalizing line endings and trimming outer whitespace. After one warm-up, the test reports the median and sample variance of 11 wall times for reading and converting the file in memory (Clean, text only, cl100k_base). This debug test excludes app startup, output writes and assertions. It measures a tiny warm input on a shared runner. It cannot predict desktop, OCR or large-file speed.

## Why Markdown for AI Workflows (and What It Does Not Guarantee)

- **Easier inspection:** Unlike binary `.docx`, `.xlsx`, or `.pdf` files, converted Markdown lets you read, search, diff, edit, and verify exactly what text you paste or upload to Claude, Gemini, ChatGPT, or a local model.
- **Structure-aware chunking:** The **AI Context Packager** splits on heading hierarchies, paragraphs, lists, and tables (repeating table headers when split and preserving fenced code blocks), writing `INDEX.md`, `manifest.json`, and optional `assets/` into a folder or ZIP archive.
- **What it does NOT guarantee:** MD Forge does **not** guarantee smaller files, fewer tokens, or lower API costs on every document. Token figures use offline `cl100k_base` / `o200k_base` BPE via `tiktoken-rs` (exact only for those OpenAI encodings) or an explicit `approximate` estimator for other model families. It does not perform generative summarization or rewrite meaning.

---

## Privacy, Security & Data Flow

```text
Local Files (PDF / Office / Images / ZIP)
        │  (never uploaded; originals never modified)
        ▼
┌─────────────────────────────────────────────────────┐
│              Rust Backend (src-tauri)               │
│  Format Detection → Engine Registry → Cleaning      │
│  Optional Tesseract OCR (local, no shell plugin)    │
│  Optional PDFium Render / lopdf Image Extraction    │
│  tiktoken-rs Metrics → Chunker → Context Packager   │
│  Local SQLite (history, settings, OCR cache)        │
└─────────────────────────────────────────────────────┘
        │  (least-privilege Tauri 2 IPC + strict CSP)
        ▼
React 19 + TypeScript UI  ──►  Local .md / assets/ / .zip exports
```

- **Zero accounts, zero cloud conversion, zero telemetry.**
- **Strict Tauri 2 security:** Least-privilege [`capabilities/default.json`](src-tauri/capabilities/default.json), strict CSP (`img-src 'self' data:`), no shell plugin, no unrestricted frontend filesystem plugin.
- **Safe handling:** Macros and embedded HTML scripts are never executed; ZIP extraction blocks path traversal (Zip Slip).

---

## Repository Structure

```text
.
├── assets/logo.svg                    # MD Forge mark
├── docs/screenshots/                  # Release screenshot (no private data)
├── scripts/fetch-local-ocr-assets.ps1 # Reproducible dev staging for Tesseract & PDFium
├── src/                               # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── components/                    # Sidebar, MarkdownPreview, StatusBadge, TokenStatsBar
│   ├── lib/                           # Tauri IPC wrappers, TypeScript types, formatters
│   └── views/                         # Dashboard, Converter, Studio, Packager, History, Settings
└── src-tauri/                         # Rust backend & Tauri 2 shell
    ├── capabilities/default.json      # Least-privilege permissions
    ├── src/engine/                    # pdf-inspector, anydoc, markup, image, ocr, pdf_visual, zip
    ├── src/                           # cleaner, chunker, db, detect, files, markdown, packager, pipeline, tokenizer
    └── tests/                         # Integration, Milestone 2 format/security, and Milestone 3 OCR/visual suites
```

---

## Build from Source

**Prerequisites (Windows x64):** Rust (stable, `x86_64-pc-windows-msvc`), MSVC Build Tools, Node.js 20+ LTS, and Microsoft Edge WebView2 Runtime.

```powershell
# 1. Install frontend dependencies
npm ci

# 2. Stage local Tesseract 5.5.6, eng/ara traineddata, and PDFium (required for OCR/PDF rendering)
powershell -ExecutionPolicy Bypass -File .\scripts\fetch-local-ocr-assets.ps1

# 3. Typecheck and build the frontend
npm run build

# 4. Run Rust tests (all 3 suites)
cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture

# 5. Build the Windows release executable and NSIS installer
npm run tauri build
```

> CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs `npm run build` and the non-OCR Rust suites (`integration_tests` and `qa_milestone2_tests`) on `windows-latest`, since the third-party Tesseract and PDFium binaries are staged via `scripts/fetch-local-ocr-assets.ps1` rather than checked into Git.

---

## Known Limitations

- Windows x64 binaries only in `v1.1.0` (unsigned — see [SECURITY.md](SECURITY.md)).
- `md-forge.exe` requires the adjacent `resources/` folder installed by `MD-Forge_1.1.0_x64-setup.exe` for local OCR and PDF page rendering.
- OCR is opt-in and runs via bundled Tesseract `5.5.6` with `eng` and `ara` `tessdata_fast` models; accuracy depends on scan resolution and image quality.
- Offline token counts are exact only for OpenAI `cl100k_base` / `o200k_base` encodings; other model families use an explicit approximation.
- Encrypted PDFs and DRM-protected EPUBs are not supported.
- Verified test results in `v1.1.0` were recorded on the Windows development host (not a separate clean VM); real-world skewed/handwritten photo benchmarks were not run.

---

## License & Project Links

- **License:** [MIT License](LICENSE) for first-party MD Forge source code. Bundled runtime binaries and dependencies retain their upstream licenses — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **Releases:** <https://github.com/ziadkarem00/md-forge/releases>
- **Changelog:** [CHANGELOG.md](CHANGELOG.md)
- **Contributing:** [CONTRIBUTING.md](CONTRIBUTING.md)
- **Security:** [SECURITY.md](SECURITY.md)
- **Report an issue:** <https://github.com/ziadkarem00/md-forge/issues>
