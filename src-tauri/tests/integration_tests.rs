use std::fs;
use std::io::Write;
use std::path::Path;

use md_forge_lib::chunker::chunk_markdown;
use md_forge_lib::cleaner::apply_profile;
use md_forge_lib::db::Database;
use md_forge_lib::engine::EngineRegistry;
use md_forge_lib::markdown::has_unclosed_code_fence;
use md_forge_lib::models::{
    ChunkConfig, ConversionProfile, DocumentFormat, PackExportRequest, PackPreviewRequest,
    TokenizerMode,
};
use md_forge_lib::packager::{build_pack_preview, export_pack};
use md_forge_lib::pipeline::{convert_file, ConvertOptions};
use md_forge_lib::tokenizer::count_tokens;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

// ---------------------------------------------------------------------------
// Real Binary Fixture Builders (zero mocked converters!)
// ---------------------------------------------------------------------------

/// Build a valid PDF 1.4 containing real extractable text lines.
fn build_text_pdf(lines: &[&str]) -> Vec<u8> {
    let mut content = String::from("BT\n/F1 18 Tf\n72 740 Td\n");
    for (idx, line) in lines.iter().enumerate() {
        let escaped = line.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
        if idx == 0 {
            content.push_str(&format!("({}) Tj\n", escaped));
            content.push_str("/F1 11 Tf\n0 -28 Td\n");
        } else {
            content.push_str(&format!("({}) Tj\n0 -16 Td\n", escaped));
        }
    }
    content.push_str("ET\n");
    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n".to_string(),
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content.len(),
            content
        ),
        "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_string(),
    ];
    assemble_pdf(&objects)
}

/// Build a valid PDF 1.4 simulating a scanned image-only page (full-page Image XObject, zero text ops).
fn build_scanned_pdf() -> Vec<u8> {
    // Minimal 1x1 white RGB raw image stretched to fill the page
    let img_bytes = b"\xFF\xFF\xFF";
    let content = "q\n612 0 0 792 0 0 cm\n/Im1 Do\nQ\n";
    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>\nendobj\n".to_string(),
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content.len(),
            content
        ),
        format!(
            "5 0 obj\n<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
            img_bytes.len()
        ),
    ];
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = vec![0usize];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
        if i == 4 {
            pdf.extend_from_slice(img_bytes);
            pdf.extend_from_slice(b"\nendstream\nendobj\n");
        }
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in &offsets[1..] {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len(),
            xref_pos
        )
        .as_bytes(),
    );
    pdf
}

fn assemble_pdf(objects: &[String]) -> Vec<u8> {
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = vec![0usize];
    for obj in objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in &offsets[1..] {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len(),
            xref_pos
        )
        .as_bytes(),
    );
    pdf
}

fn write_zip_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            zw.start_file(*name, opts).expect("start zip entry");
            zw.write_all(data).expect("write zip entry");
        }
        zw.finish().expect("finish zip");
    }
    buf.into_inner()
}

/// Build a real minimal DOCX with headings, paragraph, and table.
fn build_docx_bytes() -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let word_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style>
</w:styles>"#;

    let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Quarterly Strategy Report</w:t></w:r></w:p>
    <w:p><w:r><w:t>MD Forge extracts headings and tables locally with Rust.</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Regional Metrics</w:t></w:r></w:p>
    <w:tbl>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Region</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Revenue</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>EMEA</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>$4.2M</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr/>
  </w:body>
</w:document>"#;

    write_zip_entries(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/_rels/document.xml.rels", word_rels.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/document.xml", document.as_bytes()),
    ])
}

/// Build a real minimal XLSX workbook with two worksheets.
fn build_xlsx_bytes() -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
</Types>"#;

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let wb_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
</Relationships>"#;

    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Summary" sheetId="1" r:id="rId1"/>
    <sheet name="Details" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#;

    let shared_strings = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="4" uniqueCount="4">
  <si><t>Product</t></si>
  <si><t>Units</t></si>
  <si><t>Widget Alpha</t></si>
  <si><t>North Region</t></si>
</sst>"#;

    let sheet1 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
    <row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>420</v></c></row>
  </sheetData>
</worksheet>"#;

    let sheet2 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="s"><v>3</v></c><c r="B1"><v>99</v></c></row>
  </sheetData>
