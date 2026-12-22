//! Reconcile the dependency inventory and legal evidence against the release lockfile.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

type Identity = (String, String);
pub(super) type Locked = BTreeMap<Identity, Option<String>>;
const HEADING: &str = "Numera locked Rust package notices v1\n";
const MAX_NOTICE: usize = 4_000_000;

pub(super) fn locked_packages() -> Result<Locked> {
    parse_lock(include_str!("../../Cargo.lock"))
}

fn parse_lock(lock: &str) -> Result<Locked> {
    let mut result = BTreeMap::new();
    // Cargo emits these three package identity fields as quoted strings. Ignore dependency arrays.
    for section in lock.split("[[package]]").skip(1) {
        let field = |key: &str| -> Option<String> {
            section.lines().find_map(|line| {
                let (name, value) = line.split_once(" = ")?;
                (name == key)
                    .then(|| serde_json::from_str(value).ok())
                    .flatten()
            })
        };
        let id = (
            field("name").context("Missing locked crate name")?,
            field("version").context("Missing locked crate version")?,
        );
        ensure!(
            result.insert(id, field("source")).is_none(),
            "Ambiguous name and version in Cargo.lock"
        );
    }
    ensure!(!result.is_empty(), "Empty Cargo.lock inventory");
    Ok(result)
}

fn external(locked: &Locked) -> BTreeSet<Identity> {
    locked
        .iter()
        .filter(|(_, source)| source.is_some())
        .map(|(id, _)| id.clone())
        .collect()
}

fn id(record: &Value, version_field: &str) -> Result<Identity> {
    Ok((
        record["name"]
            .as_str()
            .context("Missing package name")?
            .to_owned(),
        record[version_field]
            .as_str()
            .context("Missing package version")?
            .to_owned(),
    ))
}

pub(super) fn verify_sbom(data: &Value, locked: &Locked) -> Result<()> {
    ensure!(
        data["spdxVersion"]
            .as_str()
            .is_some_and(|v| v.starts_with("SPDX-2.")),
        "Unsupported SPDX inventory version"
    );
    let packages = data["packages"]
        .as_array()
        .context("Missing SPDX packages")?;
    let mut represented = BTreeSet::new();
    for package in packages {
        let mut locators = package["externalRefs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|reference| {
                (reference["referenceType"] == "purl")
                    .then(|| reference["referenceLocator"].as_str())
                    .flatten()
                    .filter(|purl| purl.starts_with("pkg:cargo/"))
            })
            .peekable();
        if locators.peek().is_none() {
            continue;
        }
        let key = id(package, "versionInfo")?;
        let expected_purl = format!("pkg:cargo/{}@{}", key.0, key.1);
        for locator in locators {
            let raw = locator
                .split(['?', '#'])
                .next()
                .context("Invalid Cargo PURL")?;
            let raw = raw.replace("%2B", "+").replace("%2b", "+");
            ensure!(
                raw == expected_purl && locked.contains_key(&key),
                "Unexpected Cargo package in SPDX inventory: {} {}",
                key.0,
                key.1
            );
        }
        represented.insert(key);
    }
    let required = external(locked);
    ensure!(
        required.is_subset(&represented),
        "SPDX inventory is missing locked dependencies: {:?}",
        required.difference(&represented).collect::<Vec<_>>()
    );
    Ok(())
}

fn metadata(data: &Value, locked: &Locked) -> Result<BTreeMap<Identity, Value>> {
    let mut packages = BTreeMap::new();
    for package in data["packages"]
        .as_array()
        .context("Missing Cargo package metadata")?
    {
        let key = id(package, "version")?;
        let source = package["source"].as_str().map(str::to_owned);
        ensure!(
            locked.get(&key) == Some(&source),
            "Cargo metadata differs from Cargo.lock for {} {}",
            key.0,
            key.1
        );
        if source.is_some() {
            ensure!(
                packages.insert(key, package.clone()).is_none(),
                "Duplicate Cargo metadata package"
            );
        }
    }
    let required = external(locked);
    let provided = packages.keys().cloned().collect::<BTreeSet<_>>();
    ensure!(
        provided == required,
        "Cargo metadata is missing locked dependencies: {:?}",
        required.difference(&provided).collect::<Vec<_>>()
    );
    Ok(packages)
}

