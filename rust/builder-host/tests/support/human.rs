use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn bind_source(root: &Path, request: &mut Value) -> Result<()> {
    let path = root.join("authored-test-source.txt");
    fs::write(&path, "A traveller visits the courtyard.")?;
    builder_io::import(&path, root, 1, None)?;
    request["source_sha256"] = json!(builder_io::inspect(root)?.source_digest);
    Ok(())
}

// The synthetic reader response is used only by integration tests.
pub fn confirm(root: &Path, request: &Value) -> Result<Value> {
    let project = &request["project_id"];
    let digest = &request["source_sha256"];
    let ids = &request["cast_ids"];
    let scope = root.join("scope.json");
    fs::write(
        &scope,
        serde_json::to_vec(&json!({"project_id":project,"source_sha256":digest,"cast_ids":ids}))?,
    )?;
    let packet = builder_host::approval_packet(root, &scope)?;
    let path = root.join("human-response.json");
    fs::write(
        &path,
        serde_json::to_vec(
            &json!({"project_id":project,"source_sha256":digest,"cast_ids":ids,"packet_sha256":packet["packet_sha256"],
        "human_id":"synthetic-human-reader","decision":"approve","evidence":"Synthetic integration fixture explicitly approves the displayed packet."}),
        )?,
    )?;
    builder_host::human_approve(root, &path)?;
    Ok(packet)
}
