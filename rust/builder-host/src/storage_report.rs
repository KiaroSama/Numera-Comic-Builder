//! Account for managed book files without deleting or rewriting assets.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata},
    io::{ErrorKind, Read},
    path::{Component, Path},
};

const ROOTS: &[&str] = &[
    "project.json",
    "book.json",
    "composition.json",
    "sources",
    "assets",
    "jobs",
    "references",
    "planning",
    "reviews",
    "book",
    "pages",
    "exports",
    "output",
    "logs",
];

#[derive(Serialize)]
struct Entry {
    path: String,
    category: &'static str,
    size: u64,
    sha256: String,
    physical_identity: Option<[u64; 2]>,
    retained_by: BTreeSet<String>,
    ownership: &'static str,
}

fn linked(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn identity(metadata: &Metadata) -> Option<[u64; 2]> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some([metadata.dev(), metadata.ino()])
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

// Windows metadata has no stable volume and index accessors. Query the open
// file so the identifier always describes the bytes we just hashed.
fn opened_identity(file: &File, metadata: &Metadata) -> Option<[u64; 2]> {
    #[cfg(windows)]
    {
        let _ = metadata;
        let info = winapi_util::file::information(file).ok()?;
        let key = [info.volume_serial_number(), info.file_index()];
        (!key.contains(&0)).then_some(key)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        identity(metadata)
    }
}

fn open_regular(path: &Path) -> Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        Ok(fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?)
    }
    #[cfg(not(windows))]
    {
        Ok(File::open(path)?)
    }
}

fn relative(root: &Path, path: &Path) -> Result<String> {
    path.strip_prefix(root)?
        .components()
        .map(|component| match component {
            Component::Normal(value) => value
                .to_str()
                .map(ToOwned::to_owned)
                .context("Book contains a non-UTF-8 file name"),
            _ => anyhow::bail!("Inventory path is not relative to the book"),
        })
        .collect::<Result<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

fn category(path: &str) -> &'static str {
    let path = path.strip_prefix("book/").unwrap_or(path);
    if path.starts_with("sources/originals/")
        || path.starts_with("assets/host-originals/")
        || path.starts_with("assets/sha256/")
    {
        "original"
    } else if path.starts_with("assets/cast/") || path.starts_with("assets/fonts/") {
        "rendition"
    } else if path.starts_with("assets/assembled/") {
        "assembled"
    } else if path.starts_with("pages/") {
        "revision"
    } else if path.starts_with("exports/") || path.starts_with("output/") {
        "export"
    } else if path.starts_with("jobs/host/response-evidence/")
        || path.starts_with("jobs/host/quarantine/")
    {
        "evidence"
    } else if path.starts_with("assets/") {
        "unknown_asset"
    } else {
        "metadata"
    }
}

fn inspect_file(root: &Path, path: &Path, before: &Metadata) -> Result<Entry> {
    ensure!(
        path.canonicalize()?.starts_with(root),
        "Inventory path escaped the project"
    );
    let mut file = open_regular(path)?;
    let opened = file.metadata()?;
    ensure!(
        opened.is_file() && !linked(&opened) && identity(&opened) == identity(before),
        "Inventory entry changed while opening"
    );
    let size = opened.len();
    let modified = opened.modified()?;
    let mut hash = Sha256::new();
    let mut read = 0_u64;
    let mut chunk = [0; 64 * 1024];
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        read = read
            .checked_add(count as u64)
            .context("Inventory byte count overflow")?;
        ensure!(read <= size, "Inventory file grew while reading");
        hash.update(&chunk[..count]);
    }
    let after = file.metadata()?;
    let attached = fs::symlink_metadata(path)?;
    ensure!(
        read == size
            && after.len() == size
            && after.modified()? == modified
            && !linked(&attached)
            && attached.len() == size
            && attached.modified()? == modified
            && identity(&attached) == identity(&after)
            && path.canonicalize()?.starts_with(root),
        "Inventory file changed while reading"
    );
    let path = relative(root, path)?;
    let category = category(&path);
    Ok(Entry {
        path,
        category,
        size,
        sha256: hex::encode(hash.finalize()),
        physical_identity: opened_identity(&file, &opened),
        retained_by: BTreeSet::new(),
        ownership: if category == "metadata" {
            "managed_metadata"
        } else {
            "unknown"
        },
    })
}

