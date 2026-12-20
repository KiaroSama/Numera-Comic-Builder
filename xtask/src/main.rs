mod release;
use anyhow::{Result, bail};
use std::path::Path;
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(|arg| {
        arg.into_string()
            .map_err(|_| anyhow::anyhow!("Expected UTF-8 command arguments"))
    });
    let cmd = args.next().transpose()?.unwrap_or_default();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let arguments: Vec<String> = args.collect::<Result<_>>()?;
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
