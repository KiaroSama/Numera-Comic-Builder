use anyhow::{Context, Result, ensure};
use builder_core::SourceIndex;
use builder_render::raster::save_mask;
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs,
    path::Path,
    process::{Command, Output},
};

const HEADING: &str = "Chapter heading";
const SCAN_READING: &str = "Chapter 1.\nShe opened the gate.\nThe warning bell rang twice.";
const SCAN: &[u8] = include_bytes!("../../builder-io/tests/fixtures/reaudit-readable-scan.png");
// Derived from the synthetic audit's complete Word package by inserting a heading and page break.
const MIXED_DOCX: &[u8] = include_bytes!("fixtures/mixed-heading-and-scan.docx");
const APPROVAL: &[&str] = &[
    "review",
    "--reviewer",
    "fixture-reader",
    "--decision",
    "approved",
    "--evidence",
    "review.json",
];

fn mixed_rtf(images: usize) -> Result<String> {
    let mut rtf = format!(r"{{\rtf1\ansi {HEADING}\par");
    for _ in 0..images {
        rtf.push_str(r"{\pict\pngblip\picw1100\pich450 ");
        for byte in SCAN {
            write!(rtf, "{byte:02x}")?;
        }
        rtf.push('}');
    }
    rtf.push('}');
    Ok(rtf)
}

fn invoke(root: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_numera-comic-builder"))
        .current_dir(root)
        .args(["--project", ".", "--json"])
        .args(args)
        .output()?)
}

