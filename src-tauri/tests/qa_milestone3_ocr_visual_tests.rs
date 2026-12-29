use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use image::{ImageBuffer, Rgb};
use md_forge_lib::db::Database;
use md_forge_lib::engine::ocr::{LocalOcrProvider, OcrRunConfig, TesseractLocalOcr};
use md_forge_lib::engine::pdf_engine::PdfInspectorEngine;
use md_forge_lib::models::{
    ChunkConfig, ConversionProfile, DocumentFormat, OcrOptions, OcrQuality, PackDocumentInput,
    PackExportRequest, PackPreviewRequest, PdfOcrStrategy, TokenizerMode, VisualMode,
};
use md_forge_lib::packager::{build_pack_preview, export_pack};
use md_forge_lib::pipeline::{convert_file, ConvertOptions};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Render crisp real text images (English, Arabic, or mixed) using Windows GDI+ (System.Drawing)
/// ONLY inside tests to create authentic bitmap fixtures for Tesseract OCR verification.
fn render_text_image_windows(
    out_path: &Path,
    width: u32,
    height: u32,
    lines: &[(&str, &str, f32, bool)], // (text, font_name, size_px, rtl)
    format: &str, // "Png", "Jpeg", "Tiff"
) {
    let mut draws = String::new();
    let mut y = 60.0f32;
    for (text, font, size, rtl) in lines {
        let escaped = text.replace('\'', "''");
        let sf = if *rtl {
            "$sf = New-Object System.Drawing.StringFormat([System.Drawing.StringFormatFlags]::DirectionRightToLeft); $sf.Alignment = [System.Drawing.StringAlignment]::Near;"
        } else {
            "$sf = New-Object System.Drawing.StringFormat;"
        };
        draws.push_str(&format!(
            "$f = New-Object System.Drawing.Font('{font}', {size}, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel); \
             {sf} \
             $rect = New-Object System.Drawing.RectangleF(50, {y}, {}, 120); \
             $g.DrawString('{escaped}', $f, $brush, $rect, $sf); \
             $f.Dispose(); $sf.Dispose();\n",
            width - 100
        ));
        y += size * 1.9;
    }

    let script = format!(
        r#"
Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap({width}, {height}, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.Clear([System.Drawing.Color]::White)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::Black)
{draws}
$bmp.Save('{out}', [System.Drawing.Imaging.ImageFormat]::{format})
$brush.Dispose(); $g.Dispose(); $bmp.Dispose()
"#,
        out = out_path.to_string_lossy().replace('\'', "''"),
    );

    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .expect("run powershell System.Drawing fixture generator");
    assert!(
        out.status.success(),
        "fixture rendering failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Draw a simple chart/diagram bitmap with labeled bars and title.
fn render_chart_png(out_path: &Path) {
    let script = format!(
        r#"
Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap(900, 500, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$navy = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(0,51,102))
$slate = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(100,116,139))
$black = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::Black)
$pen = New-Object System.Drawing.Pen([System.Drawing.Color]::Black, 2)
$font = New-Object System.Drawing.Font('Arial', 28, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$lbl = New-Object System.Drawing.Font('Arial', 20, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$g.DrawString('Quarterly Revenue Chart', $font, $black, 50, 30)
$g.DrawLine($pen, 80, 400, 820, 400)
$g.FillRectangle($navy, 140, 220, 120, 180)
$g.FillRectangle($slate, 340, 150, 120, 250)
$g.FillRectangle($navy, 540, 100, 120, 300)
$g.DrawString('Q1', $lbl, $black, 185, 412)
$g.DrawString('Q2', $lbl, $black, 385, 412)
$g.DrawString('Q3', $lbl, $black, 585, 412)
$bmp.Save('{out}', [System.Drawing.Imaging.ImageFormat]::Png)
$navy.Dispose(); $slate.Dispose(); $black.Dispose(); $pen.Dispose(); $font.Dispose(); $lbl.Dispose(); $g.Dispose(); $bmp.Dispose()
"#,
        out = out_path.to_string_lossy().replace('\'', "''")
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .expect("render chart png");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Build a valid PDF 1.4 wrapping one or more JPEG-encoded pages (with optional native text layer).
fn build_pdf_with_pages(pages: &[(Option<&str>, Option<&[u8]>, u32, u32)]) -> Vec<u8> {
    let mut objects: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut next_id = 1usize;
    let catalog_id = next_id;
    next_id += 1;
    let pages_id = next_id;
    next_id += 1;
    let font_id = next_id;
    next_id += 1;

    let mut kid_ids = Vec::new();

    for (native_text, jpeg_opt, iw, ih) in pages {
        let page_id = next_id;
        next_id += 1;
        kid_ids.push(page_id);

        let content_id = next_id;
        next_id += 1;

        let mut resources = String::new();
        let mut content = String::new();

        if native_text.is_some() {
            resources.push_str(&format!("/Font << /F1 {} 0 R >> ", font_id));
        }

        if let Some(jpeg) = jpeg_opt {
            let img_id = next_id;
            next_id += 1;
            resources.push_str(&format!("/XObject << /Im1 {} 0 R >> ", img_id));
            let mut img_obj = format!(
                "{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                img_id, iw, ih, jpeg.len()
            ).into_bytes();
            img_obj.extend_from_slice(jpeg);
            img_obj.extend_from_slice(b"\nendstream\nendobj\n");
            objects.push((img_id, img_obj));

            if native_text.is_some() {
                // Place image in lower half so page is genuinely mixed (native text top, image bottom)
                content.push_str("q\n480 0 0 260 66 120 cm\n/Im1 Do\nQ\n");
            } else {
                // Full-width scanned image preserving natural aspect ratio on US Letter page
                let aspect = (*ih as f32) / (*iw as f32).max(1.0);
                let mut draw_w = 540.0f32;
                let mut draw_h = draw_w * aspect;
                if draw_h > 720.0 {
                    draw_h = 720.0;
                    draw_w = draw_h / aspect.max(0.01);
                }
                let x = (612.0 - draw_w) * 0.5;
                let y = 740.0 - draw_h;
                content.push_str(&format!(
                    "q\n{:.2} 0 0 {:.2} {:.2} {:.2} cm\n/Im1 Do\nQ\n",
                    draw_w, draw_h, x, y
                ));
            }
        }

        if let Some(txt) = native_text {
            let esc = txt.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
            content.push_str(&format!("BT\n/F1 18 Tf\n66 720 Td\n({}) Tj\nET\n", esc));
        }

        let content_obj = format!(
            "{} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content_id,
            content.len(),
            content
        )
        .into_bytes();
        objects.push((content_id, content_obj));

        let page_obj = format!(
            "{} 0 obj\n<< /Type /Page /Parent {} 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << {}>> >>\nendobj\n",
            page_id, pages_id, content_id, resources
        )
        .into_bytes();
        objects.push((page_id, page_obj));
    }

    let kids_str = kid_ids
        .iter()
        .map(|id| format!("{} 0 R", id))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push((
        catalog_id,
        format!("{} 0 obj\n<< /Type /Catalog /Pages {} 0 R >>\nendobj\n", catalog_id, pages_id)
            .into_bytes(),
    ));
    objects.push((
        pages_id,
        format!(
            "{} 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
            pages_id,
            kids_str,
            kid_ids.len()
        )
        .into_bytes(),
    ));
    objects.push((
        font_id,
        format!(
            "{} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
            font_id
        )
        .into_bytes(),
    ));

    objects.sort_by_key(|(id, _)| *id);

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize; next_id];
    for (id, body) in &objects {
        offsets[*id] = pdf.len();
        pdf.extend_from_slice(body);
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", next_id).as_bytes());
    for off in &offsets[1..] {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            next_id, catalog_id, xref_pos
        )
        .as_bytes(),
    );
    pdf
}

fn write_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    buf.into_inner()
}

fn build_docx_with_image(png_bytes: &[u8]) -> Vec<u8> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
</Relationships>"#;
    let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
  <w:body>
    <w:p><w:r><w:t>Design Specification with Embedded Visual</w:t></w:r></w:p>
    <w:p><w:r><w:drawing><wp:inline><wp:docPr id="1" name="Diagram"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image1.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId2"/></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
  </w:body>
</w:document>"#;
    write_zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/media/image1.png", png_bytes),
    ])
}

