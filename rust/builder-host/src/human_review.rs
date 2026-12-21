//! An operator records the user's decision after presenting the actual cast images.
use crate::cast::sheet_hash;
use crate::cast_types::{Decision as CastDecision, Intent, Revision};
use crate::storage::{bounded, content, document, sha, timestamp, update_ledger};
use crate::types::{Ledger, RenderJobRequest};
use crate::{valid_hash, valid_id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

#[derive(Default)]
pub(crate) struct Verification {
    cache: bool,
    sources: BTreeMap<String, (String, [usize; 2])>,
    sheets: BTreeMap<String, crate::cast_types::Sheet>,
}

impl Verification {
    pub(crate) fn scoped() -> Self {
        Self {
            cache: true,
            ..Self::default()
        }
    }

    fn source(&mut self, root: &Path, expected: &str) -> Result<(String, [usize; 2])> {
        if let Some(result) = self.sources.get(expected) {
            return Ok(result.clone());
        }
        let result = source(root, expected)?;
        if self.cache {
            self.sources.insert(expected.to_owned(), result.clone());
        }
        Ok(result)
    }

    pub(crate) fn sheet(&mut self, sheet: &crate::cast_types::Sheet, root: &Path) -> Result<()> {
        if !self.cache {
            return crate::cast_variants::verify(sheet, root, false);
        }
        let digest = sheet_hash(sheet)?;
        if let std::collections::btree_map::Entry::Vacant(entry) = self.sheets.entry(digest) {
            crate::cast_variants::verify(sheet, root, false)?;
            entry.insert(sheet.clone());
        }
        Ok(())
    }

    pub(crate) fn finish(self, root: &Path) -> Result<()> {
        for (digest, verified) in self.sources {
            ensure!(
                source(root, &digest)? == verified,
                "Source changed during page planning"
            );
        }
        for sheet in self.sheets.values() {
            crate::cast_variants::verify(sheet, root, false)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Scope {
    project_id: String,
    source_sha256: String,
    cast_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    state_ids: BTreeMap<String, Vec<String>>,
}

impl Scope {
    fn validate(&mut self) -> Result<()> {
        self.cast_ids.sort();
        ensure!(
            valid_id(&self.project_id)
                && valid_hash(&self.source_sha256)
                && self.cast_ids.len() <= 4096
                && self.cast_ids.iter().all(|id| valid_id(id))
                && self.cast_ids.windows(2).all(|p| p[0] != p[1]),
            "Invalid project, source digest or cast selection"
        );
        for (id, states) in &mut self.state_ids {
            states.sort();
            ensure!(
                self.cast_ids.binary_search(id).is_ok()
                    && !states.is_empty()
                    && states.len() <= 256
                    && states.iter().all(|s| valid_id(s))
                    && states.windows(2).all(|p| p[0] != p[1]),
                "Invalid appearance-state selection for {id}"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
    Approve,
    Reject,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    project_id: String,
    source_sha256: String,
    cast_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    state_ids: BTreeMap<String, Vec<String>>,
    packet_sha256: String,
    human_id: String,
    evidence: String,
    decision: Decision,
}

#[derive(Deserialize, Serialize)]
struct Member {
    sheet_sha256: String,
    state_ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Recorded {
    receipt: Receipt,
    source_index_sha256: String,
    members: BTreeMap<String, Member>,
    recorded_unix_s: u64,
}

fn source(root: &Path, expected: &str) -> Result<(String, [usize; 2])> {
    let path = content(root, "sources/extraction/current.json")
        .context("Import the source before requesting human cast approval")?;
    let pointer: Value = document(&path)?;
    let revision = pointer["revision"]
        .as_str()
        .filter(|s| valid_hash(s))
        .context("Invalid source revision")?;
    let index = builder_io::inspect(root)?;
    ensure!(
        index.source_digest == expected,
        "Approval scope differs from the native project's current source"
    );
    let mut original = std::fs::File::open(content(root, &index.original_path)?)?;
    let mut digest = Sha256::new();
    let mut chunk = [0_u8; 65536];
    loop {
        let count = original.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        digest.update(&chunk[..count]);
    }
    ensure!(
        hex::encode(digest.finalize()) == expected,
        "Original source bytes changed after native import"
    );
    ensure!(
        document::<Value>(&path)? == pointer,
        "The source changed while reading the review packet"
    );
    Ok((revision.to_owned(), index.selected_range))
}

fn approved<'a>(l: &'a Ledger, project: &str, id: &str) -> Result<&'a Revision> {
    l.cast
        .get(project)
        .and_then(|b| b.get(id))
        .and_then(|rows| rows.last())
        .filter(|r| {
            r.review
                .as_ref()
                .is_some_and(|v| v.decision == CastDecision::Accept)
        })
        .with_context(|| format!("Character {id} needs an independently reviewed cast revision"))
}

fn packet(
    l: &Ledger,
    root: &Path,
    scope: &Scope,
) -> Result<(Value, BTreeMap<String, Member>, String)> {
    let (index, range) = source(root, &scope.source_sha256)?;
    let mut cast = Vec::new();
    let mut hashes = BTreeMap::new();
    let mut selected_states = BTreeMap::new();
    for id in &scope.cast_ids {
        let v = approved(l, &scope.project_id, id)?;
        ensure!(
            sheet_hash(&v.sheet)? == v.sheet_sha256
                && v.review
                    .as_ref()
                    .is_some_and(crate::cast_variants::reviewed),
            "Cast review changed or lacks a rendition for {id}"
        );
        crate::cast_variants::verify(&v.sheet, root, false)?;
        let selected = match (scope.state_ids.get(id), v.sheet.states.as_slice()) {
            (Some(ids), _) => ids.clone(),
            (None, [state]) => vec![state.state_id.clone()],
            _ => anyhow::bail!(
                "Select the appearance state_ids for {id} before presenting the packet"
            ),
        };
        ensure!(
            selected
                .iter()
                .all(|id| v.sheet.states.iter().any(|s| s.state_id == *id)),
            "An unknown state was selected for {id}"
        );
        selected_states.insert(id, selected.clone());
        hashes.insert(
            id.clone(),
            Member {
                sheet_sha256: v.sheet_sha256.clone(),
                state_ids: selected.clone(),
            },
        );
        cast.push(json!({"cast_id":id,"sheet_sha256":v.sheet_sha256,"revision":v.sheet.revision,"identity":v.sheet.identity,
            "states":v.sheet.states.iter().filter(|s|selected.contains(&s.state_id)).collect::<Vec<_>>(),"views":v.sheet.views,"sources":v.sheet.sources,"source_selection":v.sheet.source_selection,"independent_review":v.review}));
    }
    let mut value = json!({"schema_version":1,"kind":"human_cast_approval","project_id":scope.project_id,"source_sha256":scope.source_sha256,
        "source_index_sha256":index,"selected_range":range,"cast_ids":scope.cast_ids,"state_ids":selected_states,"cast":cast});
    let digest = sha(&serde_json::to_vec(&value)?);
    value["packet_sha256"] = json!(digest);
    Ok((value, hashes, index))
}

/// Inspect current inputs without creating a ledger, lock, or decision.
pub fn approval_packet(project: &Path, scope: &Path) -> Result<Value> {
    let mut scope: Scope = document(scope)?;
    scope.validate()?;
    current_packet(project, &scope)
}

pub(crate) fn gallery_packet(project: &Path, input: &Path) -> Result<Value> {
    let supplied: Value =
        serde_json::from_slice(&bounded(input, crate::storage::MAX_LEDGER_BYTES)?)?;
    let exact_packet = supplied.get("packet_sha256").is_some();
    let mut scope: Scope = if exact_packet {
        serde_json::from_value(json!({"project_id": supplied["project_id"],
            "source_sha256": supplied["source_sha256"], "cast_ids": supplied["cast_ids"],
            "state_ids": supplied["state_ids"]}))?
    } else {
        serde_json::from_value(supplied.clone())?
    };
    scope.validate()?;
    let current = current_packet(project, &scope)?;
    ensure!(
        !exact_packet || current == supplied,
        "The review gallery packet is stale or changed; request the current approval packet"
    );
    for member in current["cast"].as_array().context("Missing cast members")? {
        let sources: Vec<crate::cast_types::Source> =
            serde_json::from_value(member["sources"].clone())?;
        for source in sources {
            if let Some(path) = source.path {
                let bytes = bounded(
                    &content(&project.canonicalize()?, &path)?,
                    crate::cast::MAX_SHEET_BYTES,
                )?;
                ensure!(
                    sha(&bytes) == source.sha256,
                    "Gallery source changed: {path}"
                );
            }
        }
    }
    Ok(current)
}

fn current_packet(project: &Path, scope: &Scope) -> Result<Value> {
    let root = project.canonicalize()?;
    let path = root.join("jobs/host/ledger.json");
    let ledger = if path.try_exists()? {
        serde_json::from_slice(&bounded(
            &content(&root, "jobs/host/ledger.json")?,
            crate::storage::MAX_LEDGER_BYTES,
        )?)?
    } else {
        Ledger::default()
    };
    Ok(packet(&ledger, &root, scope)?.0)
}

/// Record an explicit human response. The operator supplies its identity and evidence.
pub fn human_approve(project: &Path, receipt: &Path) -> Result<Value> {
    let mut receipt: Receipt = document(receipt)?;
    ensure!(
        valid_hash(&receipt.packet_sha256)
            && crate::cast::text(&receipt.human_id)
            && crate::cast::text(&receipt.evidence),
        "Provide the human's identity, explicit decision, response evidence and exact packet digest"
    );
    let mut scope = Scope {
        project_id: receipt.project_id.clone(),
        source_sha256: receipt.source_sha256.clone(),
        cast_ids: receipt.cast_ids.clone(),
        state_ids: receipt.state_ids.clone(),
    };
    scope.validate()?;
    receipt.cast_ids = scope.cast_ids.clone();
    update_ledger(project, |l, root, _| {
        let (current, hashes, index) = packet(l, root, &scope)?;
        ensure!(
            current["packet_sha256"] == receipt.packet_sha256,
            "The human response addresses a stale or different packet; present the current images again"
        );
        receipt.state_ids = hashes
            .iter()
            .map(|(id, m)| (id.clone(), m.state_ids.clone()))
            .collect();
        // A replay of an old response must not undo a later decision.
        if let Some(old) = l
            .human_cast_decisions
            .iter()
            .rev()
            .find(|rec| rec.receipt == receipt)
        {
            return Ok((decision_response(old, l, root, true)?, false));
        }
        let record = Recorded {
            receipt,
            source_index_sha256: index,
            members: hashes,
            recorded_unix_s: timestamp()?,
        };
        l.human_cast_decisions.push(record);
        let record = l
            .human_cast_decisions
            .last()
            .context("Missing recorded decision")?;
        Ok((decision_response(record, l, root, false)?, true))
    })
}

fn decision_response(
    record: &Recorded,
    ledger: &Ledger,
    root: &Path,
    replayed: bool,
) -> Result<Value> {
    let effective = effective_record(
        ledger,
        root,
        (
            &record.receipt.project_id,
            &record.receipt.source_sha256,
            &record.source_index_sha256,
        ),
        &mut Verification::default(),
        |candidate| {
            record.members.is_empty()
                || record.members.iter().any(|(id, member)| {
                    candidate.members.get(id).is_some_and(|current| {
                        current.sheet_sha256 == member.sheet_sha256
                            && member
                                .state_ids
                                .iter()
                                .any(|id| current.state_ids.contains(id))
                    })
                })
        },
        |candidate| {
            record.members.iter().all(|(id, member)| {
                candidate.members.get(id).is_some_and(|current| {
                    current.sheet_sha256 == member.sheet_sha256
                        && member
                            .state_ids
                            .iter()
                            .all(|id| current.state_ids.contains(id))
                })
            })
        },
    )?;
    let mut response = serde_json::to_value(record)?;
    response["replayed"] = json!(replayed);
    response["active"] = json!(effective.is_some_and(|current| std::ptr::eq(current, record)));
    response["effective_decision"] = json!(effective.map(|current| current.receipt.decision));
    Ok(response)
}

fn effective_record<'a>(
    ledger: &'a Ledger,
    root: &Path,
    scope: (&str, &str, &str),
    verification: &mut Verification,
    rejects: impl Fn(&Recorded) -> bool,
    approves: impl Fn(&Recorded) -> bool,
) -> Result<Option<&'a Recorded>> {
    let (project, source, index) = scope;
    for record in ledger.human_cast_decisions.iter().rev().filter(|record| {
        record.receipt.project_id == project
            && record.receipt.source_sha256 == source
            && record.source_index_sha256 == index
    }) {
        if (record.receipt.decision == Decision::Reject && rejects(record))
            || (record.receipt.decision == Decision::Approve
                && approves(record)
                && current_members(record, ledger, root, verification)?)
        {
            return Ok(Some(record));
        }
    }
    Ok(None)
}

pub(crate) fn require(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    verification: &mut Verification,
) -> Result<()> {
    if matches!(r.intent, Some(Intent::CharacterSheet | Intent::Environment)) {
        return Ok(());
    }
    let pending = "Human cast approval is pending. Present cast approval-packet for this source and record the user's decision with cast human-approve before starting story art.";
    ensure!(
        l.human_cast_decisions
            .iter()
            .any(|record| record.receipt.project_id == r.project_id
                && record.receipt.source_sha256 == r.source_sha256),
        "{pending}"
    );
    let (index, _) = verification.source(root, &r.source_sha256)?;
    let matches = |rec: &Recorded, b: &crate::types::CastBinding| {
        rec.members
            .get(&b.cast_id)
            .is_some_and(|m| m.sheet_sha256 == b.sheet_sha256 && m.state_ids.contains(&b.state_id))
    };
    let effective = effective_record(
        l,
        root,
        (&r.project_id, &r.source_sha256, &index),
        verification,
        |rec| r.cast_bindings.is_empty() || r.cast_bindings.iter().any(|b| matches(rec, b)),
        |rec| r.cast_bindings.iter().all(|b| matches(rec, b)),
    )?;
    ensure!(
        effective.is_some_and(|record| record.receipt.decision == Decision::Approve),
        "{pending}"
    );
    Ok(())
}

fn current_members(
    record: &Recorded,
    ledger: &Ledger,
    root: &Path,
    verification: &mut Verification,
) -> Result<bool> {
    for (id, member) in &record.members {
        let Ok(current) = approved(ledger, &record.receipt.project_id, id) else {
            return Ok(false);
        };
        if current.sheet_sha256 != member.sheet_sha256
            || sheet_hash(&current.sheet)? != member.sheet_sha256
        {
            return Ok(false);
        }
        verification.sheet(&current.sheet, root)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_read_cost_contract() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let canonical = temp.path().canonicalize()?;
        let root = canonical.as_path();
        let input = root.join("source.txt");
        std::fs::write(&input, "A traveller enters the courtyard.")?;
        builder_io::import(&input, root, 1, None)?;
        let index = builder_io::inspect(root)?;
        let mut verification = Verification::scoped();
        let initial = verification.source(root, &index.source_digest)?;
        for _ in 0..10 {
            assert_eq!(verification.source(root, &index.source_digest)?, initial);
        }
        assert_eq!(verification.sources.len(), 1);
        let original = content(root, &index.original_path)?;
        std::fs::write(original, "The source was changed.")?;
        assert!(verification.finish(root).is_err());
        assert!(
            Verification::scoped()
                .source(root, &index.source_digest)
                .is_err()
        );
        Ok(())
    }
}
