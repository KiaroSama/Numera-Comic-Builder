//! Verify immutable paired editions and package the exact accepted revision.
mod archive;
mod destination;
mod model;
mod publication;
mod publication_coverage;
mod publication_history;
mod verify;
mod webtoon;

pub use archive::bundle;
pub use destination::publication_path;
pub use model::BookValidationFailure;
pub use publication::{
    PublicationApproval, publication_status, record_repair, record_review,
    require_publication_approval,
};
pub use verify::{verify, verify_with_device};
