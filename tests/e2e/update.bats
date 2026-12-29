#!/usr/bin/env bats

load test_helper

advance_upstream() {
	printf 'next\n' >"$HOME/upstream/file"
	git -C "$HOME/upstream" commit -qam next
}

@test "update advances only the reference and a second update is a no-op" {
	clone_project
	jw add task
	printf 'unfinished\n' >task/file
	advance_upstream
	cd task
	run -0 --separate-stderr jj ws u
	[[ $output == 'Updated trunk to '* ]]
	cmp ../trunk/file "$HOME/upstream/file"
	[[ $(<file) == unfinished ]]
	run -0 jw update
	[[ $output == 'trunk is up to date' ]]
}

@test "a dirty or dependent trunk blocks update before fetch" {
	clone_project
	advance_upstream
	printf 'local\n' >trunk/file
	refuse "modified file" jw update
	[[ $(<trunk/file) == local ]]
	printf 'initial\n' >trunk/file
	jw add stacked -r trunk@
	refuse "dependent changes" jw update
	jw add baseline
	[[ $(<baseline/file) == initial ]]
}

@test "rewritten upstream history does not replace the reference checkout" {
	clone_project
	printf 'rewritten\n' >../upstream/file
	git -C ../upstream commit -qam replacement --amend
	refuse "did not fast-forward" jw update
	[[ $(<trunk/file) == initial ]]
}

@test "an unavailable remote stops update and fetch-on-add but not local add" {
	clone_project
	mv ../upstream ../offline
	refuse "git fetch failed" jw update
	refuse "git fetch failed" jw add task --fetch
	[[ ! -e task ]]
	jw add task
	cmp trunk/file task/file
}

@test "fetch-on-add resolves the new parent without moving older workspaces" {
	clone_project
	advance_upstream
	jw add local
	jw add fresh --fetch
	[[ $(<local/file) == initial && $(<trunk/file) == initial ]]
	cmp fresh/file ../upstream/file
}