fn original_paths(package: &Value, crate_root: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    if let Some(file) = package["license_file"].as_str() {
        paths.insert(crate_root.join(file).canonicalize()?);
    }
    for dir in std::iter::once(crate_root.to_owned()).chain(
        ["licenses", "LICENSES"]
            .iter()
            .map(|n| crate_root.join(n))
            .filter(|v| v.is_dir()),
    ) {
        for entry in fs::read_dir(&dir)? {
            let file = entry?.path();
            let name = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_uppercase();
            if file.is_file()
                && (dir != crate_root
                    || [
                        "LICENSE",
                        "LICENCE",
                        "COPYING",
                        "NOTICE",
                        "COPYRIGHT",
                        "UNLICENSE",
                    ]
                    .iter()
                    .any(|s| name.starts_with(s)))
            {
                paths.insert(file.canonicalize()?);
            }
        }
    }
    for path in &paths {
        ensure!(
            path.starts_with(crate_root),
            "License file is outside its crate: {}",
            path.display()
        );
    }
    Ok(paths)
}

fn write_package(
    out: &mut impl Write,
    package: &Value,
    key: &Identity,
    upstream: &Path,
) -> Result<()> {
    let root = Path::new(
        package["manifest_path"]
            .as_str()
            .context("Missing Cargo manifest path")?,
    )
    .parent()
    .context("Missing crate root")?
    .canonicalize()?;
    let paths = original_paths(package, &root)?;
    // Fallbacks are checked-in license texts from the exact upstream revision of crates that omit them.
    let fallback = upstream.join(format!("{}-{}.txt", key.0, key.1));
    let files = if paths.is_empty() {
        ensure!(
            fallback.is_file() && !fallback.is_symlink(),
            "No license evidence for {} {}. Obtain license text from the corresponding upstream revision.",
            key.0,
            key.1
        );
        vec![("Upstream license evidence".to_owned(), fallback)]
    } else {
        paths
            .into_iter()
            .map(|path| {
                Ok((
                    path.strip_prefix(&root)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                    path,
                ))
            })
            .collect::<Result<Vec<_>>>()?
    };
    writeln!(
        out,
        "Package: {}",
        json!({"name":key.0,"version":key.1,"source":package["source"],"license":package["license"],"repository":package["repository"],"files":files.len()})
    )?;
    for (name, path) in files {
        let bytes = fs::read(path)?;
        ensure!(
            bytes.len() < MAX_NOTICE && bytes.iter().any(|b| !b.is_ascii_whitespace()),
            "Missing or oversized legal notice for {} {}: {name}",
            key.0,
            key.1
        );
        writeln!(out, "Notice: {}", json!({"name":name,"bytes":bytes.len()}))?;
        out.write_all(&bytes)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn next_record(reader: &mut impl BufRead, prefix: &str) -> Result<Option<Value>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(
        line.strip_prefix(prefix)
            .context("Invalid dependency notice record")?,
    )?))
}

pub(super) fn verify_notices(input: impl Read, locked: &Locked) -> Result<()> {
    let mut reader = BufReader::new(input);
    let mut heading = String::new();
    reader.read_line(&mut heading)?;
    ensure!(heading == HEADING, "Invalid dependency notices heading");
    let mut seen = BTreeSet::new();
    while let Some(package) = next_record(&mut reader, "Package: ")? {
        let key = id(&package, "version")?;
        ensure!(
            package["source"]
                .as_str()
                .is_some_and(|source| locked.get(&key).and_then(|s| s.as_deref()) == Some(source))
                && seen.insert(key.clone()),
            "Unexpected or duplicate notice for {} {}",
            key.0,
            key.1
        );
        let count = package["files"]
            .as_u64()
            .filter(|n| *n > 0)
            .context("Missing license notice files")?;
        for _ in 0..count {
            let file = next_record(&mut reader, "Notice: ")?.context("Missing license notice")?;
            ensure!(
                file["name"].as_str().is_some_and(|n| !n.trim().is_empty()),
                "Missing license notice name"
            );
            let size = file["bytes"]
                .as_u64()
                .filter(|n| *n > 0 && *n < MAX_NOTICE as u64)
                .context("Invalid notice byte count")? as usize;
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes)?;
            ensure!(
                bytes.iter().any(|b| !b.is_ascii_whitespace()),
                "Empty dependency notice"
            );
            let mut newline = [0];
            reader.read_exact(&mut newline)?;
            ensure!(newline == *b"\n", "Truncated dependency notice");
        }
    }
    let required = external(locked);
    ensure!(
        seen == required,
        "Missing dependency notice evidence: {:?}",
        required.difference(&seen).collect::<Vec<_>>()
    );
    Ok(())
}

