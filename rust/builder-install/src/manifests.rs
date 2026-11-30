use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Deserialize)]
struct Metadata {
    name: String,
    title: String,
    version: String,
    description: String,
    author: String,
    repository: String,
    license: String,
    keywords: Vec<String>,
    prompts: Vec<String>,
}

pub(crate) const COMMANDS: [&str; 8] = [
    "build",
    "resume",
    "inspect",
    "review",
    "repair",
    "edit-text",
    "export",
    "doctor",
];
pub(crate) fn expected(root: &Path) -> Result<BTreeMap<String, Value>> {
    let meta: Metadata = serde_json::from_slice(&fs::read(root.join("config/plugin.json"))?)?;
    ensure!(
        meta.name == "numera-comic-builder" && meta.version == env!("CARGO_PKG_VERSION"),
        "Package identity differs from compiled metadata"
    );
    let base = json!({"name":meta.name,"version":meta.version,"description":meta.description,"author":{"name":meta.author,"url":format!("https://github.com/{}",meta.author)},"homepage":meta.repository,"repository":meta.repository,"license":meta.license,"keywords":meta.keywords});
    let interface = json!({"displayName":meta.title,"shortDescription":"Adapt novels into editable English comics.","longDescription":meta.description,"developerName":meta.author,"category":"Productivity","capabilities":["Read","Write","Bash"],"websiteURL":meta.repository,"defaultPrompt":meta.prompts,"brandColor":"#34302B"});
    let mut agent = base.clone();
    agent["$schema"] = json!("https://agent-plugins.org/schemas/1.0.0/plugin.schema.json");
    agent["extensions"] = json!({"com.openai":{"skills":"./skills/","interface":interface}});
    let market_name = format!("{}-tools", meta.name);
    let market = json!({"name":market_name,"interface":{"displayName":meta.title},"plugins":[{"name":meta.name,"source":{"source":"local","path":"./"},"policy":{"installation":"AVAILABLE","authentication":"ON_USE"},"category":"Productivity"}]});
    let mut claude = base.clone();
    claude["skills"] = json!([
        "./skills/numera-comic-builder/",
        "./skills/numera-comic-builder/references/voice/humanizer/"
    ]);
    claude["commands"] = json!("./commands/");
    let mut entry = base.clone();
    entry["source"] = json!("./");
    let claude_market = json!({"name":market_name,"owner":base["author"],"metadata":{"description":meta.description},"plugins":[entry]});
    let mut cursor = base.clone();
    cursor["displayName"] = json!(meta.title);
    cursor["skills"] = json!("./skills/");
    cursor["commands"] = json!("./commands/");
    let mut codex = cursor.clone();
    codex["interface"] = interface;
    let mut antigravity = base;
    antigravity["$schema"] = json!("https://antigravity.google/schemas/v1/plugin.json");
    antigravity["displayName"] = json!(meta.title);
    antigravity["suggestedPrompts"] = json!(meta.prompts);
    Ok(BTreeMap::from([
        ("plugin.json".into(), agent),
        (".agents/plugins/marketplace.json".into(), market),
        (".claude-plugin/plugin.json".into(), claude),
        (".claude-plugin/marketplace.json".into(), claude_market),
        (".codex-plugin/plugin.json".into(), codex),
        (".cursor-plugin/plugin.json".into(), cursor),
        (".antigravity-plugin/plugin.json".into(), antigravity),
    ]))
}

pub fn verify_plugins(root: &Path) -> Result<Value> {
    let manifests = expected(root)?;
    let files = crate::file_list(root)?;
    for (name, expected) in &manifests {
        let p = crate::contained_file(root, name)?;
        let actual: Value = serde_json::from_slice(&fs::read(&p)?)
            .with_context(|| format!("Invalid manifest {name}"))?;
        ensure!(
            actual == *expected,
            "Manifest disagrees with config/plugin.json: {name}"
        );
        ensure!(files.iter().any(|n| n == name), "Unlisted manifest {name}");
    }
    for command in COMMANDS {
        ensure!(
            files.contains(&format!("commands/{command}.md")),
            "Missing command {command}"
        );
    }
    for n in [
        "skills/numera-comic-builder/SKILL.md",
        "skills/numera-comic-builder/references/voice/humanizer/SKILL.md",
        "skills/numera-comic-builder/references/voice/humanizer/LICENSE",
    ] {
        ensure!(files.iter().any(|x| x == n), "Missing skill resource {n}");
    }
    for filename in &files {
        crate::contained_file(root, filename)?;
    }
    Ok(
        json!({"version":env!("CARGO_PKG_VERSION"),"families":5,"manifests":manifests.len(),"listed_files":files.len(),"evidence":"static_manifest_verification"}),
    )
}
