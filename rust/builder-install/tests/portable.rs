use anyhow::Result;
use builder_install::{install, uninstall, update, verify_plugins};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn binary_path() -> &'static str {
    if cfg!(windows) {
        "bin/numera-comic-builder.exe"
    } else {
        "bin/numera-comic-builder"
    }
}

fn make_release(repo: &Path, src: &Path) -> Result<()> {
    let allow = fs::read_to_string(repo.join("install/skill-files.txt"))?;
    for p in allow
        .lines()
        .filter(|p| !p.is_empty() && !p.starts_with('#'))
    {
        let target = src.join(p);
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Missing parent"))?,
        )?;
        fs::copy(repo.join(p), target)?;
    }
    let p = binary_path();
    fs::create_dir_all(src.join("bin"))?;
    fs::write(src.join(p), b"test payload revision 1")?;
    Ok(())
}

#[test]
fn failed_maintenance_leaves_unmanaged_destinations_untouched() -> Result<()> {
    let temp = tempdir()?;
    let missing = temp.path().join("wrong").join("install");
    let existing = temp.path().join("user directory");
    fs::create_dir(&existing)?;
    fs::write(existing.join("notes.txt"), b"Keep this")?;
    for dry_run in [false, true] {
        for destination in [&missing, &existing] {
            assert!(uninstall(destination, dry_run).is_err());
        }
        assert!(!temp.path().join("wrong").exists());
        assert_eq!(fs::read_dir(&existing)?.count(), 1);
        assert_eq!(fs::read(existing.join("notes.txt"))?, b"Keep this");
    }
    Ok(())
}

#[test]
fn malformed_maintenance_markers_do_not_create_a_lock() -> Result<()> {
    let temp = tempdir()?;
    for (index, (marker, bytes)) in [
        (".numera-owned.json", b"{}".as_slice()),
        (".numera-transaction.json", b"{}".as_slice()),
        (
            ".numera-transaction.json",
            br#"{"stage":".numera-stage-missing","changes":[]}"#.as_slice(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let destination = temp.path().join(format!("unmanaged-{index}"));
        fs::create_dir(&destination)?;
        fs::write(destination.join(marker), bytes)?;
        fs::write(destination.join("notes.txt"), b"Keep this")?;
        for dry_run in [true, false] {
            assert!(uninstall(&destination, dry_run).is_err());
            assert_eq!(fs::read_dir(&destination)?.count(), 2);
            assert_eq!(fs::read(destination.join(marker))?, bytes);
            assert_eq!(fs::read(destination.join("notes.txt"))?, b"Keep this");
        }
    }
    Ok(())
}

#[test]
fn an_empty_maintenance_journal_does_not_claim_its_stage_directory() -> Result<()> {
    let temp = tempdir()?;
    let destination = temp.path();
    let journal = destination.join(".numera-transaction.json");
    let stage = destination.join(".numera-stage-unused");
    let bytes = br#"{"stage":".numera-stage-unused","changes":[]}"#;
    fs::create_dir(&stage)?;
    fs::write(&journal, bytes)?;

    assert!(uninstall(destination, false).is_err());
    assert!(stage.is_dir());
    assert_eq!(fs::read(&journal)?, bytes);
    assert_eq!(fs::read_dir(destination)?.count(), 2);
    Ok(())
}

#[test]
fn portable_update_preserves_unrelated_and_modified_files() -> Result<()> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let listed = verify_plugins(&repo)?["skills"].clone();
    assert_eq!(
        listed,
        json!([
            "numera-comic-builder",
            "numera-comic-storyboard",
            "numera-comic-cast",
            "numera-comic-cast-renditions",
            "numera-comic-lettering",
            "persian",
            "persian-writing",
            "avoid-ai-writing",
            "ux-writing",
        ])
    );
    let d = tempdir()?;
    let src = d.path().join("release");
    let dst = d.path().join("کتاب های من").join("Comic Builder");
    make_release(&repo, &src)?;
    let p = binary_path();
    for dry_run in [false, true] {
        assert!(update(&src, &dst, dry_run).is_err());
        assert!(!dst.exists());
    }
    install(&src, &dst, true)?;
    assert!(!dst.exists());
    install(&src, &dst, false)?;
    for name in listed.as_array().unwrap() {
        let path = format!("skills/{}/SKILL.md", name.as_str().unwrap());
        assert_eq!(fs::read(dst.join(&path))?, fs::read(src.join(&path))?);
    }
    fs::write(dst.join("private-notes.txt"), b"Keep this")?;
    fs::write(src.join(p), b"test payload revision 2")?;
    fs::remove_file(dst.join(".numera-installer.lock"))?;
    update(&src, &dst, false)?;
    assert!(dst.join(".numera-installer.lock").is_file());
    assert_eq!(fs::read(dst.join(p))?, b"test payload revision 2");
    fs::write(dst.join(p), b"User modification")?;
    assert!(uninstall(&dst, false).is_err());
    assert_eq!(fs::read(dst.join(p))?, b"User modification");
    fs::write(dst.join(p), b"test payload revision 2")?;
    uninstall(&dst, false)?;
    assert_eq!(fs::read(dst.join("private-notes.txt"))?, b"Keep this");
    assert!(!dst.join(p).exists());
    Ok(())
}

