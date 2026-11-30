use super::schema::{Map, Reference, Role};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
};

pub(super) fn sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(super) struct Files {
    root: PathBuf,
    cache: Map<Option<String>>,
}
impl Files {
    pub fn new(project: &Path) -> Result<Self> {
        Ok(Self {
            root: project.canonicalize()?,
            cache: Map::new(),
        })
    }
    pub fn hash(&mut self, name: &str) -> Result<Option<String>> {
        if let Some(hash) = self.cache.get(name) {
            return Ok(hash.clone());
        }
        let path = Path::new(name);
        ensure!(
            !name.is_empty()
                && !name.contains(['\\', ':', '\0'])
                && path.components().all(|c| matches!(c, Component::Normal(_))),
            "Invalid project-relative storyboard asset path: {name}"
        );
        let resolved = match self.root.join(path).canonicalize() {
            Ok(p) => p,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                self.cache.insert(name.to_owned(), None);
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        ensure!(
            resolved.starts_with(&self.root) && resolved.is_file(),
            "Storyboard asset escapes the project or is not a file: {name}"
        );
        let file = fs::File::open(resolved)?;
        let mut data = Vec::new();
        let limit = 512 * 1024 * 1024;
        file.take(limit + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() as u64 <= limit,
            "Storyboard asset exceeds the input size limit: {name}"
        );
        let hash = Some(builder_store::digest(&data));
        self.cache.insert(name.to_owned(), hash.clone());
        Ok(hash)
    }
    pub fn reference(
        &mut self,
        all: &Map<Reference>,
        id: &str,
        role: Role,
        issues: &mut Vec<String>,
    ) -> Result<Value> {
        let r = all
            .get(id)
            .with_context(|| format!("Unknown storyboard reference {id}"))?;
        ensure!(
            r.role == role && sha(&r.approved_sha256),
            "Invalid role or approval digest for reference {id}"
        );
        let actual = self.hash(&r.path)?;
        if actual.as_ref() != Some(&r.approved_sha256) {
            issues.push(format!("Missing or changed reference {id}"));
        }
        Ok(json!({"definition":r,"actual_sha256":actual}))
    }
}
