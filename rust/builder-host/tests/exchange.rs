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
    Ok((p.clone(), hex::encode(Sha256::digest(fs::read(p)?))))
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
    assert_eq!(
        result["geometry"]["requested"],
        json!({"width":1024,"height":1536})
    );
    assert_eq!(result["geometry"]["actual"], json!({"width":2,"height":3}));
    assert_eq!(
        result["geometry"]["transformed"],
        result["geometry"]["actual"]
    );
    assert_eq!(result["geometry"]["transform"], "identity");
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
    let ledger_path = root.join("jobs/host/ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&ledger_path)?)?;
    let mut legacy_result = result;
    legacy_result
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Expected an accepted result"))?
        .remove("geometry");
    ledger["jobs"]["courtyard-001"]["result"] = legacy_result.clone();
    fs::write(ledger_path, serde_json::to_vec(&ledger)?)?;
    assert_eq!(accept(root, "courtyard-001", &p, &art)?, legacy_result);
    Ok(())
}

#[test]
fn receipt_conflict_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let job = prepare(root, &put(root, "request.json", &request()?)?)?;
    let (first, first_hash) = image(root)?;
    let first_receipt = put(
        root,
        "first.json",
        &receipt(&job["request_sha256"], &first_hash),
    )?;
    let approved = accept(root, "courtyard-001", &first_receipt, &first)?;
    let other = root.join("other.png");
    image::RgbImage::from_pixel(2, 3, image::Rgb([1, 1, 1])).save(&other)?;
    let other_hash = hex::encode(Sha256::digest(fs::read(&other)?));
    let other_receipt = put(
        root,
        "other.json",
        &receipt(&job["request_sha256"], &other_hash),
    )?;
    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    assert!(accept(root, "courtyard-001", &other_receipt, &other).is_err());
    assert!(
        !root
            .join(format!("assets/host-originals/{other_hash}.png"))
            .exists()
    );
    assert!(
        root.join(format!("jobs/host/quarantine/{other_hash}.original"))
            .exists()
    );
    let retained = root.join(format!("assets/host-originals/{first_hash}.png"));
    fs::remove_file(&retained)?;
    assert_eq!(
        accept(root, "courtyard-001", &first_receipt, &first)?,
        approved
    );
    assert_eq!(fs::read(&retained)?, fs::read(first)?);
    assert_eq!(fs::read(ledger)?, before);
    Ok(())
}