#[test]
fn rejected_first_install_preserves_the_entire_destination() -> Result<()> {
    let temp = tempdir()?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = temp.path().join("release");
    make_release(&repo, &src)?;
    for conflict in ["README.md", "bin"] {
        let dst = temp.path().join(conflict);
        fs::create_dir(&dst)?;
        fs::write(dst.join(conflict), b"Author notes")?;
        for dry_run in [true, false] {
            assert!(install(&src, &dst, dry_run).is_err());
            assert_eq!(fs::read_dir(&dst)?.count(), 1);
            assert_eq!(fs::read(dst.join(conflict))?, b"Author notes");
        }
    }
    Ok(())
}

#[test]
fn incomplete_receipts_never_authorize_maintenance() -> Result<()> {
    let temp = tempdir()?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = temp.path().join("release");
    make_release(&repo, &src)?;
    let hash = "0".repeat(64);
    for (index, (version, files)) in [
        ("0.1.0", json!({})),
        ("0.1.0", json!({"README.md":hash})),
        ("0.1.0", json!({"install/skill-files.txt":hash})),
        (
            "0.1.0",
            json!({"install/skill-files.txt":hash,(binary_path()):"incomplete"}),
        ),
        (
            "",
            json!({"install/skill-files.txt":hash,(binary_path()):hash}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let dst = temp.path().join(index.to_string());
        fs::create_dir(&dst)?;
        let bytes = serde_json::to_vec(
            &json!({"package":"numera-comic-builder","version":version,"files":files}),
        )?;
        fs::write(dst.join(".numera-owned.json"), &bytes)?;
        fs::write(dst.join("notes"), b"Keep")?;
        for dry_run in [true, false] {
            assert!(update(&src, &dst, dry_run).is_err());
            assert!(uninstall(&dst, dry_run).is_err());
            assert_eq!(fs::read_dir(&dst)?.count(), 2);
            assert_eq!(fs::read(dst.join(".numera-owned.json"))?, bytes);
            assert_eq!(fs::read(dst.join("notes"))?, b"Keep");
        }
    }
    Ok(())
}

#[test]
fn conflicted_interrupted_updates_preserve_all_files_until_recovery_is_possible() -> Result<()> {
    use sha2::{Digest, Sha256};
    let temp = tempdir()?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = temp.path().join("release");
    make_release(&repo, &src)?;
    for conflict in ["edited-target", "damaged-backup"] {
        let dst = temp.path().join(conflict);
        install(&src, &dst, false)?;
        let stage_name = ".numera-stage-regression";
        let stage = dst.join(stage_name);
        fs::create_dir(&stage)?;
        let journal = dst.join(".numera-transaction.json");
        let files = ["LICENSE", "README.md"];
        let new_bytes = b"New package content";
        let new_sha = hex::encode(Sha256::digest(new_bytes));
        let mut changes = Vec::new();
        for (i, path) in files.iter().enumerate() {
            let old = fs::read(src.join(path))?;
            fs::write(stage.join(format!("old-{i}")), &old)?;
            fs::write(stage.join(format!("new-{i}")), new_bytes)?;
            fs::write(dst.join(path), new_bytes)?;
            changes
                .push(json!({"path":path,"old":hex::encode(Sha256::digest(&old)),"new":new_sha}));
        }
        let bytes = serde_json::to_vec(&json!({"stage":stage_name,"changes":changes}))?;
        fs::write(&journal, &bytes)?;
        fs::write(dst.join("notes"), b"Keep me")?;
        let problem = if conflict == "edited-target" {
            dst.join(files[0])
        } else {
            stage.join("old-0")
        };
        let repair = fs::read(&problem)?;
        fs::write(&problem, b"An independent edit")?;
        for dry_run in [true, false] {
            assert!(update(&src, &dst, dry_run).is_err());
            assert_eq!(fs::read(dst.join(files[1]))?, new_bytes);
            assert_eq!(fs::read(&problem)?, b"An independent edit");
            assert_eq!(fs::read(&journal)?, bytes);
            assert_eq!(fs::read_dir(&stage)?.count(), 4);
        }
        fs::write(&problem, repair)?;
        update(&src, &dst, false)?;
        assert!(!stage.exists() && !journal.exists());
        for path in files {
            assert_eq!(fs::read(dst.join(path))?, fs::read(src.join(path))?);
        }
        assert_eq!(fs::read(dst.join("notes"))?, b"Keep me");
    }
    Ok(())
}

#[test]
fn host_metadata_travels_with_the_portable_installation() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path().join("package");
    let destination = temp.path().join("other");
    make_release(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), &root)?;
    install(&root, &destination, false)?;
    let report = verify_plugins(&destination)?;
    assert_eq!(report["families"], 13);
    assert_eq!(report["manifests"], 17);
    for path in [
        ".copilot-plugin/plugin.json",
        ".cursor-plugin/marketplace.json",
        ".devin-plugin/plugin.json",
        ".kimi-plugin/plugin.json",
        ".agents/plugins/marketplace.json",
        ".muse-plugin/plugin.json",
        ".muse-plugin/marketplace.json",
        ".hermes-plugin/plugin.yaml",
        "com.github.copilot/commands/build.md",
        ".opencode/opencode.json",
        "gemini-extension.json",
        "package.json",
    ] {
        let file = destination.join(path);
        let original = fs::read(&file)?;
        fs::write(&file, b"{}")?;
        assert!(verify_plugins(&destination).is_err(), "{path}");
        fs::write(&file, original)?;
    }
    for guide in [
        ".hermes-plugin/INSTALL.md",
        ".pi/extensions/INSTALL.md",
        ".opencode/INSTALL.md",
        "dev.kiro/INSTRUCTIONS.md",
    ] {
        assert!(destination.join(guide).is_file());
    }
    let muse: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join(".muse-plugin/plugin.json"))?)?;
    for (i, skill) in report["skills"].as_array().unwrap().iter().enumerate() {
        let entry = &muse["capabilities"]["skills"][i];
        assert_eq!(entry["id"], *skill);
        assert!(destination.join(entry["path"].as_str().unwrap()).is_file());
    }
    let pi: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join("package.json"))?)?;
    assert_eq!(pi["private"], true);
    assert!(pi.get("scripts").is_none() && pi.get("dependencies").is_none());
    let list = destination.join("install/skill-files.txt");
    let original = fs::read_to_string(&list)?;
    fs::write(
        &list,
        original.replace("skills/numera-comic-builder/references/image-jobs.md", ""),
    )?;
    assert!(verify_plugins(&destination).is_err());
    fs::write(&list, original)?;
    uninstall(&destination, false)?;
    assert!(!destination.join(".muse-plugin/plugin.json").exists());
    Ok(())
}