fn build_pptx_with_image(png_bytes: &[u8]) -> Vec<u8> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
    let pres_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;
    let slide_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;
    let pres = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>
</p:presentation>"#;
    let slide = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld><p:spTree>
    <p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:t>Brand Architecture Slide</a:t></a:r></a:p></p:txBody></p:sp>
    <p:pic><p:nvPicPr><p:cNvPr id="2" name="Chart"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId1"/></p:blipFill><p:spPr/></p:pic>
  </p:spTree></p:cSld>
</p:sld>"#;
    write_zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", pres_rels.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
        ("ppt/presentation.xml", pres.as_bytes()),
        ("ppt/slides/slide1.xml", slide.as_bytes()),
        ("ppt/media/image1.png", png_bytes),
    ])
}

// ---------------------------------------------------------------------------
// Milestone 3 Real OCR & Visual Document Intelligence Tests
// ---------------------------------------------------------------------------

#[test]
fn m3_ocr_engine_status_reports_only_installed_models() {
    let provider = TesseractLocalOcr::default();
    let st = provider.status(0);
    assert!(st.available, "Bundled Tesseract must be available: {:?}", st);
    assert!(st.pdfium_available, "Bundled PDFium must be available: {:?}", st);
    let codes: Vec<&str> = st.installed_languages.iter().map(|l| l.code.as_str()).collect();
    assert!(codes.contains(&"eng"), "eng must be installed, got {:?}", codes);
    assert!(codes.contains(&"ara"), "ara must be installed, got {:?}", codes);

    // Requesting an uninstalled language must fail honestly
    let dummy_img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_pixel(64, 64, Rgb([255, 255, 255]));
    let mut png = Vec::new();
    dummy_img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let err = provider.ocr_image_bytes(
        &png,
        &OcrRunConfig {
            languages: vec!["zzz_nonexistent".to_string()],
            ..Default::default()
        },
        None,
    );
    assert!(err.is_err(), "Missing language model must return explicit error");
    println!("[PASS] Engine status: {} | PDFium=true | langs={:?}", st.version.unwrap_or_default(), codes);
}