</worksheet>"#;

    write_zip_entries(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("xl/_rels/workbook.xml.rels", wb_rels.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/sharedStrings.xml", shared_strings.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
        ("xl/worksheets/sheet2.xml", sheet2.as_bytes()),
    ])
}

/// Build a real minimal PPTX presentation with two slides.
fn build_pptx_bytes() -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    let pres_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#;

    let presentation = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
  </p:sldIdLst>
</p:presentation>"#;

    let slide1 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:t>Architecture Overview</a:t></a:r></a:p></p:txBody></p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    let slide2 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:t>Deployment Roadmap</a:t></a:r></a:p></p:txBody></p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    write_zip_entries(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", pres_rels.as_bytes()),
        ("ppt/presentation.xml", presentation.as_bytes()),
        ("ppt/slides/slide1.xml", slide1.as_bytes()),
        ("ppt/slides/slide2.xml", slide2.as_bytes()),
    ])
}

// ---------------------------------------------------------------------------
// Integration Tests
// ---------------------------------------------------------------------------

#[test]
fn converts_text_based_pdf_with_page_refs() {
    let dir = TempDir::new().unwrap();
    let pdf_path = dir.path().join("report.pdf");
    let bytes = build_text_pdf(&[
        "Annual Engineering Report",
        "This document describes our Rust-first architecture.",
        "All conversions execute locally without cloud calls.",
    ]);
    fs::write(&pdf_path, bytes).unwrap();

    let doc = convert_file(
        pdf_path.to_str().unwrap(),
        &ConvertOptions {
            output_dir: Some(dir.path()),
            write_individual_file: true,
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("text PDF conversion should succeed");

    assert_eq!(doc.format, DocumentFormat::Pdf);
    assert_eq!(doc.engine_name, "pdf-inspector");
    assert!(doc.markdown.contains("Annual Engineering Report"));
    assert!(doc.markdown.contains("Rust-first architecture"));
    assert!(doc.page_references.contains(&1));
    assert!(doc.pdf_inspection.is_some());
    assert!(!doc.pdf_inspection.unwrap().ocr_performed);
    assert!(doc.output_path.as_ref().map(|p| Path::new(p).exists()).unwrap_or(false));
}

#[test]
fn detects_scanned_pdf_honestly_without_faking_ocr() {
    let dir = TempDir::new().unwrap();
    let pdf_path = dir.path().join("scanned.pdf");
    fs::write(&pdf_path, build_scanned_pdf()).unwrap();

    let doc = convert_file(
        pdf_path.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Faithful, TokenizerMode::Cl100kBase),
    )
    .expect("scanned PDF should return inspection report instead of silent failure");

    let insp = doc.pdf_inspection.expect("pdf inspection must be present");
    assert!(!insp.ocr_performed, "OCR must NEVER be falsely reported as performed");
    assert!(
        !insp.scanned_pages.is_empty(),
        "scanned page must be detected, got {:?}",
        insp
    );
    assert!(
        doc.warnings.iter().any(|w| w.code == "PDF_NEEDS_OCR"),
        "expected PDF_NEEDS_OCR warning, got {:?}",
        doc.warnings
    );
}

#[test]
fn converts_docx_with_headings_and_table() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("strategy.docx");
    fs::write(&path, build_docx_bytes()).unwrap();

    let doc = convert_file(
        path.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::O200kBase),
    )
    .expect("DOCX conversion should succeed");

    assert_eq!(doc.format, DocumentFormat::Docx);
    assert_eq!(doc.engine_name, "anydoc");
    assert!(doc.markdown.contains("Quarterly Strategy Report"));
    assert!(doc.markdown.contains("Regional Metrics"));
    assert!(doc.markdown.contains("EMEA"));
    assert!(doc.markdown.contains("$4.2M"));
    assert!(doc.markdown.contains('|'), "expected GFM table syntax");
    assert!(doc.tokens.final_tokens > 0);
}

