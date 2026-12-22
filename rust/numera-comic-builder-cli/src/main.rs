mod args;
mod project;
mod runtime;
use anyhow::{Context, Result};
use args::{Cli, Command, Job, RefAction, TextAction};
use clap::Parser;
use runtime::{RunLog, Status, error_payload};
use serde_json::{Value, json};
use std::{fs, path::Path, process::ExitCode};

fn coverage_pending(root: &Path, book: &Path, error: &anyhow::Error) -> Value {
    json!({
        "book":book,
        "status":"needs_coverage",
        "coverage_ready":false,
        "coverage_error":builder_store::sanitize_diagnostic(&format!("{error:#}")),
        "next_step":"Correct the ordered story mapping and resolve pending source regions. Preview the audit and replace the coverage report only after a successful run.",
        "coverage_path":book.join("plans/coverage.json"),
        "next_command":format!(
            "numera-comic-builder --project \"{}\" --json plan --manifest \"{}\"",
            root.display(), book.join("plans/story.json").display()
        )
    })
}

fn review_status(root: &Path, book: &Path) -> Result<Value> {
    let mut review = match project::review_state(root, book) {
        Ok(review) => review,
        Err(error) if error.is::<builder_delivery::PublicationSourcePending>() => {
            return Ok(coverage_pending(root, book, &error));
        }
        Err(error) => return Err(error),
    };
    review["book"] = json!(book);
    match builder_delivery::coverage_readiness(root, book) {
        Ok(()) => review["coverage_ready"] = json!(true),
        Err(error) => {
            let pending = coverage_pending(root, book, &error);
            for key in [
                "coverage_ready",
                "coverage_error",
                "coverage_path",
                "next_step",
                "next_command",
            ] {
                review[key] = pending[key].clone();
            }
        }
    }
    Ok(review)
}

