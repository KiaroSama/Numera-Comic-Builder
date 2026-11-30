//! Explicit loopback transport for local workflows accepting the Numera job envelope.
use crate::storage::{content, json_bytes, with_ledger};
use crate::types::{Evidence, Observation, ResultReceipt, State};
use crate::{accept, current, observed};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::time::Duration;
use tempfile::NamedTempFile;
use url::{Host, Url};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalResponse {
    request_sha256: String,
    handle: String,
    #[serde(default)]
    original: Option<String>,
    #[serde(default)]
    receipt: Option<ResultReceipt>,
}

pub fn submit_local(project: &Path, id: &str, endpoint: &str) -> Result<Value> {
    let url = Url::parse(endpoint)?;
    ensure!(
        url.scheme() == "http"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Expected an HTTP loopback endpoint without credentials or query string"
    );
    ensure!(
        matches!(url.host(),Some(Host::Ipv4(ip)) if ip.is_loopback())
            || matches!(url.host(),Some(Host::Ipv6(ip)) if ip.is_loopback()),
        "Local services require a literal loopback address"
    );
    let request = with_ledger(project, false, |l, _, _| current(l, id))?;
    ensure!(
        request.request.provider_id == "local",
        "This request does not select the local provider"
    );
    let make_obs = |state, handle| Observation {
        request_sha256: request.request_sha256.clone(),
        state,
        handle,
    };
    let job = observed(project, id, make_obs(State::SubmissionIntent, None), true)?;
    let root = project.canonicalize()?;
    let effective_prompt = with_ledger(project, false, |l, _, _| {
        let mut prompt = job.request.prompt.clone();
        prompt.push_str(&crate::cast_gate::instructions(&job.request, l)?);
        for constraint in &job.request.constraints {
            prompt.push('\n');
            prompt.push_str(constraint);
        }
        Ok(prompt)
    })?;
    let payload = json!({"version":1,"request_sha256":job.request_sha256,"attempt":job.attempt,"project_directory":root,"request":job.request,"effective_prompt":effective_prompt});
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent();
    let result = (|| -> Result<LocalResponse> {
        let mut r = agent.post(url.as_str()).send_json(&payload)?;
        ensure!(
            r.status().is_success(),
            "Local service did not return success"
        );
        let reply: LocalResponse = r.body_mut().with_config().limit(2 << 20).read_json()?;
        ensure!(
            reply.request_sha256 == request.request_sha256,
            "Local service returned a different request digest"
        );
        ensure!(
            reply.original.is_some() == reply.receipt.is_some(),
            "An original and its receipt must arrive together"
        );
        Ok(reply)
    })();
    let reply = match result {
        Ok(v) => v,
        Err(e) => {
            observed(project, id, make_obs(State::UnknownOutcome, None), false)?;
            return Err(e.context(
                "Existing attempt needs reconciliation; a new submission was not issued",
            ));
        }
    };
    let saved = observed(
        project,
        id,
        make_obs(State::Submitted, Some(reply.handle)),
        false,
    )?;
    match (reply.original, reply.receipt) {
        (Some(original), Some(receipt)) => {
            ensure!(
                receipt.evidence == Evidence::LocalServiceReported,
                "Local result requires local-service evidence"
            );
            let image = content(&root, &original)?;
            let mut tmp = NamedTempFile::new_in(root.join("jobs").join("host"))?;
            tmp.write_all(&json_bytes(&receipt)?)?;
            tmp.flush()?;
            accept(project, id, tmp.path(), &image)
        }
        _ => serde_json::to_value(saved).context("Could not serialize the submission receipt"),
    }
}
