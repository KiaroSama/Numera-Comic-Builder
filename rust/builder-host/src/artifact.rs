use super::{current, valid_hash};
use crate::storage::{bounded, document, sha, subdir, timestamp, with_ledger, write_atomic};
use crate::types::{Evidence, Job, ResultReceipt, State};
use anyhow::{Context, Result, ensure};
use image::{GenericImageView, ImageFormat, ImageReader, Limits};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::Path;

const MAX_ART_BYTES: usize = 128 << 20;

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
    with_ledger(project, true, |ledger, root, dir| {
        let checked = (|| -> Result<(_, _, _)> {
            let j = current(ledger, job_id)?;
            crate::check_request(&j.request, root)?;
            if j.state != State::Succeeded
                || j.request.intent.is_some()
                || j.request.cast_ids.is_some()
            {
                crate::cast_gate::instructions(&j.request, ledger)?;
            }
            let allowed = matches!(
                j.state,
                State::SubmissionIntent
                    | State::Submitted
                    | State::Running
                    | State::UnknownOutcome
                    | State::CancelRequested
                    | State::Succeeded
            ) || (j.state == State::Prepared
                && receipt.evidence == Evidence::ManualImport);
            ensure!(allowed, "Current job state cannot accept this evidence");
            let (ext, info) = inspect_original(&j, &receipt, &bytes)?;
            Ok((j, ext, info))
        })();
        let (mut job, ext, info) = match checked {
            Ok(v) => v,
            Err(error) => {
                let quarantine = subdir(dir, "quarantine")?;
                let h = sha(&bytes);
                let path = quarantine.join(format!("{h}.original"));
                if !path.exists() {
                    write_atomic(&path, &bytes)?;
                }
                let report = json!({"job_id":job_id,"request_sha256":receipt.request_sha256,"artifact_sha256":h,"reason":format!("{error:#}")});
                let report_data = serde_json::to_vec_pretty(&report)?;
                write_atomic(
                    &quarantine.join(format!("{}.json", sha(&report_data))),
                    &report_data,
                )?;
                return Err(error);
            }
        };
        let originals = subdir(&subdir(root, "assets")?, "host-originals")?;
        let filename = format!("{}.{}", receipt.file_sha256, ext);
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
        let proposal = json!({"receipt":receipt,"original":format!("assets/host-originals/{filename}"),"image":info,"status":"pending_visual_review"});
        if job.state == State::Succeeded {
            ensure!(
                job.result.as_ref() == Some(&proposal),
                "Job already accepted a different result"
            );
        }
        job.result = Some(proposal.clone());
        job.state = State::Succeeded;
        job.updated_unix_s = timestamp()?;
        ledger.jobs.insert(job_id.to_owned(), job);
        Ok(proposal)
    })
}
