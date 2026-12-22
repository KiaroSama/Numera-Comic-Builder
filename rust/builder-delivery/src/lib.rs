//! Verify immutable paired editions and package the exact accepted revision.
mod archive;
mod destination;
mod epub_descriptions;
mod model;
mod publication;
mod publication_coverage;
mod publication_history;
mod verify;
mod webtoon;

pub use archive::{bundle, bundle_supplementary_files};
pub use destination::publication_path;
pub use epub_descriptions::EpubDescriptions;
pub use model::BookValidationFailure;
pub use publication::{
    PublicationApproval, PublicationSourcePending, REVIEW_DECISIONS, publication_status,
    record_repair, record_review, require_publication_approval,
};
pub use publication_coverage::coverage_readiness;
pub use verify::{verify, verify_with_device};
