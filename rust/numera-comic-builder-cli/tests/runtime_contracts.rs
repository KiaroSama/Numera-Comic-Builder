use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

#[test]
fn review_arguments_contract() -> Result<()> {
    use serde_json::json;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    builder_render::raster::save_mask(&root.join("art.png"), 2, 1, &[0, 255])?;
    fs::write(
        root.join("manifest.json"),
        br#"{"title":"Decision fixture","pages":[{"id":"p1","art":"art.png"}]}"#,
    )?;
    builder_render::compose(&root.join("manifest.json"), &root.join("book"))?;
    let query = invoke(root, &["review"])?;
    assert_eq!(query.status.code(), Some(0));
    let review: Value = serde_json::from_slice(&query.stdout)?;
    fs::write(
        root.join("evidence.json"),
        serde_json::to_vec(&json!({
            "reviewer":"fixture-reader", "book_digest":review["book_digest"],
            "dependency_sha256":review["dependency_sha256"],
            "observations":["Compared the paired images and their original source pixels."]
        }))?,
    )?;

    let flags = [
        ("--decision", "approved"),
        ("--reviewer", "fixture-reader"),
        ("--evidence", "evidence.json"),
    ];
    for subset in 1..7 {
        let mut args = vec!["review"];
        for (i, (flag, value)) in flags.iter().enumerate() {
            if subset & (1 << i) != 0 {
                args.extend([*flag, *value]);
            }
        }
        let output = invoke(root, &args)?;
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(!root.join("reviews/history/current.json").exists());
    }
    let invalid = invoke(
        root,
        &[
            "review",
            "--decision",
            "approve",
            "--reviewer",
            "fixture-reader",
            "--evidence",
            "evidence.json",
        ],
    )?;
    assert_eq!(invalid.status.code(), Some(2));
    assert!(!root.join("reviews/history/current.json").exists());
    let approved = invoke(
        root,
        &[
            "review",
            "--decision",
            "approved",
            "--reviewer",
            "fixture-reader",
            "--evidence",
            "evidence.json",
        ],
    )?;
    assert!(
        approved.status.success(),
        "{}",
        String::from_utf8_lossy(&approved.stderr)
    );
    let query: Value = serde_json::from_slice(&invoke(root, &["review"])?.stdout)?;
    assert_eq!(query["status"], "approved");
    assert_eq!(
        query["history"].as_array().context("Review history")?.len(),
        1
    );
    Ok(())
}

#[test]
fn text_change_count_contract() -> Result<()> {
    use serde_json::json;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let manifest = root.join("composition.json");
    let regions = ["a", "b"]
        .map(|id| json!({"id":id,"kind":"speech","text":"Before","x":0,"y":0,"w":40,"h":40}));
    fs::write(
        &manifest,
        serde_json::to_vec(
            &json!({"title":"Batch edit","pages":[{"id":"p","art":"art.png","regions":regions}]}),
        )?,
    )?;
    let apply = |changes: Value| -> Result<Output> {
        fs::write(root.join("changes.json"), serde_json::to_vec(&changes)?)?;
        invoke(
            root,
            &[
                "text",
                "import",
                "--manifest",
                "composition.json",
                "--changes",
                "changes.json",
            ],
        )
    };
    let change = |id: &str, text: &str| json!({"page":"p","region":id,"text":text});
    let initial = fs::read(&manifest)?;
    let noop = apply(json!([change("a", "Before")]))?;
    assert!(noop.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&noop.stdout)?["changed_regions"],
        0
    );
    assert_eq!(fs::read(&manifest)?, initial);
    for invalid in [
        json!([change("a", "After"), change("a", "Other")]),
        json!([change("a", "After"), change("missing", "Other")]),
    ] {
        assert!(!apply(invalid)?.status.success());
        assert_eq!(fs::read(&manifest)?, initial);
    }
    let result = apply(json!([
        change("a", "After"),
        change("a", "After"),
        change("b", "Other")
    ]))?;
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout)?["changed_regions"],
        2
    );
    let saved: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    assert_eq!(saved["pages"][0]["regions"][0]["text"], "After");
    assert_eq!(saved["pages"][0]["regions"][1]["text"], "Other");
    Ok(())
}

