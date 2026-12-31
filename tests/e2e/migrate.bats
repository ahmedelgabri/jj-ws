#!/usr/bin/env bats

load test_helper

migrate_project() {
	cd 'old project' || return
	run -0 --separate-stderr jw migrate --dry-run
	[[ $output == *"$PWD/trunk"* && $output != *"$PWD/current"* && ! -e $PWD.jw-backup ]]
	[[ $output == *experimental*pending* && $output != *$'\e'* && -z $stderr ]]
	run -0 --separate-stderr jw migrate --force
	[[ $output == "$PWD" && $stderr == *"Backup: $PWD.jw-backup"* && ! -e current ]]

	run -0 --separate-stderr jj ws add 'first task'
	[[ $output == "$PWD/first task" && -z $stderr ]]
	cd "$output" || return
	cmp file ../../upstream/file
	run -0 --separate-stderr jw switch trunk
	[[ $output == "$(cd ../trunk && pwd -P)" && -z $stderr ]]
}

@test "migrate a plain Git checkout and start a task" {
	git clone -q upstream 'old project'
	migrate_project
}

@test "migrate a colocated jj checkout and start a task" {
	jj --quiet git clone --colocate upstream 'old project'
	migrate_project
}

@test "migrate a non-colocated jj checkout and start a task" {
	jj --quiet git clone --no-colocate upstream 'old project'
	migrate_project
}

@test "clean migration preserves directory permissions across umask changes" {
	mkdir -p upstream/src/nested
	git -C upstream mv file src/nested/file
	git -C upstream commit -qm 'add nested directories'
	for mask in 077 002; do
		git clone -q upstream "$mask"
		(
			cd "$mask" || exit 1
			chmod 755 src src/nested
			umask "$mask"
			jw migrate --force
			[[ ! -e current && -f trunk/src/nested/file ]]
			python3 -c 'import os, sys; assert all(os.stat(p).st_mode & 0o777 == 0o755 for p in sys.argv[1:])' trunk/src trunk/src/nested
		)
	done
}

@test "an existing backup is never replaced, even with force" {
	git clone -q upstream project
	mkdir project.jw-backup
	printf 'preserve\n' >project.jw-backup/notes
	cd project
	refuse "backup path already exists" jw migrate --force
	[[ $(<../project.jw-backup/notes) == preserve && ! -e .jj && -d .git ]]
}

@test "an ignored file alone requires current, not a dirty trunk" {
	cd upstream
	printf 'private\n' >.env
	run -0 jw migrate --dry-run --force
	[[ $output == *"$PWD/current"* && ! -e .jj && ! -e ../upstream.jw-backup ]]
	jw migrate --force
	[[ $(<current/.env) == private && ! -e .env && ! -e trunk/.env ]]
	cmp current/.env ../upstream.jw-backup/repository/.env
}

@test "a local file replacing a tracked directory stays untracked after jj status" {
	cd upstream
	mkdir config
	git mv file config/file
	git commit -qm 'move into directory'
	rm config/file
	rmdir config
	printf 'private\n' >config
	jw migrate --force
	[[ $(<current/config) == private && -f trunk/config/file ]]
	cd current
	jj status
	[[ $(jj diff -s) == "D config/file" ]]
}

@test "migration preserves a jj change off trunk, tracked deletions and local files" {
	for mode in colocate no-colocate; do
		jj --quiet git clone "--$mode" upstream "$mode"
		(
			cd "$mode" || exit 1
			jj --quiet new 'trunk()-'
			printf 'topic\n' >topic
			jj --quiet commit -m unpublished
			rm topic
			jj --quiet describe -m 'in progress'
			local original
			original=$(jj log --no-graph -r @ -T commit_id)
			mkdir -p cache/empty
			printf 'secret\n' >cache/private
			chmod 600 cache/private
			ln -s private cache/link
			jw migrate --dry-run
			[[ $(jj --ignore-working-copy log --no-graph -r @ -T commit_id) == "$original" ]]
			jw migrate --force
			[[ $(jj -R current log --no-graph -r @ -T commit_id) == "$original" ]]
			[[ -f current/.git && ! -e current/topic && -d current/cache/empty ]]
			[[ -L current/cache/link && $(readlink current/cache/link) == private ]]
			[[ $(<current/cache/private) == secret && ! -e trunk/cache && -f trunk/file ]]
			python3 -c 'import os; assert os.stat("current/cache/private").st_mode & 0o777 == 0o600'
			jw doctor
		)
	done
}

@test "unsnapshotted jj edits survive while preview and cancellation leave them alone" {
	jj --quiet git clone --colocate upstream project
	cd project
	local before
	before=$(jj --ignore-working-copy log --no-graph -r @ -T commit_id)
	printf 'unsaved\n' >file
	run -0 jw migrate -n
	[[ $output == *"$PWD/current"* ]]
	refuse "interactive terminal" jw migrate
	[[ $(jj --ignore-working-copy log --no-graph -r @ -T commit_id) == "$before" ]]
	[[ ! -e ../project.jw-backup && ! -e current && $(<file) == unsaved ]]
	jw migrate --force
	[[ $(<current/file) == unsaved && $(<trunk/file) == initial ]]
	[[ $(jj -R current diff -s) == "M current/file" ]]
	jw doctor
}

@test "migration refuses a Git branch switch that jj has not imported" {
	jj --quiet git clone --colocate upstream project
	cd project
	printf 'public\n' >local
	jj --quiet commit -m topic
	git switch -q -c other HEAD~1
	printf 'private\n' >local
	refuse "Git HEAD" jw migrate --force
	[[ $(git status --porcelain) == "?? local" && $(<local) == private ]]
	[[ ! -e ../project.jw-backup && ! -e current ]]
}

@test "migration refuses an occupied current destination before backup" {
	cd upstream
	ln -s missing current
	refuse "workspace path already exists" jw migrate --force
	[[ -L current && ! -e .jj && ! -e ../upstream.jw-backup ]]
}

@test "migration rejects staged changes and piped approval before Git import" {
	git clone -q upstream project
	cd project
	printf 'new\n' >local
	git add -N local
	refuse "staged changes" jw migrate --force
	git restore --staged local
	printf 'staged\n' >file
	git add file
	refuse "file" jw migrate -n
	[[ $(git show :file) == staged ]]
	git restore --source HEAD --staged --worktree file
	run -1 --separate-stderr bash -c 'echo y | jw migrate'
	[[ -z $output && $stderr == *"interactive terminal"* ]]
	[[ ! -e .jj && ! -e ../project.jw-backup ]]
}

@test "failed jj initialization leaves a usable Git backup and gives its location" {
	git clone -q upstream project
	cd project
	local head
	head=$(git rev-parse HEAD)
	printf '[invalid\n' >"$JJ_CONFIG"
	run -1 --separate-stderr jw migrate --force
	[[ -z $output && $stderr == *"migration incomplete"*"$PWD.jw-backup/repository"* ]]
	cd ../project.jw-backup/repository
	[[ ! -e .jj && $(git rev-parse HEAD) == "$head" ]]
	[[ -z $(git status --porcelain) ]]
	cmp file ../../upstream/file
}

@test "migration rejects a jj repository that already has another workspace" {
	jj --quiet git clone --no-colocate upstream project
	cd project
	jj --quiet workspace add ../other
	refuse "single active workspace" jw migrate --force
	[[ ! -e ../project.jw-backup && -f file && -f ../other/file ]]
}
