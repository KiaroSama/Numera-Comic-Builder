use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path};

#[path = "release_evidence.rs"]
mod evidence;
pub use evidence::licenses;

/// Read the machine type from the binary itself before assigning its release name.
fn verify_machine(file: &Path, target: &str) -> Result<()> {
    let mut f = File::open(file)?;
    let mut header = [0_u8; 64];
    f.read_exact(&mut header)?;
    let valid = match target {
        "x86_64-pc-windows-msvc" | "aarch64-pc-windows-msvc" => {
            ensure!(&header[..2] == b"MZ", "Missing Windows executable header");
            let offset = u32::from_le_bytes(header[60..64].try_into()?);
            ensure!(offset >= 64, "Invalid Windows executable header offset");
            f.seek(SeekFrom::Start(u64::from(offset)))?;
            let mut pe = [0_u8; 26];
            f.read_exact(&mut pe)?;
            let expected = if target.starts_with("aarch64") {
                0xaa64
            } else {
                0x8664
            };
            pe[..4] == *b"PE\0\0"
                && u16::from_le_bytes([pe[4], pe[5]]) == expected
                && u16::from_le_bytes([pe[20], pe[21]]) >= 2
                && u16::from_le_bytes([pe[24], pe[25]]) == 0x020b
        }
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu" => {
            let expected = if target.starts_with("aarch64") {
                183
            } else {
                62
            };
            header[..6] == *b"\x7fELF\x02\x01"
                && header[6] == 1
                && u32::from_le_bytes(header[20..24].try_into()?) == 1
                && u16::from_le_bytes(header[52..54].try_into()?) == 64
                && u16::from_le_bytes([header[18], header[19]]) == expected
        }
        _ => bail!("Unsupported release target {target}"),
    };
    ensure!(
        valid,
        "Executable architecture differs from target {target}"
    );
    Ok(())
}

fn put(source: &Path, destination: &Path) -> Result<()> {
    ensure!(
        source.is_file() && !source.is_symlink(),
        "Invalid release input {}",
        source.display()
    );
    fs::create_dir_all(destination.parent().context("Missing package root")?)?;
    fs::copy(source, destination)?;
    Ok(())
}

pub fn stage(
    root: &Path,
    target: &str,
    binary: &Path,
    sbom: &Path,
    notices: &Path,
    dest: &Path,
) -> Result<()> {
    stage_with(root, target, binary, sbom, notices, dest, |_| Ok(()))
}

