#!/usr/bin/env bats

load test_helper

@test "invalid names and occupied paths cannot redirect creation" {
	clone_project
	ln -s ../missing dangling
	mkdir existing
	refuse "invalid or reserved" jw add ../escape
	refuse "invalid or reserved" jw add task/../escape
	refuse "invalid or reserved" jw add jj-ws-root
	refuse "invalid or reserved" jw add jj/ws/root
	refuse "already exists" jw add dangling
	refuse "already exists" jw add existing
	[[ -L dangling && ! -e ../missing && ! -e ../escape && ! -e existing/.jj ]]
}

@test "separators flatten workspace names but not revision names" {
	clone_project
	jj --quiet bookmark create feature/auth -r 'trunk()'
	run -0 --separate-stderr jw add feature/auth -r feature/auth
	[[ $output == "$PWD/feature-auth" && ! -e feature ]]
	[[ $(jw switch 'feature\auth') == "$PWD/feature-auth" ]]
	[[ $(jj ws root --name feature/auth) == "$PWD/feature-auth" ]]
	run -0 jw status feature/auth
	[[ ${lines[0]} == feature-auth ]]
	refuse "already exists: feature-auth" jw add feature-auth
	refuse "already exists: feature-auth" jw add 'feature\auth'
	refuse "duplicate target: feature-auth" jw rm feature/auth feature-auth --force
	[[ -f feature-auth/file ]]
	run -0 jw rm feature/auth -n
	[[ $output == *"$PWD/feature-auth"* ]]
	jw rm feature/auth --force
	[[ ! -e feature-auth ]]
}

@test "revisions require a single parent and root history must be deliberate" {
	clone_project
	refuse "NAME@" jw add task -r @
	refuse "resolve to one" jw add task --revision 'all()'
	[[ ! -e task ]]
	jw add task -r 'root()'
	[[ -d task/.jj && ! -e task/file ]]
}

@test "workspace parents use recorded state until a live status snapshots edits" {
	clone_project
	jw add task
	printf 'pending\n' >task/file
	run -0 --separate-stderr jw ls --json
	jq -e 'any(.[]; .name == "task" and .empty)' <<<"$output"
	jw add before -r task@
	cmp before/file trunk/file
	run -0 --separate-stderr jw st task
	[[ $output == *file* && $stderr == *Rebased*descendant* ]]
	cmp before/file trunk/file
	jw add after --revision task@
	cmp after/file task/file
}

@test "status reports healthy workspaces when one path is missing" {
	clone_project
	jw add broken
	mv broken ../saved
	run -1 --separate-stderr jw status
	[[ $output == *trunk* && $stderr == *"broken: missing workspace"* ]]
	run -0 --separate-stderr jj ws ls --json
	jq -e 'any(.[]; .name == "broken" and .problem == "missing workspace")' <<<"$output"
}

@test "two processes racing for the same path produce one usable checkout" {
	clone_project
	jw add task >../out1 2>../err1 &
	local first=$!
	jw add task >../out2 2>../err2 &
	local second=$!
	local a=0 b=0
	wait "$first" || a=$?
	wait "$second" || b=$?
	[[ $((a + b)) == 1 ]]
	[[ $(<../out1)$(<../out2) == "$PWD/task" ]]
	[[ $(<../err1)$(<../err2) == *task* ]]
	[[ $(jw switch task) == "$PWD/task" ]]
	jw doctor
}

@test "scripts never enter a picker or mix JSON and a dashboard" {
	clone_project
	refuse "interactive terminal" jw switch
	refuse "interactive terminal" jw add
	refuse "interactive terminal" jw st -t
	run -2 --separate-stderr jw list --json --tui
	[[ -z $output && $stderr == *"cannot be used with"* ]]
}
