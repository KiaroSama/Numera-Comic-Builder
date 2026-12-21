use super::*;

const MAX_LOCATORS: usize = 20_000;
const MAX_VISUAL_XML_BYTES: usize = 4 * 1024 * 1024;
const MAX_VISUAL_XML_NODES: u32 = 100_000;

#[derive(Default)]
pub(super) struct Inventory {
    entries: Vec<SourceReference>,
    by_id: HashMap<String, usize>,
    by_member: HashMap<String, usize>,
    locators: usize,
}

impl Inventory {
    pub(super) fn finish(self) -> Vec<SourceReference> {
        self.entries
    }

    pub(super) fn member_image(
        &mut self,
        entries: &Entries,
        out: &Path,
        member: &str,
        media_type: Option<&str>,
        mut locator: Value,
    ) -> Result<()> {
        if self.at_limit() {
            return Ok(());
        }
        locator["member"] = json!(member);
        if let Some(&index) = self.by_member.get(member) {
            self.attach(index, locator);
            return Ok(());
        }
        let Ok(bytes) = entries.get(member) else {
            return self.unresolved("The local illustration member is missing", locator);
        };
        let svg = media_type == Some("image/svg+xml") || extension(Path::new(member)) == "svg";
        let index = self.retain(out, bytes, svg, locator)?;
        self.by_member.insert(member.to_owned(), index);
        Ok(())
    }

    pub(super) fn vector(&mut self, out: &Path, bytes: &[u8], locator: Value) -> Result<()> {
        if !self.at_limit() {
            self.retain(out, bytes, true, locator)?;
        }
        Ok(())
    }

    pub(super) fn unresolved(&mut self, reason: &str, locator: Value) -> Result<()> {
        if !self.at_limit() {
            let id = format!(
                "source-reference-unresolved-{}",
                digest(&serde_json::to_vec(&locator)?)
            );
            if let Some(&index) = self.by_id.get(&id) {
                self.attach(index, locator);
            } else {
                self.push(SourceReference {
                    id,
                    asset: None,
                    media_type: None,
                    width: None,
                    height: None,
                    locators: vec![locator],
                    review_required: Some(reason.into()),
                });
            }
        }
        Ok(())
    }

    fn retain(&mut self, out: &Path, bytes: &[u8], svg: bool, locator: Value) -> Result<usize> {
        let key = asset(out, bytes)?;
        let id = format!("source-reference-{key}");
        if let Some(&index) = self.by_id.get(&id) {
            self.attach(index, locator);
            if svg && self.entries[index].media_type.is_none() {
                self.entries[index].media_type = Some("image/svg+xml".into());
                self.entries[index].review_required =
                    Some("Inspect the original SVG without loading external resources".into());
            }
            return Ok(index);
        }
        let (media_type, width, height, review_required) = if svg {
            (
                Some("image/svg+xml".into()),
                None,
                None,
                Some("Inspect the original SVG without loading external resources".into()),
            )
        } else if let Ok((width, height, _, media_type)) = media::metadata(bytes) {
            (
                Some(media_type),
                Some(width),
                Some(height),
                Some(
                    "Verify the retained image pixels before use; only its header was inspected"
                        .into(),
                ),
            )
        } else {
            (
                None,
                None,
                None,
                Some("Inspect the retained image in its original format".into()),
            )
        };
        Ok(self.push(SourceReference {
            id,
            asset: Some(key),
            media_type,
            width,
            height,
            locators: vec![locator],
            review_required,
        }))
    }

    fn attach(&mut self, index: usize, locator: Value) {
        self.entries[index].locators.push(locator);
        self.locators += 1;
    }

    fn push(&mut self, entry: SourceReference) -> usize {
        let index = self.entries.len();
        self.by_id.insert(entry.id.clone(), index);
        self.entries.push(entry);
        self.locators += 1;
        index
    }

    pub(super) fn at_limit(&mut self) -> bool {
        if self.locators < MAX_LOCATORS {
            return false;
        }
        if self.locators == MAX_LOCATORS {
            self.push(SourceReference {
                id: "source-reference-inventory-limit".into(),
                asset: None,
                media_type: None,
                width: None,
                height: None,
                locators: vec![json!({"scope":"archive_reference_inventory"})],
                review_required: Some("Review the original archive for additional illustrations because the inventory reached its limit".into()),
            });
        }
        true
    }
}

pub(super) fn visual_xml(bytes: &[u8]) -> Result<roxmltree::Document<'_>> {
    ensure!(
        bytes.len() <= MAX_VISUAL_XML_BYTES,
        "Visual source markup exceeds the size limit"
    );
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_VISUAL_XML_NODES,
        ..Default::default()
    };
    Ok(roxmltree::Document::parse_with_options(
        std::str::from_utf8(bytes)?,
        options,
    )?)
}

pub(super) fn member_target(part: &str, link: &str) -> Result<String> {
    ensure!(
        link.len() <= 4096,
        "Visual source relationship exceeds the path limit"
    );
    let path = relative_target(part, link)?;
    ensure!(
        !path.is_empty() && path.len() <= 4096,
        "Visual source member exceeds the path limit"
    );
    Ok(path)
}
