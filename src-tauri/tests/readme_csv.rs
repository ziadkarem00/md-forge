use md_forge_lib::models::{ConversionProfile, TokenizerMode};
use md_forge_lib::pipeline::{convert_file, ConvertOptions};
use std::time::Instant;

#[test]
fn readme_csv() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.csv");
    let expected = "| Quarter | Service | LatencyMs | Status |
| --- | --- | --- | --- |
| Q1 | Parser | 14 | OK |
| Q2 | OCR | 3828 | OK |
| Q3 | Packager | 41 | OK |";
    let options = ConvertOptions::simple(ConversionProfile::Clean, TokenizerMode::Cl100kBase);
    let mut samples = Vec::new();
    for i in 0..12 {
        let start = Instant::now();
        let doc = convert_file(path, &options).unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(doc.markdown.replace("\r\n", "\n").trim(), expected);
        if i > 0 {
            samples.push(ms);
        }
    }
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let variance =
        samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (samples.len() - 1) as f64;
    println!("CSV samples ms {samples:?}");
    samples.sort_by(f64::total_cmp);
    println!("CSV median {:.4} ms, sample variance {variance:.6} ms², OS {}, arch {}, threads {}, debug assertions {}",
        samples[5], std::env::consts::OS, std::env::consts::ARCH,
        std::thread::available_parallelism().unwrap(), cfg!(debug_assertions));
}
