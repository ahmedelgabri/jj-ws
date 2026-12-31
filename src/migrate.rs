mod files;

use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::{
    Approval,
    project::{RESERVED, trunk},
    query, safety, setup, ui, work,
};
use files::Tree;

const GUARDED: &[&str] = &[
    "--config",
    r#"snapshot.auto-track="none()""#,
    "--config",
    "snapshot.auto-update-stale=false",
];

fn guarded(root: &Path, args: &[&str]) -> Result<()> {
    setup::run(root, &[GUARDED, args].concat())
}

#[derive(PartialEq)]
enum Layout {
    Git {
        base: String,
        head: String,
        branch: String,
        default_branch: String,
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
    check_index(root)?;
    let branch = git(root, &["branch", "--show-current"])?;
    ensure!(
        !branch.is_empty(),
        "migration requires a checked-out Git branch"
    );
    let head = git_head(root)?;
    let remotes = git(root, &["remote"])?;
    let (remote, default_branch, base) = if remotes.is_empty() {
        let branches = git(
            root,
            &["for-each-ref", "--format=%(refname)", "refs/heads/"],
        )?;
        ensure!(
            branches == format!("refs/heads/{branch}"),
            "ambiguous local trunk; initialize jj and configure trunk() before migrating"
        );
        (None, branch.clone(), head.clone())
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
        let default_branch = target
            .strip_prefix(&format!("refs/remotes/{remote}/"))
            .context("invalid remote default branch")?;
        let base = git(
            root,
            &["rev-parse", "--verify", &format!("{default}^{{commit}}")],
        )?;
        (Some(remote.to_owned()), default_branch.to_owned(), base)
    };
    Ok(Layout::Git {
        base,
        head,
        branch,
        default_branch,
        remote,
    })
}

fn git_head(root: &Path) -> Result<String> {
    git(root, &["rev-parse", "--verify", "HEAD^{commit}"])
        .context("migration requires a Git commit at HEAD")
}

fn check_index(root: &Path) -> Result<()> {
    let staged = git(
        root,
        &[
            "diff",
            "--cached",
            "--ita-visible-in-index",
            "--name-only",
            "--no-ext-diff",
            "--",
        ],
    )?;
    ensure!(
        staged.is_empty(),
        "migration cannot preserve staged changes:\n{staged}"
    );
    let index = git(root, &["ls-files", "-v", "--stage", "-z"])?;
    ensure!(
        index
            .split_terminator('\0')
            .all(|line| line.starts_with("H ") && !line.starts_with("H 160000 ")),
        "cannot verify sparse, assume-unchanged or submodule checkouts"
    );
    Ok(())
}

fn inspect(root: &Path) -> Result<Layout> {
    let metadata = root.join(".jj");
    ensure!(!metadata.is_symlink(), "refusing symlinked .jj");
    ensure!(!root.join(".git").is_symlink(), "refusing symlinked .git");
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
    if colocated {
        check_index(root)?;
    }
    ensure!(
        query(root, &["sparse", "list"])? == ".",
        "migration requires a full checkout"
    );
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
        base,
        head,
        branch,
        remote,
        ..
    } = layout
    else {
        return Ok(());
    };
    guarded(root, &["git", "init", "--colocate", "."])?;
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
        inspect(root)? == Layout::Colocated && trunk(root)? == *base,
        "imported Git history does not match trunk()"
    );
    ensure!(
        query(root, &["log", "--no-graph", "-r", "@-", "-T", "commit_id"])? == *head,
        "imported checkout does not match Git HEAD"
    );
    Ok(())
}

#[derive(PartialEq)]
struct Migration {
    layout: Layout,
    base: String,
    revision: String,
    files: Tree,
    current: bool,
    extra: bool,
}

impl Migration {
    fn inspect(root: &Path) -> Result<Self> {
        let layout = inspect(root)?;
        let (base, revision, on_trunk, store) = match &layout {
            Layout::Git {
                head,
                branch,
                default_branch,
                base,
                ..
            } => (
                base.clone(),
                head.clone(),
                head == base && branch == default_branch,
                root.join(".git"),
            ),
            _ => {
                let base = trunk(root)?;
                let state = checkout(root)?;
                // Importing a pending Git switch can change which local files jj tracks.
                if layout == Layout::Colocated {
                    ensure!(
                        git_head(root)? == state.parent,
                        "Git HEAD differs from the jj parent; reconcile the checkout before migration"
                    );
                }
                let clean = state.unused && state.parent == base;
                (
                    base,
                    state.commit,
                    clean,
                    PathBuf::from(query(root, &["git", "root"])?),
                )
            }
        };
        let files = Tree::read(root, &revision)?;
        let recorded = Tree::recorded(&store, &revision)?;
        let current = !on_trunk || files != recorded;
        let extra = files.has_extra_files(&recorded);
        if current {
            let path = root.join("current");
            ensure!(
                !path.is_symlink() && !path.try_exists()?,
                "workspace path already exists: {}",
                path.display()
            );
        }
        Ok(Self {
            layout,
            base,
            revision,
            files,
            current,
            extra,
        })
    }

