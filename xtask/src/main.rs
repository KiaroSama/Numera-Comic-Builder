mod release;
use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Validate the plugin package or stage release assets")]
struct Maintenance {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate plugin manifests and portable package resources.
    VerifyPlugins,
    /// Validate plugin resources and release files.
    VerifyRelease,
    /// Stage a native executable, inventory and notices into a new directory.
    ReleaseStage {
        /// Native target triple of the executable.
        target: String,
        /// Compiled native executable.
        binary: PathBuf,
        /// Locked SPDX JSON dependency inventory.
        spdx_json: PathBuf,
        /// Dependency notices from release-licenses.
        dependency_notices: PathBuf,
        /// New portable package directory.
        new_directory: PathBuf,
    },
    /// Collect original license notices for the locked Cargo dependencies.
    ReleaseLicenses {
        /// Output of cargo metadata --locked --all-features.
        cargo_metadata: PathBuf,
        /// New dependency notice file.
        new_notice_file: PathBuf,
    },
}

fn main() -> Result<()> {
    let Maintenance { cmd } = Maintenance::parse();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    match cmd {
        Command::ReleaseStage {
            target,
            binary,
            spdx_json,
            dependency_notices,
            new_directory,
        } => {
            release::stage(
                root,
                &target,
                &binary,
                &spdx_json,
                &dependency_notices,
                &new_directory,
            )?;
        }
        Command::ReleaseLicenses {
            cargo_metadata,
            new_notice_file,
        } => release::licenses(&cargo_metadata, &new_notice_file)?,
        Command::VerifyPlugins | Command::VerifyRelease => {
            println!("{}", builder_install::verify_plugins(root)?);
            if matches!(cmd, Command::VerifyRelease) {
                for name in ["LICENSE", "README.md", "Cargo.lock", "docs/verification.md"] {
                    if !root.join(name).is_file() {
                        bail!("Required release resource is missing: {name}");
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, error::ErrorKind};

    #[test]
    fn xtask_help_contract() {
        let valid: &[&[&str]] = &[
            &[
                "xtask",
                "release-stage",
                "x86_64-pc-windows-msvc",
                "bin.exe",
                "inventory.json",
                "notices.txt",
                "package",
            ],
            &["xtask", "release-licenses", "metadata.json", "notices.txt"],
            &["xtask", "verify-plugins"],
            &["xtask", "verify-release"],
        ];
        for args in valid {
            assert!(Maintenance::try_parse_from(*args).is_ok());
            let mut incomplete = args.to_vec();
            incomplete.pop();
            assert!(Maintenance::try_parse_from(incomplete).is_err());
            let mut extra = args.to_vec();
            extra.push("unused");
            assert!(Maintenance::try_parse_from(extra).is_err());
        }
        for child in Maintenance::command().get_subcommands() {
            assert!(child.get_about().is_some());
        }
        let help = Maintenance::try_parse_from(["xtask", "release-stage", "--help"]);
        assert_eq!(help.err().unwrap().kind(), ErrorKind::DisplayHelp);
    }
}