#[test]
fn converts_xlsx_with_multiple_sheets() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("metrics.xlsx");
    fs::write(&path, build_xlsx_bytes()).unwrap();

    let doc = convert_file(
        path.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Faithful, TokenizerMode::Cl100kBase),
    )
    .expect("XLSX conversion should succeed");

    assert_eq!(doc.format, DocumentFormat::Xlsx);
    assert!(doc.markdown.contains("Summary"));
    assert!(doc.markdown.contains("Details"));
    assert!(doc.markdown.contains("Widget Alpha"));
    assert!(doc.markdown.contains("420"));
    assert!(doc.markdown.contains("North Region"));
}

#[test]
fn converts_pptx_with_multiple_slides() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("deck.pptx");
    fs::write(&path, build_pptx_bytes()).unwrap();

    let doc = convert_file(
        path.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Faithful, TokenizerMode::Cl100kBase),
    )
    .expect("PPTX conversion should succeed");

    assert_eq!(doc.format, DocumentFormat::Pptx);
    assert!(doc.markdown.contains("Architecture Overview"));
    assert!(doc.markdown.contains("Deployment Roadmap"));
}

#[test]
fn converts_csv_html_json_xml_txt_md() {
    let dir = TempDir::new().unwrap();
    let opts = ConvertOptions {
        include_metadata_frontmatter: true,
        ..ConvertOptions::simple(ConversionProfile::AiReady, TokenizerMode::Cl100kBase)
    };

    // CSV
    let csv = dir.path().join("data.csv");
    fs::write(&csv, "Name,Score\nAlice,95\nBob,88\n").unwrap();
    let d_csv = convert_file(csv.to_str().unwrap(), &opts).unwrap();
    assert_eq!(d_csv.format, DocumentFormat::Csv);
    assert!(d_csv.markdown.contains("Alice") && d_csv.markdown.contains("95"));
    assert!(d_csv.markdown.starts_with("---\n"), "AI-ready profile adds frontmatter");

    // HTML (must strip <script> and <style>)
    let html = dir.path().join("page.html");
    fs::write(
        &html,
        "<html><head><style>body{color:red}</style><script>alert(1)</script></head><body><h1>Title</h1><p>Hello world</p></body></html>",
    )
    .unwrap();
    let d_html = convert_file(html.to_str().unwrap(), &opts).unwrap();
    assert!(d_html.markdown.contains("# Title"));
    assert!(d_html.markdown.contains("Hello world"));
    assert!(!d_html.markdown.contains("alert(1)"), "script tags must be stripped");

    // JSON
    let json = dir.path().join("config.json");
    fs::write(&json, r#"{"service":"md-forge","offline":true}"#).unwrap();
    let d_json = convert_file(json.to_str().unwrap(), &opts).unwrap();
    assert!(d_json.markdown.contains("```json"));
    assert!(d_json.markdown.contains("md-forge"));

    // XML
    let xml = dir.path().join("note.xml");
    fs::write(&xml, "<root><item>Alpha</item></root>").unwrap();
    let d_xml = convert_file(xml.to_str().unwrap(), &opts).unwrap();
    assert!(d_xml.markdown.contains("```xml"));
    assert!(d_xml.markdown.contains("Alpha"));

    // TXT
    let txt = dir.path().join("notes.txt");
    fs::write(&txt, "Plain text line 1\nPlain text line 2\n").unwrap();
    let d_txt = convert_file(txt.to_str().unwrap(), &opts).unwrap();
    assert!(d_txt.markdown.contains("Plain text line 1"));
}

#[test]
fn handles_empty_corrupted_and_unsupported_files() {
    let dir = TempDir::new().unwrap();
    let registry = EngineRegistry::new();

    // Empty supported file
    let empty_md = dir.path().join("empty.md");
    fs::write(&empty_md, b"").unwrap();
    let (fmt, out) = registry.convert_bytes(&empty_md, b"").unwrap();
    assert_eq!(fmt, DocumentFormat::Markdown);
    assert!(out.warnings.iter().any(|w| w.code == "EMPTY_FILE"));

    // Corrupted PDF
    let bad_pdf = dir.path().join("corrupt.pdf");
    let bad_pdf_bytes = b"%PDF-1.4 this is corrupted garbage";
    fs::write(&bad_pdf, bad_pdf_bytes).unwrap();
    assert!(registry.convert_bytes(&bad_pdf, bad_pdf_bytes).is_err());

    // Corrupted DOCX
    let bad_docx = dir.path().join("corrupt.docx");
    let bad_docx_bytes = b"PK\x03\x04 not a real zip";
    fs::write(&bad_docx, bad_docx_bytes).unwrap();
    assert!(registry.convert_bytes(&bad_docx, bad_docx_bytes).is_err());

    // Unsupported format
    let bin = dir.path().join("binary.xyz999");
    let bin_bytes = b"\x00\x01\x02\x03\x04\x05";
    fs::write(&bin, bin_bytes).unwrap();
    assert!(registry.convert_bytes(&bin, bin_bytes).is_err());
}

#[test]
fn converts_zip_archive_and_blocks_zip_slip() {
    let dir = TempDir::new().unwrap();
    let docx = build_docx_bytes();
    let zip_bytes = write_zip_entries(&[
        ("docs/strategy.docx", &docx),
        ("notes.csv", b"ColA,ColB\n1,2\n"),
        ("../evil.txt", b"should never be extracted"),
        ("ignored.bin", b"\x00\x01\x02"),
    ]);
    let zip_path = dir.path().join("bundle.zip");
    fs::write(&zip_path, zip_bytes).unwrap();

    let doc = convert_file(
        zip_path.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase),
    )
    .expect("ZIP conversion should succeed");

    assert_eq!(doc.format, DocumentFormat::Zip);
    assert!(doc.markdown.contains("Quarterly Strategy Report"));
    assert!(doc.markdown.contains("ColA"));
    assert!(!doc.markdown.contains("should never be extracted"));
    assert!(doc.warnings.iter().any(|w| w.code == "ZIP_PATH_SKIPPED"));
    assert!(doc.archived_children.len() >= 2);
}