    fn recheck(&self, root: &Path) -> Result<()> {
        ensure!(
            *self == Self::inspect(root)?,
            "repository or checkout changed during migration"
        );
        Ok(())
    }

    fn convert(&self, root: &Path, backup: &Path) -> Result<()> {
        self.recheck(root)?;
        initialize_jj(root, &self.layout)?;
        if self.layout != Layout::NonColocated {
            guarded(root, &["git", "colocation", "disable"])?;
        }
        if self.current {
            self.preserve(root, backup)?;
        } else {
            let original = safety::pristine(root)?;
            ensure!(
                original.parents[0] == self.base,
                "checkout changed before migration"
            );
            safety::recheck(root, &original)?;
            setup::prepare(root)?;
        }
        let trunk = root.join("trunk");
        let reference = safety::pristine(&trunk)?;
        ensure!(
            reference.parents[0] == self.base,
            "reference history changed"
        );
        if !self.current {
            self.files.restore_directory_modes(&trunk)?;
            self.files.verify(&trunk, &self.revision)?;
        }
        setup::configure(root)
    }

    fn preserve(&self, root: &Path, backup: &Path) -> Result<()> {
        guarded(root, &["workspace", "rename", RESERVED])?;
        let original = checkout(root)?;
        ensure!(
            trunk(root)? == self.base,
            "trunk() changed during migration"
        );
        self.files.verify(root, &self.revision)?;
        work::create(root, "current", &original.commit, GUARDED)?;
        let current = root.join("current");
        if self.extra {
            guarded(
                &current,
                &[
                    "config",
                    "set",
                    "--workspace",
                    "snapshot.auto-track",
                    "none()",
                ],
            )?;
        }
        files::exchange(root, &current, backup)?;
        self.files.verify(&current, &self.revision)?;
        guarded(root, &["sparse", "set", "--clear"])?;
        setup::finish(root, &self.base)?;
        // The temporary child kept the original change reachable while forgetting the root.
        guarded(&current, &["edit", &original.commit])?;
        ensure!(
            checkout(&current)?.commit == original.commit,
            "working-copy history changed"
        );
        self.files.verify(&current, &self.revision)
    }
}

#[derive(serde::Deserialize)]
struct Change {
    commit: String,
    parent: String,
    unused: bool,
    supported: bool,
}

fn checkout(root: &Path) -> Result<Change> {
    let template = r#"json({"commit" => commit_id, "parent" => stringify(parents.map(|p| p.commit_id()).join("")),
        "unused" => empty && description == "" && bookmarks.len() == 0,
        "supported" => parents.len() == 1 && !conflict && !immutable && !divergent
            && !self.contained_in("parents(@+) | tags()")})"#;
    let state: Change = serde_json::from_str(&query(
        root,
        &["log", "--no-graph", "-r", "@", "-T", template],
    )?)?;
    ensure!(
        state.supported,
        "migration requires a single-parent, mutable, conflict-free working copy without dependents or tags"
    );
    Ok(state)
}

pub fn migrate(approval: Approval) -> Result<()> {
    let root = std::env::current_dir()?;
    let migration = Migration::inspect(&root)?;
    let layout = &migration.layout;
    let base = &migration.base;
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
    if let Layout::Git {
        default_branch,
        remote,
        ..
    } = layout
    {
        let label = remote.as_ref().map_or_else(
            || default_branch.clone(),
            |r| format!("{default_branch}@{r}"),
        );
        steps.push(format!(
            "Initialize jj using {label} at {:.12} as trunk()",
            base
        ));
    }
    if *layout != Layout::NonColocated {
        steps.push("Disable Git colocation at the root".to_owned());
    }
    let reference = root.join("trunk");
    let current = root.join("current");
    let mut paths = vec![
        ("Project", root.as_path()),
        ("Backup", dest.as_path()),
        ("Workspace", reference.as_path()),
    ];
    if migration.current {
        paths.push(("Preserve", current.as_path()));
        steps.push("Keep the original checkout and all local files in current/".into());
        if migration.extra {
            steps.push("Disable automatic tracking of new files in current/ only".into());
        }
    }
    steps.extend([
        format!("Create a clean trunk/ at {:.12}", base),
        "Deactivate the root working copy".into(),
        "Install project skills and configure jj ws".into(),
    ]);
    if !approval.authorize_plan(ui::Plan {
        title: "Migration plan",
        paths: &paths,
        steps: &steps,
        warning: Some("Migration is experimental. Stop other writers before migrating."),
        preview_note: "Live checkout checks pending. No backup or changes made.",
    })? {
        return Ok(());
    }
    migration.recheck(&root)?;
    ui::progress("Backing up repository", || backup(&root, &dest, layout))?;
    eprintln!("Backup: {}", dest.display());
    migration
        .files
        .verify(&dest.join("repository"), &migration.revision)?;
    ui::progress("Converting workspace layout", || migration.convert(&root, &dest))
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
