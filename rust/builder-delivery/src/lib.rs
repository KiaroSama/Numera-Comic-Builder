//! Verify immutable paired editions and package the exact accepted revision.
mod archive;
mod model;
mod verify;
mod webtoon;

pub use archive::bundle;
pub use verify::verify;