pub fn licenses(metadata_path: &Path, output: &Path) -> Result<()> {
    let locked = locked_packages()?;
    let packages = metadata(
        &serde_json::from_reader(File::open(metadata_path)?)?,
        &locked,
    )?;
    let upstream = Path::new(env!("CARGO_MANIFEST_DIR")).join("notices");
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut out = tempfile::NamedTempFile::new_in(parent)?;
    out.write_all(HEADING.as_bytes())?;
    for (key, package) in packages {
        write_package(&mut out, &package, &key, &upstream)?;
    }
    out.as_file().sync_all()?;
    verify_notices(out.reopen()?, &locked)?;
    out.persist_noclobber(output)?;
    Ok(())
}

#[cfg(test)]
pub(super) fn fixture_evidence(locked: &Locked) -> (Value, Vec<u8>) {
    let mut notices = HEADING.as_bytes().to_vec();
    let packages: Vec<_> = locked.iter().filter_map(|((name, version), source)| source.as_ref().map(|source| {
        let record = json!({"name":name,"version":version,"source":source,"files":1});
        writeln!(&mut notices, "Package: {record}").unwrap();
        notices.extend_from_slice(b"Notice: {\"name\":\"LICENSE\",\"bytes\":15}\nSynthetic terms\n");
        json!({"name":name,"versionInfo":version,"externalRefs":[{"referenceType":"purl","referenceLocator":format!("pkg:cargo/{name}@{version}")}]})
    })).collect();
    (
        json!({"spdxVersion":"SPDX-2.3","packages":packages}),
        notices,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sbom_checks_each_cargo_reference() -> Result<()> {
        let locked = BTreeMap::from([(
            ("example".to_owned(), "1.0.0".to_owned()),
            Some("registry+https://example.test".to_owned()),
        )]);
        let (mut inventory, _) = fixture_evidence(&locked);
        let refs = &mut inventory["packages"][0]["externalRefs"];
        let initial = refs[0].clone();
        *refs = json!([initial, {"referenceType":"purl","referenceLocator":"pkg:cargo/example@1.0.0?repository_url=example"}]);
        verify_sbom(&inventory, &locked)?;
        inventory["packages"][0]["externalRefs"][1]["referenceLocator"] =
            json!("pkg:cargo/example@2.0.0");
        assert!(verify_sbom(&inventory, &locked).is_err());
        Ok(())
    }

    #[test]
    fn release_evidence_contract() -> Result<()> {
        let locked = parse_lock(
            r#"
[[package]]
name = "optional"
version = "1.2.3"
source = "registry+https://example.test"
[[package]]
name = "target-only"
version = "2.0.0"
source = "registry+https://example.test"
"#,
        )?;
        let (inventory, notices) = fixture_evidence(&locked);
        verify_sbom(&inventory, &locked)?;
        verify_notices(&notices[..], &locked)?;
        for version in ["wrong", "0.1.0"] {
            let mut invalid = inventory.clone();
            invalid["packages"][0]["versionInfo"] = json!(version);
            assert!(verify_sbom(&invalid, &locked).is_err());
        }
        let mut invalid = inventory.clone();
        invalid["packages"].as_array_mut().unwrap().pop();
        assert!(verify_sbom(&invalid, &locked).is_err());
        assert!(verify_notices(&[][..], &locked).is_err());
        assert!(verify_notices(&notices[..notices.len() - 1], &locked).is_err());

        let temp = tempfile::tempdir()?;
        let crate_path = temp.path().join("crate");
        fs::create_dir(&crate_path)?;
        let package = json!({"name":"optional","version":"1.2.3","source":"registry+https://example.test","manifest_path":crate_path.join("Cargo.toml"),"license":"MIT"});
        let mut out = Vec::new();
        assert!(
            write_package(
                &mut out,
                &package,
                &("optional".into(), "1.2.3".into()),
                temp.path()
            )
            .is_err()
        );
        let original = b"Original terms, including punctuation and\r\nline endings.\n";
        fs::write(crate_path.join("LICENSE"), original)?;
        fs::write(temp.path().join("fallback-other.txt"), b"Unrelated terms")?;
        let single = BTreeMap::from([(
            ("optional".into(), "1.2.3".into()),
            Some("registry+https://example.test".into()),
        )]);
        let mut out = HEADING.as_bytes().to_vec();
        write_package(
            &mut out,
            &package,
            &("optional".into(), "1.2.3".into()),
            temp.path(),
        )?;
        verify_notices(&out[..], &single)?;
        assert!(out.windows(original.len()).any(|bytes| bytes == original));
        Ok(())
    }
}
