#!/usr/bin/env bats

load test_helper

migrate_project() {
	cd 'old project' || return
	run -0 --separate-stderr jw migrate --dry-run
	[[ $output == *"$PWD/trunk"* && ! -e $PWD.jw-backup ]]
	[[ $output == *experimental*pending* && $output != *$'\e'* && -z $stderr ]]
	run -0 --separate-stderr jw migrate --force
	[[ $output == "$PWD" && $stderr == *"Backup: $PWD.jw-backup"* ]]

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

@test "an existing backup is never replaced, even with force" {
	git clone -q upstream project
	mkdir project.jw-backup
	printf 'preserve\n' >project.jw-backup/notes
	cd project
	refuse "backup path already exists" jw migrate --force
	[[ $(<../project.jw-backup/notes) == preserve && ! -e .jj && -d .git ]]
}

@test "migration rejects ignored files, staged changes and piped approval before Git import" {
	git clone -q upstream project
	cd project
	printf 'secret\n' >.env
	refuse ".env" jw migrate --force
	mv .env ../saved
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
