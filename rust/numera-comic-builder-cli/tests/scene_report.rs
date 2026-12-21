use anyhow::Result;
use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Stdio},
};

#[test]
fn adaptation_coverage_cli_contract() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let source = root.join("source.txt");
    fs::write(&source, b"A courier arrives.")?;
    builder_io::import(&source, root, 1, None)?;
    let index = builder_io::inspect(root)?;
    let span = &index.pages[0].spans[0].id;
    fs::write(root.join("background"), b"background")?;
    let storyboard = json!({"schema_version":1,"source_digest":index.source_digest,
        "facts":{"arrival":{"text":"Courier arrives","source_span_ids":[span]}},
        "cast":{},"references":{"road":{"role":"background","path":"background",
            "approved_sha256":builder_store::digest(b"background")}},
        "scenes":{"road":{"background_id":"road"}},
        "beats":{"arrival":{"text":"Arrival","essential":true,"source_span_ids":[span],"fact_ids":["arrival"]}},
        "pages":[{"id":"page","panels":[{"id":"panel","scene_id":"road","beat_ids":["arrival"],
            "cast_ids":[],"prop_ids":[],"flow":{"reader_enters_with":"Road","story_job":"Arrival",
                "reader_leaves_with":"Courier","handoff":"Continue"}}]}]});
    let board = root.join("storyboard.json");
    fs::write(&board, serde_json::to_vec(&storyboard)?)?;
    let current = root.join("sources/extraction/current.json");
    let before = fs::read(&current)?;
    let output = Command::new(env!("CARGO_BIN_EXE_numera-comic-builder"))
        .current_dir(root)
        .arg("--project")
        .arg(root)
        .arg("--json")
        .args(["scene-report", "--storyboard"])
        .arg(&board)
        .stdin(Stdio::null())
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report["facts"][0]["fact_id"], "arrival");
    assert_eq!(report["facts"][0]["status"], "unresolved");
    assert_eq!(fs::read(current)?, before);
    Ok(())
}
