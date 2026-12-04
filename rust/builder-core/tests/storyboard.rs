use anyhow::Result;
use builder_core::{SourceIndex, SourcePage, SourceSpan, storyboard};
use builder_store::digest;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;

fn fixture(root: &Path) -> Result<(SourceIndex, Value)> {
    let mut page = SourcePage::new(1, "pdf:page:1");
    for (id, text) in [
        ("s1", "The keeper offers a key."),
        ("s2", "The gate opens."),
    ] {
        page.spans.push(SourceSpan {
            id: id.into(),
            digest: digest(text.as_bytes()),
            transcription: text.into(),
            reading_text: None,
            script: "Latin".into(),
            method: "original".into(),
            kind: "paragraph".into(),
            locator: json!({"line":id}),
        });
    }
    let index = SourceIndex {
        schema_version: 1,
        source_name: "own.txt".into(),
        source_digest: digest(b"original"),
        extraction_status: "extracted".into(),
        format: "txt".into(),
        original_path: "original.txt".into(),
        total_pages: 1,
        selected_range: [1, 1],
        pages: vec![page],
        reference_inventory: vec![],
        saved_page_reviews: Default::default(),
    };
    for f in ["hall", "keeper", "key", "art-one", "art-two"] {
        fs::write(root.join(f), f.as_bytes())?;
    }
    let asset = |role: &str, name: &str| json!({"role":role,"path":name,"approved_sha256":digest(name.as_bytes()),"description":format!("Original {name}")});
    let flow = |input: &str, job: &str, output: &str, next: &str| json!({"reader_enters_with":input,"story_job":job,"reader_leaves_with":output,"handoff":next});
    let board = json!({
        "schema_version":1,"source_digest":index.source_digest,
        "facts":{"f1":{"text":"Keeper has the key.","source_span_ids":["s1"]}},
        "cast":{"keeper":{"fact_ids":["f1"],"reference_id":"keeper"}},
        "references":{"hall":asset("background","hall"),"keeper":asset("identity","keeper"),"key":asset("prop","key")},
        "scenes":{"hall":{"background_id":"hall","description":"Stone gate","time_weather":"Day"}},
        "beats":{"offers":{"essential":true,"text":"The keeper offers the key","source_span_ids":["s1"],"fact_ids":["f1"]},
                 "opens":{"essential":true,"text":"The gate opens","source_span_ids":["s2"],"fact_ids":[]}},
        "pages":[{"id":"p1","panels":[
          {"id":"q1","scene_id":"hall","beat_ids":["offers"],"cast_ids":["keeper"],"prop_ids":["key"],"art_path":"art-one","flow":flow("A closed gate","Show the offer","Key in hand","Look at the gate")},
          {"id":"q2","scene_id":"hall","beat_ids":["opens"],"cast_ids":[],"prop_ids":[],"art_path":"art-two","flow":flow("Key in hand","Reveal the way out","Gate is open","Turn the page")}
        ]}],"approvals":{}});
    Ok((index, board))
}
fn run(root: &Path, index: &SourceIndex, board: &Value) -> Result<Value> {
    let p = root.join("board.json");
    fs::write(&p, serde_json::to_vec(board)?)?;
    storyboard(index, root, &p)
}
#[test]
fn scoped_actual_bytes_review_source_flow_and_reference_briefs() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (index, mut board) = fixture(root)?;
    let first = run(root, &index, &board)?;
    assert_eq!(first["ready_for_approval"], true);
    assert_eq!(first["approved"], false);
    assert_eq!(
        first["panels"][0]["references"].as_object().unwrap().len(),
        3
    );
    assert_eq!(
        first["panels"][1]["references"].as_object().unwrap().len(),
        1
    );
    let brief = &first["reference_briefs"]["scenes"]["hall"];
    assert!(
        brief["background_brief"]
            .as_str()
            .unwrap()
            .contains("Stone gate")
    );
    assert!(
        brief["prop_briefs"]["key"]
            .as_str()
            .unwrap()
            .contains("Original key")
    );
    assert!(!brief.to_string().contains("{{"));
    for p in first["panels"].as_array().unwrap() {
        board["approvals"][p["id"].as_str().unwrap()] =
            json!({"reviewer":"Editor","dependency_sha256":p["dependency_sha256"]});
    }
    assert_eq!(run(root, &index, &board)?["approved"], true);
    fs::write(root.join("key"), b"changed at same path")?;
    let changed = run(root, &index, &board)?;
    assert_eq!(changed["ready_for_approval"], false);
    assert_eq!(changed["panels"][0]["status"], "stale");
    assert_eq!(changed["panels"][1]["status"], "approved");
    fs::write(root.join("key"), b"key")?;
    fs::write(root.join("art-two"), b"new art at same path")?;
    let changed = run(root, &index, &board)?;
    assert_eq!(changed["panels"][0]["status"], "approved");
    assert_eq!(changed["panels"][1]["status"], "stale");
    Ok(())
}
#[test]
fn detects_omissions_invalid_flow_and_unsafe_dependencies() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (index, mut board) = fixture(root)?;
    board["pages"][0]["panels"][1]["beat_ids"] = json!(["offers"]);
    assert_eq!(
        run(root, &index, &board)?["missing_essential_beats"],
        json!(["opens"])
    );
    board["beats"]["opens"]["essential"] = json!(false);
    assert_eq!(
        run(root, &index, &board)?["uncovered_source_span_ids"],
        json!(["s2"])
    );
    board["pages"][0]["panels"][0]["flow"]["handoff"] = json!("");
    assert!(run(root, &index, &board).is_err());
    board["pages"][0]["panels"][0]["flow"]["handoff"] = json!("Continue");
    board["references"]["hall"]["path"] = json!("../outside");
    assert!(run(root, &index, &board).is_err());
    Ok(())
}
