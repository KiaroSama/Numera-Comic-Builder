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

fn simple_book(root: &Path, output: &str) -> Result<()> {
    save_mask(&root.join("art.png"), 2, 1, &[0, 255])?;
    write_json(
        root,
        "composition.json",
        &json!({"title":"Manual fixture",
        "publication_mode":"manual","pages":[{"id":"p1","art":"art.png"}]}),
    )?;
    cli(
        root,
        &[
            "compose",
            "--device",
            "cpu",
            "--manifest",
            "composition.json",
            "--out",
            output,
        ],
        0,
    )?;
    Ok(())
}

fn approve_simple(root: &Path, output: &str, review: &Value) -> Result<Value> {
    write_json(
        root,
        "review.json",
        &json!({
            "book_digest":review["book_digest"],"dependency_sha256":review["dependency_sha256"],
            "reviewer":"fixture-reader","observations":["Compared the original and paired book page."]
        }),
    )?;
    cli(
        root,
        &[
            "review",
            "--book",
            output,
            "--reviewer",
            "fixture-reader",
            "--decision",
            "approved",
            "--evidence",
            "review.json",
        ],
        0,
    )
}

#[test]
fn coverage_before_review_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    cli(root, &["init", "--title", "Source fixture"], 0)?;
    fs::write(root.join("source.txt"), "The clock stopped.")?;
    let imported = cli(root, &["import", "--input", "source.txt"], 0)?;
    let plan = cli(root, &["plan"], 0)?;
    let spans = &plan["source_pages"][0]["span_ids"];
    save_mask(&root.join("art.png"), 2, 1, &[0, 255])?;
    write_json(
        root,
        "composition.json",
        &json!({"title":"Source fixture","publication_mode":"source_linked",
        "pages":[{"id":"p1","art":"art.png","source_pages":[1],"source_span_ids":spans}]}),
    )?;
    let run = || {
        cli(
            root,
            &[
                "resume",
                "--device",
                "cpu",
                "--manifest",
                "composition.json",
                "--out",
                "alternate",
            ],
            4,
        )
    };
    let missing_story = run()?;
    assert_eq!(missing_story["status"], "needs_coverage");
    assert_eq!(missing_story["book"], "alternate");
    assert!(
        missing_story["coverage_error"]
            .as_str()
            .unwrap_or_default()
            .contains("plans/story.json")
    );
    let preview = missing_story["next_command"]
        .as_str()
        .context("Missing preview")?;
    assert!(preview.contains("plan --manifest") && !preview.contains('>'));
    let report_path = Path::new("alternate").join("plans/coverage.json");
    assert_eq!(missing_story["coverage_path"], json!(report_path));
    assert!(missing_story.get("book_digest").is_none());
    fs::create_dir(root.join("alternate/plans"))?;
    fs::write(root.join(&report_path), b"previous report")?;
    cli(
        root,
        &["plan", "--manifest", "alternate/plans/story.json"],
        6,
    )?;
    assert_eq!(fs::read(root.join(&report_path))?, b"previous report");
    fs::remove_file(root.join(&report_path))?;
    write_json(
        root,
        "alternate/plans/story.json",
        &json!({"source_digest":imported["source_digest"],"pages":[
        {"id":"p1","source_pages":[1],"source_span_ids":spans}]}),
    )?;
    let missing_report = run()?;
    assert!(
        missing_report["coverage_error"]
            .as_str()
            .unwrap_or_default()
            .contains("plans/coverage.json")
    );
    let coverage = cli(
        root,
        &["plan", "--manifest", "alternate/plans/story.json"],
        0,
    )?;
    write_json(root, "alternate/plans/coverage.json", &coverage)?;
    let review = run()?;
    assert_eq!(review["status"], "needs_review");
    approve_simple(root, "alternate", &review)?;
    let result = cli(
        root,
        &[
            "resume",
            "--device",
            "cpu",
            "--manifest",
            "composition.json",
            "--out",
            "alternate",
        ],
        0,
    )?;
    assert_eq!(result["status"], "approved");

    let manual = tempfile::tempdir()?;
    simple_book(manual.path(), "book")?;
    assert_eq!(
        cli(
            manual.path(),
            &[
                "resume",
                "--device",
                "cpu",
                "--manifest",
                "composition.json"
            ],
            4
        )?["status"],
        "needs_review"
    );
    Ok(())
}

#[test]
fn inspect_output_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    cli(root, &["init", "--title", "Manual fixture"], 0)?;
    simple_book(root, "book")?;
    simple_book(root, "alternate")?;
    let review = cli(root, &["review", "--book", "alternate"], 0)?;
    approve_simple(root, "alternate", &review)?;
    let default = cli(root, &["inspect"], 0)?;
    assert_eq!(default["book"]["status"], "needs_review");
    let alternate = cli(root, &["inspect", "--book", "alternate"], 0)?;
    assert_eq!(alternate["book"]["status"], "approved");
    assert_eq!(alternate["book_path"], "alternate");
    cli(root, &["inspect", "--book", "absent"], 6)?;
    Ok(())
}

