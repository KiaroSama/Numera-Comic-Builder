use super::Directory;
use anyhow::Result;
use std::{fs, path::Path};

#[cfg(target_os = "linux")]
fn linked_directory(root: &Path) -> Result<()> {
    std::os::unix::fs::symlink(root.join("sentinel"), root.join("alias"))?;
    Ok(())
}

#[cfg(windows)]
fn linked_directory(root: &Path) -> Result<()> {
    use anyhow::ensure;
    let output = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/j", "alias", "sentinel"])
        .current_dir(root)
        .output()?;
    ensure!(output.status.success(), "Could not create fixture junction");
    Ok(())
}

#[test]
fn output_symlink_junction_escape() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let sentinel = tmp.path().join("sentinel");
    fs::create_dir(&sentinel)?;
    fs::write(sentinel.join("proof.txt"), b"sentinel")?;
    linked_directory(tmp.path())?;
    let out = Directory::output(tmp.path())?;
    assert!(out.open_dir("alias").is_err());
    assert!(Directory::output(&tmp.path().join("alias")).is_err());
    assert_eq!(fs::read(sentinel.join("proof.txt"))?, b"sentinel");
    assert_eq!(fs::read_dir(sentinel)?.count(), 1);
    Ok(())
}

#[test]
fn output_directory_detects_or_prevents_replacement() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let out = Directory::output(tmp.path())?;
    let child = out.make_dir("page")?;
    let renamed = fs::rename(tmp.path().join("page"), tmp.path().join("retired"));
    #[cfg(target_os = "linux")]
    {
        renamed?;
        fs::create_dir(tmp.path().join("page"))?;
        assert!(child.ensure_attached().is_err());
    }
    #[cfg(windows)]
    {
        assert!(renamed.is_err());
        child.ensure_attached()?;
    }
    Ok(())
}
