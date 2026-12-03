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

pub(super) fn active_repairs<'a>(events: &'a [Value], scope: &str) -> Vec<&'a Value> {
    events
        .iter()
        .rev()
        .filter(|event| {
            event["book_scope"].as_str() == Some(scope)
                || (event.get("book_scope").is_none() && event["decision"] == "repair")
        })
        .take_while(|event| event["decision"] != "approved")
        .filter(|event| event["decision"] == "repair")
        .collect()
}
