use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::models::{OcrEngineStatus, OcrLanguageInfo, OcrQuality};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum pixel dimension (width or height) sent to Tesseract to cap memory use.
const MAX_OCR_IMAGE_EDGE: u32 = 3600;

/// Per-image OCR subprocess timeout.
const OCR_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct OcrRunConfig {
    pub languages: Vec<String>,
    pub quality: OcrQuality,
    pub psm: u8,
    pub use_cache: bool,
    pub user_tessdata_dir: Option<PathBuf>,
    pub cache_db: Option<Arc<Database>>,
}

impl Default for OcrRunConfig {
    fn default() -> Self {
        Self {
            languages: vec!["eng".to_string()],
            quality: OcrQuality::Balanced,
            psm: 3,
            use_cache: true,
            user_tessdata_dir: None,
            cache_db: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OcrOutput {
    pub text: String,
    pub mean_confidence: Option<f32>,
    pub word_count: usize,
    pub duration_ms: u64,
    pub languages_used: Vec<String>,
    pub from_cache: bool,
}

/// Extension point for local-only OCR providers. Cloud OCR is intentionally excluded.
pub trait LocalOcrProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn is_available(&self) -> bool;
    fn ocr_image_bytes(
        &self,
        image_bytes: &[u8],
        cfg: &OcrRunConfig,
        cancel: Option<&AtomicBool>,
    ) -> AppResult<OcrOutput>;
}

/// Fallback provider when Tesseract is not present. Never pretends OCR ran.
pub struct UnconfiguredLocalOcr;

impl LocalOcrProvider for UnconfiguredLocalOcr {
    fn name(&self) -> &'static str {
        "none"
    }

    fn is_available(&self) -> bool {
        false
    }

    fn ocr_image_bytes(
        &self,
        _image_bytes: &[u8],
        _cfg: &OcrRunConfig,
        _cancel: Option<&AtomicBool>,
    ) -> AppResult<OcrOutput> {
        Err(AppError::Conversion(
            "Local OCR engine (Tesseract) is not available.".to_string(),
        ))
    }
}

/// RAII guard that always removes a temporary OCR image file on drop.
struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Bundled local Tesseract OCR 5.x provider (Apache-2.0).
/// Executed strictly from the Rust backend against the bundled binary path with
/// `CREATE_NO_WINDOW` — never exposed to frontend JS.
#[derive(Debug, Clone, Default)]
pub struct TesseractLocalOcr {
    user_tessdata_dir: Option<PathBuf>,
    resource_root: Option<PathBuf>,
}

impl TesseractLocalOcr {
    pub fn new(resource_root: Option<PathBuf>, user_tessdata_dir: Option<PathBuf>) -> Self {
        Self {
            user_tessdata_dir,
            resource_root,
        }
    }

    /// Locate the bundled `tesseract.exe` binary.
    pub fn locate_binary(&self) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(root) = &self.resource_root {
            candidates.push(root.join("resources").join("ocr").join("tesseract.exe"));
            candidates.push(root.join("ocr").join("tesseract.exe"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("resources").join("ocr").join("tesseract.exe"));
                candidates.push(dir.join("ocr").join("tesseract.exe"));
            }
        }
        // Development / `cargo test` fallback
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("ocr")
                .join("tesseract.exe"),
        );

