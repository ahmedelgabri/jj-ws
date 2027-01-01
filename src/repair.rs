use anyhow::{Context, Result, ensure};

use crate::{
    Approval,
    project::{Project, RESERVED},
    setup::run,
};

#[derive(clap::Args)]
pub struct Target {
    name: String,
    #[command(flatten)]
    approval: Approval,
}

#[derive(clap::Subcommand)]
pub enum Action {
    /// Forget a missing workspace without deleting files
    Forget(Target),
    /// Repair a workspace name to match its existing directory
    Rename(Target),
    /// Explicitly update stale files in a named workspace
    UpdateStale(Target),
}

impl Action {
    pub fn run(self) -> Result<()> {
        match self {
            Self::Forget(target) => forget(&target.name, target.approval),
            Self::Rename(target) => rename(&target.name, target.approval),
            Self::UpdateStale(target) => update_stale(&target.name, target.approval),
        }
    }
}

fn forget(input: &str, approval: Approval) -> Result<()> {
    let project = Project::discover()?;
    let name = project.workspace_name(input)?;
    ensure!(name != "trunk", "trunk is protected");
    let path = project.root.join(&name);
    let check = |project: &Project| -> Result<String> {
        project.check_except(Some(&name))?;
        let ws = project
            .workspaces
            .iter()
            .find(|ws| ws.name == name)
            .context("unknown workspace")?;
        ensure!(
            ws.problem.as_deref() == Some("missing workspace") && ws.path() == path,
            "only a missing workspace can be forgotten"
        );
        Ok(ws.commit.clone())
    };
    let before = check(&project)?;
    if approval.authorize(
        "Forget missing workspace registration",
        &[path.display().to_string()],
    )? {
        ensure!(check(&Project::discover()?)? == before, "workspace changed");
        run(&project.root, &["workspace", "forget", "--", &name])?;
        ensure!(
            !Project::inspect(&project.root)?
                .workspaces
                .iter()
                .any(|ws| ws.name == name),
            "registration remains"
        );
    }
    Ok(())
}

fn update_stale(input: &str, approval: Approval) -> Result<()> {
    let project = Project::discover()?;
    let name = project.workspace_name(input)?;
    project.check_layout()?;
    let path = project.workspace(&name)?;
    if approval.authorize("Update stale working files", &[path.display().to_string()])? {
        let fresh = Project::discover()?;
        fresh.check_layout()?;
        ensure!(
            fresh.workspace(&name)? == path
                && fresh
                    .workspaces
                    .iter()
                    .find(|w| w.name == name)
                    .map(|w| &w.commit)
                    == project
                        .workspaces
                        .iter()
                        .find(|w| w.name == name)
                        .map(|w| &w.commit),
            "workspace changed"
        );
        run(path, &["workspace", "update-stale"])?;
    }
    Ok(())
}

fn rename(input: &str, approval: Approval) -> Result<()> {
    let project = Project::discover()?;
    let name = project.workspace_name(input)?;
    let current = project
        .workspaces
        .iter()
        .find(|ws| ws.current)
        .context("run rename inside the affected child workspace")?;
    ensure!(
        current.name != RESERVED && current.name != "trunk" && name != "trunk",
        "protected workspace"
    );
    // `jj workspace rename` does not move the directory.
    ensure!(
        project.root.join(&name) == project.caller,
        "new name must match the directory"
    );
    let validate = |p: &Project| -> Result<()> {
        p.check_except(Some(&current.name))?;
        ensure!(
            p.caller == project.caller
                && p.workspaces
                    .iter()
                    .any(|ws| ws.current && ws.name == current.name && ws.commit == current.commit)
                && !p.workspaces.iter().any(|ws| ws.name == name),
            "workspace changed or name already in use"
        );
        Ok(())
    };
    validate(&project)?;
    let target = format!("{}: {} -> {name}", project.caller.display(), current.name);
    if approval.authorize("Repair workspace registration", &[target])? {
        validate(&Project::discover()?)?;
        run(&project.caller, &["workspace", "rename", "--", &name])?;
        Project::inspect(&project.root)?.check_layout()?;
    }
    Ok(())
}
