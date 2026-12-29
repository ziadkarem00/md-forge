# Third-Party Notices

MD Forge's first-party source code is licensed under the **MIT License** (see [LICENSE](LICENSE)).

The Windows release bundles or statically links the following open-source libraries and offline runtime components, each governed by its respective license.

## Bundled Offline Runtime Components (Windows Releases)

These binaries are not checked into Git source control; they are staged reproducibly during release builds using [`scripts/fetch-local-ocr-assets.ps1`](scripts/fetch-local-ocr-assets.ps1).

| Component | Version / Revision | License | Upstream |
| --- | --- | --- | --- |
| **Tesseract OCR** (`tesseract.exe`, `libtesseract-5.dll`, runtime DLLs) | `5.5.6.20261219` | Apache-2.0 | <https://github.com/tesseract-ocr/tesseract> |
| **Leptonica** (`libleptonica-6.dll`) | `1.87.0` | BSD-2-Clause | <http://www.leptonica.org/> |
| **ICU runtime data** (`libicudt79.dll`, Unicode/bidi support) | `79` (bundled with Tesseract setup) | Unicode-3.0 | <https://icu.unicode.org/> |
| **`tessdata_fast`** (`eng.traineddata`, `ara.traineddata`) | `main` | Apache-2.0 | <https://github.com/tesseract-ocr/tessdata_fast> |
| **PDFium** (`pdfium.dll`) | `chromium/8230` | BSD-3-Clause (with bundled notices) | <https://github.com/bblanchon/pdfium-binaries> |

Full upstream `LICENSE` files are included inside `resources/ocr/` and `resources/pdfium/` in the NSIS installer.

## Key Rust Dependencies

| Crate | Version | License |
| --- | --- | --- |
| `tauri` / `tauri-build` / plugins (`dialog`, `opener`, `clipboard-manager`) | `2.x` | MIT OR Apache-2.0 |
| `anydoc` | `0.2.5` | MIT |
| `pdf-inspector` | `1.27` | MIT |
| `pdfium-render` | `0.9` | MIT OR Apache-2.0 |
| `lopdf` | `0.45` | MIT |
| `image` | `0.25` | MIT OR Apache-2.0 |
| `tiktoken-rs` | `0.12` | MIT |
| `rusqlite` (bundled SQLite — public domain) | `0.44` | MIT |
| `zip` | `9` | MIT |
| `pulldown-cmark` | `0.13` | MIT |
| `htmd` | `0.8` | Apache-2.0 |
| `quick-xml` | `0.43` | MIT |
| `csv` | `1.4` | Unlicense OR MIT |
| `chardetng` | `1` | Apache-2.0 OR MIT |
| `encoding_rs` | `0.8` | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| `serde` / `serde_json` / `tokio` / `regex` / `chrono` / `uuid` / `sha2` / `hex` / `base64` / `thiserror` / `walkdir` / `once_cell` / `log` / `env_logger` | see `src-tauri/Cargo.lock` | MIT OR Apache-2.0 (see crate manifests) |

## Key Frontend Dependencies

| Package | Version | License |
| --- | --- | --- |
| `react` / `react-dom` | `19.1.x` | MIT |
| `@tauri-apps/api` & plugins | `2.x` | MIT OR Apache-2.0 |
| `react-markdown` | `10.1.x` | MIT |
| `remark-gfm` | `4.0.x` | MIT |
| `lucide-react` | `0.511.x` | ISC |
| `tailwindcss` / `@tailwindcss/vite` | `4.1.x` | MIT |
| `clsx` / `tailwind-merge` | `2.x` / `3.x` | MIT |
| `vite` / `typescript` | `7.x` / `5.8.x` | MIT / Apache-2.0 |

Refer to `src-tauri/Cargo.lock` and `package-lock.json` for the complete resolved dependency trees.
