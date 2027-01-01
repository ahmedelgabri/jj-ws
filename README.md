<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo-light.svg" alt="jj-ws">
  </picture>
</p>

# jj-ws

> [!WARNING]
>
> `jj-ws` is experimental. Back up your work before migrating a repository
> or removing a workspace.

Work on several Jujutsu changes at once, each in its own directory. Switch
tasks without changing the files in the workspace you just left.

`jj-ws` takes the same approach as [git-wt](https://github.com/ahmedelgabri/git-wt),
but for Jujutsu. One project directory holds the shared repository and all
your workspaces:

```text
my-project/
├── .jj/        # Shared Jujutsu repository
├── trunk/      # Clean reference workspace
├── auth/       # Your change
└── review/     # A separate change for review
```

Use `jw` to create, switch, and remove workspaces. In a managed project,
`jj ws` is an alias for `jw` unless that name was already in use.

## Contents

- [Installation](#installation)
  - [Nix flakes](#nix-flakes)
  - [Manual installation](#manual-installation)
  - [Shell completions](#shell-completions)
- [Usage](#usage)
  - [Clone a repository](#clone-a-repository)
  - [Convert an existing repository](#convert-an-existing-repository)
  - [Create a workspace](#create-a-workspace)
  - [Switch workspaces](#switch-workspaces)
  - [Remove workspaces](#remove-workspaces)
  - [Check and update workspaces](#check-and-update-workspaces)
- [Commands](#commands)
- [Hooks](#hooks)
- [Coding agents](#coding-agents)
- [Recovery](#recovery)
- [Development](#development)
- [Releases](#releases)

## Installation

### Nix flakes

The Nix package provides `jw` with Jujutsu and Git at runtime. It also
installs shell completions and man pages. To run `jj` or `git` directly,
install those commands separately.

```sh
nix profile add github:ahmedelgabri/jj-ws
```

To try it without installing:

```sh
nix run github:ahmedelgabri/jj-ws -- --help
```

### Manual installation

Install [Jujutsu](https://github.com/jj-vcs/jj) and Git. Download the
[latest release](https://github.com/ahmedelgabri/jj-ws/releases/latest)
for Linux (x86-64 or ARM64) or macOS (Apple Silicon). Each release includes
a SHA-256 checksum file.

Extract the archive and copy `jw` to a directory on your `PATH`. For example,
on Apple Silicon:

```sh
tar xzf jj-ws-0.1.0-darwin-arm64.tar.gz
cd jj-ws-0.1.0-darwin-arm64
mkdir -p ~/.local/bin
cp jw ~/.local/bin/
```

### Shell completions

For manual installs, copy the file for your shell from the extracted archive.
The man pages are in `man/`.

```sh
# Bash
mkdir -p ~/.local/share/bash-completion/completions
cp completions/jw.bash ~/.local/share/bash-completion/completions/jw

# Zsh
mkdir -p ~/.local/share/zsh/site-functions
cp completions/_jw ~/.local/share/zsh/site-functions/_jw

# Fish
mkdir -p ~/.config/fish/completions
cp completions/jw.fish ~/.config/fish/completions/jw.fish
```

For Zsh, include the destination directory in `fpath` before running `compinit`.
Completions are separate from [automatic directory switching](#switch-workspaces).

## Usage

When an action needs confirmation, `jw` shows the plan and the prompt
together. Review all items, scrolling with ↓ if needed. Press `y` to proceed.
Enter and Esc cancel. To print the plan and exit without making changes,
use `--dry-run`.

### Clone a repository

```sh
jw clone https://github.com/ahmedelgabri/jj-ws.git my-project
cd my-project
jj workspace list
```

The project root contains `.jj/` but has **no working copy**. Run `jj log`,
`jj git fetch`, or `jj workspace list` there. Run `jj new`, `jj edit`, and
commands that change files inside a child. Do not reuse `jj-ws-root`.

The `trunk/` workspace is independent of the remote's default bookmark name.
`trunk()` selects the base revision. `trunk@` selects the working-copy change
in `trunk/`.

### Convert an existing repository

**Migration is experimental.** Stop other writers and run `jw migrate` at
the repository root. Review the paths and steps before confirming. Use
`jw migrate --dry-run` for a read-only preview.

A clean checkout on the default branch or an empty jj change on `trunk()`
needs only `trunk/`. If you are working elsewhere or have local changes,
`jw migrate` creates two independent workspaces:

- `trunk/` is a clean checkout of the recorded default revision.
- `current/` keeps your original working files, including edits, deletions,
  ignored and untracked files, symlinks, permissions and empty directories.
  Git and jj metadata are managed separately. Continue your work here.

If the checkout contains files outside the recorded tree, migration sets
`snapshot.auto-track = "none()"` in `current/` only. This prevents a later
`jj status` from adding private files. Use `jj file track PATH` for new files.
To restore normal tracking, first ignore or move any private files, then
run `jj config unset --workspace snapshot.auto-track` inside `current/`.

Use a full checkout with its own Git store. Staged changes, nested
repositories and special files are not supported. If migration needs
`current/`, that name must be free at the repository root.

- **Git only:** Stay on your branch. Migration uses the recorded `origin/HEAD`
  or the sole remote's HEAD without fetching. With no remote, the only local
  branch becomes `trunk()`. If the choice is ambiguous, initialize jj and
  configure `trunk()` first.
- **Colocated or non-colocated jj:** Start with one active workspace and
  a mutable, conflict-free, single-parent change without dependents or tags.
  In a colocated checkout, Git HEAD must match the jj parent. Migration
  uses the existing history and snapshots edits to tracked files.

Allow space for a full copy in the sibling `PROJECT.jw-backup/` directory
and for the new workspaces. The backup includes private files. For Git-only
projects it is made before jj initialization and remains a plain Git repository.

See [Recovery](#recovery) if conversion or setup stops early.

### Create a workspace

```sh
jw add                        # Choose a name and parent interactively
jw add auth                   # Start from local trunk()
jw add review --fetch -r 'main@origin'
```

Use `--fetch` to fetch before choosing the parent. Replace `main@origin` with
a revision that exists in your repository. Each workspace starts with a new
change on top of its parent. `jw add` prints the absolute path and does not
create a bookmark.

In workspace names, `jw` replaces each `/` or `\` with `-`. For example,
`jw add feature/auth -r feature/auth` creates `feature-auth/` from the
`feature/auth` revision. Both `jw switch feature/auth` and
`jw switch feature-auth` select the same workspace. Adding either name
again fails. If jj already has a workspace with the literal input name,
`jw` refuses to redirect it to a different workspace. Use `feature-auth@`
in jj revsets.

### Switch workspaces

Without shell integration, `jw switch` prints the absolute path. Pass a name
or leave it out to open the picker:

```sh
cd "$(jw switch auth)"
cd "$(jw switch)"
```

To let `jw switch` and `jj ws switch` change directories directly, add the
matching line to your shell configuration:

```sh
# Bash: ~/.bashrc
eval "$(jw init bash)"

# Zsh: ~/.zshrc
eval "$(jw init zsh)"

# Fish: ~/.config/fish/config.fish
jw init fish | source
```

Reload your shell and run `jw switch auth`. If another tool already wraps
`jj`, pass `--no-jj-wrapper` to `jw init` and use `jw switch` instead.

### Remove workspaces

Stop writers first. File checks and deletion are not atomic.

```sh
jw rm review
```

Or run `jw rm`, mark workspaces with Tab, and press Enter to review. Only `y`
confirms. The command protects the root, `trunk/`, and the current workspace.
It refuses unverified paths, nonempty changes, dependent changes, modified
files, and extra files, including ignored ones. It does not delete bookmarks.
A clean checkout can still be based on unpublished work. Check its parent.

`--force` requires explicit names and skips confirmation, not safety checks.
Multiple removals are not a transaction: if one fails, earlier removals
remain complete.

### Check and update workspaces

```sh
jw list             # State at the last snapshot
jw list --json      # Machine-readable output
jw status           # Live changes across all workspaces
jw status auth      # Live changes in one workspace
jw doctor           # Check the layout without repairing it
jw update           # Fetch and refresh the reference workspace
```

The `State` column in `jw list` shows the last snapshot known to jj.
`empty` means the change matches its parent, not that the directory is empty.
`jw list` does not snapshot edits. `jw status` runs `jj status` and can
snapshot edits. To include the latest edits, run `jw status auth` before
using `auth@` as a parent. Workspaces share history, bookmarks, and operations.

Use `jw list -t` or `jw status -t` for an interactive view. Move with `j`/`k`
or the arrow keys, jump to either end with `g`/`G`, and quit with `q`.
Page Up and Page Down scroll the status view.

`jw update` fetches once and advances `trunk/` only if it is clean and the
previous base can fast-forward. It does not update task workspaces.

## Commands

| Command | Purpose |
| --- | --- |
| `clone SOURCE [DIRECTORY]` | Clone into a new managed project |
| `migrate` | Convert a Git or jj checkout and keep a backup (experimental) |
| `add [NAME]` | Create a workspace on a new change |
| `switch [NAME]` | Select a workspace and print its path |
| `root` | Print the workspace root, a named workspace with `--name`, or the project root with `--project` |
| `remove` / `rm` | Remove named workspaces or select several interactively |
| `list` / `ls` | Show recorded workspace state |
| `status` / `st` | Show live changes in one or all workspaces |
| `doctor` | Diagnose layout and configuration problems |
| `update` / `u` | Fetch and refresh the reference workspace |
| `forget NAME` | Remove a missing workspace registration without deleting files |
| `rename NAME` | Match the current workspace name to its existing directory |
| `update-stale NAME` | Refresh stale working files in one workspace |
| `init SHELL` | Set up automatic directory switching |
| `completion SHELL` | Print a shell completion script |
| `man DIRECTORY` | Generate man pages in a new directory |
| `agent-skill` | Install or repair coding agent instructions |

Run `jw <command> --help` for options.

## Hooks

Run commands before or after `jw add` and `jw remove`. Specify the program
and its arguments as an array in the **repository** config, for example:

```toml
[jj-ws]
after-add = ["direnv", "status"]
```

| Hook | Runs in |
| --- | --- |
| `before-add` | Project root before creation |
| `after-add` | New workspace after creation |
| `before-remove` | Workspace before removal |
| `after-remove` | Project root after removal |

Hooks receive `JW_ROOT`, `JW_PATH`, and `JW_NAME`. Output goes to stderr.
A failing hook stops the command. An after-hook failure does not undo the
operation. Only configure trusted programs.

## Coding agents

`jw clone` and `jw migrate` install the [bundled skill](skills/jj-ws/SKILL.md)
in both locations at the project root, outside the workspaces:

- `.agents/skills/jj-ws/SKILL.md`
- `.claude/skills/jj-ws/SKILL.md`

Run `jw agent-skill --print` to inspect it. Use `jw agent-skill` to repair
missing copies or `jw agent-skill --replace` to review and replace local edits.

## Recovery

If conversion fails after backup, keep both directories. Move the incomplete
project aside and restore `PROJECT.jw-backup/repository` to the original path.
Restore any saved `repo.toml` and `workspace.toml` at the paths reported by
`jj config path --repo` and `jj config path --workspace` in the restored repo.
Compare any existing config before replacing it. Check `jj status` and `jj log`.

If setup stopped before opt-in, run `jj workspace list` at the project root.
Continue only if `trunk/` is registered and the root has no working copy.

1. Run `jw agent-skill --dir .agents/skills` and repeat for `.claude/skills`.
2. If `jj ws` is unused, run `jj config set --repo aliases.ws '["util","exec","--","jw"]'`.
   Leave any existing alias intact.
3. Run `jj config set --repo jj-ws.enabled true`, then `jw doctor`.

## Development

`nix flake check` runs the Rust integration tests and a separate Bats suite
against the installed `jw` package. The Bats tests use local repositories
and real pseudo-terminals for the pickers and dashboards. See the
[coverage matrix](tests/COVERAGE.md) for tested scenarios and limits.

```sh
nix develop -c cargo fmt --all --check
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

Run `nix run .#crap` from the repository root to measure line coverage across
both suites. [cargo-crap](https://github.com/minikin/cargo-crap) combines
coverage and complexity to rank functions. The local report highlights scores
above 30. CI runs `nix run .#crap -- --fail-above` to fail on those scores.
The LCOV file is `target/crap/lcov.info`. For all functions in JSON, run
`nix run .#crap -- --format json`.

## Releases

After CI passes on `main`, the workflow publishes the version from
`Cargo.toml` as a GitHub release (for example, `v0.1.0`). It skips publication
if the tag already exists or the latest commit message contains `[skip release]`.