#[test]
fn command_log_context_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    assert!(
        invoke(root, &["init", "--title", "Log fixture"])?
            .status
            .success()
    );
    for args in [
        vec!["jobs", "list"],
        vec!["cast", "list"],
        vec!["reference", "list"],
        vec![
            "text",
            "set",
            "--manifest",
            "missing-fixture-path.json",
            "--page",
            "p",
            "--region",
            "r",
            "--text",
            "private-test-sentinel",
        ],
    ] {
        invoke(root, &args)?;
        let log = fs::read_to_string(root.join("logs/builder.jsonl"))?;
        let rows = log
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<Result<Vec<_>, _>>()?;
        let pair = &rows[rows.len() - 2..];
        assert_eq!(pair[0]["run_id"], pair[1]["run_id"]);
        for row in pair {
            assert_eq!(row["command"], args[0]);
            assert_eq!(row["action"], args[1]);
            assert!(!row["action"].to_string().contains("private-test-sentinel"));
            assert!(!row["action"].to_string().contains("missing-fixture-path"));
        }
    }
    Ok(())
}

fn invoke(project: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_numera-comic-builder"))
        .current_dir(project)
        .arg("--project")
        .arg(project)
        .arg("--json")
        .args(args)
        .stdin(Stdio::null())
        .output()?)
}

#[test]
fn approved_studies_and_sheet_chroma_cli_contract() -> Result<()> {
    use serde_json::json;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(root.join("project.json"), b"{}")?;
    fs::create_dir(root.join("assets"))?;
    fs::write(root.join("assets/fixture"), b"asset")?;
    let report = invoke(root, &["storage-report"])?;
    assert!(
        report.status.success(),
        "{}",
        String::from_utf8_lossy(&report.stderr)
    );
    let report: Value = serde_json::from_slice(&report.stdout)?;
    assert_eq!(report["logical_bytes"], 7);
    assert_eq!(fs::read(root.join("assets/fixture"))?, b"asset");
    assert!(!root.join("logs").exists());

    builder_render::raster::save_mask(&root.join("sheet.png"), 2, 1, &[0, 255])?;
    let original = fs::read(root.join("sheet.png"))?;
    let chroma = invoke(root, &["cast", "sheet-chroma", "--image", "sheet.png"])?;
    assert!(chroma.status.success());
    let chroma: Value = serde_json::from_slice(&chroma.stdout)?;
    assert_eq!(chroma["monochrome_authority_allowed"], true);
    assert_eq!(chroma["unequal_visible_rgb_pixels"], 0);
    assert_eq!(fs::read(root.join("sheet.png"))?, original);

    fs::write(root.join("source.txt"), "A room stood empty.")?;
    let imported = invoke(root, &["import", "--input", "source.txt"])?;
    assert!(
        imported.status.success(),
        "{}",
        String::from_utf8_lossy(&imported.stderr)
    );
    let imported: Value = serde_json::from_slice(&imported.stdout)?;
    let scope = json!({"project_id":"fixture-gallery","source_sha256":imported["source_digest"],"cast_ids":[]});
    fs::write(root.join("scope.json"), serde_json::to_vec(&scope)?)?;
    let approval_packet = invoke(root, &["cast", "approval-packet", "--scope", "scope.json"])?;
    assert!(
        approval_packet.status.success(),
        "{}",
        String::from_utf8_lossy(&approval_packet.stderr)
    );
    fs::write(root.join("packet.json"), &approval_packet.stdout)?;
    let packet: Value = serde_json::from_slice(&approval_packet.stdout)?;
    let gallery = invoke(
        root,
        &[
            "cast",
            "gallery",
            "--scope",
            "packet.json",
            "--output",
            "gallery.html",
        ],
    )?;
    assert!(
        gallery.status.success(),
        "{}",
        String::from_utf8_lossy(&gallery.stderr)
    );
    let gallery: Value = serde_json::from_slice(&gallery.stdout)?;
    assert_eq!(gallery["packet_sha256"], packet["packet_sha256"]);
    let html = fs::read_to_string(root.join("gallery.html"))?;
    assert!(html.contains(packet["packet_sha256"].as_str().context("Packet digest")?));
    assert!(!root.join("reviews/history/current.json").exists());
    Ok(())
}

