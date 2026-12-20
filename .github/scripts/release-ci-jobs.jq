# Stable releases require every native binary and product suite in the current CI contract.
["Repository hygiene (pure Rust)", "Format, Clippy & Rustdoc", "Package and manifest integrity",
 "Source intake and storyboard", "Cast approval and host exchange", "Lettering, PDF and editable delivery",
 "CLI and MCP integration", "Offline CLI acceptance", "Workspace function coverage", "Publish coverage badge"] as $common |
["windows-x64", "windows-arm64", "linux-x64", "linux-arm64"] as $platforms |
($common + [$platforms[] | "Build portable executable (\(.))", "Rust workspace (\(.))"] | sort) as $required |
[.[].jobs[]] | (map(.name) | sort) == $required and all(.conclusion == "success")
