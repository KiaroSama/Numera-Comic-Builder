//! Protect the book snapshot and a project's source and evidence while publishing exports.
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
};

fn resolved_parent(path: &Path) -> Result<PathBuf> {
    let mut current = path;
    let mut missing = Vec::<OsString>::new();
    let mut destination = loop {
        match fs::canonicalize(current) {
            Ok(existing) => break existing,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let name = current
                    .file_name()
                    .context("Invalid output parent directory")?;
                missing.push(name.to_owned());
                current = current
                    .parent()
                    .context("Missing output parent directory")?;
            }
            Err(err) => return Err(err.into()),
        }
    };
    for name in missing.iter().rev() {
        destination.push(name);
    }
    Ok(destination)
}

fn reserved(path: &Path, root: &Path, names: &[&str]) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    relative.components().next().is_some_and(|part| {
        names.iter().any(|name| {
            let actual = part.as_os_str();
            let expected = OsStr::new(name);
            if cfg!(windows) {
                actual.eq_ignore_ascii_case(expected)
            } else {
                actual == expected
            }
        })
    })
}

/// Resolve a publication filename before creating directories or staged output.
pub fn publication_path(book_dir: &Path, output: &Path) -> Result<PathBuf> {
    let book = fs::canonicalize(book_dir)?;
    let absolute = std::path::absolute(output)?;
    let parent = resolved_parent(absolute.parent().context("Missing export parent")?)?;
    let full = parent.join(absolute.file_name().context("Missing export filename")?);
    ensure!(full != book, "Cannot replace the book directory");
    let book_names = [
        "book.json",
        ".compose.lock",
        "pages",
        "assets",
        "bibles",
        "plans",
    ];
    let project_names = [
        "project.json",
        "sources",
        "assets",
        "jobs",
        "references",
        "reviews",
        "planning",
        "bibles",
        "plans",
    ];
    for ancestor in parent.ancestors() {
        if (ancestor == book || ancestor.join("book.json").is_file())
            && reserved(&full, ancestor, &book_names)
        {
            bail!("Cannot publish an export over a book asset");
        }
        if ancestor.join("project.json").is_file() && reserved(&full, ancestor, &project_names) {
            bail!("Cannot publish an export over project source or evidence");
        }
    }
    // Keep caller-held directory handles (such as the MCP output root) in the write path.
    Ok(absolute)
}
