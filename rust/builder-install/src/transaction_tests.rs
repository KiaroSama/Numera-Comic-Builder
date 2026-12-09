use super::*;
use sha2::{Digest, Sha256};

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn preparation_record_retires_only_its_own_staging_files() -> Result<()> {
    for with_note in [false, true] {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let other = root.join(".numera-stage-writer");
        fs::create_dir(&other)?;
        fs::write(other.join("notes"), b"Keep")?;
        fs::write(root.join(".tmp-writer"), b"Keep")?;
        let mut locked = lock(root)?;
        locked.write_all(b"Prior lock contents")?;
        let id = work::new_id();
        let j = Journal {
            stage: work::stage_name(&mut locked, &id)?,
            copy_id: Some(id),
            changes: vec![Change {
                path: "README.md".into(),
                old: None,
                new: Some(hash(b"complete")),
            }],
        };
        let stage = root.join(&j.stage);
        work::Record::save(root, &mut locked, j)?;
        fs::write(stage.join("new-0"), b"complete")?;
        fs::write(stage.join(WRITING), b"part of another snapshot")?;
        if with_note {
            fs::write(stage.join("authored.txt"), b"Keep this too")?;
        }
        drop(locked);
        assert!(pending(root)? && !root.join(JOURNAL).exists());
        let mut locked = lock(root)?;
        // An edited immutable snapshot blocks cleanup, including the in-progress copy.
        fs::write(stage.join("new-0"), b"Operator edit")?;
        assert!(recover(root, &mut locked).is_err());
        assert_eq!(fs::read(stage.join(WRITING))?, b"part of another snapshot");
        fs::write(stage.join("new-0"), b"complete")?;
        recover(root, &mut locked)?;
        drop(locked);
        assert!(!pending(root)?);
        if with_note {
            assert_eq!(fs::read_dir(&stage)?.count(), 1);
            assert_eq!(fs::read(stage.join("authored.txt"))?, b"Keep this too");
        } else {
            assert!(!stage.exists());
        }
        assert_eq!(fs::read(root.join(LOCK))?, b"Prior lock contents");
        assert_eq!(fs::read(other.join("notes"))?, b"Keep");
        assert_eq!(fs::read(root.join(".tmp-writer"))?, b"Keep");
    }
    Ok(())
}

#[test]
fn interrupted_forward_and_rollback_copies_preserve_conflicts_and_resume() -> Result<()> {
    for old_copy in [false, true] {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::create_dir(root.join("bin"))?;
        let paths = ["README.md", "bin/numera-comic-builder"];
        let old = b"Previous version of the book tool";
        let new = b"Updated version of the book tool";
        let id = work::new_id();
        let mut locked = lock(root)?;
        let mut j = Journal {
            stage: work::stage_name(&mut locked, &id)?,
            copy_id: None,
            changes: paths
                .iter()
                .map(|name| Change {
                    path: (*name).into(),
                    old: Some(hash(old)),
                    new: Some(hash(new)),
                })
                .collect(),
        };
        j.reserve_copies(root, id.clone())?;
        let stage = root.join(&j.stage);
        let published = serde_json::to_vec(&j)?;
        work::Record::save(root, &mut locked, j)?;
        for (i, p) in paths.iter().enumerate() {
            fs::write(stage.join(format!("old-{i}")), old)?;
            fs::write(stage.join(format!("new-{i}")), new)?;
            fs::write(
                root.join(p),
                if i == 0 || old_copy {
                    &new[..]
                } else {
                    &old[..]
                },
            )?;
        }
        fs::write(root.join(JOURNAL), &published)?;
        let copy = work::copy_at(root, paths[1], &id, 1)?;
        let original = if old_copy { &old[..9] } else { &new[..9] };
        fs::write(&copy, b"Independent scratch edit")?;
        fs::write(root.join("bin/.tmp-writer"), b"Operator notes")?;
        assert!(recover(root, &mut locked).is_err());
        assert_eq!(fs::read(root.join(paths[0]))?, new);
        assert_eq!(fs::read(root.join(JOURNAL))?, published);
        assert_eq!(fs::read(&copy)?, b"Independent scratch edit");
        fs::write(&copy, original)?;
        fs::write(root.join(paths[0]), b"External edit")?;
        assert!(recover(root, &mut locked).is_err());
        assert_eq!(fs::read(&copy)?, original);
        assert_eq!(fs::read(root.join(JOURNAL))?, published);
        fs::write(root.join(paths[0]), new)?;
        recover(root, &mut locked)?;
        drop(locked);
        assert!(!pending(root)? && !stage.exists() && !copy.exists());
        for p in paths {
            assert_eq!(fs::read(root.join(p))?, old);
        }
        assert_eq!(fs::read(root.join("bin/.tmp-writer"))?, b"Operator notes");
    }
    Ok(())
}

#[test]
fn interrupted_reservation_writes_never_alter_or_claim_historical_lock_bytes() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let original = b"writer notes\0Numera installer workspace v1\n\xff";
    fs::write(root.join(LOCK), original)?;
    let mut locked = lock(root)?;
    let id = work::new_id();
    let j = Journal {
        stage: work::stage_name(&mut locked, &id)?,
        copy_id: Some(id.clone()),
        changes: vec![Change {
            path: "README.md".into(),
            old: None,
            new: Some(hash(b"complete")),
        }],
    };
    let dir = root.join(&j.stage);
    let record = work::Record::save(root, &mut locked, j)?;
    let bytes = fs::read(dir.join("reservation"))?;
    record.clear()?;
    let outsider = root.join(format!(".numera-stage-{id}-{}", "0".repeat(64)));
    fs::create_dir(&outsider)?;
    fs::write(outsider.join("reservation.part"), &bytes[..12])?;
    for end in [
        None,
        Some(0),
        Some(1),
        Some(12),
        Some(bytes.len() / 2),
        Some(bytes.len() - 16),
        Some(bytes.len() - 1),
        Some(bytes.len()),
    ] {
        fs::create_dir(&dir)?;
        if let Some(end) = end {
            fs::write(dir.join("reservation.part"), &bytes[..end])?;
        }
        recover(root, &mut locked)?;
        assert!(!dir.exists() && !root.join(JOURNAL).exists());
        assert_eq!(fs::read(outsider.join("reservation.part"))?, bytes[..12]);
    }
    fs::create_dir(&dir)?;
    fs::write(dir.join("reservation.part"), b"Notes saved by the owner")?;
    assert!(recover(root, &mut locked).is_err());
    assert_eq!(
        fs::read(dir.join("reservation.part"))?,
        b"Notes saved by the owner"
    );
    drop(locked);
    assert_eq!(fs::read(root.join(LOCK))?, original);
    Ok(())
}
