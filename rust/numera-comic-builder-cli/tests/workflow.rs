use anyhow::{Context, Result};
use builder_render::raster::{file_sha, save_mask};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn cli(root: &Path, args: &[&str], expected_code: i32) -> Result<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_numera-comic-builder"))
        .current_dir(root)
        .args(["--project", ".", "--json"])
        .args(args)
        .output()?;
    assert_eq!(
        output.status.code(),
        Some(expected_code),
        "{args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.stdout.is_empty() {
        let stderr = std::str::from_utf8(&output.stderr)?;
        let error = stderr.lines().last().context("Missing CLI error")?;
        return Ok(serde_json::from_str(error)?);
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn write_json(root: &Path, name: &str, value: &Value) -> Result<()> {
    fs::write(root.join(name), serde_json::to_vec(value)?)?;
    Ok(())
}

fn approve_castless_fixture(root: &Path, project_id: &Value, source_sha: &Value) -> Result<()> {
    let scope = json!({"project_id":project_id,"source_sha256":source_sha,"cast_ids":[]});
    write_json(root, "scope.json", &scope)?;
    let packet = cli(
        root,
        &["cast", "approval-packet", "--scope", "scope.json"],
        0,
    )?;
    let packet_sha = packet["packet_sha256"]
        .as_str()
        .context("Missing cast packet digest")?;
    for action in ["preflight-page", "prepare-page"] {
        let denied = cli(root, &["jobs", action, "--spec", "page.json"], 2)?;
        assert!(
            denied["error"]
                .as_str()
                .context("Missing reason for denying story work")?
                .to_lowercase()
                .contains("human"),
            "{action} did not identify the missing human decision: {denied}"
        );
    }
    let ledger = cli(root, &["jobs", "list"], 0)?;
    assert!(ledger["jobs"].as_object().context("Job ledger")?.is_empty());

    let mut decision = scope;
    decision["packet_sha256"] = json!(packet_sha);
    decision["human_id"] = json!("fixture-human-operator");
    decision["decision"] = json!("approve");
    decision["evidence"] =
        json!("Synthetic operator confirms the imported rain-gauge story has no cast.");
    write_json(root, "human-decision.json", &decision)?;
    cli(
        root,
        &["cast", "human-approve", "--receipt", "human-decision.json"],
        0,
    )?;
    Ok(())
}

#[test]
fn import_to_paired_pdfs_preserves_source_links_and_review_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let run = |args: &[&str]| cli(root, args, 0);
    run(&["init", "--title", "Rain gauge"])?;
    fs::write(root.join("source.txt"), "Rain fell.\x0cThe gauge filled.")?;
    let imported = run(&[
        "import",
        "--input",
        "source.txt",
        "--first",
        "1",
        "--last",
        "1",
    ])?;
    assert_eq!(imported["total_pages"], 2);
    assert_eq!(imported["indexed_pages"], 1);
    let plan = run(&["plan"])?;
    let spans = &plan["source_pages"][0]["span_ids"];
    assert_eq!(spans.as_array().context("Source spans")?.len(), 1);

    let mut request: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    request["source_sha256"] = imported["source_digest"].clone();
    request["intent"] = json!("story_page");
    request["prompt"] = json!("An empty rain gauge in a shower.");
    request["constraints"] = json!([]);
    request["budget"] = json!({"book_images":1,"chapter_images":1,"max_attempts":1});
    request["canvas"] = json!({"width":200,"height":140,"accept_native_dimensions":true});
    write_json(
        root,
        "page.json",
        &json!({
            "base":request,
            "panels":[{"id":"gauge","rect":[0,0,200,140],"prompt":"Rain dots the water surface."}]
        }),
    )?;
    approve_castless_fixture(root, &request["project_id"], &imported["source_digest"])?;
    let mut unbound = request.clone();
    unbound["cast_ids"] = json!(["observer"]);
    write_json(root, "unbound.json", &unbound)?;
    let failed = cli(root, &["jobs", "prepare", "--request", "unbound.json"], 2)?;
    assert!(
        failed["error"]
            .as_str()
            .context("Cast error")?
            .contains("reviewed appearance binding")
    );
    let preview = run(&["jobs", "preflight-page", "--spec", "page.json"])?;
    assert_eq!(preview["mode"], "page");
    let requests = preview["jobs"].as_array().context("Preview requests")?;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["source_sha256"], imported["source_digest"]);
    assert_eq!(requests[0]["budget"]["book_images"], 1);
    let jobs = run(&["jobs", "list"])?;
    assert!(
        jobs["jobs"]
            .as_object()
            .context("Job ledger after preview")?
            .is_empty()
    );
    let prepared = run(&["jobs", "prepare-page", "--spec", "page.json"])?;
    assert_eq!(prepared, preview);
    let part = &prepared["parts"][0];
    let job = part["job_id"].as_str().context("Prepared job ID")?;
    let page_id = prepared["plan_id"].as_str().context("Page plan ID")?;
    // The fixture supplies its own pixels through the manual-original route.
    let pixels: Vec<u8> = (0..200 * 140).map(|i| (i % 223) as u8).collect();
    let art = root.join("rain.png");
    save_mask(&art, 200, 140, &pixels)?;
    let digest = file_sha(&art)?;
    write_json(
        root,
        "receipt.json",
        &json!({
            "request_sha256":part["request_sha256"],"attempt":0,"provider_id":"host",
            "route_model_id":"host-image-tool","evidence":"manual_import","original":true,
            "file_sha256":digest,"width":200,"height":140,"reference_sha256":[]
        }),
    )?;
    let accepted = run(&[
        "jobs",
        "accept",
        "--job",
        job,
        "--receipt",
        "receipt.json",
        "--original",
        "rain.png",
    ])?;
    assert_eq!(accepted["status"], "pending_visual_review");
    let original = accepted["original"]
        .as_str()
        .context("Original asset path")?;
    assert_eq!(file_sha(&root.join(original))?, digest);

    let assembled = run(&["jobs", "assemble-page", "--plan", page_id])?;
    assert_eq!(assembled["parts"][0]["source_sha256"], digest);
    let caption = json!({"id":"caption","kind":"caption","text":"Rain fell.","space":"caption",
        "rect":[0.05,0.1,0.8,0.8],"font_size":18,"min_font_size":14,
        "source_pages":[1],"source_span_ids":spans});
    write_json(
        root,
        "layout-plan.json",
        &json!({
            "title":"Rain gauge","trim":[200,200],"pages":[{
                "id":"p1","source_pages":[1],"source_span_ids":spans,
                "rows":[{"caption_height":60,"panels":[{"id":"gauge","art":assembled["art"],
                    "sha256":assembled["sha256"],"regions":[caption]}]}]
            }]
        }),
    )?;
    let layout = run(&["layout", "--plan", "layout-plan.json", "--out", "layout"])?;
    let manifest = layout["composition"]
        .as_str()
        .context("Prepared composition")?;
    assert_eq!(layout["sha256"], file_sha(Path::new(manifest))?);
    let audit = run(&["plan", "--manifest", manifest])?;
    assert_eq!(audit["mapped_source_spans"], 1);
    assert_eq!(audit["unmapped_pages"], json!([]));
    let composed = run(&["compose", "--manifest", manifest])?;
    assert_eq!(composed["page_count"], 1);
    assert_eq!(composed["pages"][0]["unmasked_changed_pixels"], 0);
    assert!(composed["pages"][0]["changed_pixels"].as_u64().unwrap_or(0) > 0);
    assert_eq!(run(&["verify"])?, composed);
    let book_dir = root.join("book");
    let book: Value = serde_json::from_slice(&fs::read(book_dir.join("book.json"))?)?;
    let map = book["pages"][0]["text_map"]
        .as_str()
        .context("Text map path")?;
    let text_map: Value = serde_json::from_slice(&fs::read(book_dir.join(map))?)?;
    assert_eq!(text_map["regions"][0]["source_span_ids"], *spans);
    fs::create_dir(book_dir.join("plans"))?;
    write_json(
        root,
        "book/plans/story.json",
        &json!({"source_digest": audit["source_digest"], "pages":[{
            "id":"p1","source_pages":[1],"source_span_ids":spans
        }]}),
    )?;
    let coverage = run(&["plan", "--manifest", "book/plans/story.json"])?;
    write_json(root, "book/plans/coverage.json", &coverage)?;
    let review = cli(root, &["resume", "--manifest", manifest], 4)?;
    assert_eq!(review["status"], "needs_review");
    for extension in ["pdf", "cbz", "epub", "zip"] {
        let output = format!("pending.{extension}");
        let refusal = cli(root, &["export", "--output", &output], 2)?;
        assert!(
            refusal["error"]
                .as_str()
                .context("Publication error")?
                .contains("approval")
        );
        assert!(!root.join(output).exists());
    }
    write_json(
        root,
        "review.json",
        &json!({"book_digest":review["book_digest"], "dependency_sha256":review["dependency_sha256"], "reviewer":"fixture-reader",
        "observations":["Compared the caption and both images to the first source page."]}),
    )?;
    run(&[
        "review",
        "--reviewer",
        "fixture-reader",
        "--decision",
        "changes_requested",
        "--evidence",
        "review.json",
    ])?;
    cli(root, &["export", "--output", "rejected.pdf"], 2)?;
    assert!(!root.join("rejected.pdf").exists());
    run(&[
        "review",
        "--reviewer",
        "fixture-reader",
        "--decision",
        "approved",
        "--evidence",
        "review.json",
    ])?;
    for edition in ["clean", "lettered"] {
        let name = format!("{edition}.pdf");
        let exported = run(&["export", "--edition", edition, "--output", &name])?;
        let pdf = fs::read(root.join(name))?;
        assert_eq!(exported["bytes"], pdf.len());
        assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
    }
    assert_ne!(
        file_sha(&root.join("clean.pdf"))?,
        file_sha(&root.join("lettered.pdf"))?
    );
    fs::write(root.join("source.txt"), "Rain fell. The gauge leaked.")?;
    run(&[
        "import",
        "--input",
        "source.txt",
        "--first",
        "1",
        "--last",
        "1",
    ])?;
    assert_eq!(run(&["review"])?["status"], "stale");
    cli(root, &["export", "--output", "stale.pdf"], 2)?;
    assert!(!root.join("stale.pdf").exists());
    Ok(())
}