#[test]
fn package_inventory_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path().join("source");
    make_release(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), &root)?;
    let report = verify_plugins(&root)?;
    let list = root.join("install/skill-files.txt");
    let original = fs::read_to_string(&list)?;
    assert_eq!(report["manifests"], 17);
    assert_eq!(report["families"], 13);
    assert_eq!(report["skills"].as_array().unwrap().len(), 9);
    assert_eq!(report["listed_files"], 142);
    assert_eq!(
        report["listed_files"],
        original
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .count()
    );
    for path in [
        "config/plugin.json",
        "LICENSE",
        "config/adapters/gemini.json",
        "rust/builder-render/assets/Bangers-OFL.txt",
    ] {
        fs::write(&list, original.replace(path, ""))?;
        assert!(verify_plugins(&root).is_err(), "{path}");
        let dest = temp.path().join("install");
        assert!(install(&root, &dest, false).is_err());
        assert!(!dest.exists());
    }
    fs::write(
        &list,
        include_str!("../src/inventory-2.2.0-before-writing-skills.txt"),
    )?;
    assert!(verify_plugins(&root).is_err());
    assert!(install(&root, &temp.path().join("old-source"), false).is_err());
    fs::write(root.join("commands/private.md"), "Unrecognized extra")?;
    fs::write(&list, format!("{original}\ncommands/private.md\n"))?;
    assert!(verify_plugins(&root).is_err());
    Ok(())
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn receipt_ownership_contract() -> Result<()> {
    let temp = tempdir()?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = temp.path().join("source");
    make_release(&repo, &source)?;
    for (version, inventory) in [
        ("0.1.0", include_str!("../src/inventory-0.1.0.txt")),
        ("2.0.0", include_str!("../src/inventory-2.0.0.txt")),
        ("2.1.0", include_str!("../src/inventory-2.0.0.txt")),
        (
            "2.2.0",
            include_str!("../src/inventory-2.2.0-before-writing-skills.txt"),
        ),
    ] {
        let dest = temp.path().join(version);
        let mut files = serde_json::Map::new();
        for path in inventory
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let to = dest.join(path);
            fs::create_dir_all(to.parent().unwrap())?;
            if path == "install/skill-files.txt" {
                fs::write(&to, inventory)?;
            } else {
                fs::copy(source.join(path), &to)?;
            }
            files.insert(path.into(), json!(sha(&fs::read(to)?)));
        }
        fs::create_dir_all(dest.join("bin"))?;
        fs::write(dest.join(binary_path()), b"Historical binary")?;
        files.insert(binary_path().into(), json!(sha(b"Historical binary")));
        let marker = dest.join(".numera-owned.json");
        let receipt = json!({"package":"numera-comic-builder","version":version,"files":files});
        let other = if cfg!(windows) {
            "bin/numera-comic-builder"
        } else {
            "bin/numera-comic-builder.exe"
        };
        fs::write(dest.join(other), b"Unowned binary")?;
        fs::write(dest.join("commands/private.md"), b"Author's own material")?;
        let installed_list = dest.join("install/skill-files.txt");
        for case in [
            "missing",
            "surplus",
            "binary",
            "inventory",
            "changed-list",
            "rewritten-inventory",
            "unsupported-version",
        ] {
            let mut edited = receipt.clone();
            match case {
                "missing" => {
                    edited["files"].as_object_mut().unwrap().remove("README.md");
                }
                "surplus" => {
                    edited["files"]["commands/private.md"] = json!(sha(b"Author's own material"));
                }
                "binary" => {
                    edited["files"][other] = json!(sha(b"Unowned binary"));
                }
                "inventory" => {
                    edited["files"]["install/skill-files.txt"] = json!("0".repeat(64));
                }
                "changed-list" => {
                    fs::write(
                        &installed_list,
                        format!("{inventory}\n# Independent edit\n"),
                    )?;
                }
                "rewritten-inventory" => {
                    let rewritten = inventory.replace("README.md", "");
                    fs::write(&installed_list, &rewritten)?;
                    edited["files"].as_object_mut().unwrap().remove("README.md");
                    edited["files"]["install/skill-files.txt"] = json!(sha(rewritten.as_bytes()));
                }
                "unsupported-version" => {
                    edited["version"] = json!("9.9.9");
                }
                _ => unreachable!(),
            }
            let bytes = serde_json::to_vec(&edited)?;
            let list_bytes = fs::read(&installed_list)?;
            fs::write(&marker, &bytes)?;
            for dry_run in [false, true] {
                assert!(update(&source, &dest, dry_run).is_err(), "{case}");
                assert!(uninstall(&dest, dry_run).is_err(), "{case}");
                assert_eq!(fs::read(&marker)?, bytes);
                assert_eq!(fs::read(&installed_list)?, list_bytes);
                assert!(!dest.join(".numera-installer.lock").exists());
                assert_eq!(fs::read(dest.join(other))?, b"Unowned binary");
                assert_eq!(
                    fs::read(dest.join("commands/private.md"))?,
                    b"Author's own material"
                );
            }
            fs::write(&installed_list, inventory)?;
        }
        let receipt_bytes = serde_json::to_vec(&receipt)?;
        fs::write(&marker, &receipt_bytes)?;
        let preview = update(&source, &dest, true)?;
        assert_eq!(preview["old_version"], version);
        assert_eq!(preview["new_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(preview["receipt_changed"], true);
        assert_eq!(fs::read(&marker)?, receipt_bytes);
        assert_eq!(fs::read(dest.join(binary_path()))?, b"Historical binary");
        assert!(!dest.join(".numera-installer.lock").exists());
        let actual = update(&source, &dest, false)?;
        assert_eq!(actual["changed_files"], preview["changed_files"]);
        assert_eq!(actual["receipt_changed"], true);
        assert_eq!(
            fs::read(dest.join(binary_path()))?,
            b"test payload revision 1"
        );
        let updated_receipt = fs::read(&marker)?;
        let updated: serde_json::Value = serde_json::from_slice(&updated_receipt)?;
        assert_eq!(updated["version"], env!("CARGO_PKG_VERSION"));
        for dry_run in [true, false] {
            let repeated = update(&source, &dest, dry_run)?;
            assert_eq!(repeated["changed_files"], json!([]));
            assert_eq!(repeated["receipt_changed"], false);
            assert_eq!(fs::read(&marker)?, updated_receipt);
            assert_eq!(fs::read(dest.join(other))?, b"Unowned binary");
            assert_eq!(
                fs::read(dest.join("commands/private.md"))?,
                b"Author's own material"
            );
        }
        assert_eq!(fs::read(dest.join(other))?, b"Unowned binary");
        uninstall(&dest, false)?;
        assert_eq!(
            fs::read(dest.join("commands/private.md"))?,
            b"Author's own material"
        );
    }
    Ok(())
}

#[test]
fn journal_shape_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let stage = root.join(".numera-stage-test");
    fs::create_dir(&stage)?;
    fs::write(stage.join("old-0"), b"Old")?;
    fs::write(root.join("README.md"), b"Old")?;
    let hash = sha(b"Old");
    let other = sha(b"New");
    for (old, new) in [
        (None, None),
        (Some(hash.clone()), Some(hash.clone())),
        (Some("bad".into()), Some(other)),
        (Some(hash), Some("bad".into())),
    ] {
        let journal = serde_json::to_vec(
            &json!({"stage":".numera-stage-test","changes":[{"path":"README.md","old":old,"new":new}]}),
        )?;
        fs::write(root.join(".numera-transaction.json"), &journal)?;
        assert!(uninstall(root, false).is_err());
        assert!(!root.join(".numera-installer.lock").exists());
        assert_eq!(fs::read(root.join(".numera-transaction.json"))?, journal);
        assert_eq!(fs::read(stage.join("old-0"))?, b"Old");
        assert_eq!(fs::read(root.join("README.md"))?, b"Old");
    }
    Ok(())
}

