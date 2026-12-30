use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::{Approval, project::trunk, query, safety, setup, ui};

#[derive(PartialEq)]
enum Layout {
    Git {
        head: String,
        branch: String,
        remote: Option<String>,
    },
    Colocated,
    NonColocated,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "--no-lazy-fetch",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .output()
        .context("could not run Git")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?
        .trim_end_matches('\n')
        .to_owned())
}

fn inspect_git(root: &Path) -> Result<Layout> {
    let git_dir = root.join(".git");
    ensure!(
        git_dir.is_dir() && !git_dir.is_symlink(),
        "run migrate at the root of a Git or jj repository with its own Git store"
    );
    check_store(&git_dir)?;
    let paths = git(
        root,
        &["rev-parse", "--show-toplevel", "--absolute-git-dir"],
    )?;
    ensure!(
        paths == format!("{}\n{}", root.display(), git_dir.display()),
        "external Git store or linked checkout; migration refused"
    );
    let changes = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignored",
            "--ignore-submodules=none",
        ],
    )?;
    ensure!(
        changes.is_empty(),
        "Git checkout has changes or extra files:\n{changes}"
    );
    let index = git(root, &["ls-files", "-v", "--stage", "-z"])?;
    ensure!(
        index
            .split_terminator('\0')
            .all(|line| line.starts_with("H ") && !line.starts_with("H 160000 ")),
        "cannot verify sparse, assume-unchanged or submodule checkouts"
    );

    let branch = git(root, &["branch", "--show-current"])?;
    ensure!(
        !branch.is_empty(),
        "migration requires a checked-out Git branch"
    );
    let head = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])
        .context("migration requires a Git commit")?;
    let remotes = git(root, &["remote"])?;
    let remote = if remotes.is_empty() {
        let branches = git(
            root,
            &["for-each-ref", "--format=%(refname)", "refs/heads/"],
        )?;
        ensure!(
            branches == format!("refs/heads/{branch}"),
            "ambiguous local trunk; initialize jj and configure trunk() before migrating"
        );
        None
    } else {
        let remote = if remotes.lines().any(|r| r == "origin") {
            "origin"
        } else {
            ensure!(
                remotes.lines().count() == 1,
                "ambiguous Git remotes; configure trunk() in jj before migrating"
            );
            &remotes
        };
        let default = format!("refs/remotes/{remote}/HEAD");
        let target = git(root, &["symbolic-ref", &default])
            .context("cannot determine the remote default branch")?;
        ensure!(
            target == format!("refs/remotes/{remote}/{branch}")
                && git(root, &["rev-parse", "--verify", &default])? == head,
            "migration requires the remote default branch at its recorded tip"
        );
        Some(remote.to_owned())
    };
    Ok(Layout::Git {
        head,
        branch,
        remote,
    })
}

fn inspect(root: &Path) -> Result<Layout> {
    let metadata = root.join(".jj");
    ensure!(!metadata.is_symlink(), "refusing symlinked .jj");
    if !metadata.try_exists()? {
        return inspect_git(root);
    }
    ensure!(
        metadata.is_dir() && Path::new(&query(root, &["root"])?) == root,
        "run migrate at the jj repository root"
    );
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
    let git = PathBuf::from(query(root, &["git", "root"])?).canonicalize()?;
    let colocated = git == root.join(".git");
    ensure!(
        colocated || (git.starts_with(root.join(".jj")) && !root.join(".git").try_exists()?),
        "external Git store or linked checkout; migration refused"
    );
    check_store(&git)?;
    Ok(if colocated {
        Layout::Colocated
    } else {
        Layout::NonColocated
    })
}

fn check_store(git: &Path) -> Result<()> {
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
    Ok(())
}