#[test]
fn completed_receipt_restores_original_after_reference_changes() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let reference = root.join("reference.png");
    image::GrayImage::new(2, 3).save(&reference)?;
    let reference_hash = hex::encode(Sha256::digest(fs::read(&reference)?));
    let mut req = request()?;
    req["references"] = json!([{"role":"identity","path":"reference.png","sha256":reference_hash}]);
    req["capabilities"] = json!({"evidence":"Fixture route accepts one reference","reference_inputs":"supported","max_references":1});
    let job = prepare(root, &put(root, "request.json", &req)?)?;
    let (original, digest) = image(root)?;
    let mut completed = receipt(&job["request_sha256"], &digest);
    completed["reference_sha256"] = json!([reference_hash]);
    let path = put(root, "receipt.json", &completed)?;
    let result = accept(root, "courtyard-001", &path, &original)?;

    req["job_id"] = json!("unaccepted");
    req["page"] = json!("other-page");
    let pending = prepare(root, &put(root, "unaccepted.json", &req)?)?;
    let mut pending_receipt = receipt(&pending["request_sha256"], &digest);
    pending_receipt["reference_sha256"] = json!([reference_hash]);
    let pending_path = put(root, "unaccepted-receipt.json", &pending_receipt)?;

    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    let retained = root.join(format!("assets/host-originals/{digest}.png"));
    fs::remove_file(&retained)?;
    image::GrayImage::from_pixel(2, 3, image::Luma([9])).save(&reference)?;
    assert!(accept(root, "unaccepted", &pending_path, &original).is_err());
    assert!(!retained.exists());
    assert_eq!(accept(root, "courtyard-001", &path, &original)?, result);
    assert_eq!(fs::read(&retained)?, fs::read(original)?);
    assert_eq!(fs::read(ledger)?, before);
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
        if provider == "google" {
            req["canvas"] = json!({"width":848,"height":1264});
        }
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
fn provider_google_openai_geometry() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    for (provider, model, width, height, native_fields) in [
        (
            "google",
            "gemini-3.1-flash-image",
            848,
            1264,
            json!({"aspectRatio":"2:3","imageSize":"1K"}),
        ),
        (
            "google",
            "gemini-3.1-flash-image",
            1696,
            2528,
            json!({"aspectRatio":"2:3","imageSize":"2K"}),
        ),
        (
            "google",
            "gemini-3.1-flash-image",
            384,
            688,
            json!({"aspectRatio":"9:16","imageSize":"512"}),
        ),
        (
            "google",
            "gemini-3.1-flash-image",
            1536,
            12288,
            json!({"aspectRatio":"1:8","imageSize":"4K"}),
        ),
        (
            "openai",
            "gpt-image-2.6-sunburst",
            1024,
            1536,
            json!({"size":"1024x1536","quality":"high","output_format":"png"}),
        ),
        (
            "openai",
            "gpt-image-2.6-sunburst",
            1536,
            864,
            json!({"size":"1536x864","quality":"high","output_format":"png"}),
        ),
        (
            "openai",
            "gpt-image-2.6-sunburst",
            3840,
            2160,
            json!({"size":"3840x2160","quality":"high","output_format":"png"}),
        ),
        (
            "openai",
            "gpt-image-2.6-sunburst",
            1280,
            512,
            json!({"size":"1280x512","quality":"high","output_format":"png"}),
        ),
    ] {
        let mut req = request()?;
        let id = format!("{provider}-{width}-{height}");
        req["job_id"] = json!(id);
        req["provider_id"] = json!(provider);
        req["route_model_id"] = json!(format!("test/{model}"));
        req["canonical_model_id"] = json!(model);
        req["canvas"] = json!({"width":width,"height":height});
        prepare(root, &put(root, "request.json", &req)?)?;
        let out = provider_request(root, &id)?;
        assert_eq!(out["target_canvas"]["width"], width);
        assert_eq!(out["target_canvas"]["height"], height);
        assert_eq!(out["execution"], "prepared_only");
        let body = &out["transport"]["body"];
        if provider == "google" {
            assert_eq!(body["generationConfig"]["imageConfig"], native_fields);
        } else {
            for key in ["size", "quality", "output_format"] {
                assert_eq!(body[key], native_fields[key]);
            }
        }
    }
    for (provider, model, width, height) in [
        ("google", "gemini-3.1-flash-image", 1024, 1536),
        ("openai", "gpt-image-2.6-sunburst", 1000, 1000),
        ("openai", "gpt-image-2.6-sunburst", 512, 512),
        ("openai", "gpt-image-2.6-sunburst", 4000, 1600),
        ("openai", "gpt-image-2.6-sunburst", 2048, 512),
        ("openai", "gpt-image-2.6-sunburst", 3840, 2176),
    ] {
        let mut req = request()?;
        let id = format!("unsupported-{provider}-{width}-{height}");
        req["job_id"] = json!(id);
        req["provider_id"] = json!(provider);
        req["route_model_id"] = json!(model);
        req["canonical_model_id"] = json!(model);
        req["canvas"] = json!({"width":width,"height":height,"accept_native_dimensions":true});
        let error = prepare(root, &put(root, "request.json", &req)?).unwrap_err();
        assert!(error.to_string().contains("unsupported_provider_canvas"));
        assert!(list(root)?["jobs"].get(&id).is_none());
    }
    Ok(())
}

