use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path};

/// Read the machine type from the binary itself before assigning its release name.
fn verify_machine(file: &Path, target: &str) -> Result<()> {
    let mut f = File::open(file)?;
    let mut header = [0_u8; 64];
    f.read_exact(&mut header)?;
    let valid = match target {
        "x86_64-pc-windows-msvc" | "aarch64-pc-windows-msvc" => {
            ensure!(&header[..2] == b"MZ", "Missing Windows executable header");
            let offset = u32::from_le_bytes(header[60..64].try_into()?);
            f.seek(SeekFrom::Start(u64::from(offset)))?;
            let mut pe = [0_u8; 6];
            f.read_exact(&mut pe)?;
            let expected = if target.starts_with("aarch64") {
                0xaa64
            } else {
                0x8664
            };
            pe[..4] == *b"PE\0\0" && u16::from_le_bytes([pe[4], pe[5]]) == expected
        }
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu" => {
            let expected = if target.starts_with("aarch64") {
                183
            } else {
                62
            };
            header[..6] == *b"\x7fELF\x02\x01"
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

pub fn stage(root: &Path, args: &[String]) -> Result<()> {
    let [target, binary, sbom, notices, dest] = args else {
        bail!("release-stage TARGET BINARY SPDX_JSON DEPENDENCY_NOTICES NEW_DIRECTORY");
    };
    let dest = Path::new(dest);
    ensure!(!dest.exists(), "Release staging directory already exists");
    builder_install::verify_plugins(root)?;
    let binary = Path::new(binary);
    verify_machine(binary, target)?;
    let sbom = Path::new(sbom);
    let inventory: Value = serde_json::from_reader(File::open(sbom)?)?;
    ensure!(
        inventory["spdxVersion"]
            .as_str()
            .is_some_and(|s| s.starts_with("SPDX-2."))
            && inventory["packages"]
                .as_array()
                .is_some_and(|p| p.len() > 1),
        "SPDX inventory contains no dependency packages"
    );
    let list = include_str!("../../install/skill-files.txt");
    ensure!(
        fs::read_to_string(root.join("install/skill-files.txt"))?
            .lines()
            .eq(list.lines()),
        "Package inventory changed after xtask was compiled"
    );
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
        put(&root.join(name), &dest.join(name))?;
    }
    let name = if target.contains("windows") {
        "numera-comic-builder.exe"
    } else {
        "numera-comic-builder"
    };
    put(binary, &dest.join("bin").join(name))?;
    put(sbom, &dest.join("notices/dependencies.spdx.json"))?;
    put(
        Path::new(notices),
        &dest.join("notices/rust-dependencies.txt"),
    )?;
    Ok(())
}

/// Collect the legal files shipped with the exact Cargo.lock dependencies.
pub fn licenses(args: &[String]) -> Result<()> {
    let [metadata, output] = args else {
        bail!("release-licenses CARGO_METADATA NEW_NOTICE_FILE");
    };
    let data: Value = serde_json::from_reader(File::open(metadata)?)?;
    let mut packages = data["packages"]
        .as_array()
        .context("Missing Cargo package metadata")?
        .clone();
    packages.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut out = File::create_new(output)?;
    writeln!(
        out,
        "Rust packages in this release's Cargo.lock. The resolved inventory includes optional and target-specific packages.\n"
    )?;
    for p in packages.iter().filter(|p| !p["source"].is_null()) {
        let root = Path::new(
            p["manifest_path"]
                .as_str()
                .context("Missing Cargo manifest path")?,
        )
        .parent()
        .context("Missing crate root")?
        .canonicalize()?;
        writeln!(
            out,
            "\n{} {}\nLicense: {}\nSource: {}",
            p["name"].as_str().context("Missing crate name")?,
            p["version"].as_str().context("Missing crate version")?,
            p["license"].as_str().unwrap_or("See included license file"),
            p["repository"]
                .as_str()
                .or_else(|| p["source"].as_str())
                .unwrap_or_default()
        )?;
        let mut paths = BTreeSet::new();
        if let Some(file) = p["license_file"].as_str() {
            paths.insert(root.join(file).canonicalize()?);
        }
        for dir in std::iter::once(root.clone()).chain(
            ["licenses", "LICENSES"]
                .iter()
                .map(|n| root.join(n))
                .filter(|v| v.is_dir()),
        ) {
            for e in fs::read_dir(&dir)? {
                let file = e?.path();
                let name = file
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_uppercase();
                if file.is_file()
                    && (dir != root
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
        for path in paths {
            let relative = path
                .strip_prefix(&root)
                .context("License file is outside its crate")?;
            ensure!(path.metadata()?.len() < 4_000_000, "Oversized crate notice");
            writeln!(out, "\n{}\n", relative.display())?;
            out.write_all(&fs::read(path)?)?;
            writeln!(out)?;
        }
    }
    Ok(())
}