#[test]
fn export_options_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    simple_book(root, "book")?;
    let review = cli(root, &["review"], 0)?;
    approve_simple(root, "book", &review)?;
    for options in [
        vec!["--kind", "editable", "--output", "bad.pdf"],
        vec!["--edition", "unknown", "--output", "bad.zip"],
        vec!["--quality", "unknown", "--output", "bad.zip"],
        vec![
            "--kind",
            "editable",
            "--edition",
            "unknown",
            "--output",
            "bad.zip",
        ],
        vec![
            "--kind",
            "editable",
            "--quality",
            "unknown",
            "--output",
            "bad.zip",
        ],
    ] {
        let mut args = vec!["export"];
        args.extend(options);
        cli(root, &args, 2)?;
    }
    assert!(!root.join("bad.pdf").exists());
    assert!(!root.join("bad.zip").exists());
    for (name, kind) in [
        ("paired.zip", None),
        ("editable.zip", Some("editable")),
        ("reader.pdf", None),
    ] {
        let mut args = vec!["export", "--output", name];
        if let Some(kind) = kind {
            args.extend(["--kind", kind]);
        }
        let result = cli(root, &args, 0)?;
        assert!(root.join(name).is_file());
        assert!(result["disclosure"].is_object());
    }
    Ok(())
}

#[test]
fn character_reference_keys_match_generation_and_legacy_rekey_keeps_the_evidence() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let picture = root.join("traveller.png");
    save_mask(&picture, 8, 12, &[190; 96])?;
    let original = fs::read(&picture)?;
    let digest = builder_store::digest(&original);
    let history = root.join("references/history");
    let asset = root.join("assets/sha256").join(&digest);
    let long = "a".repeat(129);
    for key in ["旅人", long.as_str()] {
        let report = cli(
            root,
            &[
                "reference",
                "add",
                "--character",
                key,
                "--input",
                "traveller.png",
                "--locked",
            ],
            2,
        )?;
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|s| s.contains("traveller-1"))
        );
        assert!(!history.exists());
        assert!(!asset.exists());
    }

    let existing = cli(
        root,
        &[
            "reference",
            "add",
            "--character",
            "existing",
            "--input",
            "traveller.png",
            "--locked",
        ],
        0,
    )?;
    let make_sheet = |job: &str, character: &str| -> Result<()> {
        let mut req: Value = serde_json::from_str(include_str!(
            "../../../config/adapters/request.example.json"
        ))?;
        req["job_id"] = json!(job);
        req["page"] = json!(job);
        req["canvas"] = json!({"width":8,"height":12});
        req["intent"] = json!("character_sheet");
        req["story_position"] = json!(4);
        req["cast_ids"] = json!([character]);
        req["references"] =
            json!([{"role":"identity","path":format!("assets/sha256/{digest}"),"sha256":digest}]);
        req["capabilities"] = json!({"reference_inputs":"supported","max_references":5,"evidence":"Synthetic host accepts one fixture reference"});
        write_json(root, &format!("{job}.json"), &req)
    };
    make_sheet("current", "existing")?;
    let good = cli(root, &["jobs", "prepare", "--request", "current.json"], 0)?;
    assert_eq!(
        good["identity_authority"]["locks"]["existing"],
        json!([digest])
    );
    make_sheet("registered-job-only", "reserved")?;
    cli(
        root,
        &["jobs", "prepare", "--request", "registered-job-only.json"],
        0,
    )?;

    let legacy_identity = json!({"character":"旅人","role":"identity","sha256":digest,"valid_from":"3","valid_until":"8","locked":true});
    let legacy_costume = json!({"character":"旅人","role":"costume","sha256":digest,"valid_from":null,"valid_until":null,"locked":false});
    let (previous, _) = builder_store::current::<Value>(&history)?;
    let previous = builder_store::publish(
        &history,
        &json!([existing, legacy_identity, legacy_costume]),
        Some(&previous),
    )?;
    let previous_file = history.join("revisions").join(format!("{previous}.json"));
    let previous_bytes = fs::read(&previous_file)?;
    let before = fs::read(history.join("current.json"))?;
    let ledger = root.join("jobs/host/ledger.json");
    let jobs_before = fs::read(&ledger)?;
    for collision in ["existing", "reserved"] {
        let report = cli(
            root,
            &["reference", "rekey", "--from", "旅人", "--to", collision],
            2,
        )?;
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|s| s.contains("already used"))
        );
        assert_eq!(fs::read(history.join("current.json"))?, before);
    }
    let recovered = cli(
        root,
        &[
            "reference",
            "rekey",
            "--from",
            "旅人",
            "--to",
            "traveller-1",
        ],
        0,
    )?;
    assert_eq!(recovered["moved"], 2);
    let active = cli(root, &["reference", "list"], 0)?;
    assert_eq!(active[0], existing);
    let mut active_identity = legacy_identity;
    active_identity["character"] = json!("traveller-1");
    let mut active_costume = legacy_costume;
    active_costume["character"] = json!("traveller-1");
    assert_eq!(active, json!([existing, active_identity, active_costume]));
    assert_eq!(fs::read(&previous_file)?, previous_bytes);
    assert_eq!(fs::read(&asset)?, original);
    assert_eq!(fs::read(&ledger)?, jobs_before);

    make_sheet("migrated", "traveller-1")?;
    let good = cli(root, &["jobs", "prepare", "--request", "migrated.json"], 0)?;
    assert_eq!(
        good["identity_authority"]["locks"]["traveller-1"],
        json!([digest])
    );
    make_sheet("legacy", "旅人")?;
    cli(root, &["jobs", "prepare", "--request", "legacy.json"], 2)?;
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
    let cpu = run(&["verify", "--device", "cpu"])?;
    assert_eq!(cpu["compute"]["selected_device"], "cpu");
    assert_eq!(cpu["compute"]["gpu_tiles"], 0);
    assert_eq!(cpu["pages"], composed["pages"]);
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
