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
    assert_eq!(first["uncovered_source_span_ids"], json!([]));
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
    assert_eq!(
        run(root, &index, &board)?["uncovered_source_span_ids"],
        json!(["s2"])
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

#[test]
fn active_span_counts_contract() -> Result<()> {
    let tmp = tempdir()?;
    let (mut index, _) = fixture(tmp.path())?;
    let page = &mut index.pages[0];
    let original = page.spans[0].clone();
    page.spans[0].reading_text = Some(String::new());
    let mut correction = original.clone();
    correction.id = "reviewed".into();
    correction.kind = "reviewed_transcription".into();
    correction.locator = json!({"region":"r1","replaces":["s1"]});
    page.spans.push(correction);
    page.review_regions.push(builder_core::ReviewRegion {
        id: "r1".into(), reason:"Correction".into(), locator:json!({}),
        resolution: Some(json!({"disposition":"transcribed","reviewer":"Editor","receipt_digest":digest(b"receipt")})),
    });
    let mut final_reading = page.spans[2].clone();
    page.spans[2].reading_text = Some(String::new());
    final_reading.id = "final".into();
    final_reading.locator = json!({"region":"r2","replaces":["reviewed"]});
    page.spans.push(final_reading);
    page.review_regions.push(builder_core::ReviewRegion {
        id: "r2".into(), reason:"Further correction".into(), locator:json!({}),
        resolution: Some(json!({"disposition":"transcribed","reviewer":"Editor","receipt_digest":digest(b"receipt-two")})),
    });
    let plan = |ids: &[&str]| {
        serde_json::to_vec(&json!({"pages":[{"id":"p1","source_pages":[1],"source_span_ids":ids}]}))
    };
    let old = builder_core::review_coverage(&index, "revision", &plan(&["s1", "s2"])?)?;
    assert_eq!(old.source_span_count, 2);
    assert_eq!(old.mapped_source_spans, 1);
    assert_eq!(old.unmapped_span_ids, ["final"]);
    assert_eq!(old.linked_historical_span_ids, ["s1"]);
    let all = builder_core::review_coverage(
        &index,
        "revision",
        &plan(&["s1", "s2", "reviewed", "final"])?,
    )?;
    assert_eq!(all.mapped_source_spans, 2);
    assert!(all.unmapped_span_ids.is_empty());
    assert_eq!(all.reviewed_excluded_span_ids, ["reviewed", "s1"]);
    let mut legacy = serde_json::to_value(&all)?;
    legacy
        .as_object_mut()
        .unwrap()
        .remove("linked_historical_span_ids");
    let legacy: builder_core::CoverageReport = serde_json::from_value(legacy)?;
    assert!(legacy.linked_historical_span_ids.is_empty());
    Ok(())
}

#[test]
fn page_turn_review_contract() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (index, mut board) = fixture(root)?;
    let second = board["pages"][0]["panels"]
        .as_array_mut()
        .unwrap()
        .pop()
        .unwrap();
    board["pages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p2","panels":[second]}));
    let first = run(root, &index, &board)?;
    for panel in first["panels"].as_array().unwrap() {
        board["approvals"][panel["id"].as_str().unwrap()] =
            json!({"reviewer":"Editor","dependency_sha256":panel["dependency_sha256"]});
    }
    let legacy = run(root, &index, &board)?;
    assert_eq!(legacy["approved"], true);
    assert_eq!(legacy["sequence_status"], "needs_review");
    board["sequence_approval"] =
        json!({"reviewer":"Editor","dependency_sha256":legacy["sequence_sha256"]});
    assert_eq!(run(root, &index, &board)?["sequence_status"], "approved");
    board["pages"].as_array_mut().unwrap().swap(0, 1);
    let reordered = run(root, &index, &board)?;
    assert_eq!(reordered["sequence_status"], "stale");
    assert_eq!(reordered["approved"], false);
    assert!(
        reordered["panels"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["status"] == "approved")
    );
    Ok(())
}

#[test]
fn adaptation_coverage_contract() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (mut index, mut board) = fixture(root)?;
    let mut third_span = index.pages[0].spans[1].clone();
    third_span.id = "s3".into();
    third_span.transcription = "The keeper conceals a torn map.".into();
    third_span.digest = digest(third_span.transcription.as_bytes());
    index.pages[0].spans.push(third_span);
    let second = board["pages"][0]["panels"]
        .as_array_mut()
        .unwrap()
        .pop()
        .unwrap();
    board["pages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p2","panels":[second]}));
    board["facts"]["f2"] = json!({"text":"The gate opens","source_span_ids":["s2"]});
    board["facts"]["f3"] = json!({"text":"The gate is accessible","source_span_ids":["s2"]});
    board["facts"]["f4"] =
        json!({"text":"The keeper conceals a torn map","source_span_ids":["s3"]});
    board["beats"]["opens"]["source_span_ids"] = json!(["s2", "s3"]);
    board["beats"]["opens"]["fact_ids"] = json!(["f2", "f3", "f4"]);
    let board_path = root.join("board.json");
    fs::write(&board_path, serde_json::to_vec(&board)?)?;
    let draft = builder_core::scene_report(&index, root, &board_path, None)?;
    let rows = draft["facts"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let mut reviews: Vec<_> = rows
        .iter()
        .map(|r| {
            json!({
                "fact_id":r["fact_id"],"panel_id":r["panel_id"],"source_sha256":r["source_sha256"],
                "page_sha256":r["page_sha256"],"disposition":"depicted","reviewer":"Editor"
            })
        })
        .collect();
    let receipt = root.join("reviews.json");
    fs::write(&receipt, serde_json::to_vec(&reviews)?)?;
    let faithful = builder_core::scene_report(&index, root, &board_path, Some(&receipt))?;
    reviews[3]["disposition"] = json!("intentionally_omitted");
    reviews[3]["note"] = json!("Reveal deferred.");
    fs::write(&receipt, serde_json::to_vec(&reviews)?)?;
    let concise = builder_core::scene_report(&index, root, &board_path, Some(&receipt))?;
    assert_eq!(faithful["facts"][3]["review"]["disposition"], "depicted");
    assert_eq!(concise["facts"][3]["review"]["note"], "Reveal deferred.");
    assert_eq!(concise["facts"][3]["status"], "current");
    assert_eq!(
        run(root, &index, &board)?["uncovered_source_span_ids"],
        json!([])
    );
    index.pages[0].spans[1].reading_text = Some("The gate opens slowly.".into());
    let changed = builder_core::scene_report(&index, root, &board_path, Some(&receipt))?;
    assert_eq!(changed["facts"][0]["status"], "current");
    assert_eq!(changed["facts"][1]["status"], "stale");
    assert_eq!(changed["facts"][2]["status"], "stale");
    assert_eq!(changed["facts"][3]["status"], "current");
    index.pages[0].spans[1].reading_text = None;
    fs::write(root.join("art-two"), b"new page art")?;
    let changed = builder_core::scene_report(&index, root, &board_path, Some(&receipt))?;
    assert_eq!(changed["facts"][0]["status"], "current");
    assert_eq!(changed["facts"][1]["status"], "stale");
    assert_eq!(changed["facts"][2]["status"], "stale");
    assert_eq!(changed["facts"][3]["status"], "stale");
    Ok(())
}
