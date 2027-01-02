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
    skills: Vec<String>,
}

pub(crate) const SKILLS: [&str; 9] = [
    "numera-comic-builder",
    "numera-comic-storyboard",
    "numera-comic-cast",
    "numera-comic-cast-renditions",
    "numera-comic-lettering",
    "persian",
    "persian-writing",
    "avoid-ai-writing",
    "ux-writing",
];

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
    ensure!(
        meta.skills.iter().map(String::as_str).eq(SKILLS),
        "Package skill list differs from the native registry"
    );
    let base = json!({"name":meta.name,"version":meta.version,"description":meta.description,"author":{"name":meta.author,"url":format!("https://github.com/{}",meta.author)},"homepage":meta.repository,"repository":meta.repository,"license":meta.license,"keywords":meta.keywords});
    let interface = json!({"displayName":meta.title,"shortDescription":"Build comics with five authoring and four writing skills.","longDescription":meta.description,"developerName":meta.author,"category":"Productivity","capabilities":["Read","Write","Bash"],"websiteURL":meta.repository,"defaultPrompt":meta.prompts,"brandColor":"#34302B"});
    let mut agent = base.clone();
    agent["$schema"] = json!("https://agent-plugins.org/schemas/1.0.0/plugin.schema.json");
    agent["extensions"] = json!({"com.openai":{"skills":"./skills/","interface":interface}});
    let market_name = format!("{}-tools", meta.name);
    let market = json!({"name":market_name,"interface":{"displayName":meta.title},"plugins":[{"name":meta.name,"version":meta.version,"description":meta.description,"source":{"source":"local","path":"./"},"policy":{"installation":"AVAILABLE","authentication":"ON_USE"},"category":"Productivity"}]});
    let mut claude = base.clone();
    let mut claude_skills: Vec<_> = meta
        .skills
        .iter()
        .map(|name| format!("./skills/{name}/"))
        .collect();
    claude_skills.push("./skills/numera-comic-builder/references/voice/humanizer/".into());
    claude["skills"] = json!(claude_skills);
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
    let mut antigravity = base.clone();
    antigravity["$schema"] = json!("https://antigravity.google/schemas/v1/plugin.json");
    antigravity["displayName"] = json!(meta.title);
    antigravity["suggestedPrompts"] = json!(meta.prompts);
    let summary = json!({"name":meta.name,"version":meta.version,"description":meta.description});
    let mut native = base;
    native["author"] = json!({"name":meta.author});
    native
        .as_object_mut()
        .context("Expected plugin metadata")?
        .remove("keywords");
    let mut directory = native.clone();
    directory["skills"] = json!("./skills/");
    let mut listing = summary.clone();
    listing["source"] = json!("./");
    let catalog = json!({"name":market_name,"owner":native["author"],"plugins":[listing]});
    let mut muse = summary.clone();
    muse["schemaVersion"] = json!(1);
    muse["displayName"] = json!(meta.title);
    muse["compat"] = json!({"source":"native","manifestDir":".muse-plugin"});
    muse["capabilities"] =
        json!({"skills":SKILLS.map(|id| json!({"id":id,"path":format!("skills/{id}/SKILL.md")}))});
    let mut pi = summary.clone();
    pi["private"] = json!(true);
    pi["homepage"] = json!(meta.repository);
    pi["repository"] = json!(meta.repository);
    pi["license"] = json!(meta.license);
    pi["pi"] = json!({"skills":["./skills"]});
    let opencode = json!({"$schema":"https://opencode.ai/config.json","skills":["./skills"]});
    Ok(BTreeMap::from([
        (".copilot-plugin/plugin.json".into(), directory.clone()),
        (".devin-plugin/plugin.json".into(), native),
        (".kimi-plugin/plugin.json".into(), directory),
        (".muse-plugin/plugin.json".into(), muse),
        (".muse-plugin/marketplace.json".into(), catalog.clone()),
        (
            ".hermes-plugin/plugin.yaml".into(),
            json!({
                "name":meta.name, "version":meta.version, "description":meta.description,
                "author":meta.author, "repository":meta.repository, "label":meta.title,
                "kind":"standalone","homepage":meta.repository,"provides_skills":meta.skills,
                "provides_hooks":[], "provides_tools":[]
            }),
        ),
        (".cursor-plugin/marketplace.json".into(), catalog),
        (".opencode/opencode.json".into(), opencode),
        ("gemini-extension.json".into(), summary),
        ("package.json".into(), pi),
        ("plugin.json".into(), agent),
        (".agents/plugins/marketplace.json".into(), market),
        (".claude-plugin/plugin.json".into(), claude),
        (".claude-plugin/marketplace.json".into(), claude_market),
        (".codex-plugin/plugin.json".into(), codex),
        (".cursor-plugin/plugin.json".into(), cursor),
        (".antigravity-plugin/plugin.json".into(), antigravity),
    ]))
}

