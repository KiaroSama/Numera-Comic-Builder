use crate::storage::{bounded, content, sha, with_ledger};
use crate::{check_request, current};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::Path;

/// Return an offline provider payload. No credentials are read and no request is sent.
pub fn provider_request(project: &Path, id: &str) -> Result<Value> {
    with_ledger(project, false, |ledger, root, _| {
        let job = current(ledger, id)?;
        let r = &job.request;
        check_request(r, root)?;
        let mut prompt = r.prompt.clone();
        prompt.push_str(&crate::cast_gate::instructions(r, ledger, root)?);
        for c in &r.constraints {
            prompt.push('\n');
            prompt.push_str(c);
        }
        let parameters = match r.provider_id.as_str() {
            "google" => {
                let mut parts = vec![json!({"text":prompt})];
                let mut total = 0usize;
                for reference in &r.references {
                    let data = bounded(&content(root, &reference.path)?, 32 << 20)?;
                    total = total
                        .checked_add(data.len())
                        .ok_or_else(|| anyhow::anyhow!("Reference data overflow"))?;
                    ensure!(
                        total <= 64 << 20,
                        "Combined reference data exceeds the inline payload limit"
                    );
                    ensure!(
                        sha(&data) == reference.sha256,
                        "Reference changed while preparing the payload"
                    );
                    let mime = image::guess_format(&data)?.to_mime_type();
                    parts.push(json!({"text":format!("Reference role: {}",reference.role)}));
                    parts.push(
                        json!({"inlineData":{"mimeType":mime,"data":STANDARD.encode(&data)}}),
                    );
                }
                json!({"method":"POST","endpoint":"https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-image:generateContent","encoding":"application/json","body":{"contents":[{"role":"user","parts":parts}],"generationConfig":{"responseModalities":["IMAGE"]}}})
            }
            "openai" if r.references.is_empty() => {
                json!({"method":"POST","endpoint":"https://api.openai.com/v1/images/generations","encoding":"application/json","body":{"model":"gpt-image-2.6-sunburst","prompt":prompt,"n":1}})
            }
            "openai" => {
                let files:Vec<_>=r.references.iter().map(|v|json!({"field":"image[]","path":v.path,"sha256":v.sha256,"role":v.role})).collect();
                json!({"method":"POST","endpoint":"https://api.openai.com/v1/images/edits","encoding":"multipart/form-data","fields":{"model":"gpt-image-2.6-sunburst","prompt":prompt,"n":"1"},"files":files})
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
            json!({"job_id":id,"request_sha256":job.request_sha256,"target_canvas":r.canvas,"transport":parameters,"execution":"prepared_only"}),
        )
    })
}