#[test]
fn chunks_long_tables_with_repeated_headers_and_preserves_code_fences() {
    // 1. Long table requiring splitting
    let mut table_md = String::from("# Financial Ledger\n\n| Account | Category | Description | Amount |\n| --- | --- | --- | --- |\n");
    for i in 0..80 {
        table_md.push_str(&format!(
            "| ACC-{:04} | Operations | Detailed recurring line item description number {} for testing | ${}.00 |\n",
            i,
            i,
            i * 125
        ));
    }
    let cfg = ChunkConfig {
        max_tokens: 350,
        overlap_tokens: 0,
        tokenizer: TokenizerMode::Cl100kBase,
        repeat_table_headers: true,
        preserve_heading_context: true,
    };
    let (chunks, _) = chunk_markdown("doc1", "ledger.md", &table_md, &cfg, 0);
    assert!(chunks.len() >= 3, "expected multiple chunks, got {}", chunks.len());
    let repeated = chunks.iter().filter(|c| c.repeated_table_header).count();
    assert!(repeated >= 1, "expected repeated table headers in subsequent chunks");
    // Verify no row dropped
    let combined_all: String = chunks.iter().map(|c| c.content.as_str()).collect::<Vec<_>>().join("\n");
    for i in 0..80 {
        assert!(
            combined_all.contains(&format!("ACC-{:04}", i)),
            "row ACC-{:04} was silently omitted!",
            i
        );
    }

    // 2. Oversized fenced code block must stay intact and be flagged
    let mut code_md = String::from("# Big Script\n\n```rust\n");
    for i in 0..120 {
        code_md.push_str(&format!("let value_{} = compute_something_important({});\n", i, i));
    }
    code_md.push_str("```\n");
    let (code_chunks, code_warnings) = chunk_markdown("doc2", "script.md", &code_md, &cfg, 0);
    assert!(!code_warnings.is_empty(), "expected oversized block warning");
    for c in &code_chunks {
        assert!(
            !has_unclosed_code_fence(&c.content),
            "chunk {} split inside a fenced code block!",
            c.filename
        );
    }
    assert!(code_chunks.iter().any(|c| c.oversized));
}

