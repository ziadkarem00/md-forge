use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{DynamicImage, GrayImage, ImageFormat, RgbImage};
use lopdf::{Document, Object, ObjectId, Stream};
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};

use crate::error::{AppError, AppResult};

/// Skip tiny mask/spacer/icon artifacts below this dimension (px).
const MIN_EXTRACTED_IMAGE_DIM: u32 = 32;

/// Maximum rendered PDF page edge (px) to protect memory on huge posters.
const MAX_RENDER_EDGE_PX: i32 = 3200;

/// Maximum recursion depth when inspecting nested PDF Form XObjects.
const MAX_FORM_DEPTH: u8 = 4;

#[derive(Debug, Clone)]
pub struct ExtractedPdfImage {
    pub page: u32, // 1-indexed
    pub index_on_page: u32, // 1-indexed
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin: String,
}

#[derive(Debug, Clone)]
pub struct RenderedPdfPage {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Locate the bundled `pdfium.dll`.
pub fn locate_pdfium_dll(resource_root: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(root) = resource_root {
        candidates.push(root.join("resources").join("pdfium").join("pdfium.dll"));
        candidates.push(root.join("pdfium").join("pdfium.dll"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join("pdfium").join("pdfium.dll"));
            candidates.push(dir.join("pdfium").join("pdfium.dll"));
        }
    }
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("pdfium")
            .join("pdfium.dll"),
    );

    candidates.into_iter().find(|p| p.is_file())
}

pub fn is_pdfium_available(resource_root: Option<&Path>) -> bool {
    locate_pdfium_dll(resource_root).is_some()
}

/// Render a single 1-indexed PDF page to PNG bytes via bundled PDFium.
/// Uses `std::sync::Mutex` to serialize calls into PDFium safely (PDFium is not thread-safe).
pub fn render_pdf_page_png(
    pdf_bytes: &[u8],
    page_one_indexed: u32,
    dpi: u32,
    resource_root: Option<&Path>,
) -> AppResult<RenderedPdfPage> {
    static PDFIUM_LOCK: once_cell::sync::Lazy<std::sync::Mutex<()>> =
        once_cell::sync::Lazy::new(|| std::sync::Mutex::new(()));
    static PDFIUM_INSTANCE: once_cell::sync::OnceCell<Pdfium> = once_cell::sync::OnceCell::new();

    let _guard = PDFIUM_LOCK
        .lock()
        .map_err(|_| AppError::Internal("PDFium mutex poisoned".to_string()))?;

    let pdfium = PDFIUM_INSTANCE.get_or_try_init(|| -> AppResult<Pdfium> {
        let dll_path = locate_pdfium_dll(resource_root).ok_or_else(|| {
            AppError::Conversion(
                "Bundled PDFium library (pdfium.dll) could not be found for PDF rendering."
                    .to_string(),
            )
        })?;

        let bindings = Pdfium::bind_to_library(&dll_path).map_err(|e| {
            AppError::Conversion(format!(
                "Failed loading PDFium from '{}': {}",
                dll_path.display(),
                e
            ))
        })?;
        Ok(Pdfium::new(bindings))
    })?;

    let doc = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| AppError::Conversion(format!("PDFium failed to open PDF: {}", e)))?;

    let page_idx = page_one_indexed.saturating_sub(1);
    if page_idx >= doc.pages().len() as u32 {
        return Err(AppError::Validation(format!(
            "Requested page {} exceeds PDF page count ({}).",
            page_one_indexed,
            doc.pages().len()
        )));
    }

    let page = doc
        .pages()
        .get(page_idx as i32)
        .map_err(|e| AppError::Conversion(format!("PDFium failed loading page {}: {}", page_one_indexed, e)))?;

    let scale = (dpi.clamp(72, 400) as f32) / 72.0;
    let target_w = ((page.width().value * scale).round() as i32).clamp(64, MAX_RENDER_EDGE_PX);
    let render_cfg = PdfRenderConfig::new()
        .set_target_width(target_w)
        .set_maximum_width(MAX_RENDER_EDGE_PX)
        .set_maximum_height(MAX_RENDER_EDGE_PX);

    let bitmap = page
        .render_with_config(&render_cfg)
        .map_err(|e| AppError::Conversion(format!("PDFium failed rendering page {}: {}", page_one_indexed, e)))?;

    let img = bitmap
        .as_image()
        .map_err(|e| AppError::Conversion(format!("PDFium bitmap conversion failed: {}", e)))?;

    let width = img.width();
    let height = img.height();
    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| AppError::Conversion(format!("PNG encode failed for page {}: {}", page_one_indexed, e)))?;

    Ok(RenderedPdfPage {
        png_bytes,
        width,
        height,
    })
}

