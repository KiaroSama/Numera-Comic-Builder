use crate::storage::{bounded, content, sha, with_ledger};
use crate::types::{Canvas, RenderJobRequest, Support};
use crate::{check_request, current};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageFormat;
use serde_json::{Value, json};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const GOOGLE_BODY_LIMIT: usize = 20_000_000;
const OPENAI_REFERENCE_LIMIT_BYTES: usize = 50_000_000;

#[derive(Debug)]
pub struct ProviderPreflightError {
    code: &'static str,
    detail: String,
}

impl ProviderPreflightError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ProviderPreflightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for ProviderPreflightError {}

fn preflight_error(code: &'static str, detail: impl Into<String>) -> ProviderPreflightError {
    ProviderPreflightError {
        code,
        detail: detail.into(),
    }
}

// Published native dimensions for Gemini 3.1 Flash Image at 512, 1K, 2K and 4K.
// https://aistudio.google.com/docs/image-generation#aspect-ratios-and-image-size
const GEMINI_SIZES: [(&str, [(u32, u32); 4]); 14] = [
    (
        "1:1",
        [(512, 512), (1024, 1024), (2048, 2048), (4096, 4096)],
    ),
    (
        "1:4",
        [(256, 1024), (512, 2048), (1024, 4096), (2048, 8192)],
    ),
    (
        "1:8",
        [(192, 1536), (384, 3072), (768, 6144), (1536, 12288)],
    ),
    ("2:3", [(424, 632), (848, 1264), (1696, 2528), (3392, 5056)]),
    ("3:2", [(632, 424), (1264, 848), (2528, 1696), (5056, 3392)]),
    ("3:4", [(448, 600), (896, 1200), (1792, 2400), (3584, 4800)]),
    (
        "4:1",
        [(1024, 256), (2048, 512), (4096, 1024), (8192, 2048)],
    ),
    ("4:3", [(600, 448), (1200, 896), (2400, 1792), (4800, 3584)]),
    ("4:5", [(464, 576), (928, 1152), (1856, 2304), (3712, 4608)]),
    ("5:4", [(576, 464), (1152, 928), (2304, 1856), (4608, 3712)]),
    (
        "8:1",
        [(1536, 192), (3072, 384), (6144, 768), (12288, 1536)],
    ),
    (
        "9:16",
        [(384, 688), (768, 1376), (1536, 2752), (3072, 5504)],
    ),
    (
        "16:9",
        [(688, 384), (1376, 768), (2752, 1536), (5504, 3072)],
    ),
    // The published 512-tier entry has an inconsistent ratio. Require explicit proof first.
    ("21:9", [(0, 0), (1584, 672), (3168, 1344), (6336, 2688)]),
];

fn google_geometry(canvas: &Canvas) -> Result<(&'static str, &'static str)> {
    for (ratio, sizes) in GEMINI_SIZES {
        if let Some(tier) = sizes
            .iter()
            .position(|&size| size != (0, 0) && size == (canvas.width, canvas.height))
        {
            return Ok((ratio, ["512", "1K", "2K", "4K"][tier]));
        }
    }
    Err(preflight_error(
        "unsupported_provider_canvas",
        format!(
            "Gemini 3.1 Flash Image has no verified {}x{} preset. Replan with a documented native canvas such as 848x1264 for 2:3 at 1K",
            canvas.width, canvas.height
        ),
    ).into())
}

fn openai_geometry(canvas: &Canvas) -> Result<String> {
    let (width, height) = (canvas.width, canvas.height);
    let max = width.max(height);
    let min = width.min(height);
    if max > 3840
        || !width.is_multiple_of(16)
        || !height.is_multiple_of(16)
        || max > min.saturating_mul(3)
        || !(655_360..=8_294_400).contains(&(u64::from(width) * u64::from(height)))
    {
        return Err(preflight_error(
            "unsupported_provider_canvas",
            format!(
                "Sunburst cannot render {width}x{height}. Replan with edges divisible by 16, at most 3840 pixels per edge, at most 3:1 aspect ratio, and 655360 to 8294400 total pixels"
            ),
        ).into());
    }
    Ok(format!("{width}x{height}"))
}

