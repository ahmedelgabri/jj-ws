# CLI coverage

`nix flake check` runs two suites. [Rust integration tests](layout.rs) inspect
repository state. [Bats](e2e/) runs the installed `jw` and `jj ws` against
local repositories. The [terminal driver](e2e/terminal.py) sends keys to a
real pseudo-terminal after it sees each prompt. There are no mock commands.

The table maps the public command surface to scenarios, not line coverage.
The Bats column names files under `tests/e2e/` without the `.bats` suffix.

| Command and options | Bats | Behavior checked |
| --- | --- | --- |
| `clone SOURCE [DIRECTORY]` | setup, workflows | Derived names, spaces, relocation, existing directories, empty remotes, alias conflicts |
| `migrate` | migrate, tty | Git and both jj layouts, trunk-only vs. retained checkout, off-trunk history, tracked edits and deletions, untracked and ignored files, modes, symlinks, empty directories, staged changes, collisions, multiple workspaces, cancelled review, failure after backup |
| `agent-skill --print --dir --replace` | setup, tty, workflows | Bundled content, two destinations, missing and modified copies, symlinks, replacement review |
| `add [NAME] -r/--revision --fetch` | daily, update, tty, hooks | Parent selection, deliberate `root()`, invalid revsets, separator normalization, name collisions, concurrent adds, local versus fetched bases, clean path output |
| `switch [NAME]` | workflows, daily, repair, tty | Absolute paths, missing targets, selection, cancellation, shell directory changes |
| `root [--project / --name NAME]` | setup, daily | Nested callers after a move, named paths, incompatible flags |
| `list` / `ls --json -t/--tui` | daily, workflows, tty | Recorded versus live state, current caller, missing paths, JSON and TUI exclusion, keyboard exit |
| `status` / `st [NAME] -t/--tui` | daily, repair, tty | Snapshot and descendant rebase, partial failures, live changes, navigation, headless refusal |
| `remove` / `rm [NAME...]` | removal, daily, hooks, repair, tty, workflows | Protected targets, ambiguous names, duplicates, ignored and stale files, symlinked workspaces, nested tracked symlinks, dependencies, multi-selection, cancellation, preflight and partial removal |
| `update` / `u` | update | Fast-forward, no-op, dirty or dependent trunk, rewritten remote, fetch failure, untouched tasks |
| `doctor` | setup, repair | Root reactivation, alias conflict, missing and unregistered workspaces, repository opt-in |
| `forget NAME` | repair | Only missing registrations, moved files preserved |
| `rename NAME` | repair | Only repair a mismatch in the caller's directory |
| `update-stale NAME` | repair | Explicit repair after an external rewrite, no implicit repair during removal or preview |
| `init SHELL [--no-jj-wrapper]` | workflows | Bash, Zsh, Fish, failed switches, unwrapped `jj ws` path output |
| `completion SHELL` | workflows | Compare installed scripts with generated output and load them in all three shells |
| `man DIRECTORY` | workflows | Installed pages, generated subcommands, refusal to overwrite a directory |
| `help`, `-h` / `--help`, `-V` / `--version` | workflows | Help via alias, version, invalid option, execution outside a repository |

## Shared checks

- `-n` / `--dry-run` and `--force` apply to migration, removal, skill
  replacement, and all three repair commands. Each has preview and forced
  execution cases. Removal and skill replacement also exercise both flags
  together. A preview must not become a write.
- `hooks.bats` and `removal.bats` check hook order, context, output routing,
  vetoes, changes after approval, and failures after a completed operation.
- `tty.bats` checks `NO_COLOR`, `TERM=dumb`, narrow terminals, cancellation,
  one confirmation per action, and alternate-screen restoration.
  `workflows.bats` checks exit status, stdout and stderr separately for scripts.
- Rust also verifies backup restoration, commit identity, operation history,
  preservation of unpublished work, and both shell wrappers on successful
  switches. The Bats suite does not repeat every repository assertion.

## Limits

The remote fixtures use local paths. These tests do not verify SSH or HTTP
credentials, hard process termination during a filesystem write, disk
exhaustion, or every possible interleaving with another writer. Migration
cancellation is tested at review, and recovery is tested separately after
an actual initialization failure. Neither proves crash atomicity.
