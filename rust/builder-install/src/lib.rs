//! Install and update product-owned files within an explicitly selected directory.
mod manifests;
mod skills;
mod transaction;
mod work;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub use manifests::verify_plugins;
pub use skills::install_skills;
const RECEIPT: &str = ".numera-owned.json";
const PACKAGE: &str = "numera-comic-builder";

#[derive(Serialize, Deserialize)]
struct Installation {
    package: String,
    version: String,
    files: BTreeMap<String, String>,
}

fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['\\', ':'])
        && s.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
        && Path::new(s)
            .components()
            .all(|p| matches!(p, Component::Normal(_)))
}
fn allowed(s: &str) -> bool {
    safe_name(s)
        && (matches!(
            s,
            "LICENSE"
                | "README.md"
                | "plugin.json"
                | ".copilot-plugin/plugin.json"
                | ".cursor-plugin/marketplace.json"
                | ".devin-plugin/plugin.json"
                | ".hermes-plugin/INSTALL.md"
                | ".hermes-plugin/plugin.yaml"
                | ".kimi-plugin/plugin.json"
                | ".muse-plugin/plugin.json"
                | ".muse-plugin/marketplace.json"
                | ".opencode/INSTALL.md"
                | ".opencode/opencode.json"
                | ".pi/extensions/INSTALL.md"
                | "dev.kiro/INSTRUCTIONS.md"
                | "gemini-extension.json"
                | "package.json"
                | "bin/numera-comic-builder"
                | "bin/numera-comic-builder.exe"
                | "install/skill-files.txt"
                | "config/plugin.json"
                | "docs/release.md"
                | "docs/architecture.md"
                | "docs/brand/Logo.png"
                | "docs/compatibility.md"
                | "docs/implementation-plan.md"
                | "docs/performance.md"
                | "docs/specification.md"
                | "docs/specification-contracts.md"
                | "docs/getting-started.md"
                | "docs/known-limitations.md"
                | "docs/project-format.md"
                | "docs/recovery.md"
                | "docs/requirements.md"
                | "docs/verification.md"
                | "rust/builder-export/assets/NOTICE.txt"
                | "rust/builder-render/assets/NOTICE.txt"
                | "rust/builder-render/assets/OFL.txt"
                | "rust/builder-render/assets/DejaVu-LICENSE.txt"
                | "rust/builder-render/assets/DejaVu-AUTHORS.txt"
                | "rust/builder-render/assets/ComicNeue-OFL.txt"
                | "rust/builder-render/assets/Bangers-OFL.txt"
                | "rust/builder-render/assets/Kalam-OFL.txt"
                | "notices/dependencies.spdx.json"
                | "notices/rust-dependencies.txt"
                | "bin/numera-comic-builder.sig"
                | "bin/numera-comic-builder.exe.sig"
        ) || [
            ".claude-plugin/",
            ".codex-plugin/",
            ".cursor-plugin/",
            ".antigravity-plugin/",
            ".agents/plugins/",
            "skills/numera-comic-builder/",
            "commands/",
            "com.github.copilot/commands/",
            "config/adapters/",
        ]
        .iter()
        .any(|prefix| s.starts_with(prefix))
            || s.strip_prefix("skills/")
                .and_then(|p| p.strip_suffix("/SKILL.md"))
                .is_some_and(|skill| manifests::SKILLS.contains(&skill))
            || matches!(
                s,
                "docs/plugin-compatibility.md" | "docs/upstream-provenance.md"
            ))
}
pub(crate) fn contained_file(root: &Path, s: &str) -> Result<PathBuf> {
    ensure!(allowed(s), "Unrecognized package path {s}");
    let p = target(root, s)?;
    ensure!(p.is_file(), "Missing packaged file {s}");
    Ok(p)
}
fn target(root: &Path, s: &str) -> Result<PathBuf> {
    ensure!(safe_name(s), "Invalid relative path {s}");
    let mut path = root.to_path_buf();
    let mut parts = Path::new(s).components().peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        if let Ok(meta) = fs::symlink_metadata(&path) {
            ensure!(
                !meta.file_type().is_symlink(),
                "Links are unsupported in a portable installation: {s}"
            );
            ensure!(
                parts.peek().is_none() || meta.is_dir(),
                "A parent of this package path is not a directory: {s}"
            );
        }
    }
    Ok(path)
}
pub(crate) fn file_list(root: &Path) -> Result<BTreeSet<String>> {
    let list = fs::read_to_string(contained_file(root, "install/skill-files.txt")?)?;
    let mut files = BTreeSet::new();
    for entry in list
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        ensure!(
            allowed(entry) && files.insert(entry.to_owned()),
            "Duplicate or invalid package path {entry}"
        );
    }
    ensure!(
        !files.is_empty() && files.contains("install/skill-files.txt"),
        "Invalid package allowlist"
    );
    Ok(files)
}
pub(crate) fn digest(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}
fn load_receipt(dst: &Path) -> Result<Option<Installation>> {
    let path = target(dst, RECEIPT)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(path.is_file(), "Invalid installation receipt");
    let state: Installation = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(
        state.package == PACKAGE
            && !state.version.trim().is_empty()
            && state.files.contains_key("install/skill-files.txt")
            && (state.files.contains_key("bin/numera-comic-builder")
                || state.files.contains_key("bin/numera-comic-builder.exe"))
            && state.files.iter().all(|(path, hash)| allowed(path)
                && hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
        "Invalid installation receipt"
    );
    Ok(Some(state))
}
fn plan_changes(
    destination: &Path,
    mode: &str,
    new_files: &BTreeMap<String, String>,
) -> Result<Vec<transaction::Change>> {
    let old = load_receipt(destination)?;
    ensure!(
        mode == "install" || old.is_some(),
        "No managed installation at {}",
        destination.display()
    );
    ensure!(
        (mode == "install") == old.is_none(),
        "Use install for a new location and update or uninstall for an existing installation"
    );
    let old_files = old.map(|o| o.files).unwrap_or_default();
    let mut edits = Vec::new();
    let paths: BTreeSet<&String> = old_files.keys().chain(new_files.keys()).collect();
    for s in paths {
        let target_file = target(destination, s)?;
        let prior = old_files.get(s);
        if let Some(expected) = prior {
            ensure!(
                target_file.is_file() && digest(&target_file)? == *expected,
                "A managed file was modified or removed: {s}"
            );
        } else {
            ensure!(
                !target_file.try_exists()?,
                "Unowned file already exists at {s}"
            );
        }
        if prior != new_files.get(s) {
            edits.push(transaction::Change {
                path: s.clone(),
                old: prior.cloned(),
                new: new_files.get(s).cloned(),
            });
        }
    }
    Ok(edits)
}

fn apply(source: Option<&Path>, destination: &Path, dry_run: bool, mode: &str) -> Result<Value> {
    let mut payload = BTreeMap::new();
    if let Some(root) = source {
        verify_plugins(root)?;
        let mut files = file_list(root)?;
        let binary = if cfg!(windows) {
            "bin/numera-comic-builder.exe"
        } else {
            "bin/numera-comic-builder"
        };
        files.insert(binary.to_owned());
        for extra in [
            "notices/dependencies.spdx.json".to_owned(),
            "notices/rust-dependencies.txt".to_owned(),
            format!("{binary}.sig"),
        ] {
            if target(root, &extra)?.try_exists()? {
                files.insert(extra);
            }
        }
        for file in files {
            payload.insert(file.clone(), contained_file(root, &file)?);
        }
    }
    ensure!(
        destination.file_name().is_some() && !destination.is_symlink(),
        "Choose a dedicated installation directory"
    );
    let exists = destination.try_exists()?;
    ensure!(
        !exists || destination.is_dir(),
        "Invalid installation directory"
    );
    let mut new_files = BTreeMap::new();
    for (s, p) in &payload {
        new_files.insert(s.clone(), digest(p)?);
    }
    let lock = target(destination, transaction::LOCK)?;
    let locked_path_exists = lock.try_exists()?;
    ensure!(
        !locked_path_exists || lock.is_file(),
        "Invalid installation lock"
    );
    if !dry_run {
        if !locked_path_exists && (exists || mode != "install") {
            // Validate an unclaimed location before creating its persistent lock. If
            // another installer claimed it meanwhile, wait and rebuild the plan below.
            let preflight = transaction::check(destination).and_then(|pending| {
                if pending {
                    Ok(())
                } else {
                    plan_changes(destination, mode, &new_files).map(drop)
                }
            });
            if let Err(error) = preflight
                && !lock.try_exists()?
            {
                return Err(error);
            }
        }
        if mode == "install" {
            fs::create_dir_all(destination)?;
        }
    }
    let mut lock = if !dry_run {
        Some(transaction::lock(destination)?)
    } else {
        None
    };
    if dry_run {
        ensure!(
            !transaction::pending(destination)?,
            "Recovery required before dry run"
        );
    } else {
        transaction::recover(
            destination,
            lock.as_mut().context("Missing installation lock")?,
        )?;
    }
    let mut edits = plan_changes(destination, mode, &new_files)?;
    let result = json!({"operation":mode,"dry_run":dry_run,"changed_files":edits.iter().map(|e|e.path.to_owned()).collect::<Vec<_>>(),"version":env!("CARGO_PKG_VERSION")});
    if dry_run {
        return Ok(result);
    }
    let receipt = if source.is_some() {
        let state = Installation {
            package: PACKAGE.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            files: new_files,
        };
        let mut bytes = serde_json::to_vec_pretty(&state)?;
        bytes.push(b'\n');
        Some(bytes)
    } else {
        None
    };
    let marker = target(destination, RECEIPT)?;
    let old_marker = if marker.is_file() {
        Some(digest(&marker)?)
    } else {
        None
    };
    let new_marker = receipt
        .as_ref()
        .map(|bytes| hex::encode(Sha256::digest(bytes)));
    if old_marker != new_marker {
        edits.push(transaction::Change {
            path: RECEIPT.into(),
            old: old_marker,
            new: new_marker,
        });
    }
    if !edits.is_empty() {
        transaction::commit(
            destination,
            lock.as_mut().context("Missing installation lock")?,
            &payload,
            receipt.as_deref(),
            edits,
        )
        .context("Package transaction failed")?;
    }
    Ok(result)
}
pub fn install(source: &Path, destination: &Path, dry_run: bool) -> Result<Value> {
    apply(Some(source), destination, dry_run, "install")
}
pub fn update(source: &Path, destination: &Path, dry_run: bool) -> Result<Value> {
    apply(Some(source), destination, dry_run, "update")
}
pub fn uninstall(destination: &Path, dry_run: bool) -> Result<Value> {
    apply(None, destination, dry_run, "uninstall")
}
