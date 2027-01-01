use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::query;

pub const RESERVED: &str = "jj-ws-root";

const TEMPLATE: &str = r#"json({
    "name" => name, "root" => root, "current" => current_workspace,
    "change" => target.change_id(), "commit" => target.commit_id(),
    "empty" => target.empty(), "conflict" => target.conflict()
}) ++ "\n""#;

#[derive(Deserialize, Serialize)]
pub struct Workspace {
    pub name: String,
    pub root: Option<PathBuf>,
    pub current: bool,
    pub change: String,
    pub commit: String,
    pub empty: bool,
    pub conflict: bool,
    #[serde(default)]
    pub problem: Option<String>,
}

impl Workspace {
    pub fn state(&self) -> &str {
        self.problem.as_deref().unwrap_or(if self.conflict {
            "conflict"
        } else if self.empty {
            "empty"
        } else {
            "changed"
        })
    }

    fn path_problem(&self, root: &Path) -> Result<Option<&'static str>> {
        Ok(match &self.root {
            None => Some("no recorded path"),
            Some(path)
                if path.parent() != Some(root) || path.file_name() != Some(self.name.as_ref()) =>
            {
                Some("unexpected path")
            }
            Some(path) if path.is_symlink() => Some("symlinked workspace"),
            Some(path) if !path.try_exists()? => Some("missing workspace"),
            Some(path) if !path.join(".jj").is_dir() => Some("missing .jj directory"),
            _ => None,
        })
    }

    pub fn path(&self) -> &Path {
        self.root.as_deref().unwrap_or(Path::new("-"))
    }
}

pub struct Project {
    pub root: PathBuf,
    pub caller: PathBuf,
    pub workspaces: Vec<Workspace>,
}

pub fn trunk(dir: &Path) -> Result<String> {
    resolve(dir, "trunk()")
}

pub fn resolve(dir: &Path, revision: &str) -> Result<String> {
    ensure!(
        revision != "@",
        "use NAME@ instead of the inactive root's @"
    );
    let id = query(
        dir,
        &[
            "log",
            "--no-graph",
            "-r",
            revision,
            "-T",
            r#"if(!conflict, commit_id, "invalid") ++ "\n""#,
        ],
    )?;
    ensure!(
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && (revision == "root()" || id.bytes().any(|b| b != b'0')),
        "{revision} must resolve to one non-root, conflict-free commit; check the remote default bookmark"
    );
    Ok(id)
}

impl Project {
    pub fn discover() -> Result<Self> {
        let caller = PathBuf::from(query(Path::new("."), &["root"])?);
        let enabled = query(
            &caller,
            &[
                "config",
                "list",
                "--repo",
                "-T",
                r#"if(name == "jj-ws.enabled", json(value))"#,
            ],
        )?;
        ensure!(enabled == "true", "repository is not managed by jw");
        let project = Self::inspect(&caller)?;
        if project.root != caller {
            let config = ["config", "path", "--repo"];
            ensure!(
                query(&project.root, &config)? == query(&caller, &config)?,
                "workspace and project belong to different repositories"
            );
        }
        Ok(project)
    }

    pub fn inspect(caller: &Path) -> Result<Self> {
        let rows = query(caller, &["workspace", "list", "-T", TEMPLATE])?;
        let mut workspaces: Vec<Workspace> = rows
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        let root = match workspaces.iter().find(|ws| ws.current) {
            None => caller,
            Some(ws) if ws.name == RESERVED => caller,
            Some(ws) => {
                ensure!(
                    ws.root.as_deref() == Some(caller),
                    "current workspace path does not match jj records"
                );
                caller.parent().context("missing project parent")?
            }
        };
        // A forgotten child also has no current workspace.
        let reference = root.join("trunk");
        ensure!(
            workspaces
                .iter()
                .any(|ws| ws.name == "trunk" && ws.root.as_ref() == Some(&reference)),
            "cannot verify project root: expected a registered workspace at {}",
            reference.display()
        );
        for ws in &mut workspaces {
            ws.problem = ws.path_problem(root)?.map(str::to_owned);
        }
        Ok(Self {
            root: root.to_owned(),
            caller: caller.to_owned(),
            workspaces,
        })
    }

