use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use crate::{Approval, project::Project, safety, setup::run, ui, work};

fn removal_names(project: &Project, mut names: Vec<String>) -> Result<Vec<String>> {
    if names.is_empty() {
        let choices = project
            .workspaces
            .iter()
            .filter(|ws| !ws.current && ws.name != "trunk")
            .map(ui::choice)
            .collect();
        names = ui::pick("Remove", choices, true)?;
    }
    names
        .iter()
        .map(|name| project.workspace_name(name))
        .collect()
}

pub fn remove(names: Vec<String>, approval: Approval) -> Result<()> {
    ensure!(
        !approval.force || !names.is_empty(),
        "--force requires explicit workspace names"
    );
    let project = Project::discover()?;
    project.check_layout()?;
    let names = removal_names(&project, names)?;
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    let mut review = Vec::new();
    for name in &names {
        ensure!(name != "trunk", "trunk is protected");
        ensure!(seen.insert(name), "duplicate target: {name}");
        let path = project.workspace(name)?;
        ensure!(
            path != project.caller,
            "cannot remove the current workspace"
        );
        ensure!(
            !path.join(".git").is_dir(),
            "refusing embedded Git repository: {name}"
        );
        let checkout = safety::pristine(path)?;
        review.push(format!(
            "{name}  {}  ·  parent {:.12}",
            path.display(),
            checkout.parents[0]
        ));
        targets.push((name, path, checkout));
    }
    if !approval.authorize_plan(ui::Plan {
        warning: Some("Stop other writers before removal."),
        preview_note: "Live checkout checks pending. No changes made.",
        ..ui::Plan::new("Delete workspace directories and files", &review)
    })? {
        return Ok(());
    }
    for (_, path, checkout) in &targets {
        safety::recheck(path, checkout)?;
    }
    for (name, path, checkout) in targets {
        remove_one(&project.root, name, path, &checkout)?;
    }
    Ok(())
}

fn remove_one(root: &Path, name: &str, path: &Path, checkout: &safety::Checkout) -> Result<()> {
    work::hook(root, "before-remove", name)?;
    let fresh = Project::discover()?;
    fresh.check_layout()?;
    ensure!(
        fresh.workspace(name)? == path && !path.join(".git").is_dir(),
        "workspace changed: {name}"
    );
    safety::recheck(path, checkout)?;
    run(root, &["workspace", "remove", "--", name])?;
    let updated = Project::inspect(root)?;
    ensure!(
        !path.try_exists()?
            && !path.is_symlink()
            && !updated.workspaces.iter().any(|ws| ws.name == name),
        "incomplete removal of {name}; inspect {}",
        path.display()
    );
    println!("Removed {name}");
    work::hook(root, "after-remove", name).with_context(|| format!("{name} was already removed"))
}