fn backup(root: &Path, dest: &Path, layout: &Layout) -> Result<()> {
    DirBuilder::new().mode(0o700).create(dest)?;
    let status = Command::new("cp")
        .arg("-a")
        .arg(root)
        .arg(dest.join("repository"))
        .status()?;
    ensure!(status.success(), "backup failed; no migration attempted");
    if matches!(layout, Layout::Git { .. }) {
        return Ok(());
    }
    for scope in ["repo", "workspace"] {
        let path = PathBuf::from(query(root, &["config", "path", &format!("--{scope}")])?);
        if path.try_exists()? {
            fs::copy(path, dest.join(format!("{scope}.toml")))?;
        }
    }
    Ok(())
}

fn initialize_jj(root: &Path, layout: &Layout) -> Result<()> {
    let Layout::Git {
        head,
        branch,
        remote,
    } = layout
    else {
        return Ok(());
    };
    setup::run(root, &["git", "init", "--colocate", "."])?;
    if remote.is_none() {
        let revset = format!("bookmarks(exact:{})", serde_json::to_string(branch)?);
        setup::run(
            root,
            &[
                "config",
                "set",
                "--repo",
                r#"revset-aliases."trunk()""#,
                &revset,
            ],
        )?;
    }
    ensure!(
        inspect(root)? == Layout::Colocated && trunk(root)? == *head,
        "imported Git history does not match trunk()"
    );
    let imported = safety::pristine(root)?;
    ensure!(
        imported.parents[0] == *head,
        "imported checkout does not match Git HEAD"
    );
    safety::recheck(root, &imported)
}

pub fn migrate(approval: Approval) -> Result<()> {
    let root = std::env::current_dir()?;
    let layout = inspect(&root)?;
    let (base, checkout) = match &layout {
        Layout::Git { head, .. } => (head.clone(), None),
        _ => {
            let checkout = safety::pristine(&root)?;
            let base = trunk(&root)?;
            ensure!(
                checkout.parents[0] == base,
                "migration requires a clean checkout based on trunk()"
            );
            (base, Some(checkout))
        }
    };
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
    let mut steps = vec!["Back up the repository".to_owned()];
    if let Layout::Git { branch, remote, .. } = &layout {
        let label = remote
            .as_ref()
            .map_or_else(|| branch.clone(), |r| format!("{branch}@{r}"));
        steps.push(format!(
            "Initialize jj using {label} at {:.12} as trunk()",
            base
        ));
    }
    if layout != Layout::NonColocated {
        steps.push("Disable Git colocation at the root".to_owned());
    }
    steps.extend([
        "Move the checkout into trunk/".into(),
        "Deactivate the root working copy".into(),
        "Install project skills and configure jj ws".into(),
    ]);
    if !approval.authorize_plan(ui::Plan {
        title: "Migration plan",
        paths: &[
            ("Project", &root),
            ("Backup", &dest),
            ("Workspace", &root.join("trunk")),
        ],
        steps: &steps,
        warning: Some("Migration is experimental. Stop other writers before migrating."),
        preview_note: "Live checkout checks pending. No backup or changes made.",
    })? {
        return Ok(());
    }
    let recheck = || -> Result<()> {
        ensure!(
            inspect(&root)? == layout,
            "repository layout or Git checkout changed"
        );
        if let Some(checkout) = &checkout {
            ensure!(trunk(&root)? == base, "trunk() changed");
            safety::recheck(&root, checkout)?;
        }
        Ok(())
    };
    recheck()?;
    ui::progress("Backing up repository", || backup(&root, &dest, &layout))?;
    eprintln!("Backup: {}", dest.display());
    ui::progress("Converting workspace layout", || {
        recheck()?;
        initialize_jj(&root, &layout)?;
        if layout != Layout::NonColocated {
            setup::run(&root, &["git", "colocation", "disable"])?;
        }
        setup::prepare(&root)?;
        let reference = safety::pristine(&root.join("trunk"))?;
        ensure!(reference.parents[0] == base, "reference history changed");
        Ok(())
    })
    .and_then(|()| setup::configure(&root))
    .with_context(|| {
        format!(
            "migration incomplete; preserve both directories. Restore {} to {} and any saved jj configuration",
            dest.join("repository").display(),
            root.display()
        )
    })?;
    println!("{}", root.display());
    Ok(())
}
