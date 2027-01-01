#!/usr/bin/env bats

load test_helper

@test "a literal jj workspace name cannot redirect removal to a different workspace" {
	clone_project
	jw add feature-auth
	jj --quiet workspace add --name 'feature\auth' --sparse-patterns full --colocate -r 'trunk()' './feature\auth'
	refuse "ambiguous workspace" jw rm 'feature\auth' --force
	[[ -f 'feature\auth/file' && -f feature-auth/file ]]
}

@test "force still requires distinct named targets and protects the caller and trunk" {
	clone_project
	jw add task
	refuse "explicit workspace names" jw rm --force
	refuse "duplicate target" jw remove task task --force
	refuse "protected" jj ws rm task trunk --force
	cd task
	refuse "current workspace" jw rm task --force
	[[ -f file && -f ../trunk/file ]]
}

@test "an ignored secret added after preview blocks the whole removal" {
	clone_project
	jw add first
	jw add second
	run -0 jw rm -n first second
	[[ $output == *"$PWD/first"*"$PWD/second"* ]]
	printf 'private\n' >second/.env
	refuse ".env" jw rm --force first second
	[[ -f first/file && $(<second/.env) == private ]]
}

@test "review does not snapshot edits or run removal hooks" {
	clone_project
	jw add task
	jj config set --repo jj-ws.before-remove '["touch","../ran"]'
	local before
	before=$(jw list --json)
	printf 'unsaved\n' >task/file
	refuse "modified file" jw remove task --dry-run
	[[ $(jw list --json) == "$before" && ! -e ran ]]
	cp trunk/file task/file
	jw rm task -n
	refuse "terminal" jw rm task
	[[ ! -e ran && -f task/file ]]
}

@test "removal checks nested tracked symlink targets without following them" {
	mkdir upstream/nested
	ln -s ../file upstream/nested/link
	git -C upstream add nested/link
	git -C upstream commit -qm 'track a nested symlink'
	clone_project
	jw add task
	ln -sfn ../.gitignore task/nested/link
	refuse "modified file" jw rm task --force
	[[ $(readlink task/nested/link) == ../.gitignore ]]
	ln -sfn ../file task/nested/link
	jw rm task --force
	[[ ! -e task && -L trunk/nested/link ]]
}

@test "removal refuses a symlink substituted for a registered directory" {
	clone_project
	jw add task
	mv task ../saved
	ln -s ../saved task
	refuse "symlinked workspace" jw rm task --force
	[[ -L task && -f ../saved/file ]]
}

@test "an empty working change with a dependent workspace is protected" {
	clone_project
	jw add parent
	jw add child -r parent@
	refuse "dependent changes" jw rm parent --force
	[[ -f child/file && -f parent/file ]]
}

@test "a before-remove hook cannot change the approved files" {
	clone_project
	jw add task
	jj config set --repo jj-ws.before-remove '["sh","-c","echo new > file"]'
	refuse "modified file" jw rm task --force
	[[ $(<task/file) == new ]]
}

@test "partial removal reports completed targets and stops at the failed hook" {
	clone_project
	jw add first
	jw add second
	jw add third
	jj config set --repo jj-ws.before-remove '["test","-d","../first"]'
	run -1 --separate-stderr jw remove first second third --force
	[[ $output == 'Removed first' && $stderr == *'before-remove failed'* ]]
	[[ ! -e first && -f second/file && -f third/file ]]
	jw doctor
}