#[test]
fn regular_recovery_files_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let stage = root.join(".numera-stage-test");
    fs::create_dir(&stage)?;
    let journal = serde_json::to_vec(
        &json!({"stage":".numera-stage-test","changes":[{"path":"README.md","old":null,"new":sha(b"New")}]}),
    )?;
    fs::write(root.join(".numera-transaction.json"), &journal)?;
    fs::create_dir(stage.join("new-0"))?;
    for fixture in [stage.join("new-0"), root.join("README.md")] {
        if !fixture.exists() {
            fs::create_dir(&fixture)?;
        }
        let error = uninstall(root, false).unwrap_err();
        assert!(format!("{error:#}").contains("regular installer file"));
        assert_eq!(fs::read(root.join(".numera-transaction.json"))?, journal);
        assert!(!root.join(".numera-installer.lock").exists());
        fs::remove_dir(fixture)?;
    }
    Ok(())
}

#[test]
fn installer_preview_contract() -> Result<()> {
    let temp = tempdir()?;
    let source = temp.path().join("source");
    make_release(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        &source,
    )?;
    let dest_v2 = temp.path().join("destination-2.0.0");
    let old_inventory = include_str!("../src/inventory-2.0.0.txt");
    let mut old_files = serde_json::Map::new();
    for path in old_inventory
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let to = dest_v2.join(path);
        fs::create_dir_all(to.parent().unwrap())?;
        if path == "install/skill-files.txt" {
            fs::write(&to, old_inventory)?;
        } else {
            fs::copy(source.join(path), &to)?;
        }
        old_files.insert(path.into(), json!(sha(&fs::read(to)?)));
    }
    fs::create_dir_all(dest_v2.join("bin"))?;
    let bin = binary_path();
    fs::copy(source.join(bin), dest_v2.join(bin))?;
    old_files.insert(bin.into(), json!(sha(&fs::read(dest_v2.join(bin))?)));
    let marker = dest_v2.join(".numera-owned.json");
    let receipt = json!({"package":"numera-comic-builder","version":"2.0.0","files":old_files});
    let mut bytes = serde_json::to_vec_pretty(&receipt)?;
    bytes.push(b'\n');
    fs::write(&marker, &bytes)?;
    let preview = update(&source, &dest_v2, true)?;
    assert_eq!(preview["receipt_changed"], true);
    assert_eq!(preview["old_version"], "2.0.0");
    assert_eq!(preview["new_version"], env!("CARGO_PKG_VERSION"));
    let changed = preview["changed_files"].as_array().unwrap();
    assert!(changed.contains(&json!("install/skill-files.txt")));
    assert!(changed.contains(&json!("skills/persian/SKILL.md")));
    assert_eq!(fs::read(&marker)?, bytes);
    let actual = update(&source, &dest_v2, false)?;
    assert_eq!(preview["receipt_changed"], actual["receipt_changed"]);
    assert_eq!(preview["changed_files"], actual["changed_files"]);
    assert_eq!(update(&source, &dest_v2, true)?["receipt_changed"], false);
    assert_eq!(update(&source, &dest_v2, false)?["receipt_changed"], false);
    let preview = uninstall(&dest_v2, true)?;
    assert_eq!(preview["receipt_changed"], true);
    assert_eq!(preview["new_version"], serde_json::Value::Null);
    assert!(marker.exists());
    let actual = uninstall(&dest_v2, false)?;
    assert_eq!(preview["changed_files"], actual["changed_files"]);
    assert_eq!(preview["receipt_changed"], actual["receipt_changed"]);
    assert!(!marker.exists());
    Ok(())
}
