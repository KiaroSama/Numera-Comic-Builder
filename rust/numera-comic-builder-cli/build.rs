fn main() {
    println!("cargo:rerun-if-changed=../../docs/brand/Logo.ico");
    println!("cargo:rerun-if-changed=publisher.rc");
    #[cfg(windows)]
    embed_resource::compile("publisher.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Compile the official Windows icon and version information");
}
