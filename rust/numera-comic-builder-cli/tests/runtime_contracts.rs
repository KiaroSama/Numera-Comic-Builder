use anyhow::Result;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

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

#[cfg(feature = "gpu")]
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
