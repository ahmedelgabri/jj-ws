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
        fs::write(repo.0.path().join("upstream/.gitignore"), ".env\n").unwrap();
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

#[test]
fn daily_workflow_uses_the_project_root_and_snapshots_only_on_status() {
    let repo = Repo::with_history();
    repo.run(".", "jw", &["clone", "upstream", "p"]);
    let root = repo.0.path().join("p").canonicalize().unwrap();
    let path = repo.run("p/trunk", "jw", &["add", "auth", "--fetch"]);
    assert_eq!(Path::new(&path), root.join("auth"));
    assert!(root.join("auth/.git").is_file());
    fs::write(root.join("auth/file"), "edit").unwrap();
    repo.refuse("p", &["st", "auth", "--tui"], "interactive terminal");
    let rows: Vec<Value> = serde_json::from_str(&repo.run("p", "jw", &["ls", "--json"])).unwrap();
    assert_eq!(
        rows.iter().find(|row| row["name"] == "auth").unwrap()["empty"],
        true
    );
    assert!(repo.run("p", "jw", &["st", "auth"]).contains("file"));
    repo.run("p", "jw", &["add", "stack", "-r", "auth@"]);
    assert_eq!(fs::read_to_string(root.join("stack/file")).unwrap(), "edit");
    assert_eq!(repo.run("p/stack", "jj", &["ws", "switch", "auth"]), path);
    repo.run("p/auth", "jw", &["add", "other"]);
    assert_eq!(
        fs::read_to_string(root.join("other/file")).unwrap(),
        "hello"
    );
    for args in [
        vec!["add", "../escape"],
        vec!["add", "auth"],
        vec!["add", "jj-ws-root"],
        vec!["add", "oops", "-r", "all()"],
        vec!["add", "oops", "-r", "@"],
        vec!["switch", "unknown"],
    ] {
        let out = repo.invoke("p", "jw", &args);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    }
    assert!(!root.join("oops").exists());
    assert!(!repo.0.path().join("escape").exists());
}

