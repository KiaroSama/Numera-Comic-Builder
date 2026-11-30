//! An operator records the user's decision after presenting the actual cast images.
use crate::cast::sheet_hash;
use crate::cast_types::{Decision as CastDecision, Intent, Revision};
use crate::storage::{bounded, content, document, sha, timestamp, with_ledger};
use crate::types::{Ledger, RenderJobRequest};
use crate::{valid_hash, valid_id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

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
    let root = project.canonicalize()?;
    let path = root.join("jobs/host/ledger.json");
    let ledger = if path.try_exists()? {
        serde_json::from_slice(&bounded(
            &content(&root, "jobs/host/ledger.json")?,
            128 << 20,
        )?)?
    } else {
        Ledger::default()
    };
    Ok(packet(&ledger, &root, &scope)?.0)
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
    with_ledger(project, true, |l, root, _| {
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
            return Ok(serde_json::to_value(old)?);
        }
        let record = Recorded {
            receipt,
            source_index_sha256: index,
            members: hashes,
            recorded_unix_s: timestamp()?,
        };
        let response = serde_json::to_value(&record)?;
        l.human_cast_decisions.push(record);
        Ok(response)
    })
}

pub(crate) fn require(r: &RenderJobRequest, l: &Ledger, root: &Path) -> Result<()> {
    if matches!(r.intent, Some(Intent::CharacterSheet | Intent::Environment)) {
        return Ok(());
    }
    let pending = "Human cast approval is pending. Present cast approval-packet for this source and record the user's decision with cast human-approve before starting story art.";
    let records: Vec<_> = l
        .human_cast_decisions
        .iter()
        .rev()
        .filter(|rec| {
            rec.receipt.project_id == r.project_id && rec.receipt.source_sha256 == r.source_sha256
        })
        .collect();
    ensure!(!records.is_empty(), "{pending}");
    let (index, _) = source(root, &r.source_sha256)?;
    for rec in records
        .into_iter()
        .filter(|rec| rec.source_index_sha256 == index)
    {
        let matches = |b: &crate::types::CastBinding| {
            rec.members.get(&b.cast_id).is_some_and(|m| {
                m.sheet_sha256 == b.sheet_sha256 && m.state_ids.contains(&b.state_id)
            })
        };
        if rec.receipt.decision == Decision::Reject
            && (r.cast_bindings.is_empty() || r.cast_bindings.iter().any(matches))
        {
            anyhow::bail!("{pending}");
        }
        if rec.receipt.decision == Decision::Approve
            && r.cast_bindings.iter().all(matches)
            && current_members(rec, l, root)?
        {
            return Ok(());
        }
    }
    anyhow::bail!("{pending}")
}

fn current_members(record: &Recorded, ledger: &Ledger, root: &Path) -> Result<bool> {
    for (id, member) in &record.members {
        let Ok(current) = approved(ledger, &record.receipt.project_id, id) else {
            return Ok(false);
        };
        if current.sheet_sha256 != member.sheet_sha256
            || sheet_hash(&current.sheet)? != member.sheet_sha256
        {
            return Ok(false);
        }
        crate::cast_variants::verify(&current.sheet, root, false)?;
    }
    Ok(true)
}