#[test]
fn invalid_lettering_targets_leave_their_directory_untouched() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let changes = r#"[{"page":"p1","region":"speech","text":"New"}]"#;
    fs::write(root.join("changes.json"), changes)?;
    for action in ["set", "import"] {
        for (case, contents) in [
            ("missing", None),
            ("malformed", Some("{")),
            ("unrelated", Some(r#"{"owner":"another project"}"#)),
            ("unknown-page", Some(r#"{"pages":[]}"#)),
            ("directory", None),
        ] {
            let target = format!("{action}-{case}/manifest.json");
            let manifest = root.join(&target);
            let folder = manifest.parent().context("Missing fixture directory")?;
            fs::create_dir(folder)?;
            fs::write(folder.join("notes.txt"), b"Keep these notes.")?;
            if let Some(data) = contents {
                fs::write(&manifest, data)?;
            } else if case == "directory" {
                fs::create_dir(&manifest)?;
            }
            let mut args = vec!["text", action, "--manifest", target.as_str()];
            if action == "set" {
                args.extend(["--page", "p1", "--region", "speech", "--text", "New"]);
            } else {
                args.extend(["--changes", "changes.json"]);
            }
            assert!(!invoke(root, &args)?.status.success(), "{target}");
            let expected_entries = if case == "missing" { 1 } else { 2 };
            assert_eq!(fs::read_dir(folder)?.count(), expected_entries, "{target}");
            assert_eq!(fs::read(folder.join("notes.txt"))?, b"Keep these notes.");
            if let Some(data) = contents {
                assert_eq!(fs::read(&manifest)?, data.as_bytes(), "{target}");
            }
        }
    }
    Ok(())
}

#[test]
fn concurrent_lettering_edits_retain_every_acknowledged_region() -> Result<()> {
    use serde_json::json;
    use std::sync::Barrier;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let regions: Vec<_> = (0..8)
        .map(|i| json!({"id":i.to_string(),"kind":"speech","text":"Before","x":0,"y":0,"w":40,"h":40}))
        .collect();
    let manifest = root.join("composition.json");
    let book =
        json!({"title":"Shared edit","pages":[{"id":"p","art":"original.png","regions":regions}]});
    fs::write(&manifest, serde_json::to_vec(&book)?)?;
    fs::write(
        root.join("changes.json"),
        br#"[{"page":"p","region":"0","text":"After"}]"#,
    )?;
    let barrier = Barrier::new(regions.len());
    std::thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = (0..regions.len())
            .map(|i| {
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    if i == 0 {
                        invoke(
                            root,
                            &[
                                "text",
                                "import",
                                "--manifest",
                                "composition.json",
                                "--changes",
                                "changes.json",
                            ],
                        )
                    } else {
                        invoke(
                            root,
                            &[
                                "text",
                                "set",
                                "--manifest",
                                "composition.json",
                                "--page",
                                "p",
                                "--region",
                                &i.to_string(),
                                "--text",
                                "After",
                            ],
                        )
                    }
                })
            })
            .collect();
        for worker in workers {
            let result = worker
                .join()
                .map_err(|_| anyhow::anyhow!("Editor thread panicked"))??;
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        Ok(())
    })?;
    let updated: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    let saved = updated["pages"][0]["regions"]
        .as_array()
        .context("Saved regions")?;
    assert_eq!(saved.len(), regions.len());
    for region in saved {
        assert_eq!(region["text"], "After", "{region}");
    }
    Ok(())
}

#[test]
fn device_comparison_keeps_evidence_and_returns_validation_failure() -> Result<()> {
    use builder_render::raster::save_mask;

    let temp = tempfile::tempdir()?;
    let clean = temp.path().join("clean.png");
    let lettered = temp.path().join("lettered.png");
    let mask = temp.path().join("mask.png");
    save_mask(&clean, 2, 1, &[10, 20])?;
    save_mask(&lettered, 2, 1, &[10, 21])?;
    let check = |device| {
        invoke(
            temp.path(),
            &[
                "device-check",
                "--device",
                device,
                "--clean",
                "clean.png",
                "--lettered",
                "lettered.png",
                "--mask",
                "mask.png",
            ],
        )
    };
    save_mask(&mask, 2, 1, &[0, 255])?;
    let covered = check("cpu")?;
    assert_eq!(covered.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&covered.stdout)?["valid"],
        true
    );

    save_mask(&mask, 2, 1, &[0, 0])?;
    let uncovered = check("cpu")?;
    assert_eq!(uncovered.status.code(), Some(5));
    let report: Value = serde_json::from_slice(&uncovered.stdout)?;
    assert_eq!(report["valid"], false);
    assert_eq!(report["unmasked_changed_pixels"], 1);
    assert_eq!(
        report["first_unmasked_change"],
        serde_json::json!({"x":1,"y":0})
    );
    assert_eq!(check("invalid-device")?.status.code(), Some(2));

    let doctor: Value = serde_json::from_slice(&invoke(temp.path(), &["doctor"])?.stdout)?;
    if doctor["device"]["hardware_compute_candidate"] == false {
        let gpu = check("gpu")?;
        assert_eq!(gpu.status.code(), Some(3));
        assert!(String::from_utf8(gpu.stderr)?.contains("blocked_capability"));
        let auto = check("auto")?;
        assert_eq!(auto.status.code(), Some(5));
        let report: Value = serde_json::from_slice(&auto.stdout)?;
        assert_eq!(report["selected_device"], "cpu");
        assert!(report["fallback_reason"].is_string());
    }
    Ok(())
}