        candidates.into_iter().find(|p| p.is_file())
    }

    /// Locate the bundled `tessdata` directory next to `tesseract.exe`.
    pub fn locate_bundled_tessdata(&self) -> Option<PathBuf> {
        let bin = self.locate_binary()?;
        let dir = bin.parent()?.join("tessdata");
        if dir.is_dir() {
            Some(dir)
        } else {
            None
        }
    }

    /// List strictly installed `*.traineddata` language packs from bundled & user directories.
    pub fn installed_languages(
        &self,
        override_user_dir: Option<&Path>,
    ) -> Vec<OcrLanguageInfo> {
        let mut by_code: BTreeMap<String, OcrLanguageInfo> = BTreeMap::new();

        if let Some(bundled_dir) = self.locate_bundled_tessdata() {
            scan_tessdata_dir(&bundled_dir, true, &mut by_code);
        }
        let user_dir = override_user_dir.or(self.user_tessdata_dir.as_deref());
        if let Some(ud) = user_dir {
            scan_tessdata_dir(ud, false, &mut by_code);
        }

        by_code.into_values().collect()
    }

    /// Query the live version string from the bundled Tesseract binary.
    pub fn detect_version(&self) -> Option<String> {
        let bin = self.locate_binary()?;
        let mut cmd = Command::new(&bin);
        cmd.arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(parent) = bin.parent() {
            cmd.current_dir(parent);
        }
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd.output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first_line = text.lines().next().unwrap_or("").trim();
        if first_line.is_empty() {
            let err = String::from_utf8_lossy(&out.stderr);
            let ef = err.lines().next().unwrap_or("").trim();
            if ef.is_empty() {
                None
            } else {
                Some(ef.to_string())
            }
        } else {
            Some(first_line.to_string())
        }
    }

    /// Build a complete live status summary for the Settings UI and diagnostics.
    pub fn status(&self, cache_entries: usize) -> OcrEngineStatus {
        let binary = self.locate_binary();
        let available = binary.is_some();
        let version = if available { self.detect_version() } else { None };
        let bundled_tessdata = self.locate_bundled_tessdata();
        let pdfium_path = crate::engine::pdf_visual::locate_pdfium_dll(self.resource_root.as_deref());
        let installed_languages = self.installed_languages(None);

        OcrEngineStatus {
            available,
            engine_name: if available {
                "Tesseract OCR (local bundled)".to_string()
            } else {
                "Not available".to_string()
            },
            version,
            binary_path: binary.map(|p| crate::files::strip_windows_verbatim(&p)),
            pdfium_available: pdfium_path.is_some(),
            pdfium_path: pdfium_path.map(|p| crate::files::strip_windows_verbatim(&p)),
            bundled_tessdata_dir: bundled_tessdata.map(|p| crate::files::strip_windows_verbatim(&p)),
            user_tessdata_dir: self
                .user_tessdata_dir
                .as_deref()
                .map(crate::files::strip_windows_verbatim),
            installed_languages,
            cache_entries,
        }
    }

    /// Resolve a single `--tessdata-dir` containing ALL requested language models.
    /// If requested languages are split across bundled and user tessdata folders,
    /// mirrors the requested `.traineddata` files into a clean local staging directory.
    fn resolve_tessdata_dir(
        &self,
        requested: &[String],
        override_user_dir: Option<&Path>,
    ) -> AppResult<(PathBuf, Vec<String>)> {
        let installed = self.installed_languages(override_user_dir);
        let map: HashMap<String, &OcrLanguageInfo> = installed
            .iter()
            .map(|l| (l.code.to_ascii_lowercase(), l))
            .collect();

        let mut normalized_langs = Vec::new();
        let mut missing = Vec::new();
        for raw in requested {
            let code = raw.trim().to_ascii_lowercase();
            if code.is_empty() {
                continue;
            }
            // Validate strictly alphanumeric/underscore to prevent flag injection
            if !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(AppError::Validation(format!(
                    "Invalid OCR language code '{}'.",
                    raw
                )));
            }
            if !map.contains_key(&code) {
                missing.push(format!("{}.traineddata", code));
            } else if !normalized_langs.contains(&code) {
                normalized_langs.push(code);
            }
        }

        if !missing.is_empty() {
            return Err(AppError::Validation(format!(
                "Missing OCR language model(s): {}. Install them in the user tessdata folder before running OCR.",
                missing.join(", ")
            )));
        }

        if normalized_langs.is_empty() {
            if map.contains_key("eng") {
                normalized_langs.push("eng".to_string());
            } else if let Some(first) = installed.first() {
                normalized_langs.push(first.code.clone());
            } else {
                return Err(AppError::Conversion(
                    "No OCR language models (.traineddata) are installed.".to_string(),
                ));
            }
        }

        let bundled_dir = self.locate_bundled_tessdata();
        let user_dir = override_user_dir
            .map(|p| p.to_path_buf())
            .or_else(|| self.user_tessdata_dir.clone());

        let all_in_bundled = bundled_dir.as_ref().is_some_and(|dir| {
            normalized_langs
                .iter()
                .all(|code| dir.join(format!("{}.traineddata", code)).is_file())
        });
        if all_in_bundled {
            if let Some(dir) = bundled_dir {
                return Ok((dir, normalized_langs));
            }
        }

        let all_in_user = user_dir.as_ref().is_some_and(|dir| {
            normalized_langs
                .iter()
                .all(|code| dir.join(format!("{}.traineddata", code)).is_file())
        });
        if all_in_user {
            if let Some(dir) = user_dir {
                return Ok((dir, normalized_langs));
            }
        }

        // Mixed across bundled + user dirs: stage selected models into a local merged dir
        let merged_dir = std::env::temp_dir().join("md-forge-tessdata-merged");
        fs::create_dir_all(&merged_dir)?;
        for code in &normalized_langs {
            let info = map.get(code).ok_or_else(|| {
                AppError::Conversion(format!("Missing language metadata for '{}'", code))
            })?;
            let src = PathBuf::from(&info.path);
            let dst = merged_dir.join(format!("{}.traineddata", code));
            if !dst.is_file() || fs::metadata(&dst).map(|m| m.len()).unwrap_or(0) != info.size_bytes {
                fs::copy(&src, &dst)?;
            }
        }
        Ok((merged_dir, normalized_langs))
    }
}

