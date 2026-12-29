# Changelog

All notable changes to **MD Forge** are documented in this file.

## [1.1.0] — 2026-12-28

### Added
- **Local OCR (opt-in):** Bundled **Tesseract OCR `5.5.6.20261219`** (`Apache-2.0`) with `tessdata_fast` English (`eng`) and Arabic (`ara`) models for scanned PDFs, image-only PDF pages, standalone `PNG`/`JPG`/`TIFF` images, and embedded Office images. Zero cloud calls.
- **Smart PDF page classification & strategies:** Per-page classification (`text-based`, `image-based`, `mixed`, `low-text`, `ocr-required`) and selectable strategies (`Native only`, `OCR scanned pages only`, `OCR all pages`, `Manual page selection`) with native/OCR line deduplication.
- **Visual Preservation modes:** `Text Only`, `Text + Extracted Images`, and `Full Visual Preservation` (PDF page rendering via bundled **PDFium `chromium/8230`**), extracting assets into per-document managed folders with relative Markdown links.
- **SQLite OCR cache:** Caches OCR results locally by image hash, language, PSM, and quality profile to speed up repeated conversions.
- **Markdown Studio Inspector:** Report, Pages (with per-page OCR retry), and Assets preview tabs rendered securely via validated IPC data URLs (keeping strict CSP `img-src 'self' data:`).
- **Context Packager asset support:** Optional `assets/` bundling inside folder and ZIP exports with `../assets/...` link rewriting in chunks and clean text placeholders when assets are excluded.
- **OCR Settings & Diagnostics:** Displays live Tesseract/PDFium availability, strictly installed language models, cache controls, and user `tessdata` directory access.

### Fixed
- Invoked Tesseract with `-c tessedit_create_tsv=1 -c tessedit_create_txt=0` instead of relying on an external `tessdata/configs/tsv` file.
- Cached `Pdfium` bindings in a process-wide `OnceCell` to prevent `PdfiumLibraryBindingsAlreadyInitialized` errors on multi-page PDF rendering.
- Added an automatic `--psm 11` sparse-text fallback when `--psm 3` finds zero words (improves sparse single-line Arabic/English headers).

## [1.0.0] — 2026-12-27

### Added
- Initial Rust-first, local-first Windows desktop release built with **Tauri 2**, **React 19**, **TypeScript**, **Tailwind CSS v4**, and **SQLite**.
- Modular Rust conversion engine integrating `firecrawl/anydoc` (`0.2.5`), `firecrawl/pdf-inspector` (`1.27`), `htmd`, `chardetng`/`encoding_rs`, `serde_json`, `quick-xml`, and safe `zip` handling with Zip Slip limits.
- Three deterministic conversion profiles: `Faithful`, `Clean`, and `AI-Ready`.
- Token analysis via `tiktoken-rs` (`cl100k_base`, `o200k_base`, and labeled `approximate` mode).
- Split-screen **Markdown Studio** with live preview, outline, find/replace, undo/redo, save, export, and copy.
- **AI Context Packager** with 8K/16K/32K/custom budgets, heading context preservation, repeated table headers, fenced code block protection, `INDEX.md`, `manifest.json`, and folder/ZIP export.
- Local SQLite history, settings persistence, light/dark themes, and NSIS Windows x64 installer.
