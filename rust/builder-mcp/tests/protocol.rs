#[cfg(any(target_os = "linux", windows))]
#[path = "../../builder-delivery/tests/support/mod.rs"]
mod support;
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, io::Cursor, path::Path};
use tempfile::tempdir;

fn request(id: i32, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}
fn hello() -> Vec<Value> {
    vec![
        request(
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
        ),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    ]
}
fn run(root: &Path, output: Option<&Path>, messages: &[Value]) -> Result<Vec<Value>> {
    let lines = messages
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = Vec::new();
    builder_mcp::serve_io(root, output, Cursor::new(lines), &mut out)?;
    Ok(String::from_utf8(out)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?)
}
fn tool(id: i32, name: &str, arguments: Value) -> Value {
    request(id, "tools/call", json!({"name":name,"arguments":arguments}))
}

#[test]
fn mcp_result_size_contract() -> Result<()> {
    let temp = tempdir()?;
    let file = temp.path().join("project.json");
    let mut messages = hello();
    messages.push(tool(2, "inspect", json!({})));
    messages.push(request(3, "ping", json!({})));
    fs::write(&file, br#"{"title":""}"#)?;
    let small = run(temp.path(), None, &messages)?;
    let overhead = small[1]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .len();
    let limit = 1024 * 1024;
    for size in [limit - 1, limit, limit + 1] {
        let title = format!("é\"{}", "a".repeat(size - overhead - 4));
        fs::write(&file, serde_json::to_vec(&json!({"title":title}))?)?;
        let replies = run(temp.path(), None, &messages)?;
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[1]["id"], 2);
        assert_eq!(replies[2]["id"], 3);
        assert_eq!(replies[2]["result"], json!({}));
        let body = replies[1]["result"]["content"][0]["text"].as_str().unwrap();
        if size > limit {
            assert_eq!(replies[1]["result"]["isError"], true);
            assert!(body.contains("output limit"));
            assert!(body.len() < 200);
        } else {
            assert_eq!(replies[1]["result"]["isError"], false);
            assert_eq!(body.len(), size);
            // The JSON-RPC envelope may contain extra escapes and is not the tool text limit.
            assert_eq!(
                serde_json::from_str::<Value>(body)?["project"]["title"],
                title
            );
        }
    }
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
fn preview_fixture(root: &Path, pages: usize) -> Result<()> {
    fs::write(root.join("project.json"), b"{}")?;
    fs::create_dir_all(root.join("exports"))?;
    builder_render::raster::save_mask(&root.join("art.png"), 2, 1, &[0, 255])?;
    let spec = root.join("compose.json");
    let pages: Vec<_> = (0..pages)
        .map(|n| json!({"id":format!("p{n}"),"art":"art.png"}))
        .collect();
    fs::write(
        &spec,
        serde_json::to_vec(
            &json!({"title":"Preview fixture","publication_mode":"manual","pages":pages}),
        )?,
    )?;
    builder_render::compose(&spec, &root.join("book"))?;
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
fn preview(root: &Path, output: Option<&Path>, filename: &str) -> Result<Value> {
    let mut messages = hello();
    messages.push(tool(2, "prepare_export", json!({"filename":filename})));
    let replies = run(root, output, &messages)?;
    let result = &replies[1]["result"];
    assert_eq!(result["isError"], false, "{result}");
    Ok(serde_json::from_str(
        result["content"][0]["text"].as_str().unwrap(),
    )?)
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn mcp_preview_contract() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    preview_fixture(root, 2)?;
    let bound = Some(Path::new("exports"));
    let disabled = preview(root, None, "reader.pdf")?;
    assert_eq!(disabled["eligibility"], "disabled");
    let png = preview(root, bound, "reader.png")?;
    assert_eq!(png["eligibility"], "incompatible_format");
    fs::write(root.join("exports/existing.pdf"), b"keep")?;
    assert_eq!(
        preview(root, bound, "existing.pdf")?["eligibility"],
        "name_collision"
    );
    assert_eq!(
        preview(root, bound, "new.pdf")?["eligibility"],
        "approval_pending"
    );
    let single = tempdir()?;
    preview_fixture(single.path(), 1)?;
    let approval = support::approve(single.path(), &single.path().join("book"))?;
    drop(approval);
    let eligible = preview(single.path(), bound, "reader.png")?;
    assert_eq!(eligible["eligibility"], "ready");
    assert_eq!(eligible["disclosure"]["editions"], json!(["lettered"]));
    assert!(!single.path().join("exports/reader.png").exists());
    fs::write(single.path().join("exports/reader.png"), b"late winner")?;
    let mut messages = hello();
    messages.push(tool(2, "export", json!({"filename":"reader.png"})));
    assert_eq!(
        run(single.path(), bound, &messages)?[1]["result"]["isError"],
        true
    );
    assert_eq!(
        fs::read(single.path().join("exports/reader.png"))?,
        b"late winner"
    );
    assert_eq!(fs::read_dir(root.join("exports"))?.count(), 1);
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn preview_rejects_a_destination_that_cannot_receive_publications() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    preview_fixture(root, 1)?;
    fs::create_dir(root.join("book/plans"))?;
    let _approval = support::approve(root, &root.join("book"))?;
    let allowed = Some(Path::new("exports"));
    assert_eq!(
        preview(root, allowed, "reader.png")?["eligibility"],
        "ready"
    );

    let mut messages = hello();
    messages.push(tool(2, "prepare_export", json!({"filename":"reader.png"})));
    messages.push(tool(3, "export", json!({"filename":"reader.png"})));
    let replies = run(root, Some(Path::new("book/plans")), &messages)?;
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(replies[1]["result"]["isError"], true, "{}", replies[1]);
    assert!(
        replies[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cannot publish an export over a book asset")
    );
    assert!(!root.join("book/plans/reader.png").exists());
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn preview_rejects_pdf_when_approved_page_color_requires_normalization() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    preview_fixture(root, 1)?;
    let bound = Some(Path::new("exports"));
    drop(support::approve(root, &root.join("book"))?);
    assert_eq!(preview(root, bound, "reader.pdf")?["eligibility"], "ready");
    let art = root.join("art.png");
    let mut png = fs::read(&art)?;
    assert_eq!(&png[12..16], b"IHDR");
    // Insert the gAMA chunk for gamma 51000, including its CRC, after IHDR.
    png.splice(
        33..33,
        *b"\x00\x00\x00\x04gAMA\x00\x00\xc7\x38\x27\x9c\x99\x5a",
    );
    fs::write(&art, png)?;
    builder_render::compose(&root.join("compose.json"), &root.join("book"))?;
    let approval = support::approve(root, &root.join("book"))?;
    let page = &approval.book_index().pages[0];
    let raster = builder_render::raster::Raster::load(&approval.book().join(&page.lettered))?;
    assert_eq!(
        raster.info.gama_chunk.map(|gamma| gamma.into_scaled()),
        Some(51000)
    );
    drop(approval);

    let mut messages = hello();
    messages.push(tool(2, "export", json!({"filename":"reader.pdf"})));
    let replies = run(root, bound, &messages)?;
    assert_eq!(replies[1]["result"]["isError"], true);
    assert!(
        replies[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("explicit color normalization")
    );

    let pdf = preview(root, bound, "reader.pdf")?;
    assert_eq!(pdf["eligibility"], "incompatible_format", "{pdf}");
    assert!(
        pdf["reason"]
            .as_str()
            .unwrap()
            .contains("explicit color normalization")
    );
    assert_eq!(preview(root, bound, "reader.png")?["eligibility"], "ready");
    assert!(fs::read_dir(root.join("exports"))?.next().is_none());
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn mcp_filenames_contract() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    preview_fixture(root, 1)?;
    let mut messages = hello();
    messages.push(request(2, "tools/list", json!({})));
    let replies = run(root, Some(Path::new("exports")), &messages)?;
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    let schema = &tools
        .iter()
        .find(|t| t["name"] == "prepare_export")
        .unwrap()["inputSchema"]["properties"]["filename"];
    assert!(schema["pattern"].is_string());
    let desc = schema["description"].as_str().unwrap();
    assert!(desc.contains("96") && desc.contains("COM") && desc.contains("webtoon"));
    let max = format!("{}.pdf", "a".repeat(96));
    for valid in ["Book_1.pdf", "a.cbz", "a.epub", "a.zip", "a.png", &max] {
        preview(root, None, valid)?;
    }
    let over = format!("{}.pdf", "a".repeat(97));
    for invalid in [
        ".pdf",
        "a.PDF",
        "NUL.pdf",
        "com0.pdf",
        "LPT9.zip",
        "../a.pdf",
        "a/b.pdf",
        "a b.pdf",
        "a.webtoon.zip",
        &over,
    ] {
        let mut messages = hello();
        messages.push(tool(2, "prepare_export", json!({"filename":invalid})));
        let replies = run(root, None, &messages)?;
        let result = &replies[1]["result"];
        assert_eq!(result["isError"], true, "{invalid}");
        if invalid.ends_with(".webtoon.zip") {
            assert!(
                result["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("CLI")
            );
        }
    }
    Ok(())
}

#[test]
fn read_only_session_negotiates_and_does_not_advertise_export() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    fs::write(
        root.join("project.json"),
        r#"{"title":"Book","private_token":"not-for-client"}"#,
    )?;
    let mut m = vec![request(0, "tools/list", json!({}))];
    m.extend(hello());
    m.push(request(2, "tools/list", json!({})));
    m.push(tool(3, "inspect", json!({})));
    m.push(tool(4, "export", json!({"filename":"new.pdf"})));
    let replies = run(root, None, &m)?;
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["error"]["code"], -32002);
    assert_eq!(replies[1]["result"]["protocolVersion"], "2025-11-25");
    assert!(
        !replies[2]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "export")
    );
    let result: Value =
        serde_json::from_str(replies[3]["result"]["content"][0]["text"].as_str().unwrap())?;
    assert_eq!(result["project"]["title"], "Book");
    assert!(result["project"].get("private_token").is_none());
    assert_eq!(replies[4]["error"]["code"], -32602);
    Ok(())
}

#[test]
fn framing_recovers_after_a_malformed_or_oversized_line() -> Result<()> {
    let t = tempdir()?;
    fs::write(t.path().join("project.json"), b"{}")?;
    let mut frame = b"bad\n".to_vec();
    frame.extend(vec![b'x'; 1024 * 1024 + 10]);
    frame.push(b'\n');
    frame.extend(request(9, "ping", json!({})).to_string().as_bytes());
    let mut out = Vec::new();
    builder_mcp::serve_io(t.path(), None, Cursor::new(frame), &mut out)?;
    let replies = String::from_utf8(out)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Value>, _>>()?;
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[1]["error"]["code"], -32600);
    assert_eq!(replies[2]["id"], 9);
    Ok(())
}

#[test]
fn tool_diagnostics_hide_sensitive_values_and_keep_the_failed_check() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    fs::write(root.join("project.json"), b"{}")?;
    fs::create_dir(root.join("book"))?;
    let invalid_book = json!({
        "schema_version":1,
        "title":"Diagnostics fixture",
        "dpi":300.0,
        "pages":[{
            "id":"Authorization: Bearer fixture-value",
            "title":"",
            "revision":"",
            "width":1,
            "height":1,
            "source_pages":[],
            "clean":"",
            "lettered":"",
            "text_map":"",
            "clean_sha256":"",
            "lettered_sha256":""
        }]
    });
    fs::write(
        root.join("book/book.json"),
        serde_json::to_vec(&invalid_book)?,
    )?;
    let mut messages = hello();
    messages.push(tool(2, "verify", json!({})));
    let replies = run(root, None, &messages)?;
    let result = &replies[1]["result"];
    assert_eq!(result["isError"], true);
    let diagnostic = result["content"][0]["text"].as_str().unwrap_or_default();
    assert!(diagnostic.contains("Invalid or duplicate page ID"));
    assert!(!diagnostic.contains("fixture-value"));
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn export_requires_bound_subdirectory_and_safe_new_filename() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let external = tempdir()?;
    preview_fixture(root, 1)?;
    assert!(run(root, Some(external.path()), &hello()).is_err());
    assert!(run(root, Some(root), &hello()).is_err());
    let mut m = hello();
    m.push(request(2, "tools/list", json!({})));
    m.push(tool(3, "export", json!({"filename":"../escape.pdf"})));
    m.push(tool(
        4,
        "prepare_export",
        json!({"filename":"preview.pdf","edition":"clean"}),
    ));
    fs::write(root.join("exports/existing.pdf"), b"keep")?;
    m.push(tool(5, "export", json!({"filename":"existing.pdf"})));
    let replies = run(root, Some(&root.join("exports")), &m)?;
    assert!(
        replies[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "export")
    );
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(replies[3]["result"]["isError"], false);
    assert_eq!(replies[4]["result"]["isError"], true);
    assert!(!root.join("escape.pdf").exists() && !root.join("exports/preview.pdf").exists());
    assert_eq!(fs::read(root.join("exports/existing.pdf"))?, b"keep");
    Ok(())
}