impl LocalOcrProvider for TesseractLocalOcr {
    fn name(&self) -> &'static str {
        "tesseract"
    }

    fn is_available(&self) -> bool {
        self.locate_binary().is_some()
    }

    fn ocr_image_bytes(
        &self,
        image_bytes: &[u8],
        cfg: &OcrRunConfig,
        cancel: Option<&AtomicBool>,
    ) -> AppResult<OcrOutput> {
        if cancel.is_some_and(|f| f.load(Ordering::SeqCst)) {
            return Err(AppError::Cancelled);
        }

        let start = Instant::now();
        let bin = self.locate_binary().ok_or_else(|| {
            AppError::Conversion(
                "Bundled Tesseract OCR executable could not be found.".to_string(),
            )
        })?;

        let (tessdata_dir, langs) =
            self.resolve_tessdata_dir(&cfg.languages, cfg.user_tessdata_dir.as_deref())?;
        let lang_arg = langs.join("+");

        // Compute deterministic cache key from original image bytes + languages + psm + quality
        let mut hasher = Sha256::new();
        hasher.update(image_bytes);
        hasher.update(lang_arg.as_bytes());
        hasher.update(&[cfg.psm]);
        hasher.update(format!("{:?}", cfg.quality).as_bytes());
        let cache_key = hex::encode(hasher.finalize());

        if cfg.use_cache {
            if let Some(db) = &cfg.cache_db {
                if let Ok(Some((text, conf, wc))) = db.get_ocr_cache(&cache_key) {
                    return Ok(OcrOutput {
                        text,
                        mean_confidence: conf,
                        word_count: wc,
                        duration_ms: start.elapsed().as_millis() as u64,
                        languages_used: langs,
                        from_cache: true,
                    });
                }
            }
        }

        // Normalize & bound image resolution in memory before writing temp PNG
        let dyn_img = image::load_from_memory(image_bytes).map_err(|e| {
            AppError::Conversion(format!("Failed decoding image for OCR: {}", e))
        })?;
        let (w, h) = (dyn_img.width(), dyn_img.height());
        let resized = if w > MAX_OCR_IMAGE_EDGE || h > MAX_OCR_IMAGE_EDGE {
            dyn_img.resize(
                MAX_OCR_IMAGE_EDGE,
                MAX_OCR_IMAGE_EDGE,
                image::imageops::FilterType::Triangle,
            )
        } else {
            dyn_img
        };

        let tmp_dir = std::env::temp_dir().join("md-forge-ocr");
        fs::create_dir_all(&tmp_dir)?;
        let tmp_path = tmp_dir.join(format!("page-{}.png", uuid::Uuid::new_v4()));
        let _guard = TempFileGuard(tmp_path.clone());

        resized
            .save_with_format(&tmp_path, image::ImageFormat::Png)
            .map_err(|e| AppError::Conversion(format!("Failed staging PNG for OCR: {}", e)))?;

        if cancel.is_some_and(|f| f.load(Ordering::SeqCst)) {
            return Err(AppError::Cancelled);
        }

        let (mut text, mut mean_conf, mut word_count) =
            run_tesseract_once(&bin, &tmp_path, &tessdata_dir, &lang_arg, cfg.psm, cancel)?;

        // Sparse-text fallback: Tesseract's default layout detector (--psm 3) can skip
        // sparse 1-line Arabic/English headers or captions; retry once with --psm 11.
        if word_count == 0 && cfg.psm == 3 {
            if cancel.is_some_and(|f| f.load(Ordering::SeqCst)) {
                return Err(AppError::Cancelled);
            }
            if let Ok((fb_text, fb_conf, fb_wc)) =
                run_tesseract_once(&bin, &tmp_path, &tessdata_dir, &lang_arg, 11, cancel)
            {
                if fb_wc > 0 {
                    text = fb_text;
                    mean_conf = fb_conf;
                    word_count = fb_wc;
                }
            }
        }

        if cfg.use_cache {
            if let Some(db) = &cfg.cache_db {
                let _ = db.put_ocr_cache(&cache_key, &text, mean_conf, word_count);
            }
        }

        Ok(OcrOutput {
            text,
            mean_confidence: mean_conf,
            word_count,
            duration_ms: start.elapsed().as_millis() as u64,
            languages_used: langs,
            from_cache: false,
        })
    }
}

