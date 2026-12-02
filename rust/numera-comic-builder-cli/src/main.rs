mod args;
mod project;
use anyhow::{Context, Result};
use args::{Cli, Command, Job, RefAction, TextAction};
use clap::Parser;
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::ExitCode};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
fn log(root: &Path, level: &str, message: &str) {
    let ts = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    let line = json!({"ts":ts,"level":level,"message":message}).to_string();
    if root.join("project.json").is_file() {
        let dir = root.join("logs");
        if fs::create_dir_all(&dir).is_ok()
            && let Ok(mut file) = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("builder.jsonl"))
        {
            let _ = writeln!(file, "{line}");
        }
    }
    if level == "ERROR" || level == "WARNING" {
        eprintln!("{line}")
    }
}
fn execute(cli: Cli) -> Result<(Value, u8)> {
    let root = cli.project;
    let default_book = root.join("book");
    let value = match cli.cmd {
        Command::Init {
            title,
            style,
            direction,
        } => project::init(&root, title, style, direction)?,
        Command::Import { input, first, last } => {
            builder_io::import(&input, &root, first, last)?;
            let ix = builder_io::inspect(&root)?;
            json!({"source_digest":ix.source_digest,"total_pages":ix.total_pages,"selected":ix.selected_range,"status":ix.extraction_status,"indexed_pages":ix.pages.len()})
        }
        Command::Ocr { receipt } => {
            builder_io::apply_ocr(&root, &receipt)?;
            json!({"status":"receipt_applied"})
        }
        Command::Inspect => {
            let mut v = json!({"project":project::read(&root.join("project.json"))?});
            if root.join("sources/extraction/current.json").is_file() {
                v["source"] = serde_json::to_value(builder_io::inspect(&root)?)?
            }
            if default_book.join("book.json").is_file() {
                v["book"] = project::review_state(&root, &default_book)?
            }
            v
        }
        Command::Mcp { .. } => unreachable!("Handled by the stdio entrypoint"),
        Command::Doctor => {
            #[cfg(feature = "gpu")]
            let gpu = builder_gpu::doctor();
            #[cfg(not(feature = "gpu"))]
            let gpu = json!({"status":"feature_disabled","selected":"cpu"});
            json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"device":gpu,"host":{"planning":"requires_host","ocr":"requires_host","image_generation":"requires_host","live_model_identity":"unknown"},"editions":["lettered","clean"]})
        }
        Command::Cast { action } => match action {
            args::CastAction::ReferencePlan { manifest } => {
                builder_host::cast_reference_plan(&root, &manifest)?
            }
            args::CastAction::ApprovalPacket { scope } => {
                builder_host::approval_packet(&root, &scope)?
            }
            args::CastAction::HumanApprove { receipt } => {
                builder_host::human_approve(&root, &receipt)?
            }
            args::CastAction::Register { sheet } => builder_host::cast_register(&root, &sheet)?,
            args::CastAction::Review { receipt } => builder_host::cast_review(&root, &receipt)?,
            args::CastAction::List => builder_host::cast_list(&root)?,
        },
        Command::Reference { action } => match action {
            RefAction::List => project::references(&root)?,
            RefAction::Add {
                character,
                input,
                role,
                from,
                until,
                locked,
            } => project::reference(&root, character, &input, role, from, until, locked)?,
        },
        Command::Plan {
            manifest,
            storyboard,
            beat_brief,
        } => match (manifest, storyboard, beat_brief) {
            (Some(path), _, _) => builder_core::audit(&builder_io::inspect(&root)?, &path)?,
            (_, Some(path), _) => {
                builder_core::storyboard(&builder_io::inspect(&root)?, &root, &path)?
            }
            (_, _, Some(path)) => builder_host::beat_brief(&root, &path)?,
            _ => project::prepare_plan(&root)?,
        },
        Command::Jobs { action } => match action {
            Job::LayoutTemplate {
                template,
                width,
                height,
                direction,
            } => builder_host::layout_template(&template, width, height, &direction)?,
            Job::Brief { spec, dialect } => builder_host::geometry_recipe(&root, &spec, &dialect)?,
            Job::PreflightPage { spec } => builder_host::page_preflight(&root, &spec)?,
            Job::PreparePage { spec } => builder_host::page_prepare(&root, &spec)?,
            Job::PageAssets { plan } => builder_host::page_assets(&root, &plan)?,
            Job::AssemblePage { plan } => {
                let assets = builder_host::page_assets(&root, &plan)?;
                builder_render::assemble_page_assets(&root, &assets)?
            }
            Job::Prepare { request } => builder_host::prepare(&root, &request)?,
            Job::ConfigureBudget { spec } => builder_host::configure_budget(&root, &spec)?,
            Job::BudgetStatus => builder_host::budget_status(&root)?,
            Job::List => builder_host::list(&root)?,
            Job::Payload { job } => builder_host::provider_request(&root, &job)?,
            Job::Reconcile { job, observation } => {
                builder_host::reconcile(&root, &job, &observation)?
            }
            Job::Accept {
                job,
                receipt,
                original,
            } => builder_host::accept(&root, &job, &receipt, &original)?,
            Job::ArtReview { job, receipt } => builder_host::art_review(&root, &job, &receipt)?,
            Job::SubmitLocal { job, endpoint } => {
                builder_host::submit_local(&root, &job, &endpoint)?
            }
        },
        Command::Layout { plan, out } => {
            builder_render::prepare_layout(&plan, &out.unwrap_or_else(|| root.join("layout")))?
        }
        Command::Compose { manifest, out } => {
            let dir = out.unwrap_or(default_book);
            builder_render::compose(&manifest, &dir)?;
            builder_delivery::verify(&dir)?
        }
        Command::Build { manifest, out } | Command::Resume { manifest, out } => {
            let dir = out.unwrap_or(default_book);
            builder_render::compose(&manifest, &dir)?;
            builder_delivery::verify(&dir)?;
            let review = project::review_state(&root, &dir)?;
            let state = if review["status"] == "approved" { 0 } else { 4 };
            return Ok((review, state));
        }
        Command::Text { action } => match action {
            TextAction::Set {
                manifest,
                page,
                region,
                text,
            } => project::text_changes(
                &manifest,
                &json!([{"page":page,"region":region,"text":text}]),
            )?,
            TextAction::Import { manifest, changes } => {
                project::text_changes(&manifest, &project::read(&changes)?)?
            }
        },
        Command::Review {
            book,
            reviewer,
            decision,
            evidence,
        } => {
            let dir = book.unwrap_or(default_book);
            if let Some(d) = decision {
                project::review(
                    &root,
                    &dir,
                    &reviewer.context("Reviewer required")?,
                    &d,
                    &evidence.context("Artifact-bound observations required")?,
                )?
            } else {
                project::review_state(&root, &dir)?
            }
        }
        Command::Repair {
            book,
            finding,
            worker,
        } => project::repair(&root, &book.unwrap_or(default_book), &finding, &worker)?,
        Command::Verify { book } => builder_delivery::verify(&book.unwrap_or(default_book))?,
        Command::Export {
            book,
            output,
            edition,
            quality,
            kind,
        } => {
            let dir = book.unwrap_or(default_book);
            let approval = builder_delivery::require_publication_approval(&root, &dir)?;
            if let Some(k) = kind {
                builder_delivery::bundle(&approval, &output, &k)?
            } else {
                builder_export::export(&approval, &output, &edition, &quality)?
            }
            json!({"output":output,"bytes":fs::metadata(&output)?.len(),"edition":edition,"quality":quality})
        }
        Command::VerifyPlugins { source } => builder_install::verify_plugins(&source)?,
        Command::Install {
            source,
            destination,
            dry_run,
        } => builder_install::install(&source, &destination, dry_run)?,
        Command::Update {
            source,
            destination,
            dry_run,
        } => builder_install::update(&source, &destination, dry_run)?,
        Command::Uninstall {
            destination,
            dry_run,
        } => builder_install::uninstall(&destination, dry_run)?,
        Command::DeviceCheck {
            clean,
            lettered,
            mask,
            device,
        } => {
            #[cfg(feature = "gpu")]
            {
                builder_gpu::check_page(&clean, &lettered, &mask, &device)?
            }
            #[cfg(not(feature = "gpu"))]
            {
                let _ = (clean, lettered, mask);
                anyhow::ensure!(
                    ["gpu", "auto", "cpu"].contains(&device.as_str()),
                    "Invalid device selection"
                );
                return Ok((
                    json!({"status":"blocked_capability","reason":"Device comparison requires a build with the gpu feature. The verify command includes the CPU reference check."}),
                    3,
                ));
            }
        }
    };
    Ok((value, 0))
}
fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Mcp {
        action: args::McpAction::Serve { export_root },
    } = &cli.cmd
    {
        let result = match export_root {
            Some(path) => builder_mcp::serve_with_exports(&cli.project, path),
            None => builder_mcp::serve(&cli.project),
        };
        return result.map(|()| ExitCode::SUCCESS).unwrap_or_else(|error| {
            eprintln!("{error:#}");
            ExitCode::from(6)
        });
    }
    let root = cli.project.clone();
    let compact = cli.json;
    log(&root, "DEBUG", "Dispatching command");
    match execute(cli) {
        Ok((v, code)) => {
            log(
                &root,
                if code == 0 { "INFO" } else { "WARNING" },
                if code == 0 {
                    "Command completed"
                } else {
                    "External review or capability required"
                },
            );
            if compact {
                println!("{v}")
            } else {
                println!("{v:#}")
            }
            ExitCode::from(code)
        }
        Err(e) => {
            log(&root, "ERROR", "Command failed");
            let mut payload = json!({"error":format!("{e:#}")});
            if let Some(reason) = e.downcast_ref::<builder_host::ProviderPreflightError>() {
                payload["code"] = json!(reason.code());
                if reason.code() == "provider_capability_unverified" {
                    payload["status"] = json!("blocked_external");
                }
            }
            eprintln!("{payload}");
            let code = if e.downcast_ref::<std::io::Error>().is_some() {
                6
            } else {
                2
            };
            ExitCode::from(code)
        }
    }
}