fn stage_with(
    root: &Path,
    target: &str,
    binary: &Path,
    sbom: &Path,
    notices: &Path,
    dest: &Path,
    before_publish: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Release staging directory already exists"
    );
    builder_install::verify_plugins(root)?;
    verify_machine(binary, target)?;
    let locked = evidence::locked_packages()?;
    evidence::verify_sbom(&serde_json::from_reader(File::open(sbom)?)?, &locked)?;
    evidence::verify_notices(File::open(notices)?, &locked)?;
    let list = include_str!("../../install/skill-files.txt");
    ensure!(
        fs::read_to_string(root.join("install/skill-files.txt"))?
            .lines()
            .eq(list.lines()),
        "Package inventory changed after xtask was compiled"
    );
    let parent = dest
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let staging = tempfile::Builder::new()
        .prefix(".numera-release-")
        .tempdir_in(parent)?;
    let layout = staging.path();
    for name in list
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        ensure!(
            Path::new(name)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "Invalid package path"
        );
        put(&root.join(name), &layout.join(name))?;
    }
    let name = if target.contains("windows") {
        "numera-comic-builder.exe"
    } else {
        "numera-comic-builder"
    };
    put(binary, &layout.join("bin").join(name))?;
    put(sbom, &layout.join("notices/dependencies.spdx.json"))?;
    put(notices, &layout.join("notices/rust-dependencies.txt"))?;
    before_publish(layout)?;
    builder_install::verify_plugins(layout)?;
    verify_machine(&layout.join("bin").join(name), target)?;
    evidence::verify_sbom(
        &serde_json::from_reader::<_, Value>(File::open(
            layout.join("notices/dependencies.spdx.json"),
        )?)?,
        &locked,
    )?;
    evidence::verify_notices(
        File::open(layout.join("notices/rust-dependencies.txt"))?,
        &locked,
    )?;
    builder_install::move_without_replacing(layout, dest)?;
    // The temporary directory's former name no longer belongs to this invocation.
    let _ = staging.keep();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(target: &str) -> Vec<u8> {
        let arm = target.starts_with("aarch64");
        if target.contains("windows") {
            let mut bytes = vec![0; 90];
            bytes[..2].copy_from_slice(b"MZ");
            bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
            bytes[64..68].copy_from_slice(b"PE\0\0");
            bytes[68..70].copy_from_slice(&(if arm { 0xaa64u16 } else { 0x8664u16 }).to_le_bytes());
            bytes[84..86].copy_from_slice(&2u16.to_le_bytes());
            bytes[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
            bytes
        } else {
            let mut bytes = vec![0; 64];
            bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            bytes[18..20].copy_from_slice(&(if arm { 183u16 } else { 62u16 }).to_le_bytes());
            bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
            bytes[52..54].copy_from_slice(&64u16.to_le_bytes());
            bytes
        }
    }

    #[test]
    fn release_machine_fixtures_contract() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("binary");
        let targets = [
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc",
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
        ];
        for target in targets {
            let bytes = header(target);
            fs::write(&file, &bytes)?;
            for candidate in targets {
                assert_eq!(
                    verify_machine(&file, candidate).is_ok(),
                    target == candidate
                );
            }
            assert!(verify_machine(&file, "other").is_err());
            fs::write(&file, &bytes[..30])?;
            assert!(verify_machine(&file, target).is_err());
            let mut bad = bytes;
            let offset = if target.contains("windows") { 60 } else { 4 };
            bad[offset] = 0;
            fs::write(&file, bad)?;
            assert!(verify_machine(&file, target).is_err());
            if target.contains("linux") {
                let mut endian = header(target);
                endian[5] = 2;
                fs::write(&file, endian)?;
                assert!(verify_machine(&file, target).is_err());
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let never = temp.path().join("never");
        assert!(stage(root, targets[0], &file, &never, &never, &never).is_err());
        assert!(!never.exists());
        Ok(())
    }

    #[test]
    fn atomic_staging_contract() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let source = temp.path().join("binary");
        let target = "x86_64-unknown-linux-gnu";
        fs::write(&source, header(target))?;
        let (inventory, notices) = evidence::fixture_evidence(&evidence::locked_packages()?);
        let sbom = temp.path().join("inventory.json");
        let notices_path = temp.path().join("notices.txt");
        fs::write(&sbom, serde_json::to_vec(&inventory)?)?;
        fs::write(&notices_path, &notices)?;
        let dest = temp.path().join("release");
        for missing in ["notices/rust-dependencies.txt", "config/plugin.json"] {
            let result = stage_with(
                root,
                target,
                &source,
                &sbom,
                &notices_path,
                &dest,
                |layout| {
                    fs::remove_file(layout.join(missing))?;
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert!(!dest.exists());
        }
        fs::write(&dest, b"User's file")?;
        assert!(stage(root, target, &source, &sbom, &notices_path, &dest).is_err());
        assert_eq!(fs::read(&dest)?, b"User's file");
        fs::remove_file(&dest)?;
        assert!(
            stage_with(root, target, &source, &sbom, &notices_path, &dest, |_| {
                fs::create_dir(&dest)?;
                fs::write(dest.join("note"), b"Independent writer")?;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(fs::read(dest.join("note"))?, b"Independent writer");
        fs::remove_file(dest.join("note"))?;
        fs::remove_dir(&dest)?;
        stage(root, target, &source, &sbom, &notices_path, &dest)?;
        assert_eq!(
            fs::read(dest.join("notices/rust-dependencies.txt"))?,
            notices
        );
        assert_eq!(
            fs::read(dest.join("bin/numera-comic-builder"))?,
            fs::read(&source)?
        );
        assert!(
            !fs::read_dir(temp.path())?.any(|entry| entry.is_ok_and(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with(".numera-release-")))
        );
        Ok(())
    }
}