pub(crate) fn reference_limit(r: &RenderJobRequest) -> usize {
    match r.provider_id.as_str() {
        "google" => 14,
        "openai" => 16,
        _ => usize::MAX,
    }
}

fn reference_mime(data: &[u8]) -> Result<&'static str> {
    match image::guess_format(data) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)) => {
            Ok(format.to_mime_type())
        }
        _ => Err(preflight_error(
            "unsupported_provider_reference",
            "Use PNG, JPEG or WebP references for this adapter",
        )
        .into()),
    }
}

pub(crate) fn check_transport(r: &RenderJobRequest, root: &Path) -> Result<()> {
    let provider = r.provider_id.as_str();
    match provider {
        "google" => {
            google_geometry(&r.canvas)?;
        }
        "openai" => {
            openai_geometry(&r.canvas)?;
        }
        _ => {}
    }
    if r.generation_quality.is_some() && provider != "openai" {
        return Err(preflight_error(
            "unsupported_generation_quality",
            "Only the Sunburst adapter accepts generation_quality",
        )
        .into());
    }
    if r.live_smoke {
        let valid_cost = r
            .budget
            .max_image_cost_usd
            .zip(r.budget.max_cost_usd)
            .is_some_and(|(image, book)| (provider == "local" || image > 0.0) && image <= book);
        if !matches!(provider, "google" | "openai" | "local")
            || r.canonical_model_id
                .as_deref()
                .is_none_or(|model| model.trim().is_empty())
            || r.budget.max_attempts != 1
            || !valid_cost
        {
            return Err(preflight_error("unbounded_live_smoke", "Use a named Google, OpenAI or local route, one attempt, and explicit per-image and book cost limits for a live smoke run").into());
        }
    }
    if !matches!(provider, "google" | "openai") {
        return Ok(());
    }
    if r.references.len() > reference_limit(r)
        || (provider == "google"
            && r.references
                .iter()
                .filter(|reference| reference.role == "cast_identity")
                .count()
                > 4)
        || (!r.references.is_empty() && r.capabilities.editing == Support::Unsupported)
    {
        return Err(preflight_error("unsupported_provider_references", "The model or the configured route cannot carry these ordered references. Replan the request without dropping required references").into());
    }
    let mut encoded_size = 0u64;
    for reference in &r.references {
        let file = File::open(content(root, &reference.path)?)?;
        let length = file.metadata()?.len();
        let mut prefix = Vec::new();
        file.take(32).read_to_end(&mut prefix)?;
        reference_mime(&prefix)?;
        if provider == "google" {
            encoded_size = encoded_size.saturating_add(length.div_ceil(3).saturating_mul(4));
            // Leave room for the prompt, JSON framing and reference role labels.
            if encoded_size > (GOOGLE_BODY_LIMIT - 1_000_000) as u64 {
                return Err(preflight_error(
                    "provider_reference_payload_too_large",
                    "The encoded Google references exceed the inline request limit",
                )
                .into());
            }
        } else if length >= OPENAI_REFERENCE_LIMIT_BYTES as u64 {
            return Err(preflight_error(
                "provider_reference_payload_too_large",
                "Each Sunburst edit reference must be smaller than 50 MB",
            )
            .into());
        }
    }
    Ok(())
}

