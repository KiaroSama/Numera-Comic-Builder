//! Verify immutable paired editions and package the exact accepted revision.
mod archive;
mod destination;
mod model;
mod verify;
mod webtoon;

pub use archive::bundle;
pub use destination::publication_path;
pub use verify::verify;
