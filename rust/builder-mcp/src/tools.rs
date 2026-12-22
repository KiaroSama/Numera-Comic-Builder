use crate::scope::{Output, filename};
use anyhow::{Context, Result, ensure};
use builder_render::safe_asset;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const FILENAME_PATTERN: &str = r"^(?!(?:[Cc][Oo][Nn]|[Pp][Rr][Nn]|[Aa][Uu][Xx]|[Nn][Uu][Ll]|[Cc][Oo][Mm][0-9]|[Ll][Pp][Tt][0-9])\.)[A-Za-z0-9_-]{1,96}\.(?:pdf|cbz|epub|zip|png)$";

pub(crate) struct Tools {
    project: PathBuf,
    output: Option<Output>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportOptions {
    filename: String,
    #[serde(default = "lettered")]
    edition: String,
    #[serde(default = "lossless")]
    quality: String,
}
fn lettered() -> String {
    "lettered".into()
}
fn lossless() -> String {
    "lossless".into()
}

fn read_json(path: &Path) -> Result<Value> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 8 * 1024 * 1024,
        "Project index exceeds the MCP metadata limit"
    );
    Ok(serde_json::from_slice(&bytes)?)
}
fn definition(name: &str, description: &str, schema: Value, read_only: bool) -> Value {
    json!({"name":name,"description":description,"inputSchema":schema,"annotations":{"readOnlyHint":read_only,"destructiveHint":false,"idempotentHint":read_only,"openWorldHint":false}})
}
impl Tools {
    pub fn new(project: &Path, output: Option<&Path>) -> Result<Self> {
        let project = fs::canonicalize(project).context("Open MCP project root")?;
        ensure!(project.is_dir(), "MCP project root must be a directory");
        ensure!(
            safe_asset(&project, "project.json")?.is_file(),
            "Missing project.json"
        );
        let output = output
            .map(|path| Output::bind(&project, path))
            .transpose()?;
        Ok(Self { project, output })
    }
    fn book(&self) -> Result<PathBuf> {
        let book = safe_asset(&self.project, "book")?;
        ensure!(book.is_dir(), "The project has no composed book");
        ensure!(
            safe_asset(&book, "book.json")?.is_file(),
            "Composed book index missing"
        );
        Ok(book)
    }
    pub fn list(&self) -> Vec<Value> {
        let empty = json!({"type":"object","properties":{},"additionalProperties":false});
        let export = json!({"type":"object","properties":{
            "filename":{"type":"string","pattern":FILENAME_PATTERN,"maxLength":101,
                "description":"Use one filename with a 1–96 character ASCII stem (letters, digits, hyphens or underscores) and a lowercase pdf, cbz, epub, zip or png extension. CON, PRN, AUX, NUL, COM0–COM9 and LPT0–LPT9 are reserved, regardless of case. The .webtoon.zip format is CLI-only."},
            "edition":{"type":"string","enum":["lettered","clean"],"default":"lettered"},
            "quality":{"type":"string","enum":["low","medium","high","lossless","max"],"default":"lossless"}},
            "required":["filename"],"additionalProperties":false});
        let mut items = vec![
            definition(
                "inspect",
                "Read project settings and the available book index.",
                empty.clone(),
                true,
            ),
            definition(
                "doctor",
                "Report this server's capabilities and output policy.",
                empty.clone(),
                true,
            ),
            definition(
                "verify",
                "Verify both editions and their text maps using the shared integrity checks.",
                empty,
                true,
            ),
            definition(
                "prepare_export",
                "Preview the edition, filename and quality for a publication.",
                export.clone(),
                true,
            ),
        ];
        if self.output.is_some() {
            items.push(definition("export","Generate a new publication in the output directory chosen when launching this server.",export,false));
        }
        items
    }
    pub fn known(&self, name: &str) -> bool {
        matches!(name, "inspect" | "doctor" | "verify" | "prepare_export")
            || (name == "export" && self.output.is_some())
    }
    pub fn call(&self, name: &str, args: Value) -> Result<Value> {
        if !matches!(name, "prepare_export" | "export") {
            ensure!(
                args.as_object().is_some_and(|m| m.is_empty()),
                "This tool accepts no arguments"
            );
        }
        match name {
            "doctor" => Ok(
                json!({"server":"numera-comic-builder","version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
                "architecture":std::env::consts::ARCH,"transport":"stdio","can_export":self.output.is_some(),"provider_calls":false}),
            ),
            "inspect" => {
                let meta = read_json(&safe_asset(&self.project, "project.json")?)?;
                let mut settings = serde_json::Map::new();
                for k in [
                    "schema_version",
                    "title",
                    "style",
                    "reading_direction",
                    "output_language",
                    "color_mode",
                    "adaptation_mode",
                ] {
                    if let Some(v) = meta.get(k).filter(|v| v.is_string() || v.is_number()) {
                        settings.insert(k.to_owned(), v.to_owned());
                    }
                }
                let book = if self.project.join("book/book.json").try_exists()? {
                    let b = read_json(&safe_asset(&self.book()?, "book.json")?)?;
                    Some(
                        json!({"page_count":b["pages"].as_array().context("Book has no page list")?.len(),"dpi":b["dpi"].as_f64()}),
                    )
                } else {
                    None
                };
                Ok(json!({"project":settings,"book":book}))
            }
            "verify" => builder_delivery::verify(&self.book()?),
            "prepare_export" | "export" => {
                let opt: ExportOptions =
                    serde_json::from_value(args).context("Invalid export arguments")?;
                filename(&opt.filename)?;
                ensure!(
                    matches!(opt.edition.as_str(), "clean" | "lettered"),
                    "Unsupported edition"
                );
                ensure!(
                    matches!(
                        opt.quality.as_str(),
                        "low" | "medium" | "high" | "lossless" | "max"
                    ),
                    "Unknown export quality"
                );
                let book = self.book()?;
                let mut result = json!({"filename":opt.filename,"edition":opt.edition,"quality":opt.quality,"status":"preview"});
                let index = read_json(&safe_asset(&book, "book.json")?)?;
                let page_count = index["pages"]
                    .as_array()
                    .context("Book has no page list")?
                    .len();
                result["page_count"] = json!(page_count);
                if name == "prepare_export" && opt.filename.ends_with(".png") && page_count != 1 {
                    result["eligibility"] = json!("incompatible_format");
                    result["reason"] = json!("Use a ZIP bundle for multiple PNG pages");
                    return Ok(result);
                }
                result["disclosure"] = builder_export::describe_output(
                    &book,
                    &opt.filename,
                    None,
                    &opt.edition,
                    &opt.quality,
                )?;
                if name == "export" {
                    let output = self.output.as_ref().context("Publishing is disabled")?;
                    let approval =
                        builder_delivery::require_publication_approval(&self.project, &book)?;
                    let bytes =
                        output.publish(&approval, &opt.filename, &opt.edition, &opt.quality)?;
                    result["status"] = json!("exported");
                    result["bytes"] = json!(bytes);
                    result["eligibility"] = json!("ready");
                } else if let Some(output) = &self.output {
                    output.validate_destination(&book, &opt.filename)?;
                    if output.occupied(&opt.filename)? {
                        result["eligibility"] = json!("name_collision");
                        result["reason"] = json!("Output already exists");
                    } else {
                        match builder_delivery::publication_status(&self.project, &book) {
                            Ok(review) if review["status"] == "approved" => {
                                let incompatibility = if opt.filename.ends_with(".pdf") {
                                    builder_export::pdf_color_incompatibility(&book, &opt.edition)?
                                } else {
                                    None
                                };
                                if let Some(reason) = incompatibility {
                                    result["eligibility"] = json!("incompatible_format");
                                    result["reason"] =
                                        json!(builder_store::sanitize_diagnostic(&reason));
                                } else {
                                    result["eligibility"] = json!("ready");
                                }
                            }
                            Ok(review) => {
                                result["eligibility"] = json!("approval_pending");
                                result["review_status"] = review["status"].clone();
                            }
                            Err(error) => {
                                result["eligibility"] = json!("approval_pending");
                                result["reason"] = json!(builder_store::sanitize_diagnostic(
                                    &format!("{error:#}")
                                ));
                            }
                        }
                    }
                } else {
                    result["eligibility"] = json!("disabled");
                    result["reason"] = json!("Publishing is disabled for this session");
                }
                Ok(result)
            }
            _ => anyhow::bail!("Unknown tool"),
        }
    }
}
