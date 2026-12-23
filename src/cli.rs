//! CLI definition. Preview-by-default: mutation requires `--apply`.

use clap::{Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

#[derive(Parser, Debug)]
#[command(
    name = "devtrim",
    author = "Marcus Neves",
    version,
    about = "Developer-machine disk hygiene: measure, classify, trim — safely.",
    long_about = None,
    after_help = "Examples:\n  devtrim                           open the interactive interface\n  devtrim scan                      preview every category; nothing changes\n  devtrim clean                     preview every actionable category; nothing changes\n  devtrim clean caches              preview one category\n  devtrim clean caches --apply      ask, then move exactly the previewed items to the Trash\n  devtrim explain ~/Library/Caches  why a path is or is not offered\n  devtrim history                   what earlier applies changed\n  devtrim scan --json               one JSON document for scripts"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Apply the exact previewed actions; can delete data (clean except leftovers, purge, trash-empty, optimize)
    #[arg(long, global = true)]
    pub apply: bool,

    /// Accept data-loss risk and skip y/N prompts; non-TTY y/N plans need it, typed-size plans need --yolo
    #[arg(short = 'y', long, global = true)]
    pub yes: bool,

    /// Accept data-loss risk and skip all interactive prompts, typed-size confirmations included; operation acknowledgments such as --confirm still apply (cleanup commands only)
    #[arg(long, global = true)]
    pub yolo: bool,

    /// Permanently delete instead of moving filesystem targets to Trash (filesystem cleanup and `scan` previews only)
    #[arg(long, global = true)]
    pub shred: bool,

    /// Emit one machine-readable JSON document
    #[arg(long, global = true)]
    pub json: bool,

    /// Replace configured/default scan roots
    #[arg(long = "root", global = true)]
    pub roots: Vec<String>,

    /// Require the fresh apply scan to match this exact SHA-256 preview plan digest (requires --apply)
    #[arg(long = "expect-digest", global = true, value_name = "SHA256")]
    pub expect_digest: Option<String>,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    // Listed in the order a cleanup runs: preview and clean, then the
    // reports, then maintenance and utilities. `--help` shows this order.
    /// Read-only report of every reclaimable category with sizes and risk
    Scan {
        /// List every finding instead of the largest few in each category
        #[arg(long)]
        all: bool,
    },
    /// Clean all actionable categories (default) or one named category
    Clean {
        /// all (default) | caches | node-modules | artifacts | simulators | xcode | docker | toolchains | installers | agents | leftovers
        #[arg(value_enum)]
        target: Option<CleanTarget>,
    },
    /// Remove stale node_modules and build artifacts across projects, largest first (Trash unless --shred)
    Purge,
    /// Build a goal-based least-regret plan to reclaim SIZE (e.g. 20GiB) across authorized categories
    Free {
        /// Target space to reclaim (e.g. 20GiB, 5GB, 500MB)
        #[arg(
            value_name = "SIZE",
            value_parser = crate::volume::parse_size,
            allow_hyphen_values = true
        )]
        size: crate::volume::ByteSize,
    },
    /// Purge macOS Trash permanently; requires --apply and --confirm=<gb>
    TrashEmpty {
        /// Approximate Trash size in GB as acknowledgment (e.g. --confirm=14)
        #[arg(long = "confirm")]
        confirm_gb: Option<u64>,
        /// List only items devtrim itself moved to the Trash, recognized by
        /// its journal; preview-only, so it refuses --apply
        #[arg(long = "only-devtrim")]
        only_devtrim: bool,
    },
    /// Say why a path is or is not offered: its protection and every finding that covers it (report-only)
    Explain {
        /// Path to explain, relative to the current directory; its last component is not followed
        path: std::path::PathBuf,
    },
    /// Show recent apply results from the local write-ahead journal
    History {
        /// Maximum entries to show (default 20, clamped to 1..=1000)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Open the interactive terminal interface
    Tui,
    /// Explore disk usage interactively, largest first; never deletes anything
    Analyze {
        /// Directory to start from (default: your home directory)
        path: Option<String>,
    },
    /// Show the largest directories one and two levels below scan roots
    Largest {
        /// Number of entries to show (clamped 1..=100)
        #[arg(long)]
        top: Option<usize>,
    },
    /// Find large directories under scan roots not covered by any cleanup category (report-only)
    Suggest {
        /// Maximum entries to show (default: 15, clamped to 1..=100)
        #[arg(long)]
        top: Option<usize>,
    },
    /// Show disk growth deltas, category spikes, and days-until-full runway (report-only unless --record)
    Growth {
        /// Comparison window in days (default: 7, clamped to 1..=365)
        #[arg(long, default_value_t = 7)]
        since: u32,
        /// Append the current scan snapshot to ~/.local/state/devtrim/snapshots.jsonl
        #[arg(long)]
        record: bool,
    },
    /// List local APFS / Time Machine snapshots with owner attribution (report-only)
    Snapshots,
    /// Read-only machine vitals: load, memory, disk, battery, thermals, processes
    Status {
        /// Refresh continuously in a live dashboard until you press q
        #[arg(long)]
        watch: bool,
    },
    /// Show free space on the home folder's volume (report-only)
    Disk {
        /// Print only a warning, and only when free space is below SIZE
        /// (e.g. 20GiB, 500MB, 1.5T; K/M/G/T are powers of 1024)
        #[arg(
            long,
            value_name = "SIZE",
            value_parser = crate::volume::parse_size,
            allow_hyphen_values = true
        )]
        warn_below: Option<crate::volume::ByteSize>,
    },
    /// Create a private, offline HTML disk inventory and category-preview dashboard
    Dashboard {
        /// Directory to map (default: your home directory)
        path: Option<std::path::PathBuf>,
        /// New HTML file to create; an existing file is never overwritten
        #[arg(long)]
        output: Option<std::path::PathBuf>,
        /// Generate the snapshot without opening the default browser
        #[arg(long)]
        no_open: bool,
    },
    /// List each repository's linked worktrees with their sizes (report-only)
    Worktrees,
    /// Measure WhatsApp data and Screen Studio projects; never deletes anything
    AppStorage,
    /// Show large iCloud Drive files and their locally allocated storage
    Icloud,
    /// List files named for an app's exact bundle identifier (report-only)
    Uninstall {
        /// Application name or bundle path (e.g. AltTab, "Visual Studio Code")
        app: String,
    },
    /// Run macOS maintenance tasks: caches the system rebuilds on demand
    Optimize {
        /// Task to run; repeatable. Default: every task
        #[arg(long = "task")]
        tasks: Vec<String>,
    },
    /// Print a shell completion script
    Completions {
        /// Shell to generate for: bash, zsh or fish
        #[arg(value_parser = completion_shell)]
        shell: Shell,
    },
    /// Print the devtrim man page in roff format
    Manpage,
    /// Run the native MCP server over stdio (JSON-RPC 2.0) for coding agents
    Mcp {
        /// Explicitly authorize the `apply` MCP tool to execute reviewed plans
        /// (off by default: MCP stays strictly read-only unless opted in)
        #[arg(long)]
        allow_apply: bool,
        /// Omit the duplicate JSON text on successful calls. Requires a client
        /// that reads structuredContent. Errors still include text.
        #[arg(long)]
        structured_only: bool,
    },
    /// Print the bundled coding-agent SKILL.md reference
    Skill,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CleanTarget {
    All,
    Caches,
    NodeModules,
    Artifacts,
    Simulators,
    Xcode,
    Docker,
    Toolchains,
    Installers,
    Agents,
    Leftovers,
}

