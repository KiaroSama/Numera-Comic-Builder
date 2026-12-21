use anyhow::{Context, Result};
use serde_json::Value;
use std::path::Path;

pub(super) fn read_history(project: &Path) -> Result<(Option<String>, Vec<Value>)> {
    let path = project.join("reviews/history");
    if path.join("current.json").try_exists()? {
        let (revision, history) = builder_store::current(&path)?;
        Ok((Some(revision), history))
    } else {
        Ok((None, Vec::new()))
    }
}

pub(super) fn book_scope(project: &Path, book: &Path) -> Result<String> {
    let relative = book
        .strip_prefix(project)
        .context("Book is outside the project")?;
    let parts = relative
        .iter()
        .map(|part| part.to_str().context("Book path is not UTF-8"))
        .collect::<Result<Vec<_>>>()?;
    Ok(parts.join("/"))
}

pub(super) fn has_observations(evidence: &Value) -> bool {
    fn has_content(value: &Value) -> bool {
        match value {
            Value::String(text) => !text.trim().is_empty(),
            Value::Object(fields) => fields
                .iter()
                .any(|(key, value)| !key.trim().is_empty() && has_content(value)),
            Value::Array(items) => items.iter().any(has_content),
            Value::Bool(_) | Value::Number(_) => true,
            Value::Null => false,
        }
    }
    evidence["observations"].as_array().is_some_and(|notes| {
        !notes.is_empty()
            && notes.iter().all(|note| {
                matches!(note, Value::String(_) | Value::Object(_)) && has_content(note)
            })
    })
}

/// New decisions require actual editorial prose. Keep the historical predicate
/// above for decisions already bound to an immutable receipt.
pub(super) fn has_new_observations(evidence: &Value) -> bool {
    let nonblank = |value: &Value| value.as_str().is_some_and(|text| !text.trim().is_empty());
    evidence["observations"].as_array().is_some_and(|notes| {
        !notes.is_empty()
            && notes.iter().all(|note| {
                nonblank(note)
                    || (note.is_object()
                        && (nonblank(&note["note"]) || nonblank(&note["observation"])))
            })
    })
}

pub(super) fn reviewed_evidence(project: &Path, event: &Value) -> Result<bool> {
    let Some(key) = event["evidence_sha256"].as_str() else {
        return Ok(false);
    };
    let Some(bytes) = builder_store::read_asset_if_valid(project, key)? else {
        return Ok(false);
    };
    Ok(serde_json::from_slice::<Value>(&bytes)
        .is_ok_and(|receipt| has_observations(&receipt) && matches_review(&receipt, event)))
}

fn matches_review(receipt: &Value, event: &Value) -> bool {
    ["book_digest", "dependency_sha256", "reviewer"]
        .into_iter()
        .all(|field| event[field].is_string() && receipt[field] == event[field])
}

pub(super) fn recorded_approval(events: &[Value], scope: &str, receipt: &Value, key: &str) -> bool {
    events.iter().any(|event| {
        event["decision"] == "approved"
            && event
                .get("book_scope")
                .is_none_or(|book| book.as_str() == Some(scope))
            && event["evidence_sha256"] == key
            && matches_review(receipt, event)
    })
}

pub(super) fn active_repairs<'a>(
    project: &Path,
    events: &'a [Value],
    scope: &str,
) -> Result<Vec<&'a Value>> {
    let mut repairs = Vec::new();
    for event in events.iter().rev().filter(|event| {
        event["book_scope"].as_str() == Some(scope)
            || (event.get("book_scope").is_none() && event["decision"] == "repair")
    }) {
        if event["decision"] == "approved" && reviewed_evidence(project, event)? {
            break;
        }
        if event["decision"] == "repair" {
            repairs.push(event);
        }
    }
    Ok(repairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stored_receipts_must_describe_the_approval_they_close() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let receipt = json!({
            "book_digest":builder_store::digest(b"book"),
            "dependency_sha256":builder_store::digest(b"dependencies"),
            "reviewer":"editor", "observations":["Read the final caption."]
        });
        let mut event = receipt.clone();
        event["evidence_sha256"] =
            json!(builder_store::asset(root, &serde_json::to_vec(&receipt)?)?);
        assert!(reviewed_evidence(root, &event)?);
        for field in ["book_digest", "dependency_sha256", "reviewer"] {
            let mut other = event.clone();
            other[field] = json!("different");
            assert!(!reviewed_evidence(root, &other)?);
        }
        event["evidence_sha256"] = json!(builder_store::asset(root, b"{")?);
        assert!(!reviewed_evidence(root, &event)?);
        event["evidence_sha256"] = json!("incomplete key");
        assert!(!reviewed_evidence(root, &event)?);
        Ok(())
    }
}
