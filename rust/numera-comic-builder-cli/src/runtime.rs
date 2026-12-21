use crate::args::{CastAction, Command, Job, McpAction, RefAction, TextAction};
use builder_store::sanitize_diagnostic;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const LOG_LIMIT: u64 = 1 << 20;
const ARCHIVES: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    Complete = 0,
    InvalidInput = 2,
    Capability = 3,
    Pending = 4,
    Validation = 5,
    Resource = 6,
    Unresolved = 7,
}

impl Status {
    pub(crate) fn from_error(error: &anyhow::Error) -> Self {
        if error
            .downcast_ref::<builder_host::UnresolvedSubmission>()
            .is_some()
        {
            return Self::Unresolved;
        }
        if let Some(reason) = error.downcast_ref::<builder_gpu::DeviceFailure>() {
            return match reason {
                builder_gpu::DeviceFailure::Unavailable => Self::Capability,
                builder_gpu::DeviceFailure::Comparison => Self::Resource,
            };
        }
        if error
            .downcast_ref::<builder_host::ProviderPreflightError>()
            .is_some_and(|reason| reason.code() == "provider_capability_unverified")
        {
            return Self::Capability;
        }
        if error.chain().any(|cause| cause.is::<io::Error>()) {
            Self::Resource
        } else if error.is::<builder_delivery::BookValidationFailure>() {
            Self::Validation
        } else {
            Self::InvalidInput
        }
    }

    pub(crate) fn exit(self) -> ExitCode {
        ExitCode::from(self as u8)
    }

    fn summary(self) -> (&'static str, &'static str) {
        match self {
            Self::Complete => ("INFO", "Command completed"),
            Self::InvalidInput => ("ERROR", "Command input was rejected"),
            Self::Capability => ("WARNING", "Required capability is unavailable"),
            Self::Pending => ("WARNING", "External work or review is pending"),
            Self::Validation => ("WARNING", "Validation failed"),
            Self::Resource => ("ERROR", "Command encountered a resource error"),
            Self::Unresolved => ("WARNING", "Submission requires reconciliation"),
        }
    }
}

pub(crate) fn error_payload(error: &anyhow::Error, status: Status) -> Value {
    let mut payload = json!({"error":sanitize_diagnostic(&format!("{error:#}"))});
    if let Some(reason) = error.downcast_ref::<builder_host::ProviderPreflightError>() {
        payload["code"] = json!(reason.code());
        if reason.code() == "provider_capability_unverified" {
            payload["status"] = json!("blocked_external");
        }
    } else if status == Status::Capability {
        payload["status"] = json!("blocked_capability");
    } else if status == Status::Unresolved {
        payload["status"] = json!("outcome_unknown");
    }
    payload
}

fn command_name(command: &Command) -> &'static str {
    match command {
        Command::Init { .. } => "init",
        Command::Import { .. } => "import",
        Command::Ocr { .. } => "ocr",
        Command::Inspect { .. } => "inspect",
        Command::Doctor => "doctor",
        Command::StorageReport => "storage-report",
        Command::Mcp { .. } => "mcp",
        Command::Cast { .. } => "cast",
        Command::Reference { .. } => "reference",
        Command::SceneReport { .. } => "scene-report",
        Command::Plan { .. } => "plan",
        Command::Jobs { .. } => "jobs",
        Command::Layout { .. } => "layout",
        Command::Compose { .. } => "compose",
        Command::Build { .. } => "build",
        Command::Resume { .. } => "resume",
        Command::Text { .. } => "text",
        Command::Review { .. } => "review",
        Command::Repair { .. } => "repair",
        Command::Verify { .. } => "verify",
        Command::Export { .. } => "export",
        Command::DeviceCheck { .. } => "device-check",
        Command::VerifyPlugins { .. } => "verify-plugins",
        Command::InstallSkills { .. } => "install-skills",
        Command::Install { .. } => "install",
        Command::Update { .. } => "update",
        Command::Uninstall { .. } => "uninstall",
    }
}