    pub fn workspace_name(&self, input: &str) -> Result<String> {
        let separators = ['/', '\\'];
        ensure!(
            !input
                .split(separators)
                .any(|part| matches!(part, "." | "..")),
            "invalid or reserved workspace name: {input:?}"
        );
        let name = input.replace(separators, "-");
        ensure!(
            name == input || !self.workspaces.iter().any(|ws| ws.name == input),
            "ambiguous workspace: {input:?} is registered in jj; refusing to target {name:?}"
        );
        ensure!(
            !name.is_empty()
                && name.trim() == name
                && !name.starts_with(['.', '-'])
                && !name.chars().any(char::is_control)
                && name != RESERVED,
            "invalid or reserved workspace name: {name:?}"
        );
        Ok(name)
    }

    pub fn workspace(&self, name: &str) -> Result<&Path> {
        let ws = self
            .workspaces
            .iter()
            .find(|ws| ws.name == name)
            .with_context(|| format!("unknown workspace: {name}"))?;
        if let Some(problem) = &ws.problem {
            anyhow::bail!("{name}: {problem}");
        }
        ws.root.as_deref().context("no recorded workspace path")
    }

    pub fn check(&self) -> Result<()> {
        self.check_layout()?;
        trunk(&self.root)?;
        self.workspace("trunk")?;
        Ok(())
    }

    pub fn verified(&self, name: &str) -> Result<&Path> {
        let path = self.workspace(name)?;
        let config = ["config", "path", "--repo"];
        ensure!(
            !path.join(".jj").is_symlink() && query(path, &config)? == query(&self.root, &config)?,
            "{name} belongs to another repository"
        );
        let current = query(
            path,
            &[
                "workspace",
                "list",
                "-T",
                "if(current_workspace, json(name))",
            ],
        )?;
        ensure!(
            current == serde_json::to_string(name)?,
            "incorrect workspace identity at {}",
            path.display()
        );
        Ok(path)
    }

    pub fn check_layout(&self) -> Result<()> {
        self.check_except(None)
    }

    pub fn check_root(&self) -> Result<()> {
        ensure!(
            !self
                .workspaces
                .iter()
                .any(|ws| ws.name == RESERVED || ws.root.as_ref() == Some(&self.root)),
            "project root is active or reserved name {RESERVED} is in use"
        );
        ensure!(
            query(&self.root, &["sparse", "list"])?.is_empty(),
            "root sparse patterns are not empty"
        );
        Ok(())
    }

    pub fn check_except(&self, exception: Option<&str>) -> Result<()> {
        self.check_root()?;
        for ws in &self.workspaces {
            if Some(ws.name.as_str()) != exception {
                self.verified(&ws.name)?;
            }
        }
        for entry in std::fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && entry.path().join(".jj").is_dir() {
                ensure!(
                    self.workspaces
                        .iter()
                        .any(|ws| ws.root.as_ref() == Some(&entry.path())),
                    "unregistered workspace: {}",
                    entry.path().display()
                );
            }
        }
        Ok(())
    }

    pub fn list(&self, json: bool) -> Result<()> {
        if json {
            println!("{}", serde_json::to_string(&self.workspaces)?);
        } else if crate::ui::interactive_output() {
            crate::ui::summary(&self.workspaces);
        } else {
            for ws in &self.workspaces {
                let current = if ws.current { "*" } else { " " };
                println!(
                    "{current} {}\t{:.12}\t{}\t{}",
                    ws.name,
                    ws.change,
                    ws.state(),
                    ws.path().display()
                );
            }
        }
        Ok(())
    }
}
