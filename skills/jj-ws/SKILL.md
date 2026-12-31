---
name: jj-ws
description: Navigate and inspect a project managed by jw or jj ws, with a shared Jujutsu repository and separate child workspaces.
---

Run `jw root --project` for the management directory and `jw list --json` for recorded workspace state. Use `jw doctor` to diagnose layout problems. The repository alias `jj ws` runs `jw` when available.

- The project root has no working copy. Do not run `jj new`, `jj edit` or `jj sparse reset` there. Keep `trunk/` clean. Never reuse the reserved name `jj-ws-root`.
- After migration, `current/` may contain the original checkout, including private files. If automatic tracking is disabled there, use `jj file track PATH` only for intended additions.
- Work inside the requested child. From the project root, use `jj -R NAME status` to snapshot its files before comparing `NAME@` with `trunk()`. A recorded empty change does not guarantee clean files.
- Changes, bookmarks and operations are shared. Do not rewrite another workspace's history. Report stale files before running `jj -R NAME workspace update-stale`.
- Never infer that a workspace is disposable. Ask before removing or forgetting it. Check ignored and untracked files too. Do not delete directories directly or bypass confirmation.
