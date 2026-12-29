use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::{Approval, project::trunk, query, safety, setup, ui};

fn inspect(root: &Path) -> Result<bool> {
    let rows = query(
        root,
        &[
            "workspace",
            "list",
            "-T",
            r#"json(current_workspace) ++ "\n""#,
        ],
    )?;
    ensure!(
        rows == "true",
        "migration requires a single active workspace"
    );
    ensure!(!root.join(".jj").is_symlink(), "refusing symlinked .jj");
    let git = PathBuf::from(query(root, &["git", "root"])?).canonicalize()?;
    let colocated = git == root.join(".git");
    ensure!(
        colocated || (git.starts_with(root.join(".jj")) && !root.join(".git").try_exists()?),
        "external Git store or linked checkout; migration refused"
    );
    for state in [
        "worktrees",
        "modules",
        "index.lock",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "rebase-apply",
        "rebase-merge",
        "objects/info/alternates",
    ] {
        ensure!(
            !git.join(state).try_exists()?,
            "unsupported Git state: {state}"
        );
    }
    Ok(colocated)
}

fn backup(root: &Path, dest: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(dest)?;
    let status = Command::new("cp")
        .arg("-a")
        .arg(root)
        .arg(dest.join("repository"))
        .status()?;
    ensure!(status.success(), "backup failed; no migration attempted");
    for scope in ["repo", "workspace"] {
        let path = PathBuf::from(query(root, &["config", "path", &format!("--{scope}")])?);
        if path.try_exists()? {
            fs::copy(path, dest.join(format!("{scope}.toml")))?;
        }
    }
    Ok(())
}

pub fn migrate(approval: Approval) -> Result<()> {
    let root = PathBuf::from(query(Path::new("."), &["root"])?);
    ensure!(
        root == std::env::current_dir()?,
        "run migrate at {}",
        root.display()
    );
    let colocated = inspect(&root)?;
    let checkout = safety::pristine(&root)?;
    let base = trunk(&root)?;
    ensure!(
        checkout.parents[0] == base,
        "migration requires a clean checkout based on trunk()"
    );
    let mut name = root
        .file_name()
        .context("missing project name")?
        .to_os_string();
    name.push(".jw-backup");
    let dest = root.with_file_name(name);
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "backup path already exists: {}",
        dest.display()
    );
    let mut steps = vec![format!("Back up {} to {}", root.display(), dest.display())];
    if colocated {
        steps.push("Disable Git colocation at the root".to_owned());
    }
    steps.extend([
        format!(
            "Move the checkout to {} and deactivate the root",
            root.join("trunk").display()
        ),
        "Install project skills and configure jj ws".into(),
    ]);
    if !approval.authorize("Migrate project · stop other writers first", &steps)? {
        println!("Live checkout checks pending. No backup or changes made.");
        return Ok(());
    }
    ensure!(inspect(&root)? == colocated, "repository layout changed");
    safety::recheck(&root, &checkout)?;
    ui::progress("Backing up repository", || backup(&root, &dest))?;
    eprintln!("Backup: {}", dest.display());
    ui::progress("Converting workspace layout", || {
        ensure!(
            inspect(&root)? == colocated && trunk(&root)? == base,
            "repository changed during backup"
        );
        safety::recheck(&root, &checkout)?;
        if colocated {
            setup::run(&root, &["git", "colocation", "disable"])?;
        }
        setup::prepare(&root)?;
        let reference = safety::pristine(&root.join("trunk"))?;
        ensure!(reference.parents == checkout.parents, "reference history changed");
        Ok(())
    })
    .and_then(|()| setup::configure(&root))
    .with_context(|| format!(
        "migration incomplete; preserve both directories. Restore {} to {} and restore the saved jj configuration",
        dest.join("repository").display(),root.display()
    ))?;
    println!("{}", root.display());
    Ok(())
}