fn run(root: &Path, args: &[&str]) -> Result<Value> {
    let output = invoke(root, args)?;
    ensure!(
        output.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn reject(root: &Path, args: &[&str], reason: &str) -> Result<()> {
    let output = invoke(root, args)?;
    assert!(
        !output.status.success(),
        "{args:?} accepted a defective source"
    );
    let diagnostic = String::from_utf8(output.stderr)?;
    assert!(diagnostic.contains(reason), "{args:?}: {diagnostic}");
    Ok(())
}

fn write_json(root: &Path, name: &str, value: &Value) -> Result<()> {
    fs::write(root.join(name), serde_json::to_vec(value)?)?;
    Ok(())
}

fn inspect(root: &Path) -> Result<SourceIndex> {
    Ok(serde_json::from_value(
        run(root, &["inspect"])?["source"].clone(),
    )?)
}

fn compose(root: &Path, source_digest: &str, page: usize, spans: &[&str]) -> Result<()> {
    write_json(
        root,
        "layout.json",
        &json!({"title":"The warning bell", "pages":[{
            "id":"p1", "art":"art.png", "source_pages":[page], "source_span_ids":spans,
            "regions":[{"id":"caption", "kind":"caption", "text":"The bell rang.",
                "x":20, "y":20, "w":200, "h":72, "font_size":16, "min_font_size":16,
                "source_pages":[page], "source_span_ids":spans}]
        }]}),
    )?;
    run(root, &["compose", "--manifest", "layout.json"])?;
    fs::create_dir_all(root.join("book/plans"))?;
    write_json(
        root,
        "book/plans/story.json",
        &json!({"source_digest":source_digest,
        "pages":[{"id":"p1", "source_pages":[page], "source_span_ids":spans}]}),
    )
}

fn refresh_coverage(root: &Path) -> Result<Value> {
    let report = run(root, &["plan", "--manifest", "book/plans/story.json"])?;
    write_json(root, "book/plans/coverage.json", &report)?;
    Ok(report)
}

fn approve(root: &Path, expected_refusal: Option<&str>) -> Result<()> {
    let review = run(root, &["review"])?;
    write_json(
        root,
        "review.json",
        &json!({"book_digest":review["book_digest"],
        "dependency_sha256":review["dependency_sha256"], "reviewer":"fixture-reader",
        "observations":["Compared the typed heading and scanned reading against the retained source."]}),
    )?;
    if let Some(reason) = expected_refusal {
        reject(root, APPROVAL, reason)?;
    } else {
        run(root, APPROVAL)?;
    }
    Ok(())
}

#[test]
fn mixed_word_and_rtf_require_reviewed_scan_coverage_for_reader_pdf() -> Result<()> {
    let rtf = mixed_rtf(1)?;
    for (name, bytes) in [("novel.docx", MIXED_DOCX), ("novel.rtf", rtf.as_bytes())] {
        let project = tempfile::tempdir()?;
        let root = project.path();
        run(root, &["init", "--title", "The warning bell"])?;
        fs::write(root.join(name), bytes)?;
        save_mask(&root.join("art.png"), 240, 128, &[230; 240 * 128])?;
        run(root, &["import", "--input", name])?;
        let source = inspect(root)?;
        assert_eq!(source.extraction_status, "needs_review", "{name}");
        assert_eq!(fs::read(root.join(&source.original_path))?, bytes);
        let [page] = source.pages.as_slice() else {
            anyhow::bail!("Expected one logical source page in {name}")
        };
        let [heading] = page.spans.as_slice() else {
            anyhow::bail!("Expected one typed heading in {name}")
        };
        let [image] = page.illustrations.as_slice() else {
            anyhow::bail!("Expected one retained scan in {name}")
        };
        let [region] = page.review_regions.as_slice() else {
            anyhow::bail!("Expected one pending scan region in {name}")
        };
        assert_eq!(heading.transcription, HEADING);
        assert_eq!(region.locator["asset"], image.asset);
        assert_eq!(builder_store::read_asset(root, &image.asset)?, SCAN);
        assert!(region.resolution.is_none());

        compose(root, &source.source_digest, page.number, &[&heading.id])?;
        let draft = run(root, &["inspect"])?;
        assert_eq!(draft["source"]["extraction_status"], "needs_review");
        assert_eq!(draft["book"]["status"], "needs_coverage");
        assert_eq!(draft["book"]["coverage_ready"], false);
        assert!(draft["book"].get("book_digest").is_none());
        assert_eq!(run(root, &["review"])?["status"], "needs_coverage");
        assert_eq!(
            invoke(root, &["inspect", "--book", "absent"])?
                .status
                .code(),
            Some(6)
        );
        let book_index = root.join("book/book.json");
        let saved_index = fs::read(&book_index)?;
        fs::write(&book_index, b"{")?;
        assert_eq!(invoke(root, &["inspect"])?.status.code(), Some(5));
        fs::write(&book_index, saved_index)?;
        let pending = refresh_coverage(root)?;
        assert_eq!(pending["pending_regions"], json!([region.id]));
        // A pending extraction has no reviewable dependency digest yet.
        write_json(
            root,
            "review.json",
            &json!({"reviewer":"fixture-reader",
            "observations":["Compared the typed heading with the scan awaiting transcription."]}),
        )?;
        reject(root, APPROVAL, "Publication source still needs review")?;
        reject(
            root,
            &["export", "--output", "pending.pdf"],
            "Publication source still needs review",
        )?;
        assert!(!root.join("pending.pdf").exists());

        write_json(
            root,
            "ocr.json",
            &json!({"source_digest":source.source_digest, "region_id":region.id,
            "reviewer":"fixture-reader", "method":"Visual transcription of the original scan", "disposition":"transcribed",
            "transcription":SCAN_READING, "additional_text":true}),
        )?;
        run(root, &["ocr", "--receipt", "ocr.json"])?;
        run(root, &["import", "--input", name])?;
        let reviewed = inspect(root)?;
        assert_eq!(reviewed.extraction_status, "extracted", "{name}");
        let [typed, transcribed] = reviewed.pages[0].spans.as_slice() else {
            anyhow::bail!("Expected heading and scan text in {name}")
        };
        assert_eq!(typed.id, heading.id);
        assert_eq!(typed.transcription, HEADING);
        assert_eq!(transcribed.transcription, SCAN_READING);
        assert_eq!(transcribed.kind, "reviewed_transcription");
        approve(root, Some("Publication coverage is stale"))?;

        let partial = refresh_coverage(root)?;
        assert_eq!(partial["unmapped_span_ids"], json!([transcribed.id]));
        assert_eq!(partial["pending_regions"], json!([]));
        assert_ne!(partial["reading_sha256"], pending["reading_sha256"]);
        approve(
            root,
            Some("Publication coverage still has unmapped source text"),
        )?;

        compose(
            root,
            &source.source_digest,
            page.number,
            &[&typed.id, &transcribed.id],
        )?;
        let full = refresh_coverage(root)?;
        assert_eq!(full["unmapped_span_ids"], json!([]));
        approve(root, None)?;
        let export = run(root, &["export", "--output", "reader.pdf"])?;
        let pdf = fs::read(root.join("reader.pdf"))?;
        assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
        assert_eq!(export["bytes"], pdf.len());
    }
    Ok(())
}

#[test]
fn repeated_decorative_rtf_images_need_separate_decisions_and_keep_the_heading() -> Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    run(root, &["init", "--title", "The warning bell"])?;
    fs::write(root.join("heading.rtf"), mixed_rtf(0)?)?;
    run(root, &["import", "--input", "heading.rtf"])?;
    let no_images = inspect(root)?;
    assert_eq!(no_images.extraction_status, "extracted");
    assert!(no_images.pages[0].review_regions.is_empty());

    fs::write(root.join("illustrated.rtf"), mixed_rtf(2)?)?;
    run(root, &["import", "--input", "illustrated.rtf"])?;
    let included = inspect(root)?;
    assert_eq!(included.extraction_status, "needs_review");
    let page = included
        .pages
        .first()
        .context("Missing illustrated RTF page")?;
    let [first, second] = page.review_regions.as_slice() else {
        anyhow::bail!("Expected a review for both occurrences")
    };
    assert_ne!(first.id, second.id);
    assert_eq!(first.locator["asset"], second.locator["asset"]);
    for (region, status) in [(first, "needs_review"), (second, "extracted")] {
        write_json(
            root,
            "decoration.json",
            &json!({"source_digest":included.source_digest,
            "region_id":region.id, "reviewer":"fixture-reader", "method":"Separate occurrence review",
            "disposition":"illustration_only"}),
        )?;
        run(root, &["ocr", "--receipt", "decoration.json"])?;
        let index = inspect(root)?;
        assert_eq!(index.extraction_status, status);
        assert_eq!(index.pages[0].spans.len(), 1);
        assert_eq!(index.pages[0].spans[0].transcription, HEADING);
    }
    Ok(())
}