#[test]
fn hooks_receive_the_selected_path_and_cannot_redirect_add() {
    let repo = Repo::with_history();
    repo.run(".", "jw", &["clone", "upstream", "p"]);
    repo.run(
        "p",
        "jj",
        &[
            "config",
            "set",
            "--repo",
            "jj-ws.after-add",
            r#"["sh","-c","echo $JW_NAME; echo $JW_PATH > ../created"]"#,
        ],
    );
    let path = repo.run("p", "jw", &["add", "task"]);
    assert_eq!(
        fs::read_to_string(repo.0.path().join("p/created"))
            .unwrap()
            .trim(),
        path
    );
    repo.run(
        "p",
        "jj",
        &[
            "config",
            "set",
            "--repo",
            "jj-ws.before-add",
            r#"["sh","-c","mkdir \"$JW_PATH\""]"#,
        ],
    );
    let out = repo.invoke("p", "jw", &["add", "occupied"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("occupied"));
    assert!(!repo.0.path().join("p/occupied/.jj").exists());
}

impl Repo {
    fn managed() -> Self {
        let repo = Repo::with_history();
        repo.run(".", "jw", &["clone", "upstream", "p"]);
        repo
    }

    fn refuse(&self, dir: &str, args: &[&str], reason: &str) {
        let out = self.invoke(dir, "jw", args);
        assert!(
            !out.status.success() && String::from_utf8_lossy(&out.stderr).contains(reason),
            "{args:?}: {out:?}"
        );
    }
}

#[test]
fn removal_is_explicit_and_protects_files_before_touching_any_target() {
    let repo = Repo::managed();
    let root = repo.0.path().join("p");
    for name in ["one", "two"] {
        repo.run("p", "jw", &["add", name]);
    }
    let op = || {
        repo.run(
            "p",
            "jj",
            &["op", "log", "--no-graph", "-n", "1", "-T", "id"],
        )
    };
    let before = op();
    assert!(
        repo.run("p", "jw", &["rm", "one", "--dry-run"])
            .contains("one")
    );
    repo.refuse("p", &["rm", "one"], "terminal");
    let piped = repo.invoke("p", "sh", &["-c", "echo y | jj ws rm one"]);
    assert!(
        !piped.status.success() && String::from_utf8_lossy(&piped.stderr).contains("terminal"),
        "{piped:?}"
    );
    repo.refuse("p", &["rm", "--force"], "explicit");
    repo.refuse("p", &["rm", "trunk", "--force"], "protected");
    repo.refuse("p/one", &["rm", "one", "--force"], "current");
    fs::write(root.join("two/file"), "dirty").unwrap();
    repo.refuse("p", &["rm", "one", "two", "--force"], "modified");
    assert!(root.join("one/file").is_file());
    assert_eq!(before, op());
    fs::write(root.join("two/file"), "hello").unwrap();
    fs::write(root.join("two/.env"), "private").unwrap();
    repo.refuse("p", &["rm", "two", "--force"], ".env");
    fs::remove_file(root.join("two/.env")).unwrap();
    repo.run("p", "jw", &["rm", "one", "two", "--force"]);
    assert!(!root.join("one").exists() && !root.join("two").exists());
    repo.run("p", "jw", &["doctor"]);
}

#[test]
fn hook_changes_and_duplicate_identities_block_removal() {
    let repo = Repo::managed();
    let root = repo.0.path().join("p");
    repo.run("p", "jw", &["add", "old"]);
    repo.run(
        "p",
        "jj",
        &[
            "config",
            "set",
            "--repo",
            "jj-ws.before-remove",
            r#"["sh","-c","echo new > .env"]"#,
        ],
    );
    repo.run("p", "jw", &["rm", "old", "--dry-run"]);
    assert!(!root.join("old/.env").exists());
    repo.refuse("p", &["rm", "old", "--force"], ".env");
    repo.run("p", "jw", &["add", "other"]);
    repo.run("p", "jj", &["workspace", "forget", "old"]);
    repo.run("p/other", "jj", &["workspace", "rename", "old"]);
    let refusal = repo.invoke("p", "jw", &["rm", "old", "--force"]);
    assert!(
        !refusal.status.success() && !refusal.stderr.is_empty(),
        "{refusal:?}"
    );
    assert!(root.join("old/.env").exists() && root.join("other/file").is_file());
}

#[test]
fn update_refreshes_only_the_pristine_reference() {
    let repo = Repo::managed();
    let home = repo.0.path();
    repo.run("p", "jw", &["add", "task"]);
    fs::write(home.join("upstream/file"), "upstream").unwrap();
    repo.run("upstream", "jj", &["describe", "-m", "next"]);
    repo.run("upstream", "jj", &["bookmark", "set", "stable", "-r", "@"]);
    repo.run("upstream", "jj", &["new"]);
    repo.run("p/task", "jw", &["update"]);
    assert_eq!(
        fs::read_to_string(home.join("p/trunk/file")).unwrap(),
        "upstream"
    );
    assert_eq!(
        fs::read_to_string(home.join("p/task/file")).unwrap(),
        "hello"
    );
    fs::write(home.join("p/trunk/file"), "local").unwrap();
    repo.refuse("p", &["u"], "modified");
    assert_eq!(
        fs::read_to_string(home.join("p/trunk/file")).unwrap(),
        "local"
    );
}

#[test]
fn skills_repair_both_locations_without_overwriting_local_edits_or_following_links() {
    let repo = Repo::managed();
    let root = repo.0.path().join("p");
    let file = root.join(".agents/skills/jj-ws/SKILL.md");
    let other = root.join(".claude/skills/jj-ws/SKILL.md");
    fs::remove_file(&file).unwrap();
    fs::write(&other, "mine").unwrap();
    repo.refuse("p/trunk", &["agent-skill"], "modified");
    assert!(!file.exists());
    repo.refuse("p", &["agent-skill", "--replace"], "terminal");
    repo.run(
        "p",
        "jw",
        &["agent-skill", "--replace", "--force", "--dry-run"],
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), "mine");
    repo.run("p/trunk", "jw", &["agent-skill", "--replace", "--force"]);
    assert_eq!(fs::read(&other).unwrap(), fs::read(&file).unwrap());
    assert_eq!(
        repo.run(".", "jw", &["agent-skill", "--print"]),
        fs::read_to_string(&file).unwrap().trim()
    );
    std::os::unix::fs::symlink(&root, root.join("bad")).unwrap();
    repo.refuse("p", &["agent-skill", "--dir", "bad"], "symlink");
    repo.run("p", "jw", &["agent-skill", "--dir", "custom"]);
    assert!(root.join("custom/jj-ws/SKILL.md").exists());
}

