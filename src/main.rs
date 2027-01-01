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
use clap::{Parser, Subcommand};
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
    /// Convert a Git or jj checkout into a managed project (experimental)
    ///
    /// Review the migration plan and confirm in the same view. A backup is made
    /// before conversion. Keep local work and off-trunk checkouts in current/
    /// alongside a clean trunk/. Staged Git changes are not supported.
    /// Use --dry-run to print the plan without a prompt.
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
    ///
    /// Replace each slash or backslash in NAME with a hyphen. Revisions are unchanged.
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
    #[command(flatten)]
    Repair(repair::Action),
    #[command(flatten)]
    Extra(extras::Action),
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

fn root(project: bool, name: Option<String>) -> Result<()> {
    let layout = Project::discover()?;
    let path = if project {
        &layout.root
    } else if let Some(name) = name {
        layout.workspace(&layout.workspace_name(&name)?)?
    } else {
        &layout.caller
    };
    println!("{}", path.display());
    Ok(())
}

fn list(json: bool, tui: bool) -> Result<()> {
    let layout = Project::discover()?;
    if tui {
        ui::require_tui()?;
        ui::browse(layout, &[])
    } else {
        layout.list(json)
    }
}

fn doctor() -> Result<()> {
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
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Action::Clone { source, directory } => setup::clone(&source, directory),
        Action::Add {
            name,
            revision,
            fetch,
        } => work::add(name, revision, fetch),
        Action::Switch { name } => work::switch(name),
        Action::Status { name, tui } => work::status(name, tui),
        Action::Migrate { approval } => migrate::migrate(approval),
        Action::AgentSkill {
            print,
            dir,
            replace,
            approval,
        } => setup::agent_skill(print, dir, replace, approval),
        Action::Root { project, name } => root(project, name),
        Action::List { json, tui } => list(json, tui),
        Action::Remove { names, approval } => removal::remove(names, approval),
        Action::Update => work::update(),
        Action::Repair(action) => action.run(),
        Action::Extra(action) => action.run(),
        Action::Doctor => doctor(),
    }
}
