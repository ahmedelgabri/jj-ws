#!/usr/bin/env bats

load test_helper

@test "forget previews a missing registration and leaves the moved files intact" {
	clone_project
	jw add task
	refuse "only a missing workspace" jw forget task --force
	mv task ../moved
	refuse "missing workspace" jw doctor
	refuse "missing workspace" jw switch task
	run -0 jw forget task -n
	[[ $output == *"$PWD/task"* ]]
	refuse "terminal" jw forget task
	jj ws forget task --force
	jw doctor
	refuse "unknown workspace" jw switch task
	[[ -f ../moved/file ]]
}

@test "rename repairs only a name mismatch in the caller's directory" {
	clone_project
	jw add task
	cd task
	jj --quiet workspace rename wrong
	refuse "match the directory" jw rename other --force
	run -0 jw rename task --dry-run
	[[ $output == *"$PWD"*'wrong -> task'* ]]
	refuse "terminal" jw rename task
	jj ws rename task --force
	[[ $(jw switch task) == "$PWD" ]]
	jw doctor
}

@test "stale working files cannot be removed or silently repaired by a preview" {
	clone_project
	jw add task
	printf 'old checkout\n' >task/file
	jw status task
	jj --quiet restore --from 'trunk()' --into task@
	refuse "modified file" jw rm task --force
	run -0 jw update-stale task -n
	[[ $output == *"$PWD/task"* ]]
	refuse "terminal" jw update-stale task
	[[ $(<task/file) == 'old checkout' ]]
	jj ws update-stale task --force
	cmp task/file trunk/file
}

@test "doctor reports root reactivation without forgetting or repairing it" {
	clone_project
	jj --quiet new 'trunk()'
	local before
	before=$(jj --ignore-working-copy log -r @ --no-graph -T commit_id)
	refuse "root is active" jw doctor
	refuse "root is active" jw add task
	[[ $(jj --ignore-working-copy log -r @ --no-graph -T commit_id) == "$before" ]]
	[[ ! -e task ]]
}

@test "a forgotten child blocks removal even if another child now has its name" {
	clone_project
	jw add old
	jw add other
	jj --quiet workspace forget old
	refuse "unregistered workspace" jw doctor
	jj --quiet -R other workspace rename old
	run -1 --separate-stderr jw rm old --force
	[[ -z $output && $stderr == *workspace* ]]
	[[ -f old/file && -f other/file ]]
}

@test "user-level opt-in alone cannot enable workspace mutations" {
	clone_project
	jj config unset --repo jj-ws.enabled
	printf '[jj-ws]\nenabled = true\n' >"$JJ_CONFIG"
	refuse "not managed" jw doctor
	refuse "not managed" jj ws add task
	[[ ! -e task ]]
}