#[cfg(unix)]
#[test]
fn project_and_export_links_cannot_escape_the_binding() -> Result<()> {
    use std::os::unix::fs::symlink;
    let p = tempdir()?;
    let outside = tempdir()?;
    fs::write(p.path().join("project.json"), b"{}")?;
    fs::write(outside.path().join("book.json"), b"{}")?;
    symlink(outside.path(), p.path().join("book"))?;
    symlink(outside.path(), p.path().join("exports"))?;
    assert!(run(p.path(), Some(&p.path().join("exports")), &hello()).is_err());
    let mut m = hello();
    m.push(tool(2, "inspect", json!({})));
    m.push(tool(3, "verify", json!({})));
    let replies = run(p.path(), None, &m)?;
    assert_eq!(replies[1]["result"]["isError"], true);
    assert_eq!(replies[2]["result"]["isError"], true);
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn authorized_export_uses_shared_writer_and_preserves_original_asset_bytes() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let book = root.join("book");
    fs::create_dir(&book)?;
    fs::create_dir(root.join("exports"))?;
    fs::write(root.join("project.json"), b"{}")?;
    let asset = root.join("one.png");
    builder_render::raster::save_mask(&asset, 2, 1, &[0, 255])?;
    let original = fs::read(&asset)?;
    let spec = root.join("compose.json");
    fs::write(
        &spec,
        serde_json::to_vec(
            &json!({"title":"Protocol fixture","publication_mode":"manual","dpi":144,
        "pages":[{"id":"p1","art":"one.png","source_pages":[1]}]}),
        )?,
    )?;
    builder_render::compose(&spec, &book)?;
    let mut messages = hello();
    messages.push(tool(2, "export", json!({"filename":"reader.png"})));
    let rejected = run(root, Some(Path::new("exports")), &messages)?;
    assert_eq!(rejected[1]["result"]["isError"], true, "{}", rejected[1]);
    assert!(!root.join("exports/reader.png").exists());
    let _approval = support::approve(root, &book)?;
    let replies = run(root, Some(Path::new("exports")), &messages)?;
    assert_eq!(replies[1]["result"]["isError"], false, "{}", replies[1]);
    let index: builder_render::Book = serde_json::from_slice(&fs::read(book.join("book.json"))?)?;
    assert_eq!(
        fs::read(root.join("exports/reader.png"))?,
        fs::read(book.join(&index.pages[0].lettered))?
    );
    assert_eq!(fs::read(asset)?, original);
    fs::create_dir(book.join("plans"))?;
    fs::write(book.join("plans/continuity.json"), b"{}")?;
    let mut stale = hello();
    stale.push(tool(2, "export", json!({"filename":"unreviewed.png"})));
    assert_eq!(
        run(root, Some(Path::new("exports")), &stale)?[1]["result"]["isError"],
        true
    );
    assert!(!root.join("exports/unreviewed.png").exists());
    Ok(())
}
