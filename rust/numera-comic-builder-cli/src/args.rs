use clap::{Parser, Subcommand};
use std::path::PathBuf;
#[derive(Parser)]
#[command(
    name = "numera-comic-builder",
    version,
    about = "Adapt a novel with a host agent, letter original art and export paired editions."
)]
pub struct Cli {
    #[arg(long, global = true, default_value = ".")]
    pub project: PathBuf,
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub cmd: Command,
}
#[derive(Subcommand)]
pub enum Command {
    Init {
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "manga")]
        style: String,
        #[arg(long, default_value = "rtl")]
        direction: String,
    },
    Import {
        #[arg(long)]
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        first: usize,
        #[arg(long)]
        last: Option<usize>,
    },
    Ocr {
        #[arg(long)]
        receipt: PathBuf,
    },
    Inspect,
    Doctor,
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    Cast {
        #[command(subcommand)]
        action: CastAction,
    },
    Reference {
        #[command(subcommand)]
        action: RefAction,
    },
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
    Compose {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Build {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Resume {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Text {
        #[command(subcommand)]
        action: TextAction,
    },
    Review {
        #[arg(long)]
        book: Option<PathBuf>,
        #[arg(long)]
        reviewer: Option<String>,
        #[arg(long)]
        decision: Option<String>,
        #[arg(long)]
        evidence: Option<PathBuf>,
    },
    Repair {
        #[arg(long)]
        finding: String,
        #[arg(long)]
        worker: String,
        #[arg(long)]
        book: Option<PathBuf>,
    },
    Verify {
        #[arg(long)]
        book: Option<PathBuf>,
    },
    Export {
        #[arg(long)]
        book: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value = "lettered")]
        edition: String,
        #[arg(long, default_value = "max")]
        quality: String,
        #[arg(long)]
        kind: Option<String>,
    },
    DeviceCheck {
        #[arg(long)]
        clean: PathBuf,
        #[arg(long)]
        lettered: PathBuf,
        #[arg(long)]
        mask: PathBuf,
        #[arg(long, default_value = "auto")]
        device: String,
    },
    VerifyPlugins {
        #[arg(long, default_value = ".")]
        source: PathBuf,
    },
    Install {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    Update {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    Uninstall {
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
}
#[derive(Subcommand)]
pub enum RefAction {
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
    /// Assemble the current verified originals into a native-size grayscale page.
    AssemblePage {
        #[arg(long)]
        plan: String,
    },
    Prepare {
        #[arg(long)]
        request: PathBuf,
    },
    List,
    Payload {
        #[arg(long)]
        job: String,
    },
    Reconcile {
        #[arg(long)]
        job: String,
        #[arg(long)]
        observation: PathBuf,
    },
    Accept {
        #[arg(long)]
        job: String,
        #[arg(long)]
        receipt: PathBuf,
        #[arg(long)]
        original: PathBuf,
    },
    SubmitLocal {
        #[arg(long)]
        job: String,
        #[arg(long)]
        endpoint: String,
    },
}
#[derive(Subcommand)]
pub enum TextAction {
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
    Import {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        changes: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum McpAction {
    Serve {
        #[arg(long)]
        export_root: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum CastAction {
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
    Register {
        #[arg(long)]
        sheet: PathBuf,
    },
    Review {
        #[arg(long)]
        receipt: PathBuf,
    },
    List,
}
