use anyhow::Result;
use builder_install::{install, uninstall, update, verify_plugins};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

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
            "numera-comic-lettering"
        ])
    );
    let d = tempdir()?;
    let src = d.path().join("release");
    let dst = d.path().join("کتاب های من").join("Comic Builder");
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
    let p = if cfg!(windows) {
        "bin/numera-comic-builder.exe"
    } else {
        "bin/numera-comic-builder"
    };
    fs::create_dir_all(src.join("bin"))?;
    fs::write(src.join(p), b"test payload revision 1")?;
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
