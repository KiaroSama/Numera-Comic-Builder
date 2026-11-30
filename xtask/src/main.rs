mod release;
use anyhow::{Result, bail};
use std::path::Path;
fn main() -> Result<()> {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let arguments: Vec<String> = std::env::args().skip(2).collect();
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
        "" | "--help" | "-h" => {
            println!("cargo run --package xtask -- verify-plugins | verify-release")
        }
        _ => bail!("Unknown maintenance command"),
    }
    Ok(())
}