#[test]
fn migration_preserves_colocated_jj_history_and_backup() {
    check_jj_migration("--colocate");
}

#[test]
fn migration_preserves_non_colocated_jj_history_and_backup() {
    check_jj_migration("--no-colocate");
}

fn check_jj_migration(mode: &str) {
    let colocated = mode == "--colocate";
    let repo = Repo::with_history();
    repo.run(".", "jj", &["git", "clone", mode, "upstream", "before"]);
    let parent = repo.run(
        "before",
        "jj",
        &["log", "-r", "@-", "-T", "commit_id", "--no-graph"],
    );
    let root = repo.0.path().join("before");
    repo.refuse("before", &["migrate"], "terminal");
    let preview = repo.run("before", "jw", &["migrate", "--dry-run"]);
    assert!(preview.contains("trunk") && preview.contains("pending"));
    assert_eq!(preview.contains("Disable Git colocation"), colocated);
    assert_eq!(root.join(".git").is_dir(), colocated);
    assert!(!root.join("trunk").exists());
    repo.run("before", "jw", &["migrate", "--force"]);
    assert_migrated(&repo, &parent);
    let backup = repo.0.path().join("before.jw-backup/repository");
    assert_eq!(backup.join(".git").is_dir(), colocated);
    assert!(backup.join(".jj").is_dir());
    assert_eq!(fs::read_to_string(backup.join("file")).unwrap(), "hello");
    repo.refuse("before", &["migrate", "--force"], "single");

    let config = repo.run("before", "jj", &["config", "path", "--repo"]);
    fs::rename(&root, repo.0.path().join("converted")).unwrap();
    fs::rename(&backup, &root).unwrap();
    fs::copy(repo.0.path().join("before.jw-backup/repo.toml"), config).unwrap();
    assert_eq!(
        repo.run(
            "before",
            "jj",
            &["log", "-r", "@-", "-T", "commit_id", "--no-graph"]
        ),
        parent
    );
    assert_eq!(
        repo.run(
            "before",
            "jj",
            &["config", "get", "revset-aliases.\"trunk()\""]
        ),
        "stable@origin"
    );
    assert!(repo.run("before", "jj", &["diff", "--summary"]).is_empty());
}

fn assert_migrated(repo: &Repo, parent: &str) {
    let root = repo.0.path().join("before");
    assert!(root.join("trunk/.git").is_file());
    assert!(!root.join("current").exists());
    assert!(!root.join(".git").exists());
    assert!(!root.join("file").exists());
    assert_eq!(
        fs::read_to_string(root.join("trunk/file")).unwrap(),
        "hello"
    );
    assert!(root.join(".claude/skills/jj-ws/SKILL.md").exists());
    assert!(root.join(".agents/skills/jj-ws/SKILL.md").exists());
    repo.run("before/trunk", "jj", &["ws", "doctor"]);
    assert_eq!(
        parent,
        repo.run(
            "before/trunk",
            "jj",
            &["log", "-r", "@-", "-T", "commit_id", "--no-graph"]
        )
    );
}

fn git_repo() -> Repo {
    let repo = Repo(tempfile::tempdir().unwrap());
    repo.run(".", "git", &["init", "-b", "stable", "source"]);
    fs::write(repo.0.path().join("source/file"), "hello").unwrap();
    fs::write(repo.0.path().join("source/.gitignore"), ".env\n").unwrap();
    repo.run("source", "git", &["add", "file", ".gitignore"]);
    repo.run(
        "source",
        "git",
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-m",
            "initial",
        ],
    );
    repo
}

