use super::{superseded, valid_hash};
use crate::storage::{
    bounded, content, document, sha, subdir, timestamp, update_ledger, write_atomic,
};
use crate::types::{Evidence, Job, ResultReceipt, State};
use anyhow::{Context, Result, ensure};
use image::{GenericImageView, ImageFormat, ImageReader, Limits};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

const MAX_ART_BYTES: usize = 128 << 20;
const MAX_RESPONSE_BYTES: u64 = 192 << 20;

fn transport_evidence(
    root: &Path,
    job: &Job,
    receipt: &ResultReceipt,
    extension: &str,
) -> Result<Option<Value>> {
    if !job.request.live_smoke && receipt.service_response_sha256.is_none() {
        return Ok(None);
    }
    let expected_evidence = match receipt.provider_id.as_str() {
        "google" | "openai" => Evidence::HostReported,
        "local" => Evidence::LocalServiceReported,
        _ => anyhow::bail!("Service evidence requires a named provider route"),
    };
    ensure!(
        job.attempt > 0
            && receipt.evidence == expected_evidence
            && receipt
                .canonical_model_id
                .as_ref()
                .is_some_and(|model| !model.trim().is_empty()),
        "Service evidence requires a reserved attempt and reported model identity"
    );
    let handle = job
        .handle
        .as_deref()
        .context("Reconcile the service request handle first")?;
    let response_sha = receipt
        .service_response_sha256
        .as_deref()
        .filter(|hash| valid_hash(hash))
        .context("Service evidence requires the SHA-256 of the response")?;
    let path = format!("jobs/host/response-evidence/{response_sha}.response");
    let mut file = File::open(content(root, &path)?)?.take(MAX_RESPONSE_BYTES + 1);
    let mut sha = Sha256::new();
    let mut size = 0u64;
    let mut chunk = [0; 16 * 1024];
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        sha.update(&chunk[..count]);
        size += count as u64;
    }
    ensure!(
        size > 0 && size <= MAX_RESPONSE_BYTES && hex::encode(sha.finalize()) == response_sha,
        "Service response bytes exceed the limit or differ from the receipt"
    );
    let references: Vec<_> = job
        .request
        .references
        .iter()
        .enumerate()
        .map(|(index, reference)| json!({"index":index + 1,"role":reference.role,"sha256":reference.sha256}))
        .collect();
    Ok(Some(json!({
        "status":"service_reported",
        "handle":handle,
        "provider_id":receipt.provider_id,
        "route_model_id":receipt.route_model_id,
        "canonical_model_id":receipt.canonical_model_id,
        "response_sha256":response_sha,
        "response_bytes":size,
        "original_format":extension,
        "attempt":receipt.attempt,
        "references":references,
        "cost_status":if receipt.cost_usd.is_some() { "reported" } else { "unknown" }
    })))
}

fn inspect_original(j: &Job, r: &ResultReceipt, bytes: &[u8]) -> Result<(&'static str, Value)> {
    ensure!(r.original, "A preview cannot be accepted as an original");
    ensure!(
        r.request_sha256 == j.request_sha256 && r.attempt == j.attempt,
        "Wrong request digest or attempt"
    );
    ensure!(
        r.provider_id == j.request.provider_id && r.route_model_id == j.request.route_model_id,
        "The provider or route differs from the request"
    );
    if let Some(expected) = &j.request.canonical_model_id {
        ensure!(
            r.canonical_model_id.as_ref() == Some(expected),
            "The model differs from the request"
        );
    }
    ensure!(
        r.cost_usd.is_none_or(|x| x.is_finite() && x >= 0.0),
        "Invalid observed image cost"
    );
    ensure!(
        r.reference_sha256.iter().map(String::as_str).eq(j
            .request
            .references
            .iter()
            .map(|x| x.sha256.as_str())),
        "Forwarded references do not match the ordered bindings"
    );
    ensure!(
        valid_hash(&r.file_sha256) && sha(bytes) == r.file_sha256,
        "Original artifact digest mismatch"
    );
    let format = image::guess_format(bytes)?;
    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::WebP => "webp",
        _ => anyhow::bail!("Unsupported original image encoding"),
    };
    let reader = ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader.into_dimensions()?;
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 48_000_000,
        "Original exceeds decoded size limits"
    );
    ensure!(
        r.width == width && r.height == height,
        "Receipt and original dimensions differ"
    );
    ensure!(
        j.request.canvas.accept_native_dimensions
            || (width == j.request.canvas.width && height == j.request.canvas.height),
        "Returned dimensions require explicit replanning"
    );
    let mut limits = Limits::default();
    limits.max_alloc = Some(384 << 20);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let image = reader
        .decode()
        .context("Could not fully decode the original artifact")?;
    ensure!(
        image.dimensions() == (width, height),
        "Decoded dimensions changed"
    );
    let format_description = format!("{:?}", image.color());
    let mut hash = Sha256::new();
    hash.update(b"numera-decoded-pixels-v1\0");
    hash.update(width.to_le_bytes());
    hash.update(height.to_le_bytes());
    hash.update(format_description.as_bytes());
    hash.update([0]);
    let sample_bytes = usize::from(image.color().bits_per_pixel() / 8)
        / usize::from(image.color().channel_count());
    if cfg!(target_endian = "big") && sample_bytes > 1 {
        for component in image.as_bytes().chunks_exact(sample_bytes) {
            for &byte in component.iter().rev() {
                hash.update([byte]);
            }
        }
    } else {
        hash.update(image.as_bytes());
    }
    Ok((
        ext,
        json!({"width":width,"height":height,"pixel_format":format_description,"pixel_sha256":hex::encode(hash.finalize()),"file_sha256":r.file_sha256,"encoded_bytes":bytes.len()}),
    ))
}