fn run_tesseract_once(
    bin: &Path,
    tmp_path: &Path,
    tessdata_dir: &Path,
    lang_arg: &str,
    psm: u8,
    cancel: Option<&AtomicBool>,
) -> AppResult<(String, Option<f32>, usize)> {
    let mut cmd = Command::new(bin);
    cmd.arg(tmp_path)
        .arg("stdout")
        .arg("--tessdata-dir")
        .arg(tessdata_dir)
        .arg("-l")
        .arg(lang_arg)
        .arg("--oem")
        .arg("1")
        .arg("--psm")
        .arg(psm.to_string())
        .arg("-c")
        .arg("tessedit_create_tsv=1")
        .arg("-c")
        .arg("tessedit_create_txt=0")
        .env("OMP_THREAD_LIMIT", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(parent) = bin.parent() {
        cmd.current_dir(parent);
    }
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Conversion(format!("Failed launching local Tesseract: {}", e)))?;

    // Drain stdout/stderr concurrently on small threads so large TSV output never deadlocks pipe buffers
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = std::thread::spawn(move || -> Vec<u8> {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || -> Vec<u8> {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let wait_start = Instant::now();
    let status = loop {
        if cancel.is_some_and(|f| f.load(Ordering::SeqCst)) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Cancelled);
        }
        if wait_start.elapsed() > OCR_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Conversion(
                "Local OCR timed out after 60 seconds for this page.".to_string(),
            ));
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                return Err(AppError::Conversion(format!(
                    "Error waiting on local Tesseract: {}",
                    e
                )));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    if !status.success() {
        let err_msg = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
        return Err(AppError::Conversion(format!(
            "Tesseract OCR failed (exit {}): {}",
            status,
            if err_msg.is_empty() {
                "unknown error".to_string()
            } else {
                err_msg
            }
        )));
    }

    let tsv = String::from_utf8_lossy(&stdout_bytes);
    Ok(parse_tesseract_tsv(&tsv))
}

/// Parse Tesseract TSV output (`level page block par line word left top width height conf text`)
/// preserving reading order, paragraphs, Unicode/Arabic UTF-8, and computing mean word confidence.
pub fn parse_tesseract_tsv(tsv: &str) -> (String, Option<f32>, usize) {
    // Group words by (block_num, par_num, line_num)
    let mut paragraphs: BTreeMap<(u32, u32), BTreeMap<u32, Vec<String>>> = BTreeMap::new();
    let mut conf_sum: f64 = 0.0;
    let mut conf_count: usize = 0;
    let mut word_count: usize = 0;

    for (line_idx, row) in tsv.lines().enumerate() {
        if line_idx == 0 && row.starts_with("level\t") {
            continue;
        }
        // Split into at most 12 fields so any literal tab in text stays intact
        let mut cols = row.splitn(12, '\t');
        let Some(level_s) = cols.next() else { continue };
        let Ok(level) = level_s.trim().parse::<u8>() else { continue };
        if level != 5 {
            continue;
        }
        let _page = cols.next();
        let Some(block_s) = cols.next() else { continue };
        let Some(par_s) = cols.next() else { continue };
        let Some(line_s) = cols.next() else { continue };
        let _word = cols.next();
        let _left = cols.next();
        let _top = cols.next();
        let _width = cols.next();
        let _height = cols.next();
        let Some(conf_s) = cols.next() else { continue };
        let Some(text_raw) = cols.next() else { continue };

        let word = text_raw.trim();
        if word.is_empty() {
            continue;
        }
        let block = block_s.parse::<u32>().unwrap_or(0);
        let par = par_s.parse::<u32>().unwrap_or(0);
        let line_no = line_s.parse::<u32>().unwrap_or(0);

        if let Ok(c) = conf_s.trim().parse::<f32>() {
            if c >= 0.0 {
                conf_sum += c as f64;
                conf_count += 1;
            }
        }

        paragraphs
            .entry((block, par))
            .or_default()
            .entry(line_no)
            .or_default()
            .push(word.to_string());
        word_count += 1;
    }

    let mut out_paras = Vec::new();
    for lines_map in paragraphs.values() {
        let mut out_lines = Vec::new();
        for words in lines_map.values() {
            let line = words.join(" ").trim().to_string();
            if !line.is_empty() {
                out_lines.push(line);
            }
        }
        if !out_lines.is_empty() {
            out_paras.push(out_lines.join("\n"));
        }
    }

    let text = out_paras.join("\n\n").trim().to_string();
    let mean_conf = if conf_count > 0 {
        Some(((conf_sum / conf_count as f64) * 10.0).round() as f32 / 10.0)
    } else {
        None
    };

    (text, mean_conf, word_count)
}

fn scan_tessdata_dir(dir: &Path, bundled: bool, out: &mut BTreeMap<String, OcrLanguageInfo>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_traineddata = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("traineddata"));
        if !is_traineddata {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let code = stem.trim().to_ascii_lowercase();
        // Skip orientation/script helper model from selectable OCR language list
        if code == "osd" || code == "equ" {
            continue;
        }
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        // Bundled models take precedence if duplicated unless user explicitly overrides? Keep bundled metadata clear.
        out.entry(code.clone()).or_insert_with(|| OcrLanguageInfo {
            name: language_display_name(&code).to_string(),
            code,
            path: crate::files::strip_windows_verbatim(&path),
            size_bytes,
            bundled,
        });
    }
}

pub fn language_display_name(code: &str) -> &str {
    match code {
        "eng" => "English",
        "ara" => "Arabic",
        "fra" => "French",
        "deu" => "German",
        "spa" => "Spanish",
        "ita" => "Italian",
        "por" => "Portuguese",
        "rus" => "Russian",
        "chi_sim" => "Chinese (Simplified)",
        "chi_tra" => "Chinese (Traditional)",
        "jpn" => "Japanese",
        "kor" => "Korean",
        "tur" => "Turkish",
        "fas" => "Persian (Farsi)",
        "urd" => "Urdu",
        "heb" => "Hebrew",
        "nld" => "Dutch",
        "pol" => "Polish",
        "ukr" => "Ukrainian",
        "hin" => "Hindi",
        _ => code,
    }
}