#[test]
fn cleans_deterministically_and_preserves_meaning() {
    let raw = "# Heading\r\n\r\n\r\n\r\nCONFIDENTIAL HEADER\n\nReal sentence one.\n\nCONFIDENTIAL HEADER\n\nReal sentence two.\n\nCONFIDENTIAL HEADER\n\nReal sentence three.\n\nCONFIDENTIAL HEADER\n\nPage 1 of 4\nPage 2 of 4\nPage 3 of 4\nPage 4 of 4\n";
    let (faithful, _) = apply_profile(raw, ConversionProfile::Faithful);
    assert!(faithful.contains("Page 2 of 4"));

    let (cleaned, notes) = apply_profile(raw, ConversionProfile::Clean);
    assert!(!notes.is_empty());
    assert!(cleaned.contains("Real sentence one."));
    assert!(cleaned.contains("Real sentence two."));
    assert!(cleaned.contains("Real sentence three."));
    assert!(!cleaned.contains("\n\n\n"));
    assert!(!cleaned.contains("Page 2 of 4"));
}

#[test]
fn tokenizer_modes_and_pack_zip_export_and_sqlite_persistence() {
    let sample = "MD Forge converts complex Office documents and PDFs into clean, structured Markdown locally in Rust.";
    let t_cl = count_tokens(sample, TokenizerMode::Cl100kBase);
    let t_o2 = count_tokens(sample, TokenizerMode::O200kBase);
    let t_ap = count_tokens(sample, TokenizerMode::Approximate);
    assert!(t_cl > 5 && t_o2 > 5 && t_ap > 5);

    let dir = TempDir::new().unwrap();
    let src = dir.path().join("handbook.md");
    fs::write(
        &src,
        "# Handbook\n\n## Intro\n\nWelcome to MD Forge.\n\n## Exclude Me\n\nLegacy notes.\n\n## Architecture\n\nBuilt on Tauri 2 and Rust.\n",
    )
    .unwrap();

    let doc = convert_file(
        src.to_str().unwrap(),
        &ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase),
    )
    .unwrap();

    // SQLite round-trip (real file-backed WAL database)
    let db = Database::open(&dir.path().join("md_forge_test.db")).unwrap();
    db.upsert_document(&doc).unwrap();
    let loaded = db.get_document(&doc.id).unwrap();
    assert_eq!(loaded.filename, "handbook.md");
    let stats = db.dashboard_stats().unwrap();
    assert_eq!(stats.total_documents, 1);

    // Pack preview with excluded heading
    let preview_req = PackPreviewRequest {
        pack_name: "Handbook Pack".to_string(),
        documents: vec![md_forge_lib::models::PackDocumentInput {
            id: doc.id.clone(),
            exclude_headings: vec!["Exclude Me".to_string()],
        }],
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
    let preview = build_pack_preview(&preview_req, &[(loaded, vec!["Exclude Me".to_string()])]).unwrap();
    assert!(preview.index_markdown.contains("# AI Context Pack"));
    assert!(preview.chunks.iter().all(|c| !c.content.contains("Legacy notes.")));
    assert!(preview.chunks.iter().any(|c| c.content.contains("Tauri 2 and Rust")));

    let out_dir = dir.path().join("exports");
    fs::create_dir_all(&out_dir).unwrap();
    let exported = export_pack(
        &PackExportRequest {
            preview_request: preview_req,
            output_dir: out_dir.to_string_lossy().to_string(),
            export_zip: true,
            export_folder: true,
        },
        &preview,
        &out_dir,
    )
    .unwrap();

    let folder = Path::new(exported.folder_path.as_ref().unwrap());
    assert!(folder.join("INDEX.md").exists());
    assert!(folder.join("manifest.json").exists());
    assert!(folder.join("FULL_DOCUMENT.md").exists());
    assert!(folder.join("chunks").is_dir());

    // Verify ZIP preserves folder structure
    let zip_file = fs::File::open(exported.zip_path.as_ref().unwrap()).unwrap();
    let mut za = ZipArchive::new(zip_file).unwrap();
    let names: Vec<String> = (0..za.len())
        .map(|i| za.by_index(i).unwrap().name().unwrap().to_string())
        .collect();
    assert!(names.iter().any(|n| n.ends_with("/INDEX.md")));
    assert!(names.iter().any(|n| n.ends_with("/manifest.json")));
    assert!(names.iter().any(|n| n.contains("/chunks/")));

    // Clear history verification
    db.clear_history().unwrap();
    assert_eq!(db.dashboard_stats().unwrap().total_documents, 0);
}