#[test]
fn command_errors_hide_sensitive_input_and_keep_context() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    assert!(
        invoke(root, &["init", "--title", "Diagnostics fixture"])?
            .status
            .success()
    );
    let cases = [
        (
            "https://example.invalid/image.png?signature=fixture-signed",
            "fixture-signed",
        ),
        (
            "https://fixture-login:fixture-pass@example.invalid/image.png",
            "fixture-pass",
        ),
        ("token=fixture-token", "fixture-token"),
        ("Authorization: Bearer fixture-header", "fixture-header"),
    ];
    for (art, sensitive) in cases {
        let input = serde_json::json!({
            "title":"Diagnostics fixture",
            "pages":[{"id":"p1","art":art}]
        });
        fs::write(root.join("invalid-art.json"), serde_json::to_vec(&input)?)?;
        let result = invoke(root, &["compose", "--manifest", "invalid-art.json"])?;
        assert!(!result.status.success());
        let diagnostics = String::from_utf8(result.stderr)?;
        assert!(diagnostics.contains("Compose page p1"), "{diagnostics}");
        assert!(!diagnostics.contains(sensitive));
        let records = fs::read_to_string(root.join("logs/builder.jsonl"))?;
        assert!(!records.contains(sensitive));
    }
    Ok(())
}

#[test]
fn project_log_rotates_and_keeps_command_outcome_records() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    assert!(
        invoke(root, &["init", "--title", "Log fixture"])?
            .status
            .success()
    );
    let log = root.join("logs/builder.jsonl");
    fs::OpenOptions::new()
        .write(true)
        .open(&log)?
        .set_len(1 << 20)?;
    assert!(invoke(root, &["inspect"])?.status.success());
    let records = fs::read_to_string(log)?;
    let rows = records
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        rows.iter()
            .any(|row| row["command"] == "inspect" && row["exit_code"] == 0)
    );
    assert!(
        rows.iter()
            .all(|row| row["ts"].as_str().is_some_and(|ts| ts.ends_with('Z')))
    );
    assert!(root.join("logs/builder.1.jsonl").is_file());
    Ok(())
}