fn execute(cli: Cli) -> Result<(Value, Status)> {
    if matches!(&cli.cmd, Command::InstallSkills { .. }) && cli.project.is_none() {
        anyhow::bail!("Pass --project with the host workspace for install-skills");
    }
    let root = cli.project.unwrap_or_else(|| ".".into());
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
        Command::Inspect { book } => {
            let mut v = json!({"project":project::read(&root.join("project.json"))?});
            if root.join("sources/extraction/current.json").is_file() {
                v["source"] = serde_json::to_value(builder_io::inspect(&root)?)?
            }
            if let Some(book) = book {
                v["book_path"] = json!(book);
                v["book"] = review_status(&root, &book)?;
            } else if default_book.join("book.json").is_file() {
                v["book_path"] = json!(default_book);
                v["book"] = review_status(&root, &default_book)?;
            }
            v
        }
        Command::Mcp { .. } => unreachable!("Handled by the stdio entrypoint"),
        Command::StorageReport => builder_host::storage_report(&root)?,
        Command::Doctor => {
            let gpu = if cli.device == "cpu" {
                json!({"selected":"cpu","probed":false,"cpu_reference":true,"remote_generation_accelerated":false})
            } else {
                let report = builder_gpu::doctor();
                if cli.device == "gpu" && report["hardware_compute_candidate"] != true {
                    return Err(builder_gpu::DeviceFailure::Unavailable.into());
                }
                report
            };
            json!({
                "version": env!("CARGO_PKG_VERSION"),
                "logo_sha256": builder_render::raster::sha(include_bytes!("../../../docs/brand/Logo.png")),
                "publisher": env!("CARGO_PKG_AUTHORS"),
                "source_repository": env!("CARGO_PKG_REPOSITORY"),
                "source_commit": option_env!("NUMERA_SOURCE_COMMIT"),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "device": gpu,
                "host": {"planning":"requires_host","ocr":"requires_host","image_generation":"requires_host","live_model_identity":"unknown"},
                "editions": ["lettered", "clean"]
            })
        }
        Command::Cast { action } => match action {
            args::CastAction::Gallery { scope, output } => {
                builder_host::cast_review_gallery(&root, &scope, &output)?
            }
            args::CastAction::SheetChroma { image } => builder_host::sheet_chroma(&image)?,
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
            RefAction::Rekey { from, to } => builder_host::rekey_reference(&root, &from, &to)?,
            RefAction::Override {
                manifest,
                human_id,
                reason,
            } => builder_host::approve_identity_override(&root, &manifest, &human_id, &reason)?,
        },
        Command::SceneReport {
            storyboard,
            reviews,
        } => builder_core::scene_report(
            &builder_io::inspect(&root)?,
            &root,
            &storyboard,
            reviews.as_deref(),
        )?,
        Command::Plan {
            manifest,
            storyboard,
            beat_brief,
        } => match (manifest, storyboard, beat_brief) {
            (Some(path), _, _) => builder_core::audit_current(&root, &path)?,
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
            let mut comparator = builder_gpu::PageComparator::new(&cli.device)?;
            builder_render::compose(&manifest, &dir)?;
            let mut report = builder_delivery::verify_with_device(&dir, &mut comparator)?;
            if cli.device != "auto" {
                report["compute"] = comparator.report();
            }
            report
        }
        Command::Build { manifest, out } | Command::Resume { manifest, out } => {
            let dir = out.unwrap_or(default_book);
            let mut comparator = builder_gpu::PageComparator::new(&cli.device)?;
            builder_render::compose(&manifest, &dir)?;
            builder_delivery::verify_with_device(&dir, &mut comparator)?;
            let mut review = match builder_delivery::coverage_readiness(&root, &dir) {
                Ok(()) => {
                    let mut ready = project::review_state(&root, &dir)?;
                    ready["book"] = json!(dir);
                    ready["coverage_ready"] = json!(true);
                    ready
                }
                Err(error) => coverage_pending(&root, &dir, &error),
            };
            if cli.device != "auto" {
                review["compute"] = comparator.report();
            }
            let state = if review["status"] == "approved" {
                Status::Complete
            } else {
                Status::Pending
            };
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
                review_status(&root, &dir)?
            }
        }
        Command::Repair {
            book,
            finding,
            worker,
        } => project::repair(&root, &book.unwrap_or(default_book), &finding, &worker)?,
        Command::Verify { book } => {
            let mut comparator = builder_gpu::PageComparator::new(&cli.device)?;
            let mut report = builder_delivery::verify_with_device(
                &book.unwrap_or(default_book),
                &mut comparator,
            )?;
            if cli.device != "auto" {
                report["compute"] = comparator.report();
            }
            report
        }
        Command::Export {
            book,
            output,
            edition,
            quality,
            kind,
        } => {
            let dir = book.unwrap_or(default_book);
            let filename = output
                .file_name()
                .and_then(|v| v.to_str())
                .context("Missing publication filename")?;
            let disclosure = builder_export::describe_output(
                &dir,
                filename,
                kind.as_deref(),
                &edition,
                &quality,
            )?;
            if let Some(warning) = disclosure["warning"].as_str() {
                eprintln!("{warning}");
            }
            let approval = builder_delivery::require_publication_approval(&root, &dir)?;
            if let Some(k) = kind {
                builder_delivery::bundle(&approval, &output, &k)?
            } else {
                builder_export::export(&approval, &output, &edition, &quality)?
            }
            json!({"output":output,"bytes":fs::metadata(&output)?.len(),"edition":edition,"quality":quality,"disclosure":disclosure})
        }
        Command::VerifyPlugins { source } => builder_install::verify_plugins(&source)?,
        Command::InstallSkills {
            source,
            client,
            dry_run,
        } => builder_install::install_skills(&source, &root, &client, dry_run)?,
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
        } => {
            let report = builder_gpu::check_page(&clean, &lettered, &mask, &cli.device)?;
            let status = if report["valid"] == true {
                Status::Complete
            } else {
                Status::Validation
            };
            return Ok((report, status));
        }
    };
    Ok((value, Status::Complete))
}
fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) if error.use_stderr() => {
            eprint!("{}", builder_store::sanitize_diagnostic(&error.to_string()));
            return Status::InvalidInput.exit();
        }
        Err(error) => {
            print!("{error}");
            return Status::Complete.exit();
        }
    };
    let project = cli
        .project
        .as_deref()
        .unwrap_or_else(|| std::path::Path::new("."));
    let log = RunLog::start(project, &cli.cmd);
    if let Command::Mcp {
        action: args::McpAction::Serve { export_root },
    } = &cli.cmd
    {
        let result = match export_root {
            Some(path) => builder_mcp::serve_with_exports(project, path),
            None => builder_mcp::serve(project),
        };
        return match result {
            Ok(()) => {
                log.finish(Status::Complete, None);
                Status::Complete.exit()
            }
            Err(error) => {
                let payload = error_payload(&error, Status::Resource);
                log.finish(Status::Resource, Some(&payload));
                eprintln!("{payload}");
                Status::Resource.exit()
            }
        };
    }
    let compact = cli.json;
    match execute(cli) {
        Ok((v, status)) => {
            log.finish(status, None);
            if compact {
                println!("{v}")
            } else {
                println!("{v:#}")
            }
            status.exit()
        }
        Err(e) => {
            let status = Status::from_error(&e);
            let payload = error_payload(&e, status);
            log.finish(status, Some(&payload));
            eprintln!("{payload}");
            status.exit()
        }
    }
}
