use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::project::{Project, RESERVED, trunk};
use crate::{jj, query};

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
    // Reserve the destination: jj itself accepts existing empty directories.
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

fn run(root: &Path, args: &[&str]) -> Result<()> {
    let status = jj(root)
        .arg("--quiet")
        .args(args)
        .status()
        .context("could not run jj")?;
    ensure!(status.success(), "jj {} failed", args.join(" "));
    Ok(())
}

fn prepare(root: &Path) -> Result<()> {
    let base = trunk(root)?;
    run(root, &["workspace", "rename", RESERVED])?;
    run(root, &["sparse", "set", "--clear"])?;
    run(
        root,
        &[
            "workspace",
            "add",
            "--sparse-patterns",
            "full",
            "--colocate",
            "--name",
            "trunk",
            "-r",
            &base,
            "./trunk",
        ],
    )?;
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
    install_skills(root)
}

fn configure(root: &Path) -> Result<()> {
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

fn install_skills(root: &Path) -> Result<()> {
    let mut missing = Vec::new();
    for agent in [".agents", ".claude"] {
        let mut path = root.to_owned();
        for part in [agent, "skills", "jj-ws", "SKILL.md"] {
            path.push(part);
            ensure!(!path.is_symlink(), "refusing symlink: {}", path.display());
        }
        match fs::read(&path) {
            Ok(content) => ensure!(
                content == SKILL.as_bytes(),
                "preserving modified skill: {}",
                path.display()
            ),
            Err(err) if err.kind() == ErrorKind::NotFound => missing.push(path),
            Err(err) => return Err(err).with_context(|| format!("cannot read {}", path.display())),
        }
    }
    for path in missing {
        fs::create_dir_all(path.parent().unwrap())?;
        File::create_new(&path)?.write_all(SKILL.as_bytes())?;
    }
    Ok(())
}
