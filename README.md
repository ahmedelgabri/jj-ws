# jj-ws

> [!WARNING]
>
> `jj-ws` is experimental. Back up your work before migrating a repository
> or removing a workspace. Use `--dry-run` to review changes first.

`jj-ws` takes the same approach as [git-wt](https://github.com/ahmedelgabri/git-wt),
but for Jujutsu: keep one shared repository and all its workspaces in a single
project directory. Use `jw` or the project alias `jj ws`. Native `jj` commands
still work.

```sh
nix build .
export PATH="$PWD/result/bin:$PATH"

jw clone <url> project
cd project
jw add auth
jw add review -r 'payments@origin'
jw list --tui
cd "$(jw switch auth)"
```

The project root contains `.jj/` but has **no working copy**. Run `jj log`,
`jj git fetch`, or `jj workspace list` there. Run `jj new`, `jj edit`, and
commands that change files inside a child. Do not reuse `jj-ws-root`.

`trunk/` is a clean reference checkout. `trunk()` is the base revision, which
can point to a remote bookmark with any name. `trunk@` is the checkout's own
change. `jw update` fetches once and refreshes the reference only if it can
safely advance from the previous tip. It does not update task workspaces.

## Daily use

- `jw add NAME` creates a new change on local `trunk()`. Use `--fetch` to fetch
  first, or `-r REV` to choose one parent. This does not create a bookmark.
- `jw add` prompts for a name and a parent. `jw switch` opens a fuzzy picker.
  Both commands print the absolute path. `jw root --project` prints the project root.
- `jw list --json` reads recorded state. `jw status [NAME]` runs live `jj status`
  and can snapshot edits. Run it before using `NAME@` as a parent if you want
  the latest files. Workspaces share history, bookmarks, and operations.
- `jw list -t` and `jw status -t` open terminal views. Use `j`/`k` or the arrow
  keys to move, `g`/`G` for the ends, and `q` to quit. Page Up/Down scrolls status.
- `jw doctor` checks the layout without repairing it. `jw update-stale NAME`
  requests an explicit refresh. `jw forget NAME` only forgets a missing checkout.
  `jw rename NAME` only repairs a name to match the current child directory.

## Removal

Stop writers first. File checks and deletion are not atomic.

```sh
jw rm review --dry-run
jw rm review
```

Or run `jw rm`, mark workspaces with Tab, and press Enter to review. Only `y`
confirms. The command protects the root, `trunk/`, and the current workspace.
It refuses unverified paths, nonempty changes, dependent changes, modified
files, and extra files, including ignored ones. It does not delete bookmarks.
A clean checkout can still be based on unpublished work. Check its parent.

`--dry-run` makes no changes. `--force` skips confirmation only. Removal with
`--force` requires explicit names. Multiple removals are not a transaction:
if one fails, earlier removals remain complete.

## Migration and recovery

Run `jw migrate --dry-run` at the repository root. The command detects the layout:

- **Git only:** Check out the default branch at its recorded remote tip.
  Migration uses `origin/HEAD` or the sole remote's HEAD without fetching.
  With no remote, the only local branch becomes `trunk()`. If the choice is
  ambiguous, initialize jj and configure `trunk()` first.
- **Colocated or non-colocated jj:** Keep a single clean workspace based on
  `trunk()`. Migration uses the existing jj repository and history.

Use a full, clean checkout with its own Git store. Move ignored and untracked
files out first. Stop other writers, then run `jw migrate`. Allow space for a
full copy in the sibling `PROJECT.jw-backup/` directory. For Git-only projects,
the backup is made before jj initialization and remains a plain Git repository.

If conversion fails after backup, keep both directories. Move the incomplete
project aside and restore `PROJECT.jw-backup/repository` to the original path.
Restore any saved `repo.toml` and `workspace.toml` at the paths reported by
`jj config path --repo` and `jj config path --workspace` in the restored repo.
Compare any existing config before replacing it. Check `jj status` and `jj log`.

Clone and migration install the bundled skill under both `.agents/skills/`
and `.claude/skills/`. `jw agent-skill` repairs missing copies. Use `--print`
to inspect the skill and `--replace` to request replacement of local edits.

If setup stopped before opt-in, run `jj workspace list` at the project root.
Continue only if `trunk/` is registered and the root has no working copy.

1. Run `jw agent-skill --dir .agents/skills` and repeat for `.claude/skills`.
2. If `jj ws` is unused, run `jj config set --repo aliases.ws '["util","exec","--","jw"]'`.
   Leave any existing alias intact.
3. Run `jj config set --repo jj-ws.enabled true`, then `jw doctor`.

## Shell integration and hooks

To let `switch` change your shell's directory, use one of:

```sh
eval "$(jw init bash)"
eval "$(jw init zsh)"
jw init fish | source
```

With integration, use `jw switch auth` directly. `--no-jj-wrapper` leaves `jj`
alone. The Nix package includes man pages and completions. `jw completion SHELL`
prints a completion script for Bash, Zsh, or Fish.

Optional hooks are argument arrays in the **repository** config, for example:

```toml
[jj-ws]
after-add = ["direnv", "status"]
```

`before-add` and `after-remove` run in the project root. `after-add` and
`before-remove` run in the child. Hooks receive `JW_ROOT`, `JW_PATH`, and
`JW_NAME`. Hook output goes to stderr. A failing hook stops the command; an
after-hook failure does not undo the operation. Only configure trusted programs.

## Development

`nix flake check` runs the Rust integration tests and a separate Bats suite
against the installed `jw` package. The Bats tests use local repositories
and real pseudo-terminals for the pickers and dashboards. See the
[coverage matrix](tests/COVERAGE.md) for tested scenarios and limits.

```sh
nix develop -c cargo test --locked
nix develop -c cargo clippy --locked --all-targets -- -D warnings
nix flake check
```

To run Bats directly, build the package first. Rebuild after changing Rust code.

```sh
nix build
nix develop -c bats tests/e2e
```

The tests use `result/bin/jw` by default. Set `JW` to another installed
`bin/jw` path to test that package and its files under `share/`.

## Releases

After CI passes on `main`, the release workflow publishes `v<VERSION>` from
`Cargo.toml` unless the tag already exists or the latest commit message
contains `[skip release]`.

[Releases](https://github.com/ahmedelgabri/jj-ws/releases) include SHA-256
checksums and archives for Linux (x86-64 and ARM64) and macOS (Apple Silicon).
Install Jujutsu and Git, extract the archive, and put `jw` on your `PATH`.
Shell completions and man pages are in `completions/` and `man/`.