#[test]
fn git_migration_backs_up_before_initializing_jj() {
    let repo = git_repo();
    repo.run(".", "git", &["clone", "source", "before"]);
    let root = repo.0.path().join("before");
    let head = repo.run("before", "git", &["rev-parse", "HEAD"]);
    let backup = repo.0.path().join("before.jw-backup");
    let index = fs::read(root.join(".git/index")).unwrap();
    let preview = repo.run("before", "jw", &["migrate", "--dry-run"]);
    assert!(
        preview.contains("Initialize jj") && preview.contains("stable"),
        "{preview}"
    );
    repo.refuse("before", &["migrate"], "terminal");
    assert!(!root.join(".jj").exists() && !backup.exists());
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    repo.run("before", "jw", &["migrate", "--force"]);
    assert!(backup.join("repository/.git").is_dir());
    assert!(!backup.join("repository/.jj").exists());
    assert_eq!(
        repo.run("before.jw-backup/repository", "git", &["rev-parse", "HEAD"]),
        head
    );
    assert_migrated(&repo, &head);
    assert_eq!(
        repo.run(
            "before",
            "jj",
            &["config", "get", "revset-aliases.\"trunk()\""]
        ),
        "stable@origin"
    );
}

#[test]
fn git_migration_keeps_the_topic_tip_and_dirty_files_separate_from_trunk() {
    let repo = git_repo();
    repo.run(".", "git", &["clone", "source", "before"]);
    repo.run("before", "git", &["switch", "-c", "feature"]);
    let root = repo.0.path().join("before");
    fs::write(root.join("file"), "topic").unwrap();
    repo.run(
        "before",
        "git",
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-am",
            "topic",
        ],
    );
    let tip = repo.run("before", "git", &["rev-parse", "HEAD"]);
    fs::write(root.join("file"), "unstaged").unwrap();
    fs::write(root.join(".env"), "ignored").unwrap();
    fs::write(root.join("local"), "untracked").unwrap();
    repo.run("before", "jw", &["migrate", "--force"]);
    assert_eq!(
        fs::read_to_string(root.join("trunk/file")).unwrap(),
        "hello"
    );
    assert_eq!(
        repo.run(
            "before/current",
            "jj",
            &["log", "--no-graph", "-r", "@-", "-T", "commit_id"]
        ),
        tip
    );
    assert_eq!(repo.run("before/current", "jj", &["diff", "-s"]), "M file");
    for (name, value) in [
        ("file", "unstaged"),
        (".env", "ignored"),
        ("local", "untracked"),
    ] {
        assert_eq!(
            fs::read_to_string(root.join("current").join(name)).unwrap(),
            value
        );
        assert_eq!(
            fs::read_to_string(repo.0.path().join("before.jw-backup/repository").join(name))
                .unwrap(),
            value
        );
        assert!(!root.join(name).exists());
    }
    repo.run("before", "jw", &["doctor"]);
}

#[test]
fn git_migration_refuses_ambiguous_local_branches() {
    let repo = git_repo();
    repo.run("source", "git", &["branch", "other"]);
    repo.refuse("source", &["migrate", "--force"], "ambiguous local trunk");
    assert!(!repo.0.path().join("source/.jj").exists());
    assert!(!repo.0.path().join("source.jw-backup").exists());
}

#[test]
fn local_git_migration_checks_files_and_keeps_the_only_branch_as_trunk() {
    let repo = git_repo();
    let root = repo.0.path().join("source");
    let head = repo.run("source", "git", &["rev-parse", "HEAD"]);
    fs::write(root.join("file"), "staged").unwrap();
    repo.run("source", "git", &["add", "file"]);
    fs::write(root.join("file"), "hello").unwrap();
    repo.refuse("source", &["migrate", "--force"], "file");
    assert!(!root.join(".jj").exists());
    assert!(!repo.0.path().join("source.jw-backup").exists());
    repo.run("source", "git", &["restore", "--staged", "file"]);
    repo.run("source", "jw", &["migrate", "--force"]);
    assert_eq!(
        repo.run(
            "source",
            "jj",
            &["log", "-r", "trunk()", "-T", "commit_id", "--no-graph"]
        ),
        head
    );
    repo.run("source", "jw", &["doctor"]);
}