#[test]
fn m3_english_arabic_and_mixed_scanned_pdfs_with_ocr_and_cache() {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("ocr_cache.db")).unwrap());
    let assets_root = dir.path().join("assets");

    // 1. English scanned PDF
    let eng_jpg = dir.path().join("eng.jpg");
    render_text_image_windows(
        &eng_jpg,
        1200,
        500,
        &[
            ("MD Forge Local OCR Verification", "Arial", 46.0, false),
            ("Offline Tesseract extracts clean Unicode Markdown.", "Arial", 32.0, false),
        ],
        "Jpeg",
    );
    let eng_pdf = dir.path().join("scanned_eng.pdf");
    fs::write(&eng_pdf, build_pdf_with_pages(&[(None, Some(&fs::read(&eng_jpg).unwrap()), 1200, 500)])).unwrap();

    // Verify NativeOnly does NOT run OCR and warns honestly
    let native_doc = convert_file(
        eng_pdf.to_str().unwrap(),
        &ConvertOptions {
            ocr: OcrOptions {
                enabled: false,
                pdf_strategy: PdfOcrStrategy::NativeOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .unwrap();
    assert!(!native_doc.pdf_inspection.as_ref().unwrap().ocr_performed);
    assert!(native_doc.warnings.iter().any(|w| w.code == "PDF_NEEDS_OCR"));

    // Now run ScannedOnly with eng OCR
    let t0 = Instant::now();
    let eng_doc = convert_file(
        eng_pdf.to_str().unwrap(),
        &ConvertOptions {
            assets_root: Some(&assets_root),
            cache_db: Some(db.clone()),
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["eng".to_string()],
                quality: OcrQuality::Balanced,
                pdf_strategy: PdfOcrStrategy::ScannedOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("English scanned PDF OCR failed");
    let eng_ms = t0.elapsed().as_millis();
    assert!(eng_doc.markdown.to_lowercase().contains("forge"), "ENG OCR output:\n{}", eng_doc.markdown);
    assert!(eng_doc.markdown.to_lowercase().contains("unicode"), "ENG OCR output:\n{}", eng_doc.markdown);
    let rep = eng_doc.conversion_report.as_ref().unwrap();
    assert_eq!(rep.ocr_pages, 1);
    assert!(rep.average_ocr_confidence.unwrap_or(0.0) > 60.0);
    println!("[PASS] English scanned PDF OCR in {}ms | conf={:?}%", eng_ms, rep.average_ocr_confidence);

    // 2. Arabic scanned PDF
    let ara_jpg = dir.path().join("ara.jpg");
    render_text_image_windows(
        &ara_jpg,
        1200,
        450,
        &[
            ("تقرير تقني محلي", "Arial", 54.0, true),
            ("معالجة المستندات بدون اتصال سحابي", "Arial", 38.0, true),
        ],
        "Jpeg",
    );
    let ara_pdf = dir.path().join("scanned_ara.pdf");
    fs::write(&ara_pdf, build_pdf_with_pages(&[(None, Some(&fs::read(&ara_jpg).unwrap()), 1200, 450)])).unwrap();

    let t1 = Instant::now();
    let ara_doc = convert_file(
        ara_pdf.to_str().unwrap(),
        &ConvertOptions {
            assets_root: Some(&assets_root),
            cache_db: Some(db.clone()),
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["ara".to_string()],
                quality: OcrQuality::Balanced,
                pdf_strategy: PdfOcrStrategy::ScannedOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("Arabic scanned PDF OCR failed");
    let ara_ms = t1.elapsed().as_millis();
    let arabic_char_count = ara_doc
        .markdown
        .chars()
        .filter(|c| ('\u{0600}'..='\u{06FF}').contains(c))
        .count();
    assert!(
        arabic_char_count >= 12,
        "Expected Arabic Unicode chars in OCR output, got {}:\n{}",
        arabic_char_count,
        ara_doc.markdown
    );
    println!(
        "[PASS] Arabic scanned PDF OCR in {}ms | {} Arabic chars | conf={:?}%",
        ara_ms,
        arabic_char_count,
        ara_doc.conversion_report.as_ref().unwrap().average_ocr_confidence
    );

    // 3. Mixed English + Arabic scanned PDF
    let mix_jpg = dir.path().join("mixed.jpg");
    render_text_image_windows(
        &mix_jpg,
        1200,
        520,
        &[
            ("Project Report 2026", "Arial", 44.0, false),
            ("ملخص الأداء السنوي", "Arial", 48.0, true),
        ],
        "Jpeg",
    );
    let mix_pdf = dir.path().join("scanned_mixed.pdf");
    fs::write(&mix_pdf, build_pdf_with_pages(&[(None, Some(&fs::read(&mix_jpg).unwrap()), 1200, 520)])).unwrap();

    let mix_doc = convert_file(
        mix_pdf.to_str().unwrap(),
        &ConvertOptions {
            assets_root: Some(&assets_root),
            cache_db: Some(db.clone()),
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["eng".to_string(), "ara".to_string()],
                quality: OcrQuality::Balanced,
                pdf_strategy: PdfOcrStrategy::ScannedOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("Mixed EN+AR PDF OCR failed");
    let has_en = mix_doc.markdown.to_lowercase().contains("report") || mix_doc.markdown.to_lowercase().contains("project");
    let has_ar = mix_doc.markdown.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
    assert!(has_en && has_ar, "Mixed OCR must preserve both English and Arabic:\n{}", mix_doc.markdown);
    println!("[PASS] Mixed EN+AR scanned PDF OCR | has_en={} | has_ar={}", has_en, has_ar);

    // 4. Verify SQLite OCR cache hit on repeated run
    assert!(db.count_ocr_cache().unwrap() >= 3);
    let t_cached = Instant::now();
    let cached_doc = convert_file(
        eng_pdf.to_str().unwrap(),
        &ConvertOptions {
            assets_root: Some(&assets_root),
            cache_db: Some(db.clone()),
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["eng".to_string()],
                quality: OcrQuality::Balanced,
                pdf_strategy: PdfOcrStrategy::ScannedOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .unwrap();
    let cached_ms = t_cached.elapsed().as_millis();
    assert!(cached_doc.markdown.contains("cached"), "Expected cached marker:\n{}", cached_doc.markdown);
    println!("[PASS] OCR cache verified | cold={}ms -> cached={}ms", eng_ms, cached_ms);
}

#[test]
fn m3_mixed_native_and_visual_pdf_dedup_and_full_visual_mode() {
    let dir = TempDir::new().unwrap();
    let assets_root = dir.path().join("assets");
    let chart_png = dir.path().join("chart.png");
    render_chart_png(&chart_png);
    let chart_jpg_path = dir.path().join("chart.jpg");
    image::open(&chart_png)
        .unwrap()
        .to_rgb8()
        .save_with_format(&chart_jpg_path, image::ImageFormat::Jpeg)
        .unwrap();
    let chart_jpg = fs::read(&chart_jpg_path).unwrap();

    // Mixed PDF: page 1 has native text + embedded chart image; page 2 is scanned English image
    let scan_jpg = dir.path().join("scan_p2.jpg");
    render_text_image_windows(&scan_jpg, 1000, 400, &[("Appendix Scanned Note", "Arial", 44.0, false)], "Jpeg");
    let scan_bytes = fs::read(&scan_jpg).unwrap();

    let pdf_path = dir.path().join("mixed_visual.pdf");
    fs::write(
        &pdf_path,
        build_pdf_with_pages(&[
            (Some("Executive Summary Native Header"), Some(&chart_jpg), 900, 500),
            (None, Some(&scan_bytes), 1000, 400),
        ]),
    )
    .unwrap();

    // FullVisual + ScannedOnly OCR
    let doc = convert_file(
        pdf_path.to_str().unwrap(),
        &ConvertOptions {
            visual_mode: VisualMode::FullVisual,
            assets_root: Some(&assets_root),
            output_dir: Some(&dir.path().join("out")),
            write_individual_file: true,
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["eng".to_string()],
                quality: OcrQuality::Fast,
                pdf_strategy: PdfOcrStrategy::ScannedOnly,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("Mixed visual PDF conversion failed");

    assert!(doc.markdown.contains("Executive Summary Native Header"), "Native text must be preserved:\n{}", doc.markdown);
    assert!(
        doc.markdown.to_lowercase().contains("appendix"),
        "Scanned page 2 must be OCR'd.\nMARKDOWN:\n{}\nWARNINGS:\n{:#?}\nINSPECTION:\n{:#?}",
        doc.markdown,
        doc.warnings,
        doc.pdf_inspection
    );
    assert!(doc.assets.iter().any(|a| a.filename == "page-001-image-001.png"), "Embedded chart must be extracted");
    assert!(doc.assets.iter().any(|a| a.filename == "page-001-full.png"), "Full page render must exist in FullVisual mode");
    let rep = doc.conversion_report.as_ref().unwrap();
    assert_eq!(rep.total_pages, 2);
    assert!(rep.extracted_images_count >= 3);

    // Check individual output folder contains co-located assets/ directory
    let out_md = Path::new(doc.output_path.as_ref().unwrap());
    assert!(out_md.exists());
    assert!(out_md.parent().unwrap().join("assets").join("page-001-image-001.png").exists());

    // Deduplication check
    let merged = PdfInspectorEngine::merge_native_and_ocr(
        "Executive Summary Native Header",
        "Executive Summary Native Header\nUnique Diagram Caption",
    );
    assert!(!merged.contains("Executive Summary Native Header"));
    assert!(merged.contains("Unique Diagram Caption"));
    println!("[PASS] Mixed visual PDF + FullVisual + deduplication | {} assets", doc.assets.len());
}

#[test]
fn m3_standalone_png_jpeg_tiff_opt_in_ocr() {
    let dir = TempDir::new().unwrap();
    let assets_root = dir.path().join("assets");

    for (fname, fmt) in [("sample.png", "Png"), ("sample.jpg", "Jpeg"), ("sample.tiff", "Tiff")] {
        let img_path = dir.path().join(fname);
        render_text_image_windows(&img_path, 950, 320, &[("Invoice Total 1250 USD", "Arial", 42.0, false)], fmt);

        // OCR disabled (default opt-in): must NOT fake OCR
        let off_doc = convert_file(
            img_path.to_str().unwrap(),
            &ConvertOptions {
                visual_mode: VisualMode::TextAndImages,
                assets_root: Some(&assets_root),
                ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
            },
        )
        .unwrap();
        assert!(off_doc.warnings.iter().any(|w| w.code == "OCR_DISABLED_FOR_IMAGE"));
        assert!(!off_doc.markdown.contains("1250"));

        // OCR enabled
        let on_doc = convert_file(
            img_path.to_str().unwrap(),
            &ConvertOptions {
                visual_mode: VisualMode::TextAndImages,
                assets_root: Some(&assets_root),
                ocr: OcrOptions {
                    enabled: true,
                    languages: vec!["eng".to_string()],
                    quality: OcrQuality::Balanced,
                    ..Default::default()
                },
                ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
            },
        )
        .unwrap();
        assert!(on_doc.markdown.contains("1250"), "{} OCR failed:\n{}", fname, on_doc.markdown);
        assert_eq!(on_doc.assets.len(), 1);
        println!("[PASS] Standalone {} opt-in OFF & ON verified", fname);
    }
}

#[test]
fn m3_docx_and_pptx_embedded_images_and_context_pack_assets() {
    let dir = TempDir::new().unwrap();
    let assets_root = dir.path().join("assets");
    let chart_png = dir.path().join("diagram.png");
    render_chart_png(&chart_png);
    let png_bytes = fs::read(&chart_png).unwrap();

    // DOCX with embedded image + OCR embedded images
    let docx_path = dir.path().join("spec_with_image.docx");
    fs::write(&docx_path, build_docx_with_image(&png_bytes)).unwrap();
    let docx_doc = convert_file(
        docx_path.to_str().unwrap(),
        &ConvertOptions {
            visual_mode: VisualMode::TextAndImages,
            assets_root: Some(&assets_root),
            ocr: OcrOptions {
                enabled: true,
                languages: vec!["eng".to_string()],
                ocr_embedded_images: true,
                ..Default::default()
            },
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("DOCX with image failed");
    assert_eq!(docx_doc.format, DocumentFormat::Docx);
    assert!(docx_doc.markdown.contains("Design Specification"));
    assert_eq!(docx_doc.assets.len(), 1);
    assert!(docx_doc.markdown.contains("assets/image-001.png"));
    assert!(
        docx_doc.markdown.to_lowercase().contains("quarterly revenue"),
        "Expected OCR text from embedded DOCX chart:\n{}",
        docx_doc.markdown
    );

    // PPTX with embedded image
    let pptx_path = dir.path().join("deck_with_image.pptx");
    fs::write(&pptx_path, build_pptx_with_image(&png_bytes)).unwrap();
    let pptx_doc = convert_file(
        pptx_path.to_str().unwrap(),
        &ConvertOptions {
            visual_mode: VisualMode::TextAndImages,
            assets_root: Some(&assets_root),
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("PPTX with image failed");
    assert_eq!(pptx_doc.format, DocumentFormat::Pptx);
    assert!(pptx_doc.markdown.contains("Brand Architecture Slide"));
    assert_eq!(pptx_doc.assets.len(), 1);

    // Context Packager WITH assets=true (verify collision namespacing & ../assets/ rewrite in chunks + ZIP)
    let out_dir = dir.path().join("packs");
    fs::create_dir_all(&out_dir).unwrap();
    let req_with = PackPreviewRequest {
        pack_name: "VisualPack".to_string(),
        documents: vec![
            PackDocumentInput { id: docx_doc.id.clone(), exclude_headings: vec![] },
            PackDocumentInput { id: pptx_doc.id.clone(), exclude_headings: vec![] },
        ],
        combine_documents: true,
        include_full_document: true,
        include_assets: true,
        config: ChunkConfig {
            max_tokens: 8000,
            overlap_tokens: 0,
            tokenizer: TokenizerMode::Cl100kBase,
            repeat_table_headers: true,
            preserve_heading_context: true,
        },
    };
    let preview_with = build_pack_preview(
        &req_with,
        &[(docx_doc.clone(), vec![]), (pptx_doc.clone(), vec![])],
    )
    .unwrap();
    assert_eq!(preview_with.assets.len(), 2, "Colliding image-001.png across 2 docs must be namespaced!");
    assert!(preview_with.chunks[0].content.contains("../assets/"), "Chunk must rewrite links to ../assets/");
    assert!(preview_with.index_markdown.contains("## Visual Assets"));

    let exp_with = export_pack(
        &PackExportRequest {
            preview_request: req_with,
            output_dir: out_dir.to_string_lossy().to_string(),
            export_zip: true,
            export_folder: true,
        },
        &preview_with,
        &out_dir,
    )
    .unwrap();
    let zf = fs::File::open(exp_with.zip_path.unwrap()).unwrap();
    let za = ZipArchive::new(zf).unwrap();
    let names: Vec<String> = (0..za.len())
        .map(|i| za.name_for_index(i).unwrap().unwrap().to_string())
        .collect();
    assert!(names.iter().any(|n| n.ends_with("/INDEX.md")));
    assert!(names.iter().any(|n| n.ends_with("/manifest.json")));
    assert!(names.iter().any(|n| n.ends_with("/FULL_DOCUMENT.md")));
    assert!(names.iter().filter(|n| n.contains("/assets/") && n.ends_with(".png")).count() == 2);

    // Context Packager WITH assets=false (zero broken image links!)
    let req_without = PackPreviewRequest {
        pack_name: "TextOnlyPack".to_string(),
        documents: vec![PackDocumentInput { id: docx_doc.id.clone(), exclude_headings: vec![] }],
        combine_documents: true,
        include_full_document: true,
        include_assets: false,
        config: ChunkConfig {
            max_tokens: 8000,
            overlap_tokens: 0,
            tokenizer: TokenizerMode::Cl100kBase,
            repeat_table_headers: true,
            preserve_heading_context: true,
        },
    };
    let preview_without = build_pack_preview(&req_without, &[(docx_doc, vec![])]).unwrap();
    assert_eq!(preview_without.assets.len(), 0);
    assert!(!preview_without.chunks[0].content.contains("assets/image-001.png"));
    assert!(preview_without.chunks[0].content.contains("Visual asset omitted"));
    println!("[PASS] DOCX/PPTX embedded images + Context Packager assets ON/OFF + ZIP integrity verified");
}
