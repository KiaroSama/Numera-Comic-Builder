//! Independently reviewed alternatives for the exact selected EPUB image.
use anyhow::{Context, Result, ensure};
use builder_render::{ComposedPage, raster::verified_reader};
use serde::Deserialize;
use std::collections::BTreeMap;

pub(crate) const PATH: &str = "plans/epub-descriptions.json";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "lowercase")]
enum Edition {
    Clean,
    Lettered,
}

#[derive(Deserialize, Eq, PartialEq)]
struct Description {
    page_id: String,
    edition: Edition,
    revision: String,
    image_sha256: String,
    language: String,
    reading_direction: String,
    text: String,
}

#[derive(Deserialize)]
struct Review {
    reviewer: String,
    decision: String,
    description: Description,
}

#[derive(Deserialize)]
struct Record {
    author: String,
    description: Description,
    review: Option<Review>,
}
impl Record {
    fn reviewed(&self) -> bool {
        !self.author.trim().is_empty()
            && !self.description.text.trim().is_empty()
            && self.review.as_ref().is_some_and(|review| {
                review.decision == "approved"
                    && !review.reviewer.trim().is_empty()
                    && !review
                        .reviewer
                        .trim()
                        .eq_ignore_ascii_case(self.author.trim())
                    && review.description == self.description
            })
    }
}

#[derive(Deserialize)]
struct Document {
    schema_version: u32,
    descriptions: Vec<Record>,
}

/// The sidecar is read from the currently approved dependency set; it is never
/// a native editable-package supplement.
#[derive(Default)]
pub struct EpubDescriptions {
    records: BTreeMap<(String, Edition), Record>,
}
impl EpubDescriptions {
    fn read(input: impl std::io::Read) -> Result<Self> {
        let document: Document =
            serde_json::from_reader(input).context("Read EPUB descriptions")?;
        ensure!(
            document.schema_version == 1,
            "Unsupported EPUB descriptions schema version"
        );
        let mut records = BTreeMap::new();
        for record in document.descriptions {
            let key = (
                record.description.page_id.clone(),
                record.description.edition,
            );
            ensure!(
                records.insert(key, record).is_none(),
                "Duplicate EPUB description for a page and edition"
            );
        }
        Ok(Self { records })
    }

    /// An absent, stale or unapproved record leaves the title fallback intact.
    pub fn matching(
        &self,
        page: &ComposedPage,
        edition: &str,
        language: &str,
        direction: &str,
    ) -> Option<&str> {
        let (edition, image) = match edition {
            "clean" => (Edition::Clean, &page.clean_sha256),
            "lettered" => (Edition::Lettered, &page.lettered_sha256),
            _ => return None,
        };
        let record = self.records.get(&(page.id.clone(), edition))?;
        let description = &record.description;
        (record.reviewed()
            && description.revision == page.revision
            && description.image_sha256 == *image
            && description.language == language
            && description.reading_direction == direction)
            .then_some(description.text.as_str())
    }
}

impl crate::PublicationApproval {
    /// Read the optional reviewed descriptions under this approval's digest.
    pub fn epub_descriptions(&self) -> Result<EpubDescriptions> {
        let Some(expected) = self.supplement_digest(PATH) else {
            return Ok(EpubDescriptions::default());
        };
        EpubDescriptions::read(verified_reader(&self.snapshot().path(PATH)?, expected)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn read(records: Value) -> Result<EpubDescriptions> {
        EpubDescriptions::read(
            serde_json::to_vec(&json!({"schema_version":1, "descriptions":records}))?.as_slice(),
        )
    }

    #[test]
    fn independent_epub_review_contract() -> Result<()> {
        let page: ComposedPage = serde_json::from_value(json!({
            "id":"p1","title":"Page","revision":"r1","width":1,"height":1,
            "source_pages":[],"clean":"clean.png","lettered":"lettered.png","text_map":"map.json",
            "clean_sha256":"clean-digest","lettered_sha256":"lettered-digest"
        }))?;
        let payload = json!({"page_id":"p1","edition":"lettered","revision":"r1",
            "image_sha256":"lettered-digest","language":"en","reading_direction":"ltr","text":"Reviewed description."});
        let mut record = json!({"author":"writer","description":payload,
            "review":{"reviewer":"editor","decision":"approved","description":payload}});
        let reviewed = read(json!([record]))?;
        assert_eq!(
            reviewed.matching(&page, "lettered", "en", "ltr"),
            Some("Reviewed description.")
        );
        assert_eq!(reviewed.matching(&page, "clean", "en", "ltr"), None);
        assert_eq!(reviewed.matching(&page, "lettered", "en", "rtl"), None);
        assert_eq!(reviewed.matching(&page, "lettered", "fa", "ltr"), None);
        assert!(read(json!([record, record])).is_err());

        record["review"]["reviewer"] = json!(" Writer ");
        assert_eq!(
            read(json!([record]))?.matching(&page, "lettered", "en", "ltr"),
            None
        );
        record["review"] = Value::Null;
        assert_eq!(
            read(json!([record]))?.matching(&page, "lettered", "en", "ltr"),
            None
        );
        Ok(())
    }
}