pub fn accept(
    project: &Path,
    job_id: &str,
    result_json: &Path,
    original_image: &Path,
) -> Result<Value> {
    let receipt: ResultReceipt = document(result_json)?;
    let bytes = bounded(original_image, MAX_ART_BYTES)?;
    update_ledger(project, |ledger, root, dir| {
        let checked = (|| -> Result<(_, _, _, _)> {
            let j = ledger
                .jobs
                .get(job_id)
                .with_context(|| format!("Unknown job {job_id}"))?;
            let stale = superseded(ledger, &j.request);
            let completed = matches!(j.state, State::Succeeded | State::Superseded);
            // Completed receipts bind historical evidence. The exact proposal check
            // below still governs replays, even when current reference files changed.
            if !completed {
                if stale {
                    ensure!(
                        j.attempt > 0 && receipt.evidence != Evidence::ManualImport,
                        "A newer page revision superseded this request"
                    );
                } else {
                    crate::check_request(&j.request, root)?;
                    crate::cast_gate::instructions(&j.request, ledger, root)?;
                }
            }
            let allowed = completed
                || match receipt.evidence {
                    Evidence::ManualImport => j.state == State::Prepared && j.attempt == 0,
                    Evidence::HostReported | Evidence::LocalServiceReported => {
                        j.attempt > 0
                            && matches!(
                                j.state,
                                State::SubmissionIntent
                                    | State::Submitted
                                    | State::Running
                                    | State::UnknownOutcome
                                    | State::CancelRequested
                            )
                    }
                };
            ensure!(allowed, "Current job state cannot accept this evidence");
            let (ext, info) = inspect_original(j, &receipt, &bytes)?;
            let evidence = transport_evidence(root, j, &receipt, ext)?;
            let filename = format!("{}.{}", receipt.file_sha256, ext);
            let retired = stale && j.state != State::Succeeded;
            let status = if retired {
                "superseded"
            } else {
                "pending_visual_review"
            };
            let mut proposal = json!({"receipt":receipt,"original":format!("assets/host-originals/{filename}"),"image":info,"status":status});
            if let Some(geometry) = &j.request.geometry {
                let planned = geometry.planned_observations();
                if !planned.is_empty() {
                    proposal["planned_observations"] = serde_json::to_value(planned)?;
                }
            }
            if j.result
                .as_ref()
                .is_none_or(|result| result.get("geometry").is_some())
            {
                let canvas = &j.request.canvas;
                let actual = json!({"width":receipt.width,"height":receipt.height});
                proposal["geometry"] = json!({
                    "requested":{"width":canvas.width,"height":canvas.height},
                    "actual":actual,
                    "transformed":actual,
                    "transform":"identity",
                    "matches_requested":receipt.width == canvas.width && receipt.height == canvas.height
                });
            }
            if let Some(evidence) = evidence {
                proposal["transport_evidence"] = evidence;
            }
            if completed {
                ensure!(
                    j.result.as_ref() == Some(&proposal),
                    "Job already accepted a different result"
                );
            } else {
                for plan in ledger.page_plans.values() {
                    for part in plan.parts.iter().filter(|part| {
                        part.job_id == job_id && part.request_sha256 == j.request_sha256
                    }) {
                        crate::pages::check_native_placement(
                            plan.fit,
                            part,
                            receipt.width,
                            receipt.height,
                        )?;
                    }
                }
            }
            Ok((j.clone(), filename, proposal, retired))
        })();
        let (mut job, filename, proposal, retired) = match checked {
            Ok(v) => v,
            Err(error) => {
                let quarantine = subdir(dir, "quarantine")?;
                let h = sha(&bytes);
                let path = quarantine.join(format!("{h}.original"));
                if !path.exists() {
                    write_atomic(&path, &bytes)?;
                }
                let report = json!({"job_id":job_id,"request_sha256":receipt.request_sha256,"artifact_sha256":h,"reason":builder_store::sanitize_diagnostic(&format!("{error:#}"))});
                let report_data = serde_json::to_vec_pretty(&report)?;
                write_atomic(
                    &quarantine.join(format!("{}.json", sha(&report_data))),
                    &report_data,
                )?;
                return Err(error);
            }
        };
        let originals = subdir(&subdir(root, "assets")?, "host-originals")?;
        let path = originals.join(&filename);
        ensure!(!path.is_symlink(), "Invalid asset location");
        if path.exists() {
            ensure!(
                sha(&bounded(&path, MAX_ART_BYTES)?) == receipt.file_sha256,
                "Stored original failed integrity verification"
            );
        } else {
            write_atomic(&path, &bytes)?;
        }
        if matches!(job.state, State::Succeeded | State::Superseded) {
            return Ok((proposal, false));
        }
        job.result = Some(proposal.clone());
        job.state = if retired {
            State::Superseded
        } else {
            State::Succeeded
        };
        job.updated_unix_s = timestamp()?;
        ledger.jobs.insert(job_id.to_owned(), job);
        Ok((proposal, true))
    })
}
