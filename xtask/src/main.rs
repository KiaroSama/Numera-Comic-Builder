mod release;
use anyhow::{Result, bail};
use clap::Parser;
use std::path::Path;

#[derive(Parser)]
#[command(about = "Validate the plugin package or stage release assets")]
struct Maintenance {
    #[arg(value_parser = ["release-stage", "release-licenses", "verify-plugins", "verify-release"])]
    cmd: Option<String>,
    #[arg(trailing_var_arg = true)]
    arguments: Vec<String>,
}

fn main() -> Result<()> {
    let Maintenance { cmd, arguments } = Maintenance::parse();
    let cmd = cmd.unwrap_or_default();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    match cmd.as_str() {
        "release-stage" => release::stage(root, &arguments)?,
        "release-licenses" => release::licenses(&arguments)?,
        "verify-plugins" | "verify-release" => {
            println!("{}", builder_install::verify_plugins(root)?);
            if cmd == "verify-release" {
                for name in ["LICENSE", "README.md", "Cargo.lock", "docs/verification.md"] {
                    if !root.join(name).is_file() {
                        bail!("Required release resource is missing: {name}");
                    }
                }
            }
        }
        "" => {
            println!("cargo run --package xtask -- verify-plugins | verify-release")
        }
        _ => bail!("Unknown maintenance command"),
    }
    Ok(())
}
