use anyhow::Result;
use builder_delivery::{
    PublicationApproval, publication_status, record_review, require_publication_approval,
};
use serde_json::json;
use std::path::Path;

pub fn approve(project: &Path, book: &Path) -> Result<PublicationApproval> {
    let review = publication_status(project, book)?;
    let document = json!({
        "book_digest": review["book_digest"],
        "dependency_sha256": review["dependency_sha256"],
        "reviewer": "fixture-reader",
        "observations": ["Synthetic fixture checks both renderings and the known input."]
    });
    record_review(
        project,
        book,
        "fixture-reader",
        "approved",
        &serde_json::to_vec(&document)?,
    )?;
    require_publication_approval(project, book)
}
