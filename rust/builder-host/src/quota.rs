//! Operator-owned book budgets and attempt accounting under the host ledger lock.
use crate::storage::{document, timestamp, with_ledger};
use crate::types::{Budget, Job, Ledger, RenderJobRequest, State};
use crate::{same_book_scope, valid_hash, valid_id};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Deserialize, Serialize)]
pub(crate) struct BookBudget {
    project_id: String,
    source_sha256_at_registration: Option<String>,
    #[serde(default)]
    policies: Vec<PolicyRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicySpec {
    project_id: String,
    expected_revision: u64,
    owner_id: String,
    reason: String,
    budget: Budget,
    #[serde(default)]
    chapter_ids: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
struct PolicyRecord {
    revision: u64,
    recorded_unix_s: u64,
    source_sha256: Option<String>,
    owner_id: String,
    reason: String,
    budget: Budget,
    chapter_ids: Option<Vec<String>>,
}

// Every finite f64 has a shortest decimal at a scale no finer than 10^-324.
// Keep decimal digits for comparisons so prices like 0.10 + 0.20 equal 0.30.
// The additional high digits can hold sums of all attempts in a bounded ledger.
#[derive(Clone)]
struct DecimalCost([u8; 650]);

impl Default for DecimalCost {
    fn default() -> Self {
        Self([0; 650])
    }
}

impl DecimalCost {
    fn from_usd(amount: f64) -> Result<Self> {
        ensure!(amount.is_finite() && amount >= 0.0, "Invalid image cost");
        let mut result = Self::default();
        if amount == 0.0 {
            return Ok(result);
        }
        let decimal = amount.to_string();
        let (whole, fractional) = decimal.split_once('.').unwrap_or((&decimal, ""));
        ensure!(
            fractional.len() <= 324 && whole.len() <= 326,
            "Image cost exceeds the accounting range"
        );
        for (position, digit) in fractional.bytes().enumerate() {
            ensure!(digit.is_ascii_digit(), "Invalid decimal image cost");
            result.0[323 - position] = digit - b'0';
        }
        for (position, digit) in whole.bytes().rev().enumerate() {
            ensure!(digit.is_ascii_digit(), "Invalid decimal image cost");
            result.0[324 + position] = digit - b'0';
        }
        Ok(result)
    }

    fn add_usd(&mut self, amount: f64) -> Result<()> {
        let other = Self::from_usd(amount)?;
        let mut carry = 0;
        for (left, right) in self.0.iter_mut().zip(other.0) {
            let sum = *left + right + carry;
            *left = sum % 10;
            carry = sum / 10;
        }
        ensure!(
            carry == 0,
            "Stored attempt costs exceed the accounting range"
        );
        Ok(())
    }

    fn within(&self, cap: f64) -> Result<bool> {
        let limit = Self::from_usd(cap)?;
        Ok(self.0.iter().rev().cmp(limit.0.iter().rev()).is_le())
    }
}

#[derive(Default, Serialize)]
struct Usage {
    attempts: u64,
    chapter_attempts: BTreeMap<String, u64>,
    active_attempts: u64,
    unresolved_attempts: u64,
    committed_cost_usd: f64,
    reserved_upper_bound_usd: f64,
    unreconciled_upper_bound_usd: f64,
    unknown_cost_attempts: u64,
    #[serde(skip)]
    decimal_total: DecimalCost,
}

impl Usage {
    fn read(ledger: &Ledger) -> Result<Self> {
        let mut usage = Self::default();
        for job in ledger.jobs.values() {
            let count = u64::from(job.attempt);
            usage.attempts += count;
            *usage
                .chapter_attempts
                .entry(job.request.chapter.clone())
                .or_default() += count;
            let active = matches!(
                job.state,
                State::SubmissionIntent | State::Submitted | State::Running
            );
            let unresolved = matches!(job.state, State::UnknownOutcome | State::CancelRequested);
            if active {
                usage.active_attempts += 1;
            }
            if unresolved {
                usage.unresolved_attempts += 1;
            }

            let costs = ledger.attempt_cost_bounds.get(&job.request.job_id);
            ensure!(
                costs.is_none_or(|rows| rows.len() == job.attempt as usize),
                "Saved attempt cost bounds differ from the attempt count for {}",
                job.request.job_id
            );
            let actual = job
                .result
                .as_ref()
                .and_then(|v| v.pointer("/receipt/cost_usd"))
                .and_then(Value::as_f64);
            for attempt in 0..job.attempt {
                let last = attempt + 1 == job.attempt;
                let bound = costs.map_or(job.request.budget.max_image_cost_usd, |rows| {
                    rows[attempt as usize]
                });
                if last && let Some(known) = actual {
                    usage.decimal_total.add_usd(known)?;
                    usage.committed_cost_usd += known;
                } else if let Some(upper) = bound {
                    usage.decimal_total.add_usd(upper)?;
                    if last && (active || unresolved) {
                        usage.reserved_upper_bound_usd += upper;
                    } else {
                        usage.unreconciled_upper_bound_usd += upper;
                    }
                } else {
                    usage.unknown_cost_attempts += 1;
                }
            }
        }
        ensure!(
            usage.total_cost().is_finite(),
            "Stored attempt costs exceed the accounting range"
        );
        Ok(usage)
    }

    fn total_cost(&self) -> f64 {
        self.committed_cost_usd + self.reserved_upper_bound_usd + self.unreconciled_upper_bound_usd
    }
}

pub(crate) fn validate_budget(budget: &Budget) -> Result<()> {
    ensure!(
        budget.book_images > 0 && budget.chapter_images > 0,
        "Image budget is exhausted"
    );
    ensure!(
        (1..=10).contains(&budget.max_attempts),
        "Choose one to ten bounded attempts"
    );
    ensure!(
        budget
            .max_parallel_images
            .is_none_or(|limit| (1..=16).contains(&limit)),
        "Choose one to sixteen concurrent images"
    );
    for cap in [budget.max_cost_usd, budget.max_image_cost_usd]
        .into_iter()
        .flatten()
    {
        ensure!(cap.is_finite() && cap >= 0.0, "Invalid image cost limit");
    }
    Ok(())
}

fn policy(ledger: &Ledger) -> Option<&PolicyRecord> {
    ledger.book_budget.as_ref()?.policies.last()
}

pub(crate) fn check_identity(ledger: &Ledger, req: &RenderJobRequest) -> Result<()> {
    if let Some(book) = &ledger.book_budget {
        ensure!(
            book.project_id == req.project_id,
            "Request project_id differs from the book registered in this project folder"
        );
    } else {
        ensure!(
            ledger
                .jobs
                .values()
                .all(|job| job.request.project_id == req.project_id),
            "Request project_id differs from the existing book or its legacy aliases need explicit migration"
        );
    }
    if let Some(chapters) = policy(ledger).and_then(|p| p.chapter_ids.as_ref()) {
        ensure!(
            chapters.contains(&req.chapter),
            "Chapter {} is outside the registered budget policy",
            req.chapter
        );
    }
    Ok(())
}

fn source_binding(root: &Path) -> Result<Option<String>> {
    if !root.join("sources/extraction/current.json").try_exists()? {
        return Ok(None);
    }
    let digest = builder_io::inspect(root)?.source_digest;
    ensure!(valid_hash(&digest), "Current source has an invalid digest");
    Ok(Some(digest))
}

pub(crate) fn bind(ledger: &mut Ledger, root: &Path, req: &RenderJobRequest) -> Result<()> {
    if ledger.book_budget.is_none() {
        ledger.book_budget = Some(BookBudget {
            project_id: req.project_id.clone(),
            source_sha256_at_registration: source_binding(root)?,
            policies: Vec::new(),
        });
    }
    Ok(())
}

fn status(ledger: &Ledger) -> Result<Value> {
    let book = ledger.book_budget.as_ref();
    let legacy: BTreeSet<_> = ledger
        .jobs
        .values()
        .map(|job| job.request.project_id.as_str())
        .collect();
    let id = book
        .map(|b| b.project_id.as_str())
        .or(legacy.first().copied().filter(|_| legacy.len() == 1));
    let latest = policy(ledger);
    Ok(json!({
        "project_id": id,
        "source_sha256_at_registration": book.and_then(|b| b.source_sha256_at_registration.as_ref()),
        "legacy_project_ids": legacy,
        "policy_revision": latest.map_or(0, |p| p.revision),
        "budget_policy": latest,
        "usage": Usage::read(ledger)?,
    }))
}

/// Return the current owner policy and the spend retained for this book.
pub fn budget_status(project: &Path) -> Result<Value> {
    with_ledger(project, false, |ledger, _, _| status(ledger))
}

/// Register or revise one book budget through an explicit operator action.
pub fn configure_budget(project: &Path, spec: &Path) -> Result<Value> {
    let spec: PolicySpec = document(spec)?;
    validate_budget(&spec.budget)?;
    ensure!(
        valid_id(&spec.project_id)
            && valid_id(&spec.owner_id)
            && !spec.reason.trim().is_empty()
            && spec.reason.len() <= 4000,
        "Provide a valid book ID, operator ID and reason for changing budget policy"
    );
    ensure!(
        spec.budget.max_cost_usd.is_none() || spec.budget.max_image_cost_usd.is_some(),
        "A book cost ceiling needs an operator-set upper bound for each attempt"
    );
    ensure!(
        spec.budget.chapter_images >= spec.budget.book_images || spec.chapter_ids.is_some(),
        "Set chapter_ids when the chapter cap is smaller than the book cap"
    );
    if let Some(chapters) = &spec.chapter_ids {
        let ids: BTreeSet<_> = chapters.iter().collect();
        ensure!(
            !ids.is_empty() && ids.len() == chapters.len() && ids.iter().all(|id| valid_id(id)),
            "Provide distinct, valid chapter IDs for this book"
        );
    }
    with_ledger(project, true, |ledger, root, _| {
        let revision = policy(ledger).map_or(0, |p| p.revision);
        ensure!(
            revision == spec.expected_revision,
            "Budget policy changed. Read the current revision before updating it"
        );
        let mut charged = ledger.jobs.values().filter(|job| job.attempt > 0);
        if let Some(book) = &ledger.book_budget {
            ensure!(
                (revision == 0 && charged.next().is_none()) || book.project_id == spec.project_id,
                "Budget policy cannot change the registered book ID"
            );
        } else if let Some(first) = charged.next() {
            ensure!(
                first.request.project_id == spec.project_id
                    || charged.any(|job| job.request.project_id == spec.project_id),
                "Select a book ID already present in the legacy attempt ledger"
            );
        }
        let source = source_binding(root)?;
        let book = ledger.book_budget.get_or_insert_with(|| BookBudget {
            project_id: spec.project_id.clone(),
            source_sha256_at_registration: source.clone(),
            policies: Vec::new(),
        });
        if revision == 0 {
            book.project_id = spec.project_id;
            if book.source_sha256_at_registration.is_none() {
                book.source_sha256_at_registration.clone_from(&source);
            }
        }
        book.policies.push(PolicyRecord {
            revision: revision
                .checked_add(1)
                .context("Budget policy revision exhausted")?,
            recorded_unix_s: timestamp()?,
            source_sha256: source,
            owner_id: spec.owner_id,
            reason: spec.reason,
            budget: spec.budget,
            chapter_ids: spec.chapter_ids,
        });
        status(ledger)
    })
}

fn lower(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

pub(crate) fn reserve(ledger: &mut Ledger, job: &Job, root: &Path) -> Result<()> {
    check_identity(ledger, &job.request)?;
    let owner = policy(ledger).map(|p| &p.budget);
    ensure!(
        owner.is_some() || !root.join("project.json").try_exists()?,
        "Configure an operator book budget before submitting images for this project"
    );
    let budget = &job.request.budget;
    ensure!(
        job.attempt
            < budget
                .max_attempts
                .min(owner.map_or(u32::MAX, |p| p.max_attempts)),
        "Attempt budget exhausted"
    );
    let now = timestamp()?;
    ensure!(
        [
            budget.deadline_unix_s,
            owner.and_then(|p| p.deadline_unix_s)
        ]
        .into_iter()
        .flatten()
        .all(|deadline| now < deadline),
        "Image deadline has passed"
    );
    let mut book_limit = budget
        .book_images
        .min(owner.map_or(u32::MAX, |p| p.book_images));
    let mut chapter_limit = budget
        .chapter_images
        .min(owner.map_or(u32::MAX, |p| p.chapter_images));
    let mut cost_cap = lower(budget.max_cost_usd, owner.and_then(|p| p.max_cost_usd));
    let mut parallel_limit = budget
        .max_parallel_images
        .unwrap_or(1)
        .min(owner.map_or(u32::MAX, |p| p.max_parallel_images.unwrap_or(1)));
    for other in ledger.jobs.values() {
        let b = &other.request.budget;
        if owner.is_none() {
            book_limit = book_limit.min(b.book_images);
            cost_cap = lower(cost_cap, b.max_cost_usd);
            if other.request.chapter == job.request.chapter {
                chapter_limit = chapter_limit.min(b.chapter_images);
            }
        }
        match other.state {
            State::UnknownOutcome | State::CancelRequested => {
                bail!("Another image submission is unresolved");
            }
            State::SubmissionIntent | State::Submitted | State::Running => {
                ensure!(
                    !same_book_scope(&job.request, &other.request),
                    "Another image submission for the same scope is unresolved"
                );
                parallel_limit = parallel_limit.min(b.max_parallel_images.unwrap_or(1));
            }
            _ => {}
        }
    }
    let usage = Usage::read(ledger)?;
    ensure!(
        usage.active_attempts < u64::from(parallel_limit),
        "Another image submission is unresolved and the concurrent image limit is reached"
    );
    let chapter = usage
        .chapter_attempts
        .get(&job.request.chapter)
        .copied()
        .unwrap_or_default();
    ensure!(
        usage.attempts < u64::from(book_limit) && chapter < u64::from(chapter_limit),
        "Book or chapter image-count budget exhausted"
    );
    let owner_bound = owner.and_then(|p| p.max_image_cost_usd);
    ensure!(
        owner_bound
            .zip(budget.max_image_cost_usd)
            .is_none_or(|(approved, requested)| requested <= approved),
        "The requested attempt cost can exceed the registered per-attempt limit"
    );
    let amount = owner_bound.or(budget.max_image_cost_usd);
    if let Some(cap) = cost_cap {
        let bound = amount.context(
            "A priced route or an explicit upper bound is required to enforce the cost budget",
        )?;
        let mut total = usage.decimal_total;
        total.add_usd(bound)?;
        ensure!(
            usage.unknown_cost_attempts == 0 && total.within(cap)?,
            "Book cost budget unavailable or exhausted"
        );
    }
    bind(ledger, root, &job.request)?;
    // Keep the reservation amount that applied at submission even when policy is revised.
    ledger
        .attempt_cost_bounds
        .entry(job.request.job_id.clone())
        .or_insert_with(|| vec![budget.max_image_cost_usd; job.attempt as usize])
        .push(amount);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_budgets_contract() -> Result<()> {
        let mut cost = DecimalCost::default();
        cost.add_usd(0.10)?;
        cost.add_usd(0.20)?;
        assert!(cost.within(0.30)?);
        assert!(!cost.within(0.2999999999999999)?);
        cost.add_usd(f64::from_bits(1))?;
        assert!(!cost.within(0.30)?);
        let mut maximum = DecimalCost::default();
        maximum.add_usd(f64::MAX)?;
        assert!(maximum.within(f64::MAX)?);
        maximum.add_usd(1.0)?;
        assert!(!maximum.within(f64::MAX)?);
        Ok(())
    }
}
