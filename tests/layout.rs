use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

struct Repo(TempDir);

impl Repo {
    fn new() -> Self {
        let repo = Self(tempfile::tempdir().unwrap());
        repo.run(".", "jj", &["git", "init", "--colocate", "upstream"]);
        repo
    }

    fn with_history() -> Self {
        let repo = Self::new();
        fs::write(repo.0.path().join("upstream/file"), "hello").unwrap();
        repo.run("upstream", "jj", &["describe", "-m", "initial"]);
        repo.run(
            "upstream",
            "jj",
            &["bookmark", "create", "stable", "-r", "@"],
        );
        repo.run("upstream", "jj", &["new"]);
        repo
    }

    fn invoke(&self, dir: &str, program: &str, args: &[&str]) -> Output {
        let home = self.0.path();
        let bin = Path::new(env!("CARGO_BIN_EXE_jw")).parent().unwrap();
        let path = env::join_paths(
            std::iter::once(bin.to_owned()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
        )
        .unwrap();
        Command::new(program)
            .args(args)
            .current_dir(home.join(dir))
            .env("PATH", path)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("JJ_CONFIG", home.join("user.toml"))
            .env("JJ_USER", "Test")
            .env("JJ_EMAIL", "test@example.org")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
    }

    fn run(&self, dir: &str, program: &str, args: &[&str]) -> String {
        let output = self.invoke(dir, program, args);
        assert!(output.status.success(), "{program} {args:?}: {output:?}");
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("Warning:"),
            "{output:?}"
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_owned()
    }
}

#[test]
fn clone_creates_a_portable_project_with_an_inactive_root() {
    let repo = Repo::with_history();
    let home = repo.0.path();
    repo.run(".", "jw", &["clone", "upstream", "project"]);
    fs::rename(home.join("project"), home.join("moved project")).unwrap();
    let root = home.join("moved project").canonicalize().unwrap();
    assert!(root.join(".jj").is_dir());
    assert!(!root.join(".git").exists());
    assert!(!root.join("file").exists());
    assert!(root.join("trunk/.git").is_file());
    assert_eq!(
        fs::read_to_string(root.join("trunk/file")).unwrap(),
        "hello"
    );
    for dir in [".agents", ".claude"] {
        assert_eq!(
            fs::read_to_string(root.join(dir).join("skills/jj-ws/SKILL.md")).unwrap(),
            include_str!("../skills/jj-ws/SKILL.md")
        );
    }
    fs::write(root.join("notes"), "private").unwrap();
    assert_eq!(
        repo.run("moved project", "jj", &["status"]),
        "No working copy."
    );
    repo.run("moved project", "jw", &["doctor"]);
    repo.run(
        "moved project",
        "jj",
        &[
            "workspace",
            "add",
            "--sparse-patterns",
            "full",
            "-r",
            "trunk()",
            "./auth",
        ],
    );
    fs::create_dir(root.join("auth/nested")).unwrap();
    let dir = "moved project/auth/nested";
    assert_eq!(
        repo.run(dir, "jj", &["ws", "root", "--project"]),
        root.to_str().unwrap()
    );
    assert_eq!(
        repo.run(dir, "jw", &["root"]),
        root.join("auth").to_str().unwrap()
    );
    assert_eq!(
        repo.run(dir, "jw", &["root", "--name", "trunk"]),
        root.join("trunk").to_str().unwrap()
    );
    fs::write(root.join("auth/file"), "edit").unwrap();
    let rows: Vec<Value> = serde_json::from_str(&repo.run(dir, "jw", &["ls", "--json"])).unwrap();
    assert_eq!(rows.len(), 2);
    let auth = rows.iter().find(|row| row["current"] == true).unwrap();
    assert_eq!(auth["name"], "auth");
    assert_eq!(auth["empty"], true, "list must not snapshot edits");
    repo.run("moved project", "jj", &["new", "trunk()"]);
    let output = repo.invoke("moved project", "jw", &["doctor"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("active"),
        "{output:?}"
    );
}

#[test]
fn scripts_receive_plain_output_and_never_enter_a_terminal_ui() {
    let repo = Repo::with_history();
    let root = repo.run(".", "jw", &["clone", "upstream", "project"]);
    assert_eq!(
        Path::new(&root),
        repo.0.path().join("project").canonicalize().unwrap()
    );
    for args in [&["list"][..], &["list", "--json"], &["doctor"], &["root"]] {
        let output = repo.invoke("project", "jw", args);
        assert!(output.status.success(), "{output:?}");
        assert!(!output.stdout.contains(&0x1b), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let output = repo.invoke("project", "jw", &["list", "--tui"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("interactive terminal"),
        "{output:?}"
    );
}

#[test]
fn a_forgotten_workspace_is_not_a_project_root() {
    let repo = Repo::with_history();
    fs::rename(
        repo.0.path().join("upstream"),
        repo.0.path().join("example.git"),
    )
    .unwrap();
    repo.run(".", "jw", &["clone", "./example.git"]);
    repo.run(
        "example",
        "jj",
        &[
            "workspace",
            "add",
            "--sparse-patterns",
            "full",
            "-r",
            "trunk()",
            "./task",
        ],
    );
    repo.run("example", "jj", &["workspace", "forget", "task"]);
    let output = repo.invoke("example/task", "jw", &["root", "--project"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("project root"));
    let doctor = repo.invoke("example", "jw", &["doctor"]);
    assert!(!doctor.status.success());
    assert!(String::from_utf8_lossy(&doctor.stderr).contains("unregistered workspace"));
    assert!(repo.0.path().join("example/task/file").exists());
}

#[test]
fn clone_preserves_existing_aliases_and_requires_repo_opt_in() {
    let repo = Repo::with_history();
    fs::write(
        repo.0.path().join("user.toml"),
        "[aliases]\nws = ['workspace']\n[jj-ws]\nenabled = true\n",
    )
    .unwrap();
    let unmanaged = repo.invoke("upstream", "jw", &["root", "--project"]);
    assert!(!unmanaged.status.success());
    assert!(String::from_utf8_lossy(&unmanaged.stderr).contains("not managed"));
    let output = repo.invoke(".", "jw", &["clone", "./upstream/", "work"]);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("aliases.ws"));
    assert_eq!(
        repo.run("work", "jj", &["ws", "root", "--name", "trunk"]),
        repo.0
            .path()
            .join("work/trunk")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
}

#[test]
fn clone_refuses_existing_destinations_and_unresolved_trunk() {
    let repo = Repo::new();
    let home = repo.0.path();
    fs::create_dir(home.join("taken")).unwrap();
    let existing = repo.invoke(".", "jw", &["clone", "upstream", "taken"]);
    assert!(!existing.status.success());
    assert!(String::from_utf8_lossy(&existing.stderr).contains("taken"));
    assert_eq!(fs::read_dir(home.join("taken")).unwrap().count(), 0);
    let empty = repo.invoke(".", "jw", &["clone", "upstream", "empty"]);
    assert!(!empty.status.success());
    assert!(
        String::from_utf8_lossy(&empty.stderr).contains("trunk()"),
        "{empty:?}"
    );
    assert!(home.join("empty/.jj").exists());
    assert!(!home.join("empty/trunk").exists());
}
