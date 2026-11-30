use anyhow::Result;
use builder_host::{accept, list, prepare, provider_request, reconcile, submit_local};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn put(root: &Path, name: &str, doc: &Value) -> Result<PathBuf> {
    let p = root.join(name);
    fs::write(&p, serde_json::to_vec(doc)?)?;
    Ok(p)
}
fn request() -> Result<Value> {
    Ok(serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?)
}
fn image(root: &Path) -> Result<(PathBuf, String)> {
    let p = root.join("returned.png");
    image::RgbaImage::from_pixel(2, 3, image::Rgba([240, 127, 32, 200])).save(&p)?;
    Ok((p.clone(), format!("{:x}", Sha256::digest(fs::read(p)?))))
}
fn receipt(hash: &Value, art: &str) -> Value {
    json!({"request_sha256":hash,"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":art,"width":2,"height":3,"reference_sha256":[]})
}

#[test]
fn accepts_the_same_original_idempotently_and_quarantines_a_changed_receipt() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let input = put(root, "request.json", &request()?)?;
    let job = prepare(root, &input)?;
    assert_eq!(prepare(root, &input)?, job);
    let (art, digest) = image(root)?;
    let mut r = receipt(&job["request_sha256"], &digest);
    let p = put(root, "receipt.json", &r)?;
    let result = accept(root, "courtyard-001", &p, &art)?;
    assert_eq!(accept(root, "courtyard-001", &p, &art)?, result);
    assert_eq!(
        fs::read(root.join(result["original"].as_str().unwrap_or_default()))?,
        fs::read(&art)?
    );
    assert_eq!(result["image"]["width"], 2);
    assert!(
        result["image"]["pixel_sha256"]
            .as_str()
            .is_some_and(|s| s.len() == 64)
    );
    assert_eq!(result["status"], "pending_visual_review");
    r["width"] = json!(1);
    let bad = put(root, "bad.json", &r)?;
    assert!(accept(root, "courtyard-001", &bad, &art).is_err());
    assert!(
        root.join("jobs/host/quarantine")
            .join(format!("{digest}.original"))
            .exists()
    );
    Ok(())
}
#[test]
fn unverified_reference_capacity_and_superseded_receipts_are_rejected() -> Result<()> {
    let d = tempdir()?;
    let r = d.path();
    let mut req = request()?;
    let (image, hash) = image(r)?;
    req["references"] = json!([{"role":"identity","path":"returned.png","sha256":hash}]);
    assert!(prepare(r, &put(r, "request.json", &req)?).is_err());
    req["capabilities"] = json!({"evidence":"Fixture route accepts one reference","reference_inputs":"supported","max_references":1});
    let first = prepare(r, &put(r, "request.json", &req)?)?;
    req["revision"] = json!(2);
    req["job_id"] = json!("courtyard-002");
    prepare(r, &put(r, "request2.json", &req)?)?;
    let mut stale = receipt(&first["request_sha256"], &hash);
    stale["reference_sha256"] = json!([hash]);
    assert!(accept(r, "courtyard-001", &put(r, "receipt.json", &stale)?, &image).is_err());
    Ok(())
}
#[test]
fn provider_payloads_keep_image_endpoints_and_aliases_separate() -> Result<()> {
    let d = tempdir()?;
    let r = d.path();
    for (provider, model) in [
        ("google", "gemini-3.1-flash-image"),
        ("openai", "gpt-image-2.6-sunburst"),
    ] {
        let mut req = request()?;
        req["job_id"] = json!(provider);
        req["provider_id"] = json!(provider);
        req["route_model_id"] = json!(format!("gateway/{model}"));
        req["canonical_model_id"] = json!(model);
        prepare(r, &put(r, "request.json", &req)?)?;
        let body = provider_request(r, provider)?;
        assert_eq!(body["execution"], "prepared_only");
        if provider == "openai" {
            assert_eq!(body["transport"]["body"]["model"], model);
            assert!(
                body["transport"]["endpoint"]
                    .as_str()
                    .is_some_and(|s| s.ends_with("images/generations"))
            );
        } else {
            assert!(body["transport"]["body"]["contents"][0]["parts"][0]["text"].is_string());
        }
    }
    Ok(())
}
#[test]
fn unknown_outcome_blocks_resubmission_even_after_restart() -> Result<()> {
    let d = tempdir()?;
    let r = d.path();
    let mut req = request()?;
    req["provider_id"] = json!("local");
    req["route_model_id"] = json!("test-local");
    let prepared = prepare(r, &put(r, "request.json", &req)?)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/jobs", listener.local_addr()?);
    let peer = std::thread::spawn(move || -> std::io::Result<()> {
        let (stream, _) = listener.accept()?;
        let mut input = BufReader::new(stream);
        let mut line = String::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 || line == "\r\n" {
                break;
            }
        }
        // Simulate an upstream that took the request but lost the response.
        Ok(())
    });
    assert!(submit_local(r, "courtyard-001", &endpoint).is_err());
    peer.join()
        .map_err(|_| anyhow::anyhow!("Fixture service panicked"))??;
    assert!(submit_local(r, "courtyard-001", &endpoint).is_err());
    let jobs = list(r)?;
    assert_eq!(jobs["jobs"]["courtyard-001"]["state"], "unknown_outcome");
    assert_eq!(jobs["jobs"]["courtyard-001"]["attempt"], 1);
    let note =
        json!({"request_sha256":prepared["request_sha256"],"state":"submitted","handle":"queue-1"});
    assert_eq!(
        reconcile(r, "courtyard-001", &put(r, "observation.json", &note)?)?["handle"],
        "queue-1"
    );
    Ok(())
}
#[test]
fn loopback_bridge_accepts_a_deterministic_acknowledgement() -> Result<()> {
    let d = tempdir()?;
    let r = d.path();
    let mut req = request()?;
    req["provider_id"] = json!("local");
    req["route_model_id"] = json!("fixture-model");
    let prepared = prepare(r, &put(r, "request.json", &req)?)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/jobs", listener.local_addr()?);
    let hash = prepared["request_sha256"].clone();
    let peer = std::thread::spawn(move || -> Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut input = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        let mut len = None;
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 || line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                len = Some(value.trim().parse::<usize>()?);
            }
        }
        let size = len.ok_or_else(|| anyhow::anyhow!("Expected a content length"))?;
        let mut body = vec![0; size];
        input.read_exact(&mut body)?;
        let job: Value = serde_json::from_slice(&body)?;
        assert_eq!(job["request_sha256"], hash);
        let response = serde_json::to_vec(&json!({"request_sha256":hash,"handle":"fixture-24"}))?;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            response.len()
        )?;
        stream.write_all(&response)?;
        Ok(())
    });
    let success = submit_local(r, "courtyard-001", &endpoint)?;
    peer.join()
        .map_err(|_| anyhow::anyhow!("Fixture service panicked"))??;
    assert_eq!(success["state"], "submitted");
    assert_eq!(success["handle"], "fixture-24");
    Ok(())
}