#[test]
fn shell_integration_changes_directory_only_on_switch() {
    let repo = Repo::managed();
    repo.run("p", "jw", &["add", "two words"]);
    for shell in ["bash", "zsh", "fish"] {
        let script = if shell == "fish" {
            "jw init fish | source; jw switch --help >/dev/null; and jw switch 'two words'; and pwd; and jj ws switch trunk; and pwd".to_owned()
        } else {
            format!(
                r#"eval "$(jw init {shell})"; jw switch --help >/dev/null && jw switch 'two words' && pwd && jj ws switch trunk && pwd"#
            )
        };
        let script = script.as_str();
        let args = match shell {
            "fish" => ["--no-config", "-c", script],
            "zsh" => ["-f", "-c", script],
            _ => ["--norc", "-c", script],
        };
        let result = repo.run("p", shell, &args);
        let root = repo.0.path().join("p").canonicalize().unwrap();
        assert_eq!(
            result,
            format!("{}/two words\n{}/trunk", root.display(), root.display())
        );
        assert!(
            repo.run(".", "jw", &["completion", shell])
                .contains("switch")
        );
    }
    repo.run(".", "jw", &["man", "manual"]);
    for file in ["jw.1", "jw-add.1", "jw-remove.1"] {
        assert!(repo.0.path().join("manual").join(file).is_file());
    }
}

#[test]
fn repair_commands_do_not_bypass_layout_guards() {
    let repo = Repo::managed();
    repo.run("p", "jw", &["add", "task"]);
    repo.refuse("p", &["forget", "task", "--force"], "missing");
    repo.refuse("p/task", &["rename", "wrong", "--force"], "directory");
    repo.run("p/task", "jj", &["workspace", "rename", "mismatched"]);
    repo.run("p/task", "jw", &["rename", "task", "--force"]);
    let path = repo.0.path().join("p/task");
    fs::write(path.join("file"), "edited").unwrap();
    repo.run("p/task", "jj", &["status"]);
    repo.run(
        "p",
        "jj",
        &["restore", "--from", "trunk()", "--into", "task@"],
    );
    repo.refuse("p", &["rm", "task", "--force"], "modified");
    repo.run("p", "jw", &["update-stale", "task", "--force"]);
    assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "hello");
    fs::rename(&path, repo.0.path().join("moved")).unwrap();
    repo.run("p", "jw", &["forget", "task", "--dry-run"]);
    repo.run("p", "jw", &["forget", "task", "--force"]);
    assert!(repo.0.path().join("moved/file").exists());
    repo.run("p", "jw", &["doctor"]);
}

#[test]
fn concurrent_adds_reserve_only_one_checkout_and_reject_symlinks() {
    let repo = Repo::managed();
    let root = repo.0.path().join("p");
    fs::create_dir(root.join("trunk/nested")).unwrap();
    std::os::unix::fs::symlink("missing", root.join("redirect")).unwrap();
    repo.refuse("p", &["add", "redirect"], "exists");
    let (a, b) = std::thread::scope(|s| {
        let first = s.spawn(|| repo.invoke("p/trunk/nested", "jw", &["add", "duplicate"]));
        let second = repo.invoke("p", "jw", &["add", "duplicate"]);
        (first.join().unwrap(), second)
    });
    assert_ne!(a.status.success(), b.status.success(), "{a:?} {b:?}");
    let failed = if a.status.success() { b } else { a };
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("duplicate"),
        "{failed:?}"
    );
    repo.run("p", "jw", &["doctor"]);
    assert_eq!(
        fs::read_to_string(root.join("duplicate/file")).unwrap(),
        "hello"
    );
}

#[test]
fn removal_reviews_the_parent_and_preserves_unmerged_history() {
    let repo = Repo::managed();
    repo.run("p", "jw", &["add", "local"]);
    fs::write(repo.0.path().join("p/local/file"), "local work").unwrap();
    repo.run("p/local", "jj", &["describe", "-m", "not published"]);
    repo.run("p/local", "jj", &["new"]);
    let parent = repo.run(
        "p/local",
        "jj",
        &["log", "-r", "@-", "--no-graph", "-T", "commit_id"],
    );
    let preview = repo.run("p", "jw", &["rm", "local", "--dry-run"]);
    assert!(
        preview.contains(&parent[..12]) && preview.contains("pending"),
        "{preview}"
    );
    repo.run("p", "jw", &["rm", "local", "--force"]);
    assert_eq!(
        repo.run("p", "jj", &["file", "show", "-r", &parent, "file"]),
        "local work"
    );
}