/// Extract embedded raster images (`/Subtype /Image`) per 1-indexed page from a PDF using `lopdf`.
/// Returns a map from `page_number (1-indexed) -> Vec<ExtractedPdfImage>`.
/// Never panics on malformed PDFs; skips unparseable or tiny mask images gracefully.
pub fn extract_pdf_images_by_page(pdf_bytes: &[u8]) -> BTreeMap<u32, Vec<ExtractedPdfImage>> {
    let mut result: BTreeMap<u32, Vec<ExtractedPdfImage>> = BTreeMap::new();
    let Ok(doc) = Document::load_mem(pdf_bytes) else {
        return result;
    };

    for (page_num, page_id) in doc.get_pages() {
        let mut collected: Vec<ExtractedPdfImage> = Vec::new();
        let mut visited_forms = HashSet::new();
        let mut seen_images = HashSet::new();

        if let Ok((resources_opt, _)) = doc.get_page_resources(page_id) {
            if let Some(resources) = resources_opt {
                collect_images_from_resources(
                    &doc,
                    resources,
                    page_num,
                    0,
                    &mut visited_forms,
                    &mut seen_images,
                    &mut collected,
                );
            }
        }

        if !collected.is_empty() {
            result.insert(page_num, collected);
        }
    }

    result
}