impl CleanTarget {
    pub(crate) fn into_target(self) -> Option<Target> {
        match self {
            Self::All => None,
            Self::Caches => Some(Target::Caches),
            Self::NodeModules => Some(Target::NodeModules),
            Self::Artifacts => Some(Target::Artifacts),
            Self::Simulators => Some(Target::Simulators),
            Self::Xcode => Some(Target::Xcode),
            Self::Docker => Some(Target::Docker),
            Self::Toolchains => Some(Target::Toolchains),
            Self::Installers => Some(Target::Installers),
            Self::Agents => Some(Target::Agents),
            Self::Leftovers => Some(Target::Leftovers),
        }
    }

    pub(crate) fn as_str(&self) -> &'static str {
        self.into_target().map_or("clean", |target| target.as_str())
    }
}

impl Target {
    /// The category's name, which is also its `clean` argument: one table,
    /// each operation's own `Op::name`.
    pub(crate) fn as_str(&self) -> &'static str {
        crate::ops::for_target(*self).name()
    }
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Caches,
    NodeModules,
    Artifacts,
    Simulators,
    Xcode,
    Docker,
    Toolchains,
    Installers,
    Agents,
    Leftovers,
}

fn completion_shell(value: &str) -> Result<Shell, String> {
    match value {
        "bash" => Ok(Shell::Bash),
        "zsh" => Ok(Shell::Zsh),
        "fish" => Ok(Shell::Fish),
        _ => Err("supported shells: bash, zsh, fish".into()),
    }
}