fn command_action(command: &Command) -> Option<&'static str> {
    Some(match command {
        Command::Jobs { action } => match action {
            Job::LayoutTemplate { .. } => "layout-template",
            Job::Brief { .. } => "brief",
            Job::PreflightPage { .. } => "preflight-page",
            Job::PreparePage { .. } => "prepare-page",
            Job::PageAssets { .. } => "page-assets",
            Job::AssemblePage { .. } => "assemble-page",
            Job::Prepare { .. } => "prepare",
            Job::ConfigureBudget { .. } => "configure-budget",
            Job::BudgetStatus => "budget-status",
            Job::List => "list",
            Job::Payload { .. } => "payload",
            Job::Reconcile { .. } => "reconcile",
            Job::Accept { .. } => "accept",
            Job::ArtReview { .. } => "art-review",
            Job::SubmitLocal { .. } => "submit-local",
        },
        Command::Cast { action } => match action {
            CastAction::Gallery { .. } => "gallery",
            CastAction::SheetChroma { .. } => "sheet-chroma",
            CastAction::ReferencePlan { .. } => "reference-plan",
            CastAction::ApprovalPacket { .. } => "approval-packet",
            CastAction::HumanApprove { .. } => "human-approve",
            CastAction::Register { .. } => "register",
            CastAction::Review { .. } => "review",
            CastAction::List => "list",
        },
        Command::Reference { action } => match action {
            RefAction::Add { .. } => "add",
            RefAction::Rekey { .. } => "rekey",
            RefAction::Override { .. } => "override",
            RefAction::List => "list",
        },
        Command::Text { action } => match action {
            TextAction::Set { .. } => "set",
            TextAction::Import { .. } => "import",
        },
        Command::Mcp {
            action: McpAction::Serve { .. },
        } => "serve",
        _ => return None,
    })
}

pub(crate) struct RunLog {
    root: PathBuf,
    command: &'static str,
    action: Option<&'static str>,
    run_id: String,
    start: Instant,
}

impl RunLog {
    pub(crate) fn start(root: &Path, command: &Command) -> Self {
        let log = Self {
            root: root.to_path_buf(),
            command: command_name(command),
            action: command_action(command),
            run_id: format!(
                "{}-{}",
                std::process::id(),
                OffsetDateTime::now_utc().unix_timestamp_nanos()
            ),
            start: Instant::now(),
        };
        log.write("DEBUG", "Dispatching command", None, None);
        log
    }

    pub(crate) fn finish(&self, status: Status, diagnostic: Option<&Value>) {
        let (level, message) = status.summary();
        self.write(level, message, Some(status), diagnostic);
    }

    fn write(
        &self,
        level: &str,
        message: &str,
        status: Option<Status>,
        diagnostic: Option<&Value>,
    ) {
        let ts = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        let mut row = json!({
            "ts":ts,"level":level,"message":message,"component":"cli","command":self.command,
            "run_id":self.run_id,"elapsed_ms":self.start.elapsed().as_millis() as u64,
            "exit_code":status.map(|v| v as u8)
        });
        if let Some(action) = self.action {
            row["action"] = json!(action);
        }
        if let Some(diagnostic) = diagnostic {
            row["diagnostic"] = diagnostic.clone();
        }
        let line = row.to_string();
        if !matches!(self.command, "install-skills" | "storage-report")
            && self.root.join("project.json").is_file()
            && append_log(&self.root, &line).is_err()
        {
            eprintln!("Could not write the project log.");
        }
        if matches!(level, "ERROR" | "WARNING") {
            eprintln!("{line}");
        }
    }
}

fn file_size(path: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_file() => Ok(Some(info.len())),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected a regular log file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn append_log(root: &Path, line: &str) -> io::Result<()> {
    let dir = root.join("logs");
    fs::create_dir_all(&dir)?;
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected a regular log directory",
        ));
    }
    let lock = dir.join(".builder-log.lock");
    file_size(&lock)?;
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    guard.lock()?;

    let active = dir.join("builder.jsonl");
    if file_size(&active)?
        .is_some_and(|size| size.saturating_add(line.len() as u64 + 1) > LOG_LIMIT)
    {
        let oldest = dir.join(format!("builder.{ARCHIVES}.jsonl"));
        if file_size(&oldest)?.is_some() {
            fs::remove_file(oldest)?;
        }
        for generation in (1..ARCHIVES).rev() {
            let source = dir.join(format!("builder.{generation}.jsonl"));
            if file_size(&source)?.is_some() {
                fs::rename(
                    source,
                    dir.join(format!("builder.{}.jsonl", generation + 1)),
                )?;
            }
        }
        fs::rename(&active, dir.join("builder.1.jsonl"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(active)?;
    writeln!(file, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unresolved_submissions_keep_their_status_over_nested_io_errors() {
        let io = || io::Error::new(io::ErrorKind::TimedOut, "The provider response timed out");
        let io_error = anyhow::Error::new(io());
        let unresolved = anyhow::Error::new(io()).context(builder_host::UnresolvedSubmission);
        assert_eq!(Status::from_error(&io_error) as u8, 6);
        assert_eq!(Status::from_error(&unresolved) as u8, 7);
    }
}
