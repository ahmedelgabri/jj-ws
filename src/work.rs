use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::project::{Project, RESERVED, resolve};
use crate::{jj, query, setup::run, ui};

pub fn create(root: &Path, name: &str, base: &str) -> Result<()> {
    let destination = root.join(name);
    run(
        root,
        &[
            "workspace",
            "add",
            "--sparse-patterns",
            "full",
            "--colocate",
            "--name",
            name,
            "-r",
            base,
            destination
                .to_str()
                .context("workspace path is not UTF-8")?,
        ],
    )
}

pub fn hook(root: &Path, event: &str, name: &str) -> Result<()> {
    let template = format!(r#"if(name == "jj-ws.{event}", json(value))"#);
    let value = query(root, &["config", "list", "--repo", "-T", &template])?;
    if value.is_empty() {
        return Ok(());
    }
    let args: Vec<String> = serde_json::from_str(&value)
        .with_context(|| format!("jj-ws.{event} must be an array of strings"))?;
    let program = args.first().context("empty hook command")?;
    let path = root.join(name);
    let cwd = match event {
        "after-add" | "before-remove" => &path,
        _ => root,
    };
    let output = Command::new(program)
        .args(&args[1..])
        .current_dir(cwd)
        .env("JW_ROOT", root)
        .env("JW_PATH", path.as_os_str())
        .env("JW_NAME", name)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("cannot run jj-ws.{event}"))?;
    io::stderr().write_all(&output.stdout)?;
    ensure!(output.status.success(), "jj-ws.{event} failed");
    Ok(())
}

pub fn valid_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.trim() == name
            && !name.starts_with(['.', '-'])
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control)
            && name != RESERVED,
        "invalid or reserved workspace name: {name:?}"
    );
    Ok(())
}

fn available(project: &Project, name: &str) -> Result<()> {
    valid_name(name)?;
    let path = project.root.join(name);
    ensure!(
        !project.workspaces.iter().any(|ws| ws.name == name)
            && !path.is_symlink()
            && !path.try_exists()?,
        "workspace or path already exists: {name}"
    );
    Ok(())
}

fn pick_revision(root: &Path) -> Result<String> {
    #[derive(Deserialize)]
    struct Revision {
        id: String,
        label: String,
    }
    let template = r#"json({"id"=>commit_id,"label"=>stringify(commit_id.short() ++ "  " ++ bookmarks ++ " " ++ working_copies ++ " " ++ description.first_line())}) ++ "\n""#;
    let records = query(
        root,
        &[
            "log",
            "--no-graph",
            "-r",
            "bookmarks() | remote_bookmarks() | working_copies()",
            "-T",
            template,
        ],
    )?;
    let mut choices = vec![("trunk()".to_owned(), "trunk()  ·  default base".to_owned())];
    for line in records.lines() {
        let rev: Revision = serde_json::from_str(line)?;
        choices.push((rev.id, rev.label.escape_debug().to_string()));
    }
    ui::pick_one("Parent", choices)
}

pub fn add(name: Option<String>, revision: Option<String>, fetch: bool) -> Result<()> {
    let project = Project::discover()?;
    project.check_layout()?;
    let interactive = name.is_none();
    let name = match name {
        Some(name) => name,
        None => ui::prompt("New workspace name")?,
    };
    available(&project, &name)?;
    let root = &project.root;
    if fetch {
        run(root, &["git", "fetch"])?;
    }
    let revision = match revision {
        Some(rev) => rev,
        None if interactive => pick_revision(root)?,
        None => "trunk()".to_owned(),
    };
    add_from(root, &name, &revision)
}

fn add_from(root: &Path, name: &str, revision: &str) -> Result<()> {
    let base = resolve(root, revision)?;
    hook(root, "before-add", name)?;
    let fresh = Project::discover()?;
    ensure!(
        fresh.root == root && resolve(root, revision)? == base,
        "project or parent changed"
    );
    fresh.check_layout()?;
    available(&fresh, name)?;
    let dest = root.join(name);
    std::fs::create_dir(&dest).with_context(|| format!("cannot reserve {}", dest.display()))?;
    ui::progress("Creating workspace", || create(root, name, &base))?;
    Project::inspect(root)?.verified(name)?;
    hook(root, "after-add", name)
        .with_context(|| format!("workspace created at {}", dest.display()))?;
    println!("{}", dest.display());
    Ok(())
}

pub fn switch(name: Option<String>) -> Result<()> {
    let project = Project::discover()?;
    let name = match name {
        Some(name) => name,
        None => ui::pick_one(
            "Switch",
            project
                .workspaces
                .iter()
                .filter(|ws| ws.problem.is_none())
                .map(ui::choice)
                .collect(),
        )?,
    };
    let path = project.verified(&name)?;
    println!("{}", path.display());
    Ok(())
}

fn live_status(project: &Project, name: &str) -> Result<String> {
    let path = project.verified(name)?;
    let out = jj(path).arg("status").stderr(Stdio::inherit()).output()?;
    ensure!(out.status.success(), "jj status failed");
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn status(name: Option<String>, tui: bool) -> Result<()> {
    if tui {
        ui::require_tui()?;
    }
    let project = Project::discover()?;
    project.check_root()?;
    if let Some(name) = &name {
        project.workspace(name)?;
    }
    let mut failed = false;
    let mut reports = Vec::new();
    for ws in &project.workspaces {
        if name.as_ref().is_some_and(|n| n != &ws.name) {
            continue;
        }
        match live_status(&project, &ws.name) {
            Ok(report) => reports.push((ws.name.clone(), report)),
            Err(err) => {
                failed = true;
                eprintln!("{}: {err:#}", ws.name.escape_debug());
            }
        }
    }
    show_status(&reports, tui)?;
    ensure!(!failed, "some workspaces could not be inspected");
    Ok(())
}

fn show_status(reports: &[(String, String)], tui: bool) -> Result<()> {
    if tui && !reports.is_empty() {
        let mut live = Project::discover()?;
        live.workspaces
            .retain(|ws| reports.iter().any(|(name, _)| name == &ws.name));
        ensure!(!live.workspaces.is_empty(), "workspace list changed");
        ui::browse(live, reports)?;
    } else {
        for (name, report) in reports {
            println!("{}\n{report}", name.escape_debug());
        }
    }
    Ok(())
}

pub fn update() -> Result<()> {
    use crate::{project::trunk, safety};
    let project = Project::discover()?;
    project.check_layout()?;
    let reference = project.workspace("trunk")?;
    let old = trunk(&project.root)?;
    let checkout = safety::pristine(reference)?;
    ensure!(
        checkout.parents[0] == old,
        "trunk workspace is not on the previous trunk() tip"
    );
    run(&project.root, &["git", "fetch"])?;
    let new = trunk(&project.root)?;
    if new == old {
        println!("trunk is up to date");
        return Ok(());
    }
    let ancestor = query(
        &project.root,
        &[
            "log",
            "--no-graph",
            "-r",
            &format!("{old} & ::{new}"),
            "-T",
            "commit_id",
        ],
    )?;
    ensure!(
        ancestor == old,
        "trunk() did not fast-forward; leaving the checkout alone"
    );
    Project::discover()?.check_layout()?;
    safety::recheck(reference, &checkout)?;
    run(reference, &["new", &new])?;
    println!("Updated trunk to {:.12}", new);
    Ok(())
}
