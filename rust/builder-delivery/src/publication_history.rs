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

pub(super) fn reviewed_evidence(project: &Path, event: &Value) -> Result<bool> {
    let Some(key) = event["evidence_sha256"].as_str() else {
        return Ok(false);
    };
    let evidence = serde_json::from_slice(&builder_store::read_asset(project, key)?)?;
    Ok(has_observations(&evidence))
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
