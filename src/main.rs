mod extras;
mod migrate;
mod project;
mod removal;
mod repair;
mod safety;
mod setup;
mod ui;
mod work;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use clap::{CommandFactory, Parser, Subcommand};
use project::Project;

#[derive(Parser)]
#[command(
    name = "jw",
    version,
    about = "Manage Jujutsu workspaces from a single project root"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(clap::Args, Clone, Copy, Default)]
struct Approval {
    /// Print the proposed changes without making them
    #[arg(long, short = 'n')]
    dry_run: bool,
    /// Skip confirmation, never safety checks
    #[arg(long)]
    force: bool,
}

#[derive(Subcommand)]
enum Action {
    /// Clone a Git repository into a new managed project
    Clone {
        source: String,
        directory: Option<PathBuf>,
    },
    /// Convert a clean Git or jj checkout into a managed project (experimental)
    ///
    /// Review the migration plan and confirm in the same view. A backup is made
    /// before conversion. Use --dry-run to print the plan without a prompt.
    Migrate {
        #[command(flatten)]
        approval: Approval,
    },
    /// Install or repair the project-local agent skill
    AgentSkill {
        /// Print the bundled skill without installing it
        #[arg(long, conflicts_with_all = ["dir", "replace", "dry_run", "force"])]
        print: bool,
        /// Install in this skill directory instead of both project directories
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Allow replacing modified skills after confirmation
        #[arg(long)]
        replace: bool,
        #[command(flatten)]
        approval: Approval,
    },
    /// Create a colocated workspace on trunk() or a single parent revision
    Add {
        name: Option<String>,
        #[arg(short = 'r', long)]
        revision: Option<String>,
        /// Fetch before resolving the parent
        #[arg(long)]
        fetch: bool,
    },
    /// Print a workspace path, prompting with skim if no name is given
    Switch { name: Option<String> },
    /// Snapshot and show live changes in one workspace or all workspaces
    #[command(visible_alias = "st")]
    Status {
        name: Option<String>,
        /// Browse refreshed workspaces in the terminal
        #[arg(short, long)]
        tui: bool,
    },
    /// Print the current workspace, a named workspace, or the project root
    Root {
        #[arg(long, conflicts_with = "name")]
        project: bool,
        #[arg(long)]
        name: Option<String>,
    },
    /// List workspaces without snapshotting edits
    ///
    /// State reflects the last snapshot known to jj. Use `jw status` to include live edits.
    #[command(visible_alias = "ls")]
    List {
        /// Print machine-readable workspace records
        #[arg(long)]
        json: bool,
        /// Browse workspace details in an interactive terminal
        #[arg(short, long, conflicts_with = "json")]
        tui: bool,
    },
    /// Remove named workspaces or select them interactively
    #[command(visible_alias = "rm")]
    Remove {
        names: Vec<String>,
        #[command(flatten)]
        approval: Approval,
    },
    /// Fetch and refresh the clean reference workspace, without moving tasks
    #[command(visible_alias = "u")]
    Update,
    /// Forget a missing workspace without deleting files
    Forget {
        name: String,
        #[command(flatten)]
        approval: Approval,
    },
    /// Repair a workspace name to match its existing directory
    Rename {
        name: String,
        #[command(flatten)]
        approval: Approval,
    },
    /// Explicitly update stale files in a named workspace
    UpdateStale {
        name: String,
        #[command(flatten)]
        approval: Approval,
    },
    /// Print shell functions so switch can change the parent directory
    Init {
        shell: extras::Shell,
        /// Wrap only jw, leaving the jj command alone
        #[arg(long)]
        no_jj_wrapper: bool,
    },
    /// Print shell completions
    Completion { shell: extras::Shell },
    /// Generate man pages in a new directory
    Man { directory: PathBuf },
    /// Check the managed layout without making repairs
    Doctor,
}

fn jj(dir: &Path) -> Command {
    let mut cmd = Command::new("jj");
    cmd.current_dir(dir)
        .args(["--no-pager", "--color", "never"]);
    cmd
}

fn query(dir: &Path, args: &[&str]) -> Result<String> {
    let output = jj(dir)
        .arg("--ignore-working-copy")
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .context("could not run jj")?;
    ensure!(
        output.status.success(),
        "jj {} failed in {}",
        args[0],
        dir.display()
    );
    let mut text = String::from_utf8(output.stdout)?;
    if text.ends_with('\n') {
        text.pop();
    }
    Ok(text)
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Action::Clone { source, directory } => setup::clone(&source, directory)?,
        Action::Add {
            name,
            revision,
            fetch,
        } => work::add(name, revision, fetch)?,
        Action::Switch { name } => work::switch(name)?,
        Action::Status { name, tui } => work::status(name, tui)?,
        Action::Migrate { approval } => migrate::migrate(approval)?,
        Action::AgentSkill {
            print,
            dir,
            replace,
            approval,
        } => setup::agent_skill(print, dir, replace, approval)?,
        Action::Root { project, name } => {
            let layout = Project::discover()?;
            let path = if project {
                &layout.root
            } else if let Some(name) = name {
                layout.workspace(&name)?
            } else {
                &layout.caller
            };
            println!("{}", path.display());
        }
        Action::List { json, tui } => {
            let layout = Project::discover()?;
            if tui {
                ui::require_tui()?;
                ui::browse(layout, &[])?;
            } else {
                layout.list(json)?;
            }
        }
        Action::Remove { names, approval } => removal::remove(names, approval)?,
        Action::Update => work::update()?,
        Action::Forget { name, approval } => repair::forget(&name, approval)?,
        Action::UpdateStale { name, approval } => repair::update_stale(&name, approval)?,
        Action::Rename { name, approval } => repair::rename(&name, approval)?,
        Action::Init {
            shell,
            no_jj_wrapper,
        } => shell.init(no_jj_wrapper),
        Action::Completion { shell } => shell.completion(Cli::command()),
        Action::Man { directory } => {
            std::fs::create_dir(&directory)?;
            clap_mangen::generate_to(Cli::command(), directory)?;
        }
        Action::Doctor => {
            let root = ui::progress("Checking workspace paths and configuration", || {
                let layout = Project::discover()?;
                layout.check()?;
                ensure!(
                    setup::alias_is_installed(&layout.root)?,
                    "aliases.ws is missing or conflicts with jj ws"
                );
                Ok(layout.root)
            })?;
            ui::healthy(&root);
        }
    }
    Ok(())
}