#[test]
fn provider_edit_keeps_reference_order_and_generation_quality() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let (_, first) = image(root)?;
    let second = root.join("second.png");
    image::RgbImage::from_pixel(2, 3, image::Rgb([7, 9, 15])).save(&second)?;
    let second = hex::encode(Sha256::digest(fs::read(second)?));
    let mut req = request()?;
    req["provider_id"] = json!("openai");
    req["canonical_model_id"] = json!("gpt-image-2.6-sunburst");
    req["generation_quality"] = json!("medium");
    req["references"] = json!([
        {"role":"identity","path":"returned.png","sha256":first},
        {"role":"location","path":"second.png","sha256":second},
    ]);
    req["capabilities"] = json!({"evidence":"Synthetic route","reference_inputs":"supported","max_references":8,"editing":"supported"});
    prepare(root, &put(root, "request.json", &req)?)?;
    let out = provider_request(root, "courtyard-001")?;
    let edit = &out["transport"];
    assert_eq!(edit["encoding"], "multipart/form-data");
    assert_eq!(edit["fields"]["size"], "1024x1536");
    assert_eq!(edit["fields"]["quality"], "medium");
    assert_eq!(edit["fields"]["output_format"], "png");
    assert_eq!(edit["files"][0]["sha256"], first);
    assert_eq!(edit["files"][1]["sha256"], second);
    Ok(())
}

#[test]
fn named_provider_requires_observed_capabilities_before_reserving() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut req = request()?;
    req["provider_id"] = json!("google");
    req["canonical_model_id"] = json!("gemini-3.1-flash-image");
    req["canvas"] = json!({"width":848,"height":1264});
    let job = prepare(root, &put(root, "request.json", &req)?)?;
    assert_eq!(
        provider_request(root, "courtyard-001")?["execution"],
        "prepared_only"
    );
    let observation = put(
        root,
        "observation.json",
        &json!({"request_sha256":job["request_sha256"],"state":"submission_intent"}),
    )?;
    let error = reconcile(root, "courtyard-001", &observation).unwrap_err();
    assert!(error.to_string().contains("provider_capability_unverified"));
    assert_eq!(list(root)?["jobs"]["courtyard-001"]["attempt"], 0);
    Ok(())
}

#[test]
fn model_live_smoke_verifies_local_evidence_and_reserves_a_single_attempt() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut req = request()?;
    req["provider_id"] = json!("local");
    req["route_model_id"] = json!("test-loopback");
    req["canonical_model_id"] = json!("synthetic-model");
    req["canvas"] = json!({"width":2,"height":3});
    req["live_smoke"] = json!(true);
    req["budget"] = json!({"book_images":1,"chapter_images":1,"max_attempts":1});
    assert!(prepare(root, &put(root, "request.json", &req)?).is_err());
    req["budget"]["max_cost_usd"] = json!(0.0);
    req["budget"]["max_image_cost_usd"] = json!(0.0);
    req["capabilities"] = json!({"generation":"supported","original_retrieval":"supported","evidence":"Synthetic route","observed_unix_s":1});
    let job = prepare(root, &put(root, "request.json", &req)?)?;
    let hash = &job["request_sha256"];
    for (state, handle) in [
        ("submission_intent", None),
        ("submitted", Some("service-24")),
    ] {
        reconcile(
            root,
            "courtyard-001",
            &put(
                root,
                "observation.json",
                &json!({"request_sha256":hash,"state":state,"handle":handle}),
            )?,
        )?;
    }
    let (image, image_digest) = image(root)?;
    let mut returned = receipt(hash, &image_digest);
    returned["provider_id"] = json!("local");
    returned["route_model_id"] = json!("test-loopback");
    returned["canonical_model_id"] = json!("synthetic-model");
    returned["attempt"] = json!(1);
    returned["evidence"] = json!("local_service_reported");
    assert!(
        accept(
            root,
            "courtyard-001",
            &put(root, "receipt.json", &returned)?,
            &image
        )
        .is_err()
    );
    let report = b"synthetic response evidence bytes";
    let response_sha = hex::encode(Sha256::digest(report));
    fs::create_dir(root.join("jobs/host/response-evidence"))?;
    let report_name = format!("jobs/host/response-evidence/{response_sha}.response");
    fs::write(root.join(&report_name), b"wrong bytes")?;
    returned["service_response_sha256"] = json!(response_sha);
    let r = put(root, "receipt.json", &returned)?;
    assert!(accept(root, "courtyard-001", &r, &image).is_err());
    fs::write(root.join(&report_name), report)?;
    let accepted = accept(root, "courtyard-001", &r, &image)?;
    assert_eq!(accepted["transport_evidence"]["status"], "service_reported");
    assert_eq!(accepted["transport_evidence"]["handle"], "service-24");
    assert_eq!(
        accepted["transport_evidence"]["response_sha256"],
        response_sha
    );
    assert_eq!(accepted["transport_evidence"]["cost_status"], "unknown");
    assert_eq!(accepted["status"], "pending_visual_review");
    assert_eq!(accept(root, "courtyard-001", &r, &image)?, accepted);
    assert_eq!(
        fs::read(root.join(accepted["original"].as_str().unwrap_or_default()))?,
        fs::read(image)?
    );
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