pub(crate) fn check_submission(r: &RenderJobRequest, root: &Path) -> Result<()> {
    check_transport(r, root)?;
    if r.live_smoke || matches!(r.provider_id.as_str(), "google" | "openai") {
        let caps = &r.capabilities;
        if caps.generation != Support::Supported
            || caps.original_retrieval != Support::Supported
            || (!r.references.is_empty() && caps.editing != Support::Supported)
            || caps
                .evidence
                .as_deref()
                .is_none_or(|evidence| evidence.trim().is_empty())
            || caps.observed_unix_s.is_none_or(|observed| observed == 0)
        {
            return Err(preflight_error("provider_capability_unverified", "Record dated generation, original retrieval and relevant edit capabilities for the configured route before submitting").into());
        }
    }
    Ok(())
}

/// Return an offline provider payload. No credentials are read and no request is sent.
pub fn provider_request(project: &Path, id: &str) -> Result<Value> {
    with_ledger(project, false, |ledger, root, _| {
        let job = current(ledger, id)?;
        let r = &job.request;
        check_request(r, root)?;
        check_transport(r, root)?;
        crate::authority::require_current(&job, ledger, root)?;
        let (prompt, style) = crate::upstream::effective_prompt(r, ledger, root)?;
        let parameters = match r.provider_id.as_str() {
            "google" => {
                let (aspect_ratio, image_size) = google_geometry(&r.canvas)?;
                let mut parts = vec![json!({"text":prompt})];
                for reference in &r.references {
                    let data = bounded(&content(root, &reference.path)?, GOOGLE_BODY_LIMIT)?;
                    ensure!(
                        sha(&data) == reference.sha256,
                        "Reference changed while preparing the payload"
                    );
                    let mime = reference_mime(&data)?;
                    parts.push(json!({"text":format!("Reference role: {}",reference.role)}));
                    parts.push(
                        json!({"inlineData":{"mimeType":mime,"data":STANDARD.encode(&data)}}),
                    );
                }
                let body = json!({"contents":[{"role":"user","parts":parts}],"generationConfig":{"responseModalities":["IMAGE"],"imageConfig":{"aspectRatio":aspect_ratio,"imageSize":image_size}}});
                if serde_json::to_vec(&body)?.len() > GOOGLE_BODY_LIMIT {
                    return Err(preflight_error(
                        "provider_reference_payload_too_large",
                        "The Google request exceeds the inline request limit",
                    )
                    .into());
                }
                json!({"method":"POST","endpoint":"https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-image:generateContent","encoding":"application/json","body":body})
            }
            "openai" if r.references.is_empty() => {
                json!({"method":"POST","endpoint":"https://api.openai.com/v1/images/generations","encoding":"application/json","body":{"model":"gpt-image-2.6-sunburst","prompt":prompt,"n":1,"size":openai_geometry(&r.canvas)?,"quality":r.generation_quality.unwrap_or_default(),"output_format":"png"}})
            }
            "openai" => {
                let files:Vec<_>=r.references.iter().map(|v|json!({"field":"image[]","path":v.path,"sha256":v.sha256,"role":v.role})).collect();
                json!({"method":"POST","endpoint":"https://api.openai.com/v1/images/edits","encoding":"multipart/form-data","fields":{"model":"gpt-image-2.6-sunburst","prompt":prompt,"n":"1","size":openai_geometry(&r.canvas)?,"quality":r.generation_quality.unwrap_or_default(),"output_format":"png"},"files":files})
            }
            "local" => {
                json!({"adapter":"numera-loopback-v1","request":r,"effective_prompt":prompt})
            }
            _ => {
                let paths: Vec<_> = r
                    .references
                    .iter()
                    .map(|reference| content(root, &reference.path))
                    .collect::<Result<_>>()?;
                let mut args = json!({"prompt":prompt,"transparent_background":false});
                if !paths.is_empty() {
                    args["referenced_image_paths"] = json!(paths);
                }
                json!({"adapter":"host-native","route_model_id":r.route_model_id,"arguments":args})
            }
        };
        Ok(
            json!({"job_id":id,"request_sha256":job.request_sha256,"target_canvas":r.canvas,"transport":parameters,"execution":"prepared_only","style_guidance":style}),
        )
    })
}