fn walk(
    root: &Path,
    path: &Path,
    entries: &mut BTreeMap<String, Entry>,
    anomalies: &mut Vec<Value>,
    depth: usize,
) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) if error.kind() == ErrorKind::NotFound && depth == 0 => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let name = relative(root, path)?;
    if linked(&metadata) {
        anomalies.push(json!({"path":name,"reason":"linked_path_excluded"}));
        return Ok(());
    }
    if path
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with('.')
                || name.ends_with(".lock")
                || name.starts_with("credentials")
                || name.starts_with("secrets.")
        })
    {
        anomalies.push(json!({"path":name,"reason":"hidden_or_coordination_path_excluded"}));
        return Ok(());
    }
    ensure!(
        depth <= 64 && entries.len() < 100_000,
        "Book inventory exceeds its directory or entry limit"
    );
    ensure!(
        path.canonicalize()?.starts_with(root),
        "Inventory directory escaped the project"
    );
    if metadata.is_dir() {
        for child in fs::read_dir(path)? {
            walk(root, &child?.path(), entries, anomalies, depth + 1)?;
        }
    } else if metadata.is_file() {
        match inspect_file(root, path, &metadata) {
            Ok(entry) => {
                entries.insert(entry.path.clone(), entry);
            }
            Err(error) => anomalies.push(json!({"path":name,"reason":"unreadable_or_changed_file","excluded_regular_bytes":metadata.len(),"detail":builder_store::sanitize_diagnostic(&format!("{error:#}"))})),
        }
    } else {
        anomalies.push(json!({"path":name,"reason":"non_regular_file_excluded"}));
    }
    Ok(())
}

fn is_relative_path(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['\\', ':'])
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn document_refs(
    value: &Value,
    document: &str,
    parent: &str,
    entries: &mut BTreeMap<String, Entry>,
    assets: &BTreeMap<String, Vec<String>>,
    missing: &mut BTreeSet<(String, String)>,
    path_field: bool,
) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                document_refs(
                    value,
                    document,
                    parent,
                    entries,
                    assets,
                    missing,
                    matches!(
                        key.as_str(),
                        "path"
                            | "original"
                            | "original_path"
                            | "source_path"
                            | "art"
                            | "file"
                            | "relative_path"
                    ),
                );
            }
        }
        Value::Array(items) => {
            for value in items {
                document_refs(
                    value, document, parent, entries, assets, missing, path_field,
                );
            }
        }
        Value::String(value) if is_relative_path(value) => {
            let sibling = if parent.is_empty() {
                value.clone()
            } else {
                format!("{parent}/{value}")
            };
            let mut found = false;
            for path in [sibling.as_str(), value.as_str()] {
                if let Some(entry) = entries.get_mut(path)
                    && path != document
                {
                    entry.retained_by.insert(document.to_owned());
                    found = true;
                }
            }
            if let Some(paths) = assets.get(value) {
                for path in paths {
                    if let Some(entry) = entries.get_mut(path) {
                        entry.retained_by.insert(document.to_owned());
                    }
                }
            } else if !found
                && path_field
                && ["assets/", "sources/", "pages/"]
                    .iter()
                    .any(|prefix| value.starts_with(prefix))
            {
                missing.insert((document.to_owned(), value.clone()));
            }
        }
        _ => {}
    }
}

