//! Explicit loopback transport for local workflows accepting the Numera job envelope.
use crate::storage::{content, json_bytes, with_ledger};
use crate::types::{Evidence, Observation, ResultReceipt, State};
use crate::{accept, current, observed};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use std::{fmt, io::Write};
use tempfile::NamedTempFile;
use url::{Host, Url};

#[derive(Debug)]
pub struct UnresolvedSubmission;

impl fmt::Display for UnresolvedSubmission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Existing attempt needs reconciliation before retrying")
    }
}

impl std::error::Error for UnresolvedSubmission {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalResponse {
    request_sha256: String,
    handle: String,
    #[serde(default)]
    attempt: Option<u32>,
    #[serde(default)]
    original: Option<String>,
    #[serde(default)]
    receipt: Option<ResultReceipt>,
}

fn validate_reply(reply: &LocalResponse, request_sha: &str, attempt: u32) -> Result<()> {
    ensure!(
        reply.request_sha256 == request_sha,
        "Local service returned a different request digest"
    );
    crate::validate_handle(&reply.handle)?;
    ensure!(
        reply
            .attempt
            .map_or(attempt == 1, |number| number == attempt),
        "Local service acknowledgement must identify attempt {attempt}"
    );
    ensure!(
        reply.original.is_some() == reply.receipt.is_some(),
        "An original and its receipt must arrive together"
    );
    if let Some(receipt) = &reply.receipt {
        ensure!(
            receipt.attempt == attempt
                && receipt.request_sha256 == request_sha
                && receipt.evidence == Evidence::LocalServiceReported,
            "Local service receipt differs from the reserved attempt or request"
        );
    }
    Ok(())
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
    let (request, root, effective_prompt, style) = with_ledger(project, false, |l, root, _| {
        let job = current(l, id)?;
        ensure!(
            job.request.provider_id == "local",
            "This request does not select the local provider"
        );
        let (prompt, style) = crate::upstream::effective_prompt(&job.request, l, root)?;
        Ok((job, root.to_path_buf(), prompt, style))
    })?;
    let make_obs = |attempt, state, handle| Observation {
        request_sha256: request.request_sha256.clone(),
        attempt: Some(attempt),
        state,
        handle,
    };
    let next = request
        .attempt
        .checked_add(1)
        .context("Attempt count exhausted")?;
    let job = observed(
        project,
        id,
        make_obs(next, State::SubmissionIntent, None),
        true,
    )?;
    let payload = json!({"version":1,"request_sha256":job.request_sha256,"attempt":job.attempt,"project_directory":root,"request":job.request,"effective_prompt":effective_prompt,"style_guidance":style});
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
        validate_reply(&reply, &job.request_sha256, job.attempt)?;
        Ok(reply)
    })();
    let reply = match result {
        Ok(v) => v,
        Err(e) => {
            observed(
                project,
                id,
                make_obs(job.attempt, State::UnknownOutcome, None),
                false,
            )?;
            return Err(e.context(UnresolvedSubmission));
        }
    };
    let saved = observed(
        project,
        id,
        make_obs(job.attempt, State::Submitted, Some(reply.handle)),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(handle: &str, attempt: Option<u32>) -> Result<LocalResponse> {
        Ok(serde_json::from_value(
            json!({"request_sha256":"fixture", "handle":handle, "attempt":attempt}),
        )?)
    }

    #[test]
    fn invalid_local_handle_contract() -> Result<()> {
        for handle in ["", "  ", "https://local", "\n", &"a".repeat(513)] {
            assert!(validate_reply(&reply(handle, Some(1))?, "fixture", 1).is_err());
        }
        assert!(validate_reply(&reply("opaque", Some(1))?, "fixture", 1).is_ok());
        Ok(())
    }

    #[test]
    fn bridge_attempt_contract() -> Result<()> {
        assert!(validate_reply(&reply("legacy", None)?, "fixture", 1).is_ok());
        assert!(validate_reply(&reply("legacy", None)?, "fixture", 2).is_err());
        assert!(validate_reply(&reply("old", Some(1))?, "fixture", 2).is_err());
        assert!(validate_reply(&reply("current", Some(2))?, "fixture", 2).is_ok());
        Ok(())
    }
}
