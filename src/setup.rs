use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::project::{Project, RESERVED, trunk};
use crate::{Approval, jj, query};

const SKILL: &str = include_str!("../skills/jj-ws/SKILL.md");
const ALIAS: &str = r#"["util","exec","--","jw"]"#;

pub fn clone(source: &str, directory: Option<PathBuf>) -> Result<()> {
    let dest = match directory {
        Some(path) => path,
        None => {
            let name = source
                .trim_end_matches('/')
                .rsplit(['/', ':'])
                .next()
                .unwrap_or_default();
            PathBuf::from(name.strip_suffix(".git").unwrap_or(name))
        }
    };
    ensure!(
        dest.file_name().is_some(),
        "specify a new project directory"
    );
    // `jj git clone` accepts existing empty directories.
    fs::create_dir(&dest).with_context(|| format!("cannot create {}", dest.display()))?;
    let status = jj(Path::new("."))
        .args(["git", "clone", "--no-colocate", "--", source])
        .arg(&dest)
        .status()
        .context("could not run jj git clone")?;
    ensure!(
        status.success(),
        "clone failed; inspect {} before retrying",
        dest.display()
    );
    let root = dest.canonicalize()?;
    crate::ui::progress("Setting up trunk and project skills", || prepare(&root))
        .and_then(|()| configure(&root))
        .with_context(|| format!(
            "setup incomplete; clone kept at {}. Inspect with jj workspace list from that directory",
            root.display()
        ))?;
    println!("{}", root.display());
    Ok(())
}

pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let status = jj(root)
        .arg("--quiet")
        .args(args)
        .status()
        .context("could not run jj")?;
    ensure!(status.success(), "jj {} failed", args.join(" "));
    Ok(())
}

pub fn prepare(root: &Path) -> Result<()> {
    let base = trunk(root)?;
    run(root, &["workspace", "rename", RESERVED])?;
    run(root, &["sparse", "set", "--clear"])?;
    finish(root, &base)
}

pub fn finish(root: &Path, base: &str) -> Result<()> {
    crate::work::create(root, "trunk", base, &[])?;
    let reference = root.join("trunk");
    let parent = query(
        &reference,
        &["log", "--no-graph", "-r", "@-", "-T", "commit_id"],
    )?;
    ensure!(
        parent == base && reference.join(".git").is_file(),
        "could not verify trunk checkout"
    );
    run(&reference, &["workspace", "forget", RESERVED])?;
    Project::inspect(root)?.check()?;
    install_skills(root, None, false, Approval::default())
}

pub fn configure(root: &Path) -> Result<()> {
    match alias(root)?.as_str() {
        "" => run(root, &["config", "set", "--repo", "aliases.ws", ALIAS])?,
        ALIAS => (),
        _ => eprintln!(
            "Warning: jj ws already exists; leaving aliases.ws unchanged. Use jw directly."
        ),
    }
    run(root, &["config", "set", "--repo", "jj-ws.enabled", "true"])
}

fn alias(root: &Path) -> Result<String> {
    let help = query(root, &["--help"])?;
    if help
        .lines()
        .any(|line| line.split_whitespace().next() == Some("ws"))
    {
        return Ok("native".into());
    }
    query(
        root,
        &[
            "config",
            "list",
            "--include-defaults",
            "aliases",
            "-T",
            r#"if(name == "aliases.ws", json(value))"#,
        ],
    )
}

pub fn alias_is_installed(root: &Path) -> Result<bool> {
    Ok(alias(root)? == ALIAS)
}

pub fn agent_skill(
    print: bool,
    dir: Option<PathBuf>,
    replace: bool,
    approval: Approval,
) -> Result<()> {
    if print {
        print!("{SKILL}");
        return Ok(());
    }
    ensure!(!approval.force || replace, "--force requires --replace");
    let root = if dir.is_some() {
        std::env::current_dir()?
    } else {
        let project = Project::discover()?;
        project.check_layout()?;
        project.root
    };
    install_skills(&root, dir, replace, approval)
}

fn check_skill_path(path: &Path) -> Result<()> {
    for parent in path.ancestors() {
        ensure!(
            !parent.is_symlink(),
            "refusing symlink: {}",
            parent.display()
        );
    }
    Ok(())
}

fn install_skills(
    root: &Path,
    dir: Option<PathBuf>,
    replace: bool,
    approval: Approval,
) -> Result<()> {
    let dirs = match dir {
        Some(dir) => vec![root.join(dir)],
        None => vec![root.join(".agents/skills"), root.join(".claude/skills")],
    };
    let mut missing = Vec::new();
    let mut modified = Vec::new();
    for dir in dirs {
        let path = dir.join("jj-ws/SKILL.md");
        check_skill_path(&path)?;
        match fs::read(&path) {
            Ok(content) if content == SKILL.as_bytes() => (),
            Ok(content) => {
                ensure!(replace, "preserving modified skill: {}", path.display());
                modified.push((path, content));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => missing.push(path),
            Err(err) => return Err(err).with_context(|| format!("cannot read {}", path.display())),
        }
    }
    if missing.is_empty() && modified.is_empty() {
        return Ok(());
    }
    if approval.dry_run || !modified.is_empty() {
        let installs = missing
            .iter()
            .map(|path| format!("Install {}", path.display()));
        let replacements = modified
            .iter()
            .map(|(path, _)| format!("Replace {}", path.display()));
        let steps = installs.chain(replacements).collect::<Vec<_>>();
        if !approval.authorize("Update agent skills", &steps)? {
            return Ok(());
        }
    }
    write_skills(missing, modified)
}

fn write_skills(missing: Vec<PathBuf>, modified: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    for (path, previous) in modified {
        check_skill_path(&path)?;
        ensure!(fs::read(&path)? == previous, "skill changed during review");
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        file.write_all(SKILL.as_bytes())?;
        file.persist(path)?;
    }
    for path in missing {
        check_skill_path(&path)?;
        fs::create_dir_all(path.parent().unwrap())?;
        File::create_new(&path)?.write_all(SKILL.as_bytes())?;
    }
    Ok(())
}