fn verify_skill(root: &Path, path: &str, expected_name: &str) -> Result<()> {
    let text = fs::read_to_string(crate::contained_file(root, path)?)?;
    let mut lines = text.lines();
    ensure!(
        lines.next() == Some("---"),
        "Missing skill frontmatter: {path}"
    );
    let headers: Vec<_> = lines.by_ref().take_while(|line| *line != "---").collect();
    let names = headers
        .iter()
        .filter_map(|line| line.strip_prefix("name: "));
    let mut descriptions = headers
        .iter()
        .filter_map(|line| line.strip_prefix("description: "));
    ensure!(
        names.eq([expected_name]),
        "Skill name differs from its path: {path}"
    );
    ensure!(
        descriptions.next().is_some_and(|value| {
            let description = value.trim_matches(['\'', '"']).trim();
            !description.is_empty() && description.chars().count() <= 1024
        }) && descriptions.next().is_none(),
        "Expected a single skill description: {path}"
    );
    ensure!(
        lines.any(|line| !line.trim().is_empty()),
        "Empty skill body: {path}"
    );
    Ok(())
}

fn render_hermes_yaml(expected: &Value) -> Result<String> {
    let field = |key: &str| {
        expected
            .get(key)
            .and_then(Value::as_str)
            .with_context(|| format!("Missing Hermes manifest field: {key}"))
    };
    let skills = expected
        .get("provides_skills")
        .and_then(Value::as_array)
        .context("Missing Hermes manifest field: provides_skills")?;
    let mut out = format!(
        "name: {}\nversion: {}\ndescription: {}\nauthor: {}\nrepository: {}\nlabel: {}\nkind: {}\nhomepage: {}\nprovides_skills:\n",
        field("name")?,
        serde_json::to_string(field("version")?)?,
        serde_json::to_string(field("description")?)?,
        field("author")?,
        field("repository")?,
        field("label")?,
        field("kind")?,
        field("homepage")?,
    );
    for skill in skills {
        let name = skill
            .as_str()
            .context("Expected string entry in Hermes provides_skills")?;
        out.push_str("  - ");
        out.push_str(name);
        out.push('\n');
    }
    out.push_str("provides_hooks: []\nprovides_tools: []\n");
    Ok(out)
}

pub fn verify_plugins(root: &Path) -> Result<Value> {
    let manifests = expected(root)?;
    let files = crate::file_list(root)?;
    for (name, expected) in &manifests {
        let p = crate::contained_file(root, name)?;
        if name == ".hermes-plugin/plugin.yaml" {
            let actual = fs::read_to_string(&p)
                .with_context(|| format!("Invalid manifest {name}"))?
                .replace("\r\n", "\n");
            ensure!(
                actual == render_hermes_yaml(expected)?,
                "Manifest disagrees with config/plugin.json: {name}"
            );
        } else {
            let actual: Value = serde_json::from_slice(&fs::read(&p)?)
                .with_context(|| format!("Invalid manifest {name}"))?;
            ensure!(
                actual == *expected,
                "Manifest disagrees with config/plugin.json: {name}"
            );
        }
        ensure!(files.iter().any(|n| n == name), "Unlisted manifest {name}");
    }
    for guide in [
        ".hermes-plugin/INSTALL.md",
        ".opencode/INSTALL.md",
        ".pi/extensions/INSTALL.md",
        "dev.kiro/INSTRUCTIONS.md",
    ] {
        ensure!(
            files.contains(guide)
                && !fs::read_to_string(crate::contained_file(root, guide)?)?
                    .trim()
                    .is_empty(),
            "Missing host instructions: {guide}"
        );
    }
    for command in COMMANDS {
        ensure!(
            files.contains(&format!("commands/{command}.md")),
            "Missing command {command}"
        );
        let shortcut = format!("com.github.copilot/commands/{command}.md");
        ensure!(
            files.contains(&shortcut)
                && fs::read(crate::contained_file(root, &shortcut)?)?
                    == fs::read(crate::contained_file(
                        root,
                        &format!("commands/{command}.md")
                    )?)?,
            "Copilot command differs from the canonical command: {command}"
        );
    }
    for skill in SKILLS {
        let path = format!("skills/{skill}/SKILL.md");
        ensure!(files.contains(&path), "Missing skill resource {path}");
        verify_skill(root, &path, skill)?;
    }
    for filename in &files {
        crate::contained_file(root, filename)?;
    }
    let formats = [
        "agent-plugins",
        "claude",
        "codex",
        "cursor",
        "antigravity",
        "copilot",
        "devin",
        "kimi",
        "muse",
        "opencode",
        "pi",
        "gemini",
        "hermes",
    ];
    Ok(
        json!({"version":env!("CARGO_PKG_VERSION"),"families":formats.len(),"formats":formats,"manifests":manifests.len(),"skills":SKILLS,"listed_files":files.len(),"evidence":"static_manifest_verification"}),
    )
}
