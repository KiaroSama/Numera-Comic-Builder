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

#[test]
fn abandoning_an_unpublished_plan_leaves_signature_ownership_to_the_next_plan() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut locked = lock(root)?;
    let id = work::new_id();
    let signature = "bin/numera-comic-builder.sig";
    fs::create_dir(root.join("bin"))?;
    let j = Journal {
        stage: work::stage_name(&mut locked, &id)?,
        copy_id: Some(id),
        changes: vec![Change {
            path: signature.into(),
            old: None,
            new: Some(hash(b"Earlier package signature")),
        }],
    };
    let stage = root.join(&j.stage);
    work::Record::save(root, &mut locked, j)?;
    fs::write(stage.join("new-0"), b"Earlier package signature")?;
    fs::write(root.join(signature), b"Operator's separate signature")?;
    recover(root, &mut locked)?;
    assert!(!stage.exists());
    let mut files = BTreeMap::from([("README.md".to_string(), hash(b"Reader guide"))]);
    assert_eq!(
        super::super::plan_changes(root, "install", &files)?.len(),
        1
    );
    files.insert(signature.to_string(), hash(b"New package signature"));
    assert!(super::super::plan_changes(root, "install", &files).is_err());
    assert_eq!(
        fs::read(root.join(signature))?,
        b"Operator's separate signature"
    );
    Ok(())
}

#[test]
fn legacy_rollback_uses_space_only_for_an_actual_replacement() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut locked = lock(root)?;
    let stage = root.join(".numera-stage-legacy");
    fs::create_dir(&stage)?;
    let old = b"Already restored documentation";
    let new = b"Newly installed file";
    fs::write(root.join("README.md"), old)?;
    fs::write(root.join("LICENSE"), new)?;
    fs::write(stage.join("new-1"), new)?;
    let journal = Journal {
        stage: ".numera-stage-legacy".into(),
        copy_id: None,
        changes: vec![
            Change {
                path: "README.md".into(),
                old: Some(hash(old)),
                new: Some(hash(new)),
            },
            Change {
                path: "LICENSE".into(),
                old: None,
                new: Some(hash(new)),
            },
        ],
    };
    let encoded = serde_json::to_vec(&journal)?;
    fs::write(root.join(JOURNAL), &encoded)?;
    let out_of_space = |_: &Path, _: &mut File, _: Journal| -> Result<work::Record> {
        anyhow::bail!("No reservation space available")
    };
    // A real replacement needs its verified backup and a reservation first.
    fs::write(root.join("README.md"), new)?;
    assert!(
        recover_with(root, &mut locked, out_of_space)
            .unwrap_err()
            .to_string()
            .contains("Missing or damaged")
    );
    fs::write(stage.join("old-0"), old)?;
    assert!(
        recover_with(root, &mut locked, out_of_space)
            .unwrap_err()
            .to_string()
            .contains("No reservation space")
    );
    assert_eq!(fs::read(root.join("LICENSE"))?, new);
    assert_eq!(fs::read(root.join(JOURNAL))?, encoded);
    fs::write(root.join("README.md"), old)?;
    recover_with(root, &mut locked, out_of_space)?;
    assert_eq!(fs::read(root.join("README.md"))?, old);
    assert!(!root.join("LICENSE").exists() && !stage.exists() && !root.join(JOURNAL).exists());
    Ok(())
}

#[test]
fn edit_between_preflight_and_claim_survives_retry_and_a_new_original() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut locked = lock(root)?;
    let id = work::new_id();
    let old = b"Earlier reader guide";
    let new = b"Revised reader guide";
    let j = Journal {
        stage: work::stage_name(&mut locked, &id)?,
        copy_id: Some(id.clone()),
        changes: vec![Change {
            path: "README.md".into(),
            old: Some(hash(old)),
            new: Some(hash(new)),
        }],
    };
    let stage = root.join(&j.stage);
    let bytes = serde_json::to_vec(&j)?;
    let record = work::Record::save(root, &mut locked, j)?;
    fs::write(stage.join("old-0"), old)?;
    fs::write(stage.join("new-0"), new)?;
    fs::write(root.join(JOURNAL), &bytes)?;
    fs::write(root.join("README.md"), new)?;
    let original = work::copy_at(root, "README.md", &id, 0)?;
    let before = &new[..4];
    let edit = &new[..9];
    fs::write(&original, before)?;
    let proof = record.journal.preflight(root, true)?;
    // Both byte strings are valid immutable-snapshot prefixes. Only the first was inspected.
    fs::write(&original, edit)?;
    let err = record
        .journal
        .finish_rollback(root, true, &proof)
        .unwrap_err();
    let folder = root.join(format!(".numera-claim-{id}-0"));
    let held = folder.join(hash(before));
    let message = format!("{err:#}");
    assert!(
        message.contains(original.to_str().unwrap()) && message.contains(held.to_str().unwrap())
    );
    assert_eq!(fs::read(&held)?, edit);
    assert!(!original.exists());
    fs::write(&original, b"Writer's new file")?;
    assert!(recover(root, &mut locked).is_err());
    assert_eq!(fs::read(&original)?, b"Writer's new file");
    assert_eq!(fs::read(&held)?, edit);
    assert_eq!(fs::read(root.join("README.md"))?, new);
    assert_eq!(fs::read(root.join(JOURNAL))?, bytes);
    fs::rename(&held, root.join("editor-saved"))?;
    fs::rename(&original, root.join("writer-saved"))?;
    // A previous process can also stop just after it claims a correctly verified copy.
    fs::write(&original, before)?;
    WorkingCopy::at(root, "README.md", &id, 0)?.claim(Some(&hash(before)))?;
    drop(locked);
    let mut locked = lock(root)?;
    recover(root, &mut locked)?;
    assert_eq!(fs::read(root.join("README.md"))?, old);
    assert!(!folder.exists() && !stage.exists() && !root.join(JOURNAL).exists());
    assert_eq!(fs::read(root.join("editor-saved"))?, edit);
    assert_eq!(fs::read(root.join("writer-saved"))?, b"Writer's new file");
    Ok(())
}

#[test]
fn reservation_readers_and_cleanup_reject_nonregular_markers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut locked = lock(root)?;
    let id = work::new_id();
    let dir = root.join(work::stage_name(&mut locked, &id)?);
    fs::create_dir(&dir)?;
    for marker in ["reservation", "reservation.part"] {
        let path = dir.join(marker);
        fs::create_dir(&path)?;
        fs::write(path.join("editor-note"), b"Keep me")?;
        let error = recover(root, &mut locked).unwrap_err();
        assert!(format!("{error:#}").contains("Expected a regular installer file"));
        if marker == "reservation.part" {
            assert!(work::Reservation::clear_draft(&dir, &id).is_err());
        }
        assert_eq!(fs::read(path.join("editor-note"))?, b"Keep me");
        fs::remove_file(path.join("editor-note"))?;
        fs::remove_dir(path)?;
    }
    fs::remove_dir(&dir)?;
    let j = Journal {
        stage: work::stage_name(&mut locked, &id)?,
        copy_id: Some(id),
        changes: vec![Change {
            path: "README.md".into(),
            old: None,
            new: Some(hash(b"Notes")),
        }],
    };
    let record = work::Record::save(root, &mut locked, j)?;
    fs::rename(dir.join("reservation"), dir.join("saved-reservation"))?;
    fs::create_dir(dir.join("reservation"))?;
    assert!(record.clear().is_err());
    assert!(dir.join("reservation").is_dir() && dir.join("saved-reservation").is_file());
    Ok(())
}