fn bridge_response(
    root: &Path,
    hash: &Value,
    response: Value,
    attempt: u32,
) -> Result<Result<Value>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = format!("http://{}/jobs", listener.local_addr()?);
    let hash = hash.clone();
    let peer = std::thread::spawn(move || -> Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        let mut length = None;
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = Some(value.trim().parse::<usize>()?);
            }
        }
        let mut body = vec![0; length.ok_or_else(|| anyhow::anyhow!("Missing request length"))?];
        reader.read_exact(&mut body)?;
        let outgoing: Value = serde_json::from_slice(&body)?;
        assert_eq!(outgoing["request_sha256"], hash);
        assert_eq!(outgoing["attempt"], attempt);
        let bytes = serde_json::to_vec(&response)?;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        )?;
        stream.write_all(&bytes)?;
        Ok(())
    });
    let result = submit_local(root, "courtyard-001", &endpoint);
    peer.join()
        .map_err(|_| anyhow::anyhow!("Fixture service panicked"))??;
    Ok(result)
}

#[test]
fn invalid_local_handle_contract() -> Result<()> {
    for handle in ["", "  ", "https://local", "\n", &"a".repeat(513)] {
        let temp = tempdir()?;
        let root = temp.path();
        let mut req = request()?;
        req["provider_id"] = json!("local");
        req["route_model_id"] = json!("fixture-model");
        let prepared = prepare(root, &put(root, "request.json", &req)?)?;
        let hash = &prepared["request_sha256"];
        assert!(
            bridge_response(
                root,
                hash,
                json!({"request_sha256":hash,"handle":handle}),
                1
            )?
            .is_err()
        );
        let stored = &list(root)?["jobs"]["courtyard-001"];
        assert_eq!(stored["state"], "unknown_outcome");
        assert_eq!(stored["attempt"], 1);
        assert_eq!(stored["handle"], Value::Null);
    }
    Ok(())
}

#[test]
fn bridge_attempt_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut req = request()?;
    req["provider_id"] = json!("local");
    req["route_model_id"] = json!("fixture-model");
    req["budget"] = json!({"book_images":6,"chapter_images":6,"max_attempts":4});
    let prepared = prepare(root, &put(root, "request.json", &req)?)?;
    let hash = &prepared["request_sha256"];
    for attempt in 1..=4 {
        let mut response = json!({"request_sha256":hash,"handle":format!("attempt-{attempt}")});
        if attempt == 3 {
            response["attempt"] = json!(1);
        }
        if attempt == 4 {
            response["attempt"] = json!(4);
        }
        let result = bridge_response(root, hash, response, attempt)?;
        let stored = list(root)?["jobs"]["courtyard-001"].clone();
        if [1, 4].contains(&attempt) {
            result?;
            assert_eq!(stored["state"], "submitted");
            assert_eq!(stored["handle"], format!("attempt-{attempt}"));
        } else {
            assert!(result.is_err());
            assert_eq!(stored["state"], "unknown_outcome");
            assert_eq!(stored["handle"], Value::Null);
        }
        assert_eq!(stored["attempt"], attempt);
        if attempt < 4 {
            reconcile(
                root,
                "courtyard-001",
                &put(
                    root,
                    "failed.json",
                    &json!({"request_sha256":hash,"state":"failed","attempt":attempt}),
                )?,
            )?;
        }
    }
    Ok(())
}