/// Inventory the standard project/book paths and explain which byte totals can be established.
pub fn storage_report(project: &Path) -> Result<Value> {
    let root = project.canonicalize()?;
    ensure!(root.is_dir(), "Storage report requires a project directory");
    let mut entries = BTreeMap::new();
    let mut anomalies = Vec::new();
    for name in ROOTS {
        walk(&root, &root.join(name), &mut entries, &mut anomalies, 0)?;
    }
    let mut paths_by_digest = BTreeMap::<String, Vec<String>>::new();
    for entry in entries.values() {
        let name = Path::new(&entry.path)
            .file_stem()
            .and_then(|name| name.to_str());
        if name == Some(entry.sha256.as_str()) {
            paths_by_digest
                .entry(entry.sha256.clone())
                .or_default()
                .push(entry.path.clone());
        }
    }
    let mut missing = BTreeSet::new();
    let documents: Vec<_> = entries
        .values()
        .filter(|entry| entry.path.ends_with(".json"))
        .map(|entry| (entry.path.clone(), entry.sha256.clone()))
        .collect();
    for (path, digest) in documents {
        let parsed = (|| -> Result<Value> {
            let source = crate::storage::content(&root, &path)?;
            ensure!(
                !linked(&fs::symlink_metadata(root.join(&path))?),
                "Inventory metadata became linked"
            );
            let bytes = crate::storage::bounded(&source, crate::storage::MAX_LEDGER_BYTES)?;
            ensure!(
                crate::storage::sha(&bytes) == digest,
                "Inventory metadata changed during dependency analysis"
            );
            Ok(serde_json::from_slice(&bytes)?)
        })();
        match parsed {
            Ok(value) => document_refs(
                &value,
                &path,
                path.rsplit_once('/').map_or("", |(parent, _)| parent),
                &mut entries,
                &paths_by_digest,
                &mut missing,
                false,
            ),
            Err(_) => anomalies
                .push(json!({"path":path,"reason":"metadata_unreadable_invalid_or_changed"})),
        }
    }
    for (document, path) in missing {
        anomalies.push(json!({"path":path,"reason":"missing_reference","referenced_by":document}));
    }
    let mut logical = 0_u64;
    let mut known_physical = 0_u64;
    let mut unknown_physical = 0_u64;
    let mut by_category = BTreeMap::<&str, u64>::new();
    let mut by_digest = BTreeMap::<String, (u64, u64)>::new();
    let mut physical = BTreeMap::<[u64; 2], (String, u64)>::new();
    for entry in entries.values_mut() {
        if !entry.retained_by.is_empty() {
            entry.ownership = "retained_dependency";
        }
        logical = logical
            .checked_add(entry.size)
            .context("Inventory size overflow")?;
        *by_category.entry(entry.category).or_default() += entry.size;
        let stats = by_digest
            .entry(entry.sha256.clone())
            .or_insert((entry.size, 0));
        ensure!(
            stats.0 == entry.size,
            "Identical digest reported conflicting sizes"
        );
        stats.1 += 1;
        if let Some(id) = entry.physical_identity {
            if let Some(previous) = physical.insert(id, (entry.sha256.clone(), entry.size)) {
                ensure!(
                    previous == (entry.sha256.clone(), entry.size),
                    "Physical file identity changed during inventory"
                );
            } else {
                known_physical += entry.size;
            }
        } else {
            unknown_physical += entry.size;
        }
    }
    let unique_bytes: u64 = by_digest.values().map(|(size, _)| size).sum();
    let duplicates: Vec<_> = by_digest
        .iter()
        .filter(|(_, (_, count))| *count > 1)
        .map(
            |(hash, (size, count))| json!({"sha256":hash,"path_count":count,"bytes_per_path":size}),
        )
        .collect();
    let mut unmanaged = 0_u64;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_none_or(|name| !ROOTS.contains(&name))
        {
            unmanaged += 1;
        }
    }
    let excluded_regular_bytes: u64 = anomalies
        .iter()
        .filter_map(|anomaly| anomaly["excluded_regular_bytes"].as_u64())
        .sum();
    Ok(
        json!({"schema_version":1,"logical_bytes":logical,"unique_digest_bytes":unique_bytes,
        "repeated_logical_bytes":logical-unique_bytes,"known_physical_file_bytes":known_physical,
        "unknown_physical_logical_bytes":unknown_physical,"by_category":by_category,
        "path_count":entries.len(),"digest_count":by_digest.len(),"duplicate_digests":duplicates,
        "files":entries.into_values().collect::<Vec<_>>(),"anomalies":anomalies,"unmanaged_root_entry_count":unmanaged,"excluded_regular_bytes":excluded_regular_bytes,
        "physical_identity_available":!physical.is_empty(),"read_only":true}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_report_contract() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for path in ["assets/host-originals", "assets/cast", "exports"] {
            fs::create_dir_all(root.join(path))?;
        }
        let bytes = b"synthetic-original";
        let digest = crate::storage::sha(bytes);
        let original = root.join(format!("assets/host-originals/{digest}.png"));
        fs::write(&original, bytes)?;
        let copy = root.join("assets/cast/copy.png");
        fs::write(&copy, bytes)?;
        let link = root.join("exports/hard-link.png");
        fs::hard_link(&original, &link)?;
        let project = root.join("project.json");
        let doc = serde_json::to_vec(
            &json!({"original":format!("assets/host-originals/{digest}.png"),"path":"assets/cast/missing.png"}),
        )?;
        fs::write(&project, &doc)?;
        let bad_doc = root.join("book.json");
        fs::write(&bad_doc, b"invalid metadata")?;
        #[cfg(unix)]
        {
            fs::create_dir(root.join("unmanaged"))?;
            fs::write(root.join("unmanaged/hidden.png"), b"excluded")?;
            std::os::unix::fs::symlink(root.join("unmanaged"), root.join("assets/linked-dir"))?;
        }
        let tracked = [&original, &copy, &link, &project, &bad_doc];
        let before: Vec<_> = tracked
            .iter()
            .map(|path| Ok((fs::read(path)?, fs::metadata(path)?.modified()?)))
            .collect::<Result<_>>()?;
        let report = storage_report(root)?;
        let size = bytes.len() as u64;
        let metadata_size = doc.len() as u64 + b"invalid metadata".len() as u64;
        assert_eq!(report["logical_bytes"], size * 3 + metadata_size);
        assert_eq!(report["repeated_logical_bytes"], size * 2);
        assert_eq!(report["unique_digest_bytes"], size + metadata_size);
        assert_eq!(report["by_category"]["original"], size);
        assert_eq!(report["by_category"]["rendition"], size);
        assert_eq!(report["by_category"]["export"], size);
        #[cfg(any(unix, windows))]
        {
            assert_eq!(report["physical_identity_available"], true);
            assert_eq!(
                report["known_physical_file_bytes"],
                size * 2 + metadata_size
            );
            assert_eq!(report["unknown_physical_logical_bytes"], 0);
        }
        #[cfg(not(any(unix, windows)))]
        {
            assert_eq!(report["physical_identity_available"], false);
            assert_eq!(report["known_physical_file_bytes"], 0);
            assert_eq!(
                report["unknown_physical_logical_bytes"],
                size * 3 + metadata_size
            );
        }
        let rows = report["files"].as_array().context("Missing file entries")?;
        assert!(
            rows.iter().any(|row| row["category"] == "original"
                && row["retained_by"] == json!(["project.json"]))
        );
        assert!(
            rows.iter()
                .any(|row| row["category"] == "rendition" && row["ownership"] == "unknown")
        );
        let anomalies = report["anomalies"]
            .as_array()
            .context("Missing anomaly list")?;
        assert!(
            anomalies
                .iter()
                .any(|row| row["reason"] == "missing_reference")
        );
        assert!(
            anomalies
                .iter()
                .any(|row| row["reason"] == "metadata_unreadable_invalid_or_changed")
        );
        #[cfg(unix)]
        assert!(
            anomalies
                .iter()
                .any(|row| row["reason"] == "linked_path_excluded")
        );
        let after: Vec<_> = tracked
            .iter()
            .map(|path| Ok((fs::read(path)?, fs::metadata(path)?.modified()?)))
            .collect::<Result<_>>()?;
        assert_eq!(before, after);
        Ok(())
    }
}