#[test]
fn book_verification_classifies_validation_io_and_arguments() -> Result<()> {
    use builder_render::{
        compose,
        raster::{file_sha, save_mask},
    };
    use serde_json::json;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    let plan = root.join("plan.json");
    save_mask(&root.join("art.png"), 4, 3, &[170; 12])?;
    fs::write(
        &plan,
        br#"{"title":"Validation fixture","pages":[{"id":"p1","art":"art.png","regions":[]}]}"#,
    )?;
    compose(&plan, &book)?;
    let index = book.join("book.json");
    let index_bytes = fs::read(&index)?;
    let data: Value = serde_json::from_slice(&index_bytes)?;
    let map = book.join(data["pages"][0]["text_map"].as_str().context("Text map")?);
    let revision = map.parent().context("Revision directory")?;
    let mask = revision.join("layers/text-mask.png");
    let manifest = revision.join("manifest.json");
    let valid_mask = fs::read(&mask)?;
    let valid_manifest = fs::read(&manifest)?;

    let pending = invoke(root, &["review"])?;
    assert_eq!(pending.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<Value>(&pending.stdout)?["status"],
        "needs_review"
    );
    assert_eq!(invoke(root, &["verify"])?.status.code(), Some(0));
    assert_eq!(
        invoke(root, &["verify", "--unknown-option"])?.status.code(),
        Some(2)
    );
    assert_eq!(
        invoke(root, &["verify", "--book", "absent"])?.status.code(),
        Some(6)
    );

    for path in [
        &map,
        &manifest,
        &revision.join("index-entry.json"),
        &book.join("pages/p1/current.json"),
    ] {
        let bytes = fs::read(path)?;
        fs::remove_file(path)?;
        fs::create_dir(path)?;
        assert_eq!(
            invoke(root, &["verify"])?.status.code(),
            Some(6),
            "{path:?}"
        );
        fs::remove_dir(path)?;
        fs::write(path, b"{")?;
        assert_eq!(
            invoke(root, &["verify"])?.status.code(),
            Some(5),
            "{path:?}"
        );
        fs::write(path, bytes)?;
    }

    save_mask(&mask, 4, 3, &[255; 12])?;
    let mut conflicting: Value = serde_json::from_slice(&valid_manifest)?;
    conflicting["mask_sha256"] = json!(file_sha(&mask)?);
    let conflicting = serde_json::to_vec(&conflicting)?;
    fs::write(&manifest, &conflicting)?;
    let bad_mask = fs::read(&mask)?;
    let failure = invoke(root, &["verify"])?;
    assert_eq!(failure.status.code(), Some(5));
    let error = String::from_utf8(failure.stderr)?;
    assert!(error.contains("Verify page p1"));
    assert!(error.contains("Stored mask differs from the union of rendered glyph coverage"));
    assert_eq!(fs::read(&index)?, index_bytes);
    assert_eq!(fs::read(&manifest)?, conflicting);
    assert_eq!(fs::read(&mask)?, bad_mask);
    fs::write(&mask, valid_mask)?;
    fs::write(&manifest, valid_manifest)?;
    assert_eq!(invoke(root, &["verify"])?.status.code(), Some(0));
    Ok(())
}

#[test]
fn cpu_doctor_does_not_enumerate_adapters() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for args in [["doctor", "--device", "cpu"], ["--device", "cpu", "doctor"]] {
        let output = invoke(temp.path(), &args)?;
        assert!(output.status.success());
        let value: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(value["device"]["selected"], "cpu");
        assert_eq!(value["device"]["probed"], false);
        assert!(value["device"].get("adapters").is_none());
    }
    Ok(())
}

#[cfg(not(feature = "gpu"))]
#[test]
fn non_gpu_build_contract() -> Result<()> {
    let status = builder_gpu::doctor();
    assert_eq!(status["status"], "feature_disabled");
    assert_eq!(status["probed"], false);
    device_comparison_keeps_evidence_and_returns_validation_failure()
}

#[test]
fn device_contract_contract() -> Result<()> {
    cpu_doctor_does_not_enumerate_adapters()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    builder_render::raster::save_mask(&root.join("art.png"), 2, 1, &[0, 255])?;
    fs::write(
        root.join("manifest.json"),
        br#"{"title":"Device fixture","pages":[{"id":"p1","art":"art.png"}]}"#,
    )?;
    let comparator = builder_gpu::PageComparator::new("auto")?;
    assert_eq!(comparator.report()["selected_device"], "cpu");
    assert_eq!(comparator.report()["gpu_tiles"], 0);
    let run = |args: &[&str], expected: i32, compute: bool| -> Result<()> {
        let output = invoke(root, args)?;
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout)?;
        if compute {
            assert_eq!(result["compute"]["selected_device"], "cpu");
            assert_eq!(result["compute"]["gpu_tiles"], 0);
        } else {
            assert!(result.get("compute").is_none());
        }
        Ok(())
    };
    run(&["compose", "--manifest", "manifest.json"], 0, false)?;
    run(&["verify"], 0, false)?;
    run(&["verify", "--device", "cpu"], 0, true)?;
    run(&["resume", "--manifest", "manifest.json"], 4, false)?;
    run(
        &["resume", "--manifest", "manifest.json", "--device", "cpu"],
        4,
        true,
    )?;
    #[cfg(not(feature = "gpu"))]
    for cmd in ["doctor", "verify"] {
        let output = invoke(root, &[cmd, "--device", "gpu"])?;
        assert_eq!(output.status.code(), Some(3));
        assert!(String::from_utf8(output.stderr)?.contains("blocked_capability"));
    }
    Ok(())
}
