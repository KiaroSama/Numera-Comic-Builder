use clap::{Parser, Subcommand};
use std::path::PathBuf;
#[derive(Parser)]
#[command(
    name = "numera-comic-builder",
    version,
    about = "Build a comic from a novel with a host agent, then letter and export paired editions."
)]
pub struct Cli {
    /// Book directory (default .). For install-skills, specify the host workspace explicitly.
    #[arg(long, global = true)]
    pub project: Option<PathBuf>,
    /// Write compact JSON for commands that return a result.
    #[arg(long, global = true)]
    pub json: bool,
    /// Select local compute for capability discovery and exact pixel comparison.
    #[arg(long, global = true, default_value = "auto", value_parser = ["auto", "cpu", "gpu"])]
    pub device: String,
    #[command(subcommand)]
    pub cmd: Command,
}
#[derive(Subcommand)]
pub enum Command {
    /// Create a book project.
    Init {
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "manga")]
        style: String,
        #[arg(long, default_value = "rtl")]
        direction: String,
    },
    /// Index the selected pages of a source file.
    Import {
        #[arg(long)]
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        first: usize,
        #[arg(long)]
        last: Option<usize>,
    },
    /// Apply a reviewed OCR receipt to the source index.
    Ocr {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Read the current project, source and book state.
    Inspect {
        /// Select a composed book directory (default PROJECT/book).
        #[arg(long)]
        book: Option<PathBuf>,
    },
    /// Report runtime capabilities and host requirements.
    Doctor,
    /// Report project storage by asset category without changing retained files.
    StorageReport,
    /// Compare optional fact-to-panel judgments with current scene evidence.
    SceneReport {
        #[arg(long)]
        storyboard: PathBuf,
        #[arg(long)]
        reviews: Option<PathBuf>,
    },
    /// Serve project inspection and book verification over stdio.
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    /// Plan reference coverage, register character sheets and record reviews.
    Cast {
        #[command(subcommand)]
        action: CastAction,
    },
    /// Add or list original character reference images.
    Reference {
        #[command(subcommand)]
        action: RefAction,
    },
    /// Prepare the adaptation or check its coverage and storyboard.
    Plan {
        #[arg(long, conflicts_with_all = ["storyboard", "beat_brief"])]
        manifest: Option<PathBuf>,
        /// Validate essential beats, scene references and panel-level approvals.
        #[arg(long, conflicts_with = "beat_brief")]
        storyboard: Option<PathBuf>,
        /// Prepare a source-grounded Inkstone beat brief for the host.
        #[arg(long)]
        beat_brief: Option<PathBuf>,
    },
    /// Prepare and track image jobs, then assemble accepted page art.
    Jobs {
        #[command(subcommand)]
        action: Job,
    },
    /// Assemble reviewed model PNGs at native scale and write a composition manifest.
    Layout {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Render and verify the clean and lettered editions.
    Compose {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Compose and verify a book, then report its review status.
    Build {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Continue a book build and check whether its review is current.
    Resume {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Edit dialogue, captions and sound effects in a composition manifest.
    Text {
        #[command(subcommand)]
        action: TextAction,
    },
    /// Read or record an editorial decision for the current book.
    Review {
        #[arg(long)]
        book: Option<PathBuf>,
        #[arg(long, requires_all = ["decision", "evidence"])]
        reviewer: Option<String>,
        #[arg(long, requires_all = ["reviewer", "evidence"], value_parser = builder_delivery::REVIEW_DECISIONS)]
        decision: Option<String>,
        #[arg(long, requires_all = ["decision", "reviewer"])]
        evidence: Option<PathBuf>,
    },
    /// Record a repair assignment for an editorial finding.
    Repair {
        #[arg(long)]
        finding: String,
        #[arg(long)]
        worker: String,
        #[arg(long)]
        book: Option<PathBuf>,
    },
    /// Check page pairs, text masks and recorded file digests.
    Verify {
        #[arg(long)]
        book: Option<PathBuf>,
    },
    /// Write an edition or a book bundle.
    Export {
        #[arg(long)]
        book: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        /// Select clean or lettered for single-edition formats.
        #[arg(long, default_value = "lettered")]
        edition: String,
        /// Select PDF quality (low, medium, high, lossless or max).
        #[arg(long, default_value = "max")]
        quality: String,
        /// Pick editable, png or webtoon for a .zip output. Bundles include both editions.
        #[arg(long)]
        kind: Option<String>,
    },
    /// Compare the clean and lettered pixels outside the text mask.
    DeviceCheck {
        #[arg(long)]
        clean: PathBuf,
        #[arg(long)]
        lettered: PathBuf,
        #[arg(long)]
        mask: PathBuf,
    },
    /// Validate the packaged manifests and skill files.
    VerifyPlugins {
        #[arg(long, default_value = ".")]
        source: PathBuf,
    },
    /// Copy only the five skill folders into an existing host workspace.
    InstallSkills {
        #[arg(long, default_value = ".")]
        source: PathBuf,
        #[arg(long, value_parser = ["claude","codex","cursor","kiro","cline","hermes","opencode","antigravity","copilot","vscode","pi","gemini","openclaw"])]
        client: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Install the portable binary and skills.
    Install {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Update a managed installation.
    Update {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove the files owned by a managed installation.
    Uninstall {
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
}
#[derive(Subcommand)]
pub enum RefAction {
    /// Register an original character image for a role and story range.
    Add {
        #[arg(long)]
        character: String,
        #[arg(long)]
        input: PathBuf,
        #[arg(long, default_value = "identity")]
        role: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        until: Option<String>,
        #[arg(long)]
        locked: bool,
    },
    /// Move legacy registrations to an unused character ID without replacing the images.
    Rekey {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
    },
    /// Record a human-approved identity exception for the exact drawing request.
    Override {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        human_id: String,
        #[arg(long)]
        reason: String,
    },
    /// List the original character image references registered in this project.
    List,
}
#[derive(Subcommand)]
pub enum Job {
    /// Resolve a named TT_AutoManga layout at the requested native dimensions.
    LayoutTemplate {
        #[arg(long)]
        template: String,
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
        #[arg(long, default_value = "rtl")]
        direction: String,
    },
    /// Export a prepared shot's external adapter brief.
    Brief {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        dialect: String,
    },
    /// Inspect cast requirements and the provider's capacity without reserving jobs.
    PreflightPage {
        #[arg(long)]
        spec: PathBuf,
    },
    /// Record whole-page or split panel requests without dropping any references.
    PreparePage {
        #[arg(long)]
        spec: PathBuf,
    },
    /// Resolve and recheck original artifacts for a prepared page.
    PageAssets {
        #[arg(long)]
        plan: String,
    },
    /// Assemble verified originals at native size in grayscale, or RGB when the page plan sets preserve_color.
    AssemblePage {
        #[arg(long)]
        plan: String,
    },
    /// Validate an image request and reserve its job.
    Prepare {
        #[arg(long)]
        request: PathBuf,
    },
    /// Register or update the project owner's persistent image budget.
    ConfigureBudget {
        #[arg(long)]
        spec: PathBuf,
    },
    /// Show the registered book, budget revision and accounted attempts.
    BudgetStatus,
    /// List the recorded image jobs and their current states.
    List,
    /// Write the prepared provider request for an image job.
    Payload {
        #[arg(long)]
        job: String,
    },
    /// Record a provider observation for the matching image attempt.
    Reconcile {
        #[arg(long)]
        job: String,
        #[arg(long)]
        observation: PathBuf,
    },
    /// Verify a delivery receipt and retain the original image for this job.
    Accept {
        #[arg(long)]
        job: String,
        #[arg(long)]
        receipt: PathBuf,
        #[arg(long)]
        original: PathBuf,
    },
    /// Bind observed panel edges and acting beats to an accepted original.
    ArtReview {
        #[arg(long)]
        job: String,
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Submit a prepared image job to the configured local endpoint.
    SubmitLocal {
        #[arg(long)]
        job: String,
        #[arg(long)]
        endpoint: String,
    },
}
#[derive(Subcommand)]
pub enum TextAction {
    /// Replace the text in one lettering region.
    Set {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        page: String,
        #[arg(long)]
        region: String,
        #[arg(long)]
        text: String,
    },
    /// Apply a batch of lettering changes from a JSON file.
    Import {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        changes: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum McpAction {
    /// Start MCP for the selected project with read-only tools by default.
    Serve {
        /// Allow export under this existing directory inside the project.
        #[arg(long)]
        export_root: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum CastAction {
    /// Write an offline review gallery for the current cast approval packet.
    Gallery {
        #[arg(long)]
        scope: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Check visible chroma in a PNG before registering a character sheet.
    SheetChroma {
        #[arg(long)]
        image: PathBuf,
    },
    /// Check the supplied images and identify which of the six views still need art.
    ReferencePlan {
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Show the exact current reference images and approval digest for a selected cast.
    ApprovalPacket {
        #[arg(long)]
        scope: PathBuf,
    },
    /// Record the human operator's explicit decision for a matching packet.
    HumanApprove {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Register a character sheet for a cast member.
    Register {
        #[arg(long)]
        sheet: PathBuf,
    },
    /// Record the review of a registered cast sheet.
    Review {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// List the cast members and their registered sheets.
    List,
}

#[cfg(test)]
mod tests {
    use super::{CastAction, Cli, Command as CliCommand};
    use clap::{Command, CommandFactory, Parser};

    #[test]
    fn approved_studies_cli_contract() {
        let gallery = Cli::try_parse_from([
            "builder",
            "cast",
            "gallery",
            "--scope",
            "scope.json",
            "--output",
            "gallery.html",
        ])
        .unwrap();
        assert!(matches!(
            gallery.cmd,
            CliCommand::Cast {
                action: CastAction::Gallery { .. }
            }
        ));
        assert!(
            Cli::try_parse_from(["builder", "cast", "gallery", "--scope", "scope.json"]).is_err()
        );
        assert!(matches!(
            Cli::try_parse_from(["builder", "storage-report"])
                .unwrap()
                .cmd,
            CliCommand::StorageReport
        ));
    }

    #[test]
    fn assembly_help_contract() {
        let root = Cli::command();
        let help = root
            .find_subcommand("jobs")
            .unwrap()
            .find_subcommand("assemble-page")
            .unwrap()
            .get_about()
            .unwrap()
            .to_string();
        assert!(help.contains("grayscale"));
        assert!(help.contains("preserve_color"));
    }

    #[test]
    fn public_commands_explain_their_actions_in_help() {
        fn check_children(command: &Command) {
            for child in command.get_subcommands() {
                assert!(
                    child.get_about().is_some(),
                    "Missing help for {} {}",
                    command.get_name(),
                    child.get_name()
                );
                check_children(child);
            }
        }
        check_children(&Cli::command());
    }
}