fn collect_images_from_resources(
    doc: &Document,
    resources: &lopdf::Dictionary,
    page_num: u32,
    depth: u8,
    visited_forms: &mut HashSet<ObjectId>,
    seen_images: &mut HashSet<ObjectId>,
    out: &mut Vec<ExtractedPdfImage>,
) {
    if depth > MAX_FORM_DEPTH {
        return;
    }
    let Ok(xobj_obj) = resources.get(b"XObject") else {
        return;
    };
    let xobj_dict = match xobj_obj {
        Object::Dictionary(d) => d,
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Dictionary(d)) => d,
            _ => return,
        },
        _ => return,
    };

    for (name_bytes, val) in xobj_dict.iter() {
        let Ok(obj_id) = val.as_reference() else {
            continue;
        };
        let Ok(Object::Stream(stream)) = doc.get_object(obj_id) else {
            continue;
        };
        let subtype = stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok());

        match subtype {
            Some(b"Image") => {
                if !seen_images.insert(obj_id) {
                    continue;
                }
                if let Some((png_bytes, width, height)) = decode_pdf_image_stream(doc, stream) {
                    if width < MIN_EXTRACTED_IMAGE_DIM || height < MIN_EXTRACTED_IMAGE_DIM {
                        continue;
                    }
                    let idx = (out.len() + 1) as u32;
                    let name = String::from_utf8_lossy(name_bytes).into_owned();
                    out.push(ExtractedPdfImage {
                        page: page_num,
                        index_on_page: idx,
                        png_bytes,
                        width,
                        height,
                        origin: format!("page {} XObject /{}", page_num, name),
                    });
                }
            }
            Some(b"Form") => {
                if !visited_forms.insert(obj_id) {
                    continue;
                }
                if let Ok(res_obj) = stream.dict.get(b"Resources") {
                    let form_res = match res_obj {
                        Object::Dictionary(d) => Some(d),
                        Object::Reference(rid) => match doc.get_object(*rid) {
                            Ok(Object::Dictionary(d)) => Some(d),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(d) = form_res {
                        collect_images_from_resources(
                            doc,
                            d,
                            page_num,
                            depth + 1,
                            visited_forms,
                            seen_images,
                            out,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn decode_pdf_image_stream(doc: &Document, stream: &Stream) -> Option<(Vec<u8>, u32, u32)> {
    // Skip pure stencil masks
    if stream
        .dict
        .get(b"ImageMask")
        .ok()
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(false)
    {
        return None;
    }

    let width = stream.dict.get(b"Width").ok()?.as_i64().ok()? as u32;
    let height = stream.dict.get(b"Height").ok()?.as_i64().ok()? as u32;
    if width == 0 || height == 0 || width > 12_000 || height > 12_000 {
        return None;
    }

    let filters = extract_filter_names(&stream.dict);

    // 1. JPEG-encoded stream (`/DCTDecode`) — pass raw bytes straight to `image` crate
    if filters.iter().any(|f| f == b"DCTDecode" || f == b"DCT") {
        let img = image::load_from_memory(&stream.content).ok()?;
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).ok()?;
        return Some((png, img.width(), img.height()));
    }

    // 2. Raw or Flate-compressed pixel buffers
    let bpc = stream
        .dict
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(8) as u32;
    if bpc != 8 {
        return None;
    }

    let decoded = if filters.is_empty() {
        stream.content.clone()
    } else {
        stream.decompressed_content().ok()?
    };

    let cs_kind = detect_colorspace(doc, &stream.dict);
    let expected_px = (width as usize).checked_mul(height as usize)?;

    let dyn_img: DynamicImage = match cs_kind {
        ColorSpaceKind::Rgb => {
            let need = expected_px.checked_mul(3)?;
            if decoded.len() < need {
                return None;
            }
            let buf = RgbImage::from_raw(width, height, decoded[..need].to_vec())?;
            DynamicImage::ImageRgb8(buf)
        }
        ColorSpaceKind::Gray => {
            if decoded.len() < expected_px {
                return None;
            }
            let buf = GrayImage::from_raw(width, height, decoded[..expected_px].to_vec())?;
            DynamicImage::ImageLuma8(buf)
        }
        ColorSpaceKind::Cmyk => {
            let need = expected_px.checked_mul(4)?;
            if decoded.len() < need {
                return None;
            }
            let mut rgb = Vec::with_capacity(expected_px * 3);
            for chunk in decoded[..need].chunks_exact(4) {
                let c = chunk[0] as f32 / 255.0;
                let m = chunk[1] as f32 / 255.0;
                let y = chunk[2] as f32 / 255.0;
                let k = chunk[3] as f32 / 255.0;
                rgb.push(((1.0 - c) * (1.0 - k) * 255.0).clamp(0.0, 255.0) as u8);
                rgb.push(((1.0 - m) * (1.0 - k) * 255.0).clamp(0.0, 255.0) as u8);
                rgb.push(((1.0 - y) * (1.0 - k) * 255.0).clamp(0.0, 255.0) as u8);
            }
            let buf = RgbImage::from_raw(width, height, rgb)?;
            DynamicImage::ImageRgb8(buf)
        }
        ColorSpaceKind::Unknown => {
            // Best-effort inference from buffer size
            if decoded.len() == expected_px * 3 {
                let buf = RgbImage::from_raw(width, height, decoded)?;
                DynamicImage::ImageRgb8(buf)
            } else if decoded.len() == expected_px {
                let buf = GrayImage::from_raw(width, height, decoded)?;
                DynamicImage::ImageLuma8(buf)
            } else {
                return None;
            }
        }
    };

    let mut png = Vec::new();
    dyn_img
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some((png, dyn_img.width(), dyn_img.height()))
}

#[derive(Debug, Clone, Copy)]
enum ColorSpaceKind {
    Rgb,
    Gray,
    Cmyk,
    Unknown,
}

fn detect_colorspace(doc: &Document, dict: &lopdf::Dictionary) -> ColorSpaceKind {
    let Ok(cs) = dict.get(b"ColorSpace") else {
        return ColorSpaceKind::Unknown;
    };
    let resolved = match cs {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    };
    match resolved {
        Some(Object::Name(n)) => match n.as_slice() {
            b"DeviceRGB" | b"RGB" => ColorSpaceKind::Rgb,
            b"DeviceGray" | b"G" => ColorSpaceKind::Gray,
            b"DeviceCMYK" | b"CMYK" => ColorSpaceKind::Cmyk,
            _ => ColorSpaceKind::Unknown,
        },
        Some(Object::Array(arr)) => {
            if let Some(Object::Name(tag)) = arr.first() {
                if tag == b"ICCBased" {
                    if let Some(Object::Reference(pid)) = arr.get(1) {
                        if let Ok(Object::Stream(ps)) = doc.get_object(*pid) {
                            let n = ps.dict.get(b"N").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
                            return match n {
                                1 => ColorSpaceKind::Gray,
                                3 => ColorSpaceKind::Rgb,
                                4 => ColorSpaceKind::Cmyk,
                                _ => ColorSpaceKind::Unknown,
                            };
                        }
                    }
                } else if tag == b"CalRGB" {
                    return ColorSpaceKind::Rgb;
                } else if tag == b"CalGray" {
                    return ColorSpaceKind::Gray;
                }
            }
            ColorSpaceKind::Unknown
        }
        _ => ColorSpaceKind::Unknown,
    }
}

fn extract_filter_names(dict: &lopdf::Dictionary) -> Vec<Vec<u8>> {
    match dict.get(b"Filter") {
        Ok(Object::Name(n)) => vec![n.clone()],
        Ok(Object::Array(arr)) => arr
            .iter()
            .filter_map(|o| o.as_name().ok().map(|n| n.to_vec()))
            .collect(),
        _ => Vec::new(),
    }
}
