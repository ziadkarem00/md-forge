use std::fs;
use std::io::Write;
use std::path::Path;

use md_forge_lib::chunker::chunk_markdown;
use md_forge_lib::db::Database;
use md_forge_lib::detect::detect_format;
use md_forge_lib::engine::EngineRegistry;
use md_forge_lib::files::{
    resolve_output_md_path, sanitize_filename, slugify, validate_input_file, validate_output_dir,
};
use md_forge_lib::markdown::has_unclosed_code_fence;
use md_forge_lib::models::{
    ChunkConfig, ConversionProfile, DocumentFormat, PackDocumentInput, PackExportRequest,
    PackPreviewRequest, TokenizerMode,
};
use md_forge_lib::packager::{build_pack_preview, export_pack};
use md_forge_lib::pipeline::{convert_file, ConvertOptions};
use md_forge_lib::tokenizer::count_tokens;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn write_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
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

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).expect("read file for sha256");
    let mut h = Sha256::new();
    h.update(&bytes);
    hex::encode(h.finalize())
}

fn convert_opts(profile: ConversionProfile, tokenizer: TokenizerMode) -> ConvertOptions<'static> {
    ConvertOptions::simple(profile, tokenizer)
}

// ---------------------------------------------------------------------------
// Minimal spec-compliant OLE2 Compound File Binary (v3, 512-byte sectors) writer
// Used purely to generate genuine legacy .doc / .xls / .ppt test fixtures.
// ---------------------------------------------------------------------------
fn build_ole2(streams: &[(&str, &[u8])]) -> Vec<u8> {
    const SEC: usize = 512;
    const ENDOFCHAIN: u32 = 0xFFFFFFFE;
    const FREESECT: u32 = 0xFFFFFFFF;
    const FATSECT: u32 = 0xFFFFFFFD;
    const NOSTREAM: u32 = 0xFFFFFFFF;

    // Pad every stream to >= 4096 bytes so we avoid the mini-stream completely (valid MS-CFB v3).
    let mut sector_data: Vec<[u8; SEC]> = Vec::new();
    let mut fat: Vec<u32> = Vec::new();
    let mut stream_meta: Vec<(String, u32, u32)> = Vec::new(); // (name, start_sector, real_size)

    // Sort streams in MS-CFB directory order: shorter name first, then case-insensitive ASCII order.
    let mut sorted_streams: Vec<(&str, &[u8])> = streams.to_vec();
    sorted_streams.sort_by(|(a, _), (b, _)| {
        a.len()
            .cmp(&b.len())
            .then_with(|| a.to_ascii_uppercase().cmp(&b.to_ascii_uppercase()))
    });

    for (name, raw) in &sorted_streams {
        let padded_len = raw.len().max(4096);
        let real_size = padded_len as u32;
        let n_secs = (padded_len + SEC - 1) / SEC;
        let start = sector_data.len() as u32;
        for s in 0..n_secs {
            let mut sec = [0u8; SEC];
            let lo = s * SEC;
            if lo < raw.len() {
                let hi = (lo + SEC).min(raw.len());
                sec[..hi - lo].copy_from_slice(&raw[lo..hi]);
            }
            sector_data.push(sec);
            let next = if s + 1 < n_secs { start + s as u32 + 1 } else { ENDOFCHAIN };
            fat.push(next);
        }
        stream_meta.push((name.to_string(), start, real_size));
    }

    // Directory entries: Root Entry + streams, padded to multiple of 4 (each entry is 128 bytes = 1/4 sector)
    let dir_entries_count = 1 + stream_meta.len();
    let dir_sectors = (dir_entries_count + 3) / 4;
    let dir_start = sector_data.len() as u32;
    let mut dir_bytes = vec![0u8; dir_sectors * SEC];

    let write_dir_entry = |buf: &mut [u8],
                           idx: usize,
                           name: &str,
                           obj_type: u8,
                           color: u8,
                           left: u32,
                           right: u32,
                           child: u32,
                           start_sec: u32,
                           size: u64| {
        let base = idx * 128;
        let utf16: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        for (i, u) in utf16.iter().take(32).enumerate() {
            buf[base + i * 2..base + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        let name_len = (utf16.len().min(32) * 2) as u16;
        buf[base + 64..base + 66].copy_from_slice(&name_len.to_le_bytes());
        buf[base + 66] = obj_type;
        buf[base + 67] = color;
        buf[base + 68..base + 72].copy_from_slice(&left.to_le_bytes());
        buf[base + 72..base + 76].copy_from_slice(&right.to_le_bytes());
        buf[base + 76..base + 80].copy_from_slice(&child.to_le_bytes());
        buf[base + 116..base + 120].copy_from_slice(&start_sec.to_le_bytes());
        buf[base + 120..base + 128].copy_from_slice(&size.to_le_bytes());
    };

    // Simple left-skewed tree for children (cfb accepts valid BST/linear red-black traversal)
    let root_child = if stream_meta.is_empty() { NOSTREAM } else { 1u32 };
    write_dir_entry(&mut dir_bytes, 0, "Root Entry", 5, 1, NOSTREAM, NOSTREAM, root_child, ENDOFCHAIN, 0);
    for (i, (name, start, size)) in stream_meta.iter().enumerate() {
        let entry_idx = i + 1;
        let right = if i + 1 < stream_meta.len() { (i + 2) as u32 } else { NOSTREAM };
        write_dir_entry(&mut dir_bytes, entry_idx, name, 2, 1, NOSTREAM, right, NOSTREAM, *start, *size as u64);
    }

    for s in 0..dir_sectors {
        let mut sec = [0u8; SEC];
        sec.copy_from_slice(&dir_bytes[s * SEC..(s + 1) * SEC]);
        sector_data.push(sec);
        let next = if s + 1 < dir_sectors { dir_start + s as u32 + 1 } else { ENDOFCHAIN };
        fat.push(next);
    }

    // Reserve 1 FAT sector (plenty for 128 entries = up to 64 KB fixtures)
    let fat_sec_idx = sector_data.len() as u32;
    fat.push(FATSECT);
    let mut fat_sec = [0xFFu8; SEC];
    for (i, &val) in fat.iter().enumerate() {
        fat_sec[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
    }
    sector_data.push(fat_sec);

    // Build 512-byte CFB header
    let mut hdr = [0u8; SEC];
    hdr[0..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    hdr[24..26].copy_from_slice(&0x003Eu16.to_le_bytes()); // minor version
    hdr[26..28].copy_from_slice(&0x0003u16.to_le_bytes()); // major version 3
    hdr[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes()); // little-endian
    hdr[30..32].copy_from_slice(&9u16.to_le_bytes());      // sector shift (512)
    hdr[32..34].copy_from_slice(&6u16.to_le_bytes());      // mini sector shift (64)
    hdr[44..48].copy_from_slice(&1u32.to_le_bytes());      // num FAT sectors
    hdr[48..52].copy_from_slice(&dir_start.to_le_bytes()); // first dir sector
    hdr[56..60].copy_from_slice(&4096u32.to_le_bytes());   // mini stream cutoff
    hdr[60..64].copy_from_slice(&ENDOFCHAIN.to_le_bytes());// first mini FAT
    hdr[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes());// first DIFAT
    // DIFAT table starts at offset 76
    hdr[76..80].copy_from_slice(&fat_sec_idx.to_le_bytes());
    for i in 1..109 {
        hdr[76 + i * 4..76 + i * 4 + 4].copy_from_slice(&FREESECT.to_le_bytes());
    }

    let mut out = Vec::with_capacity(SEC * (1 + sector_data.len()));
    out.extend_from_slice(&hdr);
    for s in sector_data {
        out.extend_from_slice(&s);
    }
    out
}

// ---------------------------------------------------------------------------
// Fixture builders for all 11 previously untested formats
// ---------------------------------------------------------------------------

fn build_rtf() -> Vec<u8> {
    br#"{\rtf1\ansi\deff0
{\fonttbl{\f0 Arial;}}
{\stylesheet{\s1 heading 1;}}
\pard\s1\b\fs32 Quarterly Audit Report\b0\fs22\par
\pard MD Forge converts RTF documents locally without Python.\par
\trowd\trgaph108
\cellx2500\cellx5000
\intbl Department\cell Status\cell\row
\intbl Engineering\cell Verified\cell\row
}"#
    .to_vec()
}

fn build_odt() -> Vec<u8> {
    let mimetype = b"application/vnd.oasis.opendocument.text";
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;
    let content = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0">
  <office:body>
    <office:text>
      <text:h text:outline-level="1">ODT Technical Specification</text:h>
      <text:p>This OpenDocument Text file validates heading, list, and table extraction.</text:p>
      <text:list>
        <text:list-item><text:p>Pure Rust parser</text:p></text:list-item>
        <text:list-item><text:p>Zero cloud calls</text:p></text:list-item>
      </text:list>
      <table:table table:name="Summary">
        <table:table-row>
          <table:table-cell><text:p>Component</text:p></table:table-cell>
          <table:table-cell><text:p>State</text:p></table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell><text:p>ODT Engine</text:p></table:table-cell>
          <table:table-cell><text:p>Active</text:p></table:table-cell>
        </table:table-row>
      </table:table>
    </office:text>
  </office:body>
</office:document-content>"#;
    write_zip(&[
        ("mimetype", mimetype),
        ("META-INF/manifest.xml", manifest),
        ("content.xml", content),
    ])
}

fn build_ods() -> Vec<u8> {
    let mimetype = b"application/vnd.oasis.opendocument.spreadsheet";
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;
    let content = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0">
  <office:body>
    <office:spreadsheet>
      <table:table table:name="Revenue">
        <table:table-row>
          <table:table-cell office:value-type="string"><text:p>Quarter</text:p></table:table-cell>
          <table:table-cell office:value-type="string"><text:p>Amount</text:p></table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell office:value-type="string"><text:p>Q1</text:p></table:table-cell>
          <table:table-cell office:value-type="float" office:value="12500"><text:p>12500</text:p></table:table-cell>
        </table:table-row>
      </table:table>
      <table:table table:name="Expenses">
        <table:table-row>
          <table:table-cell office:value-type="string"><text:p>Item</text:p></table:table-cell>
          <table:table-cell office:value-type="string"><text:p>Cost</text:p></table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell office:value-type="string"><text:p>Hosting</text:p></table:table-cell>
          <table:table-cell office:value-type="float" office:value="300"><text:p>300</text:p></table:table-cell>
        </table:table-row>
      </table:table>
    </office:spreadsheet>
  </office:body>
</office:document-content>"#;
    write_zip(&[
        ("mimetype", mimetype),
        ("META-INF/manifest.xml", manifest),
        ("content.xml", content),
    ])
}

fn build_odp() -> Vec<u8> {
    let mimetype = b"application/vnd.oasis.opendocument.presentation";
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.presentation"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;
    let content = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body>
    <office:presentation>
      <draw:page draw:name="SlideOne">
        <draw:frame><draw:text-box><text:p>Executive Briefing</text:p></draw:text-box></draw:frame>
        <draw:frame><draw:text-box><text:p>Key outcomes for FY2026.</text:p></draw:text-box></draw:frame>
      </draw:page>
      <draw:page draw:name="SlideTwo">
        <draw:frame><draw:text-box><text:p>Next Quarter Plan</text:p></draw:text-box></draw:frame>
        <draw:frame><draw:text-box><text:p>Complete desktop QA audit.</text:p></draw:text-box></draw:frame>
      </draw:page>
    </office:presentation>
  </office:body>
</office:document-content>"#;
    write_zip(&[
        ("mimetype", mimetype),
        ("META-INF/manifest.xml", manifest),
        ("content.xml", content),
    ])
}

fn build_epub() -> Vec<u8> {
    let mimetype = b"application/epub+zip";
    let container = br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;
    let opf = br#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">mdforge-epub-test</dc:identifier>
    <dc:title>MD Forge Handbook</dc:title>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>"#;
    let ch1 = br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter 1</title></head>
<body><h1>Chapter One: Introduction</h1><p>EPUB chapters convert cleanly into structured Markdown.</p></body></html>"#;
    let ch2 = br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter 2</title></head>
<body><h1>Chapter Two: Verification</h1><p>Multiple spine chapters maintain reading order.</p></body></html>"#;
    write_zip(&[
        ("mimetype", mimetype),
        ("META-INF/container.xml", container),
        ("OEBPS/content.opf", opf),
        ("OEBPS/ch1.xhtml", ch1),
        ("OEBPS/ch2.xhtml", ch2),
    ])
}

fn build_docm() -> Vec<u8> {
    let ct = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.ms-word.document.macroEnabled.main+xml"/>
</Types>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let doc = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Macro Enabled Policy Document</w:t></w:r></w:p>
    <w:p><w:r><w:t>Macros must never execute during conversion.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
    write_zip(&[
        ("[Content_Types].xml", ct),
        ("_rels/.rels", rels),
        ("word/document.xml", doc),
        ("word/vbaProject.bin", b"DUMMY_VBA_MACRO_DO_NOT_EXECUTE"),
    ])
}

fn build_xlsm() -> Vec<u8> {
    let ct = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.ms-excel.sheet.macroEnabled.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
</Types>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
    let wb_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
</Relationships>"#;
    let wb = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="MacroSheet" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let sst = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2">
  <si><t>Metric</t></si><si><t>Throughput</t></si>
</sst>"#;
    let s1 = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
    <row r="2"><c r="A2"><v>2026</v></c><c r="B2"><v>999</v></c></row>
  </sheetData>
</worksheet>"#;
    write_zip(&[
        ("[Content_Types].xml", ct),
        ("_rels/.rels", rels),
        ("xl/_rels/workbook.xml.rels", wb_rels),
        ("xl/workbook.xml", wb),
        ("xl/sharedStrings.xml", sst),
        ("xl/worksheets/sheet1.xml", s1),
        ("xl/vbaProject.bin", b"DUMMY_XLSM_MACRO"),
    ])
}

/// Helper to emit an MS-XLSB variable-length record (type + 7-bit varint len + payload).
fn push_xlsb_rec(out: &mut Vec<u8>, mut rec_type: u16, payload: &[u8]) {
    if rec_type >= 0x80 {
        out.push(((rec_type & 0x7F) | 0x80) as u8);
        rec_type >>= 7;
    }
    out.push(rec_type as u8);
    let mut len = payload.len();
    loop {
        let mut b = (len & 0x7F) as u8;
        len >>= 7;
        if len > 0 {
            b |= 0x80;
        }
        out.push(b);
        if len == 0 {
            break;
        }
    }
    out.extend_from_slice(payload);
}

fn push_xlsb_str(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn build_xlsb() -> Vec<u8> {
    let ct = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/>
  <Override PartName="/xl/workbook.bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/>
  <Override PartName="/xl/worksheets/sheet1.bin" ContentType="application/vnd.ms-excel.worksheet"/>
  <Override PartName="/xl/sharedStrings.bin" ContentType="application/vnd.ms-excel.sharedStrings"/>
</Types>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.bin"/>
</Relationships>"#;
    let wb_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.bin"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.bin"/>
</Relationships>"#;

    // xl/workbook.bin: BrtBundleSh (156) = hsState(u32=0) + iTabID(u32=1) + relId(XLNullableWideString) + name(XLWideString)
    let mut wb_bin = Vec::new();
    let mut sh = Vec::new();
    sh.extend_from_slice(&0u32.to_le_bytes()); // visible
    sh.extend_from_slice(&1u32.to_le_bytes()); // tab id
    push_xlsb_str(&mut sh, "rId1");
    push_xlsb_str(&mut sh, "BinarySheet");
    push_xlsb_rec(&mut wb_bin, 156, &sh);

    // xl/sharedStrings.bin: BrtSSTItem (19) = flags(u8=0) + XLWideString
    let mut sst_bin = Vec::new();
    for s in ["XlsbHeader", "XlsbValue"] {
        let mut item = vec![0u8];
        push_xlsb_str(&mut item, s);
        push_xlsb_rec(&mut sst_bin, 19, &item);
    }

    // xl/worksheets/sheet1.bin: BrtRowHdr (0) requires 12+ bytes: rw(4) + ixfe(4) + miyRw(2) + flags(1) + flags2(1)
    let mut s1_bin = Vec::new();
    let mut row0 = [0u8; 12];
    row0[0..4].copy_from_slice(&0u32.to_le_bytes());
    push_xlsb_rec(&mut s1_bin, 0, &row0);
    for (col, isst) in [(0u32, 0u32), (1u32, 1u32)] {
        let mut cell = Vec::new();
        cell.extend_from_slice(&col.to_le_bytes());
        cell.extend_from_slice(&0u32.to_le_bytes()); // iStyleRef
        cell.extend_from_slice(&isst.to_le_bytes());
        push_xlsb_rec(&mut s1_bin, 7, &cell);
    }
    let mut row1 = [0u8; 12];
    row1[0..4].copy_from_slice(&1u32.to_le_bytes());
    push_xlsb_rec(&mut s1_bin, 0, &row1);
    // BrtCellReal (5) = col(u32) + iStyleRef(u32) + f64
    let mut num_cell = Vec::new();
    num_cell.extend_from_slice(&0u32.to_le_bytes());
    num_cell.extend_from_slice(&0u32.to_le_bytes());
    num_cell.extend_from_slice(&42.5f64.to_le_bytes());
    push_xlsb_rec(&mut s1_bin, 5, &num_cell);

    write_zip(&[
        ("[Content_Types].xml", ct),
        ("_rels/.rels", rels),
        ("xl/_rels/workbook.bin.rels", wb_rels),
        ("xl/workbook.bin", &wb_bin),
        ("xl/sharedStrings.bin", &sst_bin),
        ("xl/worksheets/sheet1.bin", &s1_bin),
    ])
}

/// Build a real minimal Word 97-2003 binary (.doc) using [MS-CFB] + [MS-DOC] FIB + Clx piece table.
fn build_doc_ole2() -> Vec<u8> {
    let text = "Legacy DOC Binary Test\rVerified via pure Rust anydoc parser.\r";
    let text_bytes = text.as_bytes();
    let text_offset: u32 = 0x400; // store text at byte 1024 in WordDocument stream
    let mut word_doc = vec![0u8; 0x800];
    // FIB header
    word_doc[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes()); // wIdent
    word_doc[0x06..0x08].copy_from_slice(&0x0409u16.to_le_bytes()); // lid = en-US
    word_doc[0x0A..0x0C].copy_from_slice(&0x0200u16.to_le_bytes()); // fWhichTblStm = 1Table
    word_doc[0x4C..0x50].copy_from_slice(&(text_bytes.len() as u32).to_le_bytes()); // ccpText

    // Build Clx in 1Table: 0x02 + lcb(u32) + PlcPcd (2 CPs + 1 PCD of 8 bytes)
    let mut pcdt = Vec::new();
    pcdt.extend_from_slice(&0u32.to_le_bytes()); // cp[0]
    pcdt.extend_from_slice(&(text_bytes.len() as u32).to_le_bytes()); // cp[1]
    // PCD (8 bytes): flags(u16) + fcCompressed(u32) + prm(u16)
    // Bit 30 (0x4000_0000) marks compressed 8-bit ANSI; actual offset = (fc & !0x4000_0000) / 2
    let fc_compressed = (text_offset * 2) | 0x4000_0000;
    pcdt.extend_from_slice(&0u16.to_le_bytes());
    pcdt.extend_from_slice(&fc_compressed.to_le_bytes());
    pcdt.extend_from_slice(&0u16.to_le_bytes());

    let mut table = Vec::new();
    table.push(0x02); // Pcdt marker
    table.extend_from_slice(&(pcdt.len() as u32).to_le_bytes());
    table.extend_from_slice(&pcdt);

    word_doc[0x1A2..0x1A6].copy_from_slice(&0u32.to_le_bytes()); // fcClx
    word_doc[0x1A6..0x1AA].copy_from_slice(&(table.len() as u32).to_le_bytes()); // lcbClx

    word_doc[text_offset as usize..text_offset as usize + text_bytes.len()].copy_from_slice(text_bytes);

    build_ole2(&[("WordDocument", &word_doc), ("1Table", &table)])
}

/// Build a real minimal Excel 97-2003 binary (.xls) using BIFF8 records inside OLE2 CFB.
fn build_xls_ole2() -> Vec<u8> {
    let push_biff = |out: &mut Vec<u8>, rec: u16, payload: &[u8]| {
        out.extend_from_slice(&rec.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        out.extend_from_slice(payload);
    };

    let mut wb = Vec::new();
    // Globals BOF (dt=0x0005)
    let mut bof_g = vec![0u8; 16];
    bof_g[0..2].copy_from_slice(&0x0600u16.to_le_bytes()); // BIFF8
    bof_g[2..4].copy_from_slice(&0x0005u16.to_le_bytes()); // workbook globals
    push_biff(&mut wb, 0x0809, &bof_g);

    // SST with 2 strings
    let mut sst = Vec::new();
    sst.extend_from_slice(&2u32.to_le_bytes()); // cstTotal
    sst.extend_from_slice(&2u32.to_le_bytes()); // cstUnique
    for s in ["LegacyRegion", "LegacySales"] {
        sst.extend_from_slice(&(s.len() as u16).to_le_bytes());
        sst.push(0x00); // compressed 8-bit
        sst.extend_from_slice(s.as_bytes());
    }
    push_biff(&mut wb, 0x00FC, &sst);

    // Placeholder BOUNDSHEET (remember offset field position)
    let sheet_name = "Sales97";
    let mut bs = Vec::new();
    bs.extend_from_slice(&0u32.to_le_bytes()); // lbPlyPos placeholder
    bs.push(0); // visible
    bs.push(0); // worksheet
    bs.push(sheet_name.len() as u8);
    bs.push(0x00); // compressed 8-bit
    bs.extend_from_slice(sheet_name.as_bytes());
    let bs_pos_in_wb = wb.len() + 4; // skip 4-byte record header
    push_biff(&mut wb, 0x0085, &bs);

    // Globals EOF
    push_biff(&mut wb, 0x000A, &[]);

    // Patch BOUNDSHEET offset
    let sheet_start = wb.len() as u32;
    wb[bs_pos_in_wb..bs_pos_in_wb + 4].copy_from_slice(&sheet_start.to_le_bytes());

    // Worksheet BOF (dt=0x0010)
    let mut bof_s = vec![0u8; 16];
    bof_s[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
    bof_s[2..4].copy_from_slice(&0x0010u16.to_le_bytes());
    push_biff(&mut wb, 0x0809, &bof_s);

    // Row 0 LABELSST cells
    for (col, sst_idx) in [(0u16, 0u32), (1u16, 1u32)] {
        let mut lbl = Vec::new();
        lbl.extend_from_slice(&0u16.to_le_bytes()); // row
        lbl.extend_from_slice(&col.to_le_bytes());
        lbl.extend_from_slice(&0u16.to_le_bytes()); // xf
        lbl.extend_from_slice(&sst_idx.to_le_bytes());
        push_biff(&mut wb, 0x00FD, &lbl);
    }
    // Row 1 NUMBER cell
    let mut num = Vec::new();
    num.extend_from_slice(&1u16.to_le_bytes());
    num.extend_from_slice(&0u16.to_le_bytes());
    num.extend_from_slice(&0u16.to_le_bytes());
    num.extend_from_slice(&750.0f64.to_le_bytes());
    push_biff(&mut wb, 0x0203, &num);

    // Worksheet EOF
    push_biff(&mut wb, 0x000A, &[]);

    build_ole2(&[("Workbook", &wb)])
}

/// Build a real minimal PowerPoint 97-2003 binary (.ppt) stream inside OLE2 CFB.
fn build_ppt_ole2() -> Vec<u8> {
    let rec = |ver_inst: u16, rec_type: u16, body: &[u8]| -> Vec<u8> {
        let mut v = Vec::with_capacity(8 + body.len());
        v.extend_from_slice(&ver_inst.to_le_bytes());
        v.extend_from_slice(&rec_type.to_le_bytes());
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        v
    };

    // TextHeaderAtom (0x0F9F): 0 = title, 1 = body
    // TextBytesAtom (0x0FA8): ANSI text bytes
    // SlideListWithText (0x0FF0) container holding SlidePersistAtom (0x03F3) + text atoms
    let mut slwt_body = Vec::new();
    let mut persist_atom = vec![0u8; 20];
    persist_atom[0..4].copy_from_slice(&1u32.to_le_bytes()); // psrReference = 1
    persist_atom[16..20].copy_from_slice(&256u32.to_le_bytes()); // slideId
    slwt_body.extend_from_slice(&rec(0x0000, 0x03F3, &persist_atom));
    slwt_body.extend_from_slice(&rec(0x0000, 0x0F9F, &0u32.to_le_bytes()));
    slwt_body.extend_from_slice(&rec(0x0000, 0x0FA8, b"Legacy PPT Slide Title"));
    slwt_body.extend_from_slice(&rec(0x0000, 0x0F9F, &1u32.to_le_bytes()));
    slwt_body.extend_from_slice(&rec(0x0000, 0x0FA8, b"Legacy PPT bullet content."));

    let slwt = rec(0x000F, 0x0FF0, &slwt_body);
    let doc_container = rec(0x000F, 0x03E8, &slwt); // RT_Document

    // PersistDirectoryAtom (0x1772): maps persistId=1 -> offset 0
    let mut pdir_body = Vec::new();
    pdir_body.extend_from_slice(&((1u32 << 20) | 1u32).to_le_bytes()); // cPersist=1, persistId=1
    pdir_body.extend_from_slice(&0u32.to_le_bytes()); // offset 0
    let pdir = rec(0x0000, 0x1772, &pdir_body);
    let persist_offset = doc_container.len() as u32;

    // UserEditAtom (0x0FF5)
    let mut ue_body = vec![0u8; 28];
    ue_body[12..16].copy_from_slice(&0u32.to_le_bytes()); // offsetLastEdit = 0
    ue_body[16..20].copy_from_slice(&persist_offset.to_le_bytes()); // offsetPersistDirectory
    ue_body[20..24].copy_from_slice(&1u32.to_le_bytes()); // docPersistIdRef
    let ue_offset = (doc_container.len() + pdir.len()) as u32;
    let ue = rec(0x0000, 0x0FF5, &ue_body);

    let mut ppt_doc = Vec::new();
    ppt_doc.extend_from_slice(&doc_container);
    ppt_doc.extend_from_slice(&pdir);
    ppt_doc.extend_from_slice(&ue);

    // Current User stream (CurrentUserAtom 0x0FF6)
    let mut cu_body = vec![0u8; 24];
    cu_body[0..4].copy_from_slice(&20u32.to_le_bytes()); // size
    cu_body[4..8].copy_from_slice(&0xE391_C05Fu32.to_le_bytes()); // unencrypted header token
    cu_body[8..12].copy_from_slice(&ue_offset.to_le_bytes()); // offsetToCurrentEdit
    let cu = rec(0x0000, 0x0FF6, &cu_body);

    build_ole2(&[("PowerPoint Document", &ppt_doc), ("Current User", &cu)])
}

// ---------------------------------------------------------------------------
// SECTION 4: Format Compatibility Audit (11 previously untested formats)
// ---------------------------------------------------------------------------

#[test]
fn qa_formats_rtf_odt_ods_odp_epub() {
    let dir = TempDir::new().unwrap();
    let opts = convert_opts(ConversionProfile::Clean, TokenizerMode::Cl100kBase);

    let cases: Vec<(&str, Vec<u8>, DocumentFormat, Vec<&str>)> = vec![
        ("sample.rtf", build_rtf(), DocumentFormat::Rtf, vec!["Quarterly Audit Report", "Department", "Engineering", "Verified"]),
        ("sample.odt", build_odt(), DocumentFormat::Odt, vec!["ODT Technical Specification", "Pure Rust parser", "ODT Engine", "Active"]),
        ("sample.ods", build_ods(), DocumentFormat::Ods, vec!["Revenue", "Quarter", "12500", "Expenses", "Hosting", "300"]),
        ("sample.odp", build_odp(), DocumentFormat::Odp, vec!["Executive Briefing", "FY2026", "Next Quarter Plan", "QA audit"]),
        ("sample.epub", build_epub(), DocumentFormat::Epub, vec!["Chapter One", "EPUB chapters", "Chapter Two", "reading order"]),
    ];

    for (name, bytes, expected_fmt, expected_terms) in cases {
        let p = dir.path().join(name);
        fs::write(&p, &bytes).unwrap();
        let doc = convert_file(p.to_str().unwrap(), &opts)
            .unwrap_or_else(|e| panic!("{} failed to convert: {}", name, e));
        assert_eq!(doc.format, expected_fmt, "{} detected wrong format", name);
        assert!(!doc.markdown.trim().is_empty(), "{} produced empty markdown", name);
        for term in expected_terms {
            assert!(
                doc.markdown.contains(term),
                "{} missing expected text '{}'\n--- OUTPUT ---\n{}",
                name,
                term,
                doc.markdown
            );
        }
        println!("[PASS] {} -> {} bytes, {} tokens", name, doc.markdown.len(), doc.tokens.final_tokens);
    }
}

#[test]
fn qa_formats_docm_xlsm_xlsb() {
    let dir = TempDir::new().unwrap();
    let opts = convert_opts(ConversionProfile::Clean, TokenizerMode::Cl100kBase);

    // DOCM
    let docm = dir.path().join("policy.docm");
    fs::write(&docm, build_docm()).unwrap();
    let d_docm = convert_file(docm.to_str().unwrap(), &opts).expect("DOCM conversion failed");
    assert_eq!(d_docm.format, DocumentFormat::Docm);
    assert!(d_docm.markdown.contains("Macro Enabled Policy Document"));
    assert!(!d_docm.markdown.contains("DUMMY_VBA_MACRO"));
    assert!(d_docm.warnings.iter().any(|w| w.code == "MACROS_IGNORED"));
    println!("[PASS] policy.docm -> {} tokens, MACROS_IGNORED verified", d_docm.tokens.final_tokens);

    // XLSM
    let xlsm = dir.path().join("metrics.xlsm");
    fs::write(&xlsm, build_xlsm()).unwrap();
    let d_xlsm = convert_file(xlsm.to_str().unwrap(), &opts).expect("XLSM conversion failed");
    assert_eq!(d_xlsm.format, DocumentFormat::Xlsm);
    assert!(d_xlsm.markdown.contains("Throughput"));
    assert!(d_xlsm.markdown.contains("999"));
    assert!(d_xlsm.warnings.iter().any(|w| w.code == "MACROS_IGNORED"));
    println!("[PASS] metrics.xlsm -> {} tokens, MACROS_IGNORED verified", d_xlsm.tokens.final_tokens);

    // XLSB
    let xlsb = dir.path().join("binary.xlsb");
    fs::write(&xlsb, build_xlsb()).unwrap();
    let d_xlsb = convert_file(xlsb.to_str().unwrap(), &opts).expect("XLSB conversion failed");
    assert_eq!(d_xlsb.format, DocumentFormat::Xlsb);
    assert!(d_xlsb.markdown.contains("XlsbHeader"), "XLSB missing header:\n{}", d_xlsb.markdown);
    assert!(d_xlsb.markdown.contains("XlsbValue"), "XLSB missing value:\n{}", d_xlsb.markdown);
    assert!(d_xlsb.markdown.contains("42.5"), "XLSB missing numeric:\n{}", d_xlsb.markdown);
    println!("[PASS] binary.xlsb -> {} tokens", d_xlsb.tokens.final_tokens);
}

#[test]
fn qa_formats_legacy_ole2_doc_xls_ppt() {
    let dir = TempDir::new().unwrap();
    let opts = convert_opts(ConversionProfile::Faithful, TokenizerMode::Cl100kBase);

    // DOC
    let doc_path = dir.path().join("legacy.doc");
    let doc_bytes = build_doc_ole2();
    fs::write(&doc_path, &doc_bytes).unwrap();
    let d_doc = convert_file(doc_path.to_str().unwrap(), &opts).expect("DOC conversion failed");
    assert_eq!(d_doc.format, DocumentFormat::Doc);
    assert!(d_doc.markdown.contains("Legacy DOC Binary Test"), "DOC output:\n{}", d_doc.markdown);
    println!("[PASS] legacy.doc -> {} tokens", d_doc.tokens.final_tokens);

    // XLS
    let xls_path = dir.path().join("legacy.xls");
    let xls_bytes = build_xls_ole2();
    fs::write(&xls_path, &xls_bytes).unwrap();
    let d_xls = convert_file(xls_path.to_str().unwrap(), &opts).expect("XLS conversion failed");
    assert_eq!(d_xls.format, DocumentFormat::Xls);
    assert!(d_xls.markdown.contains("LegacyRegion"), "XLS output:\n{}", d_xls.markdown);
    assert!(d_xls.markdown.contains("750"), "XLS output:\n{}", d_xls.markdown);
    println!("[PASS] legacy.xls -> {} tokens", d_xls.tokens.final_tokens);

    // PPT
    let ppt_path = dir.path().join("legacy.ppt");
    let ppt_bytes = build_ppt_ole2();
    fs::write(&ppt_path, &ppt_bytes).unwrap();
    let d_ppt = convert_file(ppt_path.to_str().unwrap(), &opts).expect("PPT conversion failed");
    assert_eq!(d_ppt.format, DocumentFormat::Ppt);
    assert!(d_ppt.markdown.contains("Legacy PPT Slide Title"), "PPT output:\n{}", d_ppt.markdown);
    assert!(d_ppt.markdown.contains("Legacy PPT bullet content"), "PPT output:\n{}", d_ppt.markdown);
    println!("[PASS] legacy.ppt -> {} tokens", d_ppt.tokens.final_tokens);

    // Misnamed OLE2 check: .xls renamed to .doc should still be detected accurately!
    let misnamed = dir.path().join("actually_excel.doc");
    let detected = detect_format(&misnamed, &xls_bytes);
    println!("[AUDIT] misnamed XLS-as-.doc detected as: {:?}", detected);
    assert_eq!(
        detected,
        DocumentFormat::Xls,
        "OLE2 magic detection should inspect stream names instead of trusting extension"
    );
}

// ---------------------------------------------------------------------------
// SECTION 5: AI Context Packager Audit
// ---------------------------------------------------------------------------

#[test]
fn qa_packager_budgets_overlap_nested_headings_and_no_headings() {
    // 1. Exact tiktoken-rs cross-check
    let text = "MD Forge packs structured Markdown documents into deterministic AI context windows with exact tiktoken-rs counts.";
    let cl_ours = count_tokens(text, TokenizerMode::Cl100kBase);
    let cl_ref = tiktoken_rs::cl100k_base().unwrap().encode_ordinary(text).len();
    assert_eq!(cl_ours, cl_ref, "cl100k_base mismatch vs tiktoken-rs");

    let o2_ours = count_tokens(text, TokenizerMode::O200kBase);
    let o2_ref = tiktoken_rs::o200k_base().unwrap().encode_ordinary(text).len();
    assert_eq!(o2_ours, o2_ref, "o200k_base mismatch vs tiktoken-rs");

    // 2. Document with NO headings
    let no_heading_md = (0..60)
        .map(|i| format!("Paragraph {} contains important reference facts about system module alpha-{}.", i, i))
        .collect::<Vec<_>>()
        .join("\n\n");
    let cfg_500 = ChunkConfig {
        max_tokens: 500,
        overlap_tokens: 0,
        tokenizer: TokenizerMode::Cl100kBase,
        repeat_table_headers: true,
        preserve_heading_context: true,
    };
    let (nh_chunks, _) = chunk_markdown("nh", "plain.md", &no_heading_md, &cfg_500, 0);
    assert!(nh_chunks.len() >= 2);
    for c in &nh_chunks {
        assert!(!c.title.is_empty());
        assert!(c.token_count <= 500 || c.oversized);
    }
    let joined_nh = nh_chunks.iter().map(|c| c.content.as_str()).collect::<Vec<_>>().join("\n");
    for i in 0..60 {
        assert!(joined_nh.contains(&format!("alpha-{}", i)), "lost paragraph {}", i);
    }

    // 3. Zero overlap vs nonzero overlap
    let (z_chunks, _) = chunk_markdown("ov", "ov.md", &no_heading_md, &cfg_500, 0);
    let cfg_overlap = ChunkConfig {
        overlap_tokens: 80,
        ..cfg_500.clone()
    };
    let (o_chunks, _) = chunk_markdown("ov", "ov.md", &no_heading_md, &cfg_overlap, 0);
    assert!(z_chunks.len() >= 2 && o_chunks.len() >= 2);
    // Verify paragraph from end of chunk 0 repeats at start of chunk 1 when overlap > 0
    let z_total: usize = z_chunks.iter().map(|c| c.token_count).sum();
    let o_total: usize = o_chunks.iter().map(|c| c.token_count).sum();
    assert!(o_total > z_total, "expected overlap ({}) to exceed zero-overlap ({})", o_total, z_total);

    // 4. Nested headings H1 > H2 > H3 > H4 + stale title regression check!
    let nested_md = "\
# Root System\n\nIntro paragraph.\n\n\
## Subsystem A\n\n\
### Component One\n\n\
#### Deep Detail\n\n".to_string()
        + &(0..30)
            .map(|i| {
                format!(
                    "Detail line {} for component one deep specification covering deterministic parsing and memory safety guarantees across modules.",
                    i
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n")
        + "\n\n## Subsystem B\n\nFinal section body for subsystem B.";
    let cfg_tight = ChunkConfig {
        max_tokens: 220,
        overlap_tokens: 0,
        tokenizer: TokenizerMode::Cl100kBase,
        repeat_table_headers: true,
        preserve_heading_context: true,
    };
    let (n_chunks, _) = chunk_markdown("nest", "nested.md", &nested_md, &cfg_tight, 0);
    let deep_chunk = n_chunks.iter().find(|c| c.content.contains("Detail line 25")).unwrap();
    assert_eq!(
        deep_chunk.heading_path,
        vec!["Root System", "Subsystem A", "Component One", "Deep Detail"]
    );
    let sub_b = n_chunks.iter().find(|c| c.content.contains("Final section body")).unwrap();
    assert_eq!(sub_b.heading_path, vec!["Root System", "Subsystem B"]);
    assert_eq!(sub_b.title, "Subsystem B", "chunk title must update when section changes (not stay stale!)");

    // 5. Presets 8K / 16K / 32K
    for budget in [8000usize, 16000, 32000] {
        let cfg = ChunkConfig {
            max_tokens: budget,
            overlap_tokens: 0,
            tokenizer: TokenizerMode::Cl100kBase,
            repeat_table_headers: true,
            preserve_heading_context: true,
        };
        let (chunks, _) = chunk_markdown("b", "b.md", &nested_md, &cfg, 0);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].token_count <= budget);
    }

    // 6. Combined vs separate ordering & manifest JSON validity + ZIP integrity
    let dir = TempDir::new().unwrap();
    let f1 = dir.path().join("first.md");
    let f2 = dir.path().join("second.md");
    fs::write(&f1, "# Alpha Doc\n\nFirst document body.").unwrap();
    fs::write(&f2, "# Beta Doc\n\nSecond document body.").unwrap();
    let d1 = convert_file(f1.to_str().unwrap(), &convert_opts(ConversionProfile::Clean, TokenizerMode::Cl100kBase)).unwrap();
    let d2 = convert_file(f2.to_str().unwrap(), &convert_opts(ConversionProfile::Clean, TokenizerMode::Cl100kBase)).unwrap();

    for combine in [true, false] {
        let req = PackPreviewRequest {
            pack_name: if combine { "CombinedQA" } else { "SeparateQA" }.to_string(),
            documents: vec![
                PackDocumentInput { id: d1.id.clone(), exclude_headings: vec![] },
                PackDocumentInput { id: d2.id.clone(), exclude_headings: vec![] },
            ],
            combine_documents: combine,
            include_full_document: true,
            include_assets: false,
            config: cfg_500.clone(),
        };
        let preview = build_pack_preview(&req, &[(d1.clone(), vec![]), (d2.clone(), vec![])]).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&preview.manifest_json).expect("valid manifest JSON");
        assert_eq!(manifest["stats"]["documentCount"], 2);
        assert_eq!(manifest["sources"][0]["filename"], "first.md");
        assert_eq!(manifest["sources"][1]["filename"], "second.md");
        let combined_text: String = preview.chunks.iter().map(|c| c.content.as_str()).collect::<Vec<_>>().join("\n");
        let p1 = combined_text.find("First document body.").unwrap();
        let p2 = combined_text.find("Second document body.").unwrap();
        assert!(p1 < p2, "document ordering broken!");
        for c in &preview.chunks {
            assert!(!has_unclosed_code_fence(&c.content));
        }

        let exp = export_pack(
            &PackExportRequest {
                preview_request: req,
                output_dir: dir.path().to_string_lossy().to_string(),
                export_zip: true,
                export_folder: true,
            },
            &preview,
            dir.path(),
        )
        .unwrap();
        let zf = fs::File::open(exp.zip_path.unwrap()).unwrap();
        let za = ZipArchive::new(zf).unwrap();
        assert!(za.len() >= 3 + preview.chunks.len());
    }
}

// ---------------------------------------------------------------------------
// SECTION 6: Security, Unicode/Arabic, Duplicates, Persistence & Integrity
// ---------------------------------------------------------------------------

#[test]
fn qa_security_unicode_arabic_duplicates_and_persistence() {
    let dir = TempDir::new().unwrap();

    // 1. Path traversal & invalid output dir rejections
    assert!(validate_output_dir("").is_err());
    assert!(validate_output_dir("relative/path").is_err());
    assert!(validate_output_dir("C:\\temp\\..\\Windows").is_err());
    assert!(validate_output_dir("C:\\temp\0evil").is_err());
    let regular_file = dir.path().join("not_a_dir.txt");
    fs::write(&regular_file, "hi").unwrap();
    assert!(validate_output_dir(regular_file.to_str().unwrap()).is_err());
    assert!(validate_input_file("C:\\does_not_exist\0.pdf").is_err());

    // 2. Windows reserved & unusual filenames sanitization
    assert_eq!(sanitize_filename("CON"), "_CON");
    assert_eq!(sanitize_filename("nul.txt"), "_nul.txt");
    assert_eq!(sanitize_filename("a<b>c:d\"e/f\\g|h?i*j"), "a-b-c-d-e-f-g-h-i-j");
    assert_eq!(sanitize_filename("..."), "document");

    // 3. Arabic / Unicode filename, content, chunking, and original immutability
    let arabic_src = dir.path().join("التقرير المالي ٢٠٢٦.md");
    let arabic_content = "# التقرير المالي السنوي\n\n## ملخص تنفيذي\n\nيعمل التطبيق محلياً بالكامل باستخدام لغة Rust دون أي اتصال سحابي.\n\n| البند | القيمة |\n| --- | --- |\n| الإيرادات | 50000 |\n";
    fs::write(&arabic_src, arabic_content.as_bytes()).unwrap();
    let hash_before = sha256_file(&arabic_src);

    let out_dir = dir.path().join("output");
    fs::create_dir_all(&out_dir).unwrap();
    let doc = convert_file(
        arabic_src.to_str().unwrap(),
        &ConvertOptions {
            output_dir: Some(&out_dir),
            write_individual_file: true,
            overwrite_existing: false,
            ..ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase)
        },
    )
    .expect("Arabic Markdown conversion should succeed");

    assert!(doc.markdown.contains("التقرير المالي السنوي"));
    assert!(doc.markdown.contains("الإيرادات"));
    assert!(doc.output_path.as_ref().map(|p| Path::new(p).exists()).unwrap_or(false));
    assert_eq!(sha256_file(&arabic_src), hash_before, "Original document MUST NEVER be modified!");
    let slug = slugify("التقرير المالي");
    assert!(!slug.is_empty());

    // 4. Duplicate filenames with overwrite=false must NOT collide
    let d_a = dir.path().join("dirA");
    let d_b = dir.path().join("dirB");
    fs::create_dir_all(&d_a).unwrap();
    fs::create_dir_all(&d_b).unwrap();
    let f_a = d_a.join("report.txt");
    let f_b = d_b.join("report.txt");
    fs::write(&f_a, "Alpha content").unwrap();
    fs::write(&f_b, "Beta content").unwrap();

    let out_a = resolve_output_md_path(&out_dir, "report.txt", false).unwrap();
    fs::write(&out_a, "Alpha content").unwrap();
    let out_b = resolve_output_md_path(&out_dir, "report.txt", false).unwrap();
    assert_ne!(out_a, out_b, "duplicate output filenames must auto-number when overwrite=false");

    // 5. Large Markdown document (~2 MB, realistic large reference doc) converts cleanly without crash
    let large_md = (0..12_000)
        .map(|i| format!("## Section {}\n\nLine item {} with structured reference text for throughput testing.\n\n", i, i))
        .collect::<String>();
    let large_path = dir.path().join("large_ref.md");
    fs::write(&large_path, large_md.as_bytes()).unwrap();
    let d_large = convert_file(large_path.to_str().unwrap(), &convert_opts(ConversionProfile::Clean, TokenizerMode::Approximate)).unwrap();
    assert!(d_large.tokens.final_tokens > 100_000);
    println!("[PASS] large_ref.md ({} bytes) -> {} approx tokens", large_md.len(), d_large.tokens.final_tokens);

    // 6. Malformed ZIP, Zip Slip variants, malformed PDF, malformed DOCX
    let reg = EngineRegistry::new();
    let slip_zip = write_zip(&[
        ("..\\win_evil.txt", b"bad"),
        ("../unix_evil.txt", b"bad"),
        ("/abs/evil.txt", b"bad"),
        ("safe.txt", b"Hello safe world"),
    ]);
    let (_, slip_out) = reg.convert_bytes(Path::new("slip.zip"), &slip_zip).unwrap();
    assert!(slip_out.markdown.contains("Hello safe world"));
    assert!(!slip_out.markdown.contains("bad"));
    assert!(slip_out.warnings.iter().filter(|w| w.code == "ZIP_PATH_SKIPPED").count() >= 2);
    assert!(reg.convert_bytes(Path::new("bad.zip"), b"PK\x03\x04truncated").is_err());
    assert!(reg.convert_bytes(Path::new("bad.pdf"), b"%PDF-1.7\n1 0 obj\n<<>>\n").is_err());
    assert!(reg.convert_bytes(Path::new("bad.docx"), &write_zip(&[("word/document.xml", b"<unclosed>")])).is_err());

    // 7. SQLite persistence across closing and reopening database file (simulates app restart)
    let db_path = dir.path().join("restart_test.db");
    {
        let db = Database::open(&db_path).unwrap();
        db.upsert_document(&doc).unwrap();
        let mut s = db.load_settings().unwrap();
        s.theme = "dark".to_string();
        s.default_chunk_budget = 16000;
        db.save_settings(&s).unwrap();
    }
    {
        let db2 = Database::open(&db_path).unwrap();
        let loaded = db2.get_document(&doc.id).unwrap();
        assert_eq!(loaded.filename, doc.filename);
        let s2 = db2.load_settings().unwrap();
        assert_eq!(s2.theme, "dark");
        assert_eq!(s2.default_chunk_budget, 16000);
        assert_eq!(db2.dashboard_stats().unwrap().total_documents, 1);
    }
}
