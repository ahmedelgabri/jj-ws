#!/usr/bin/env bats

load test_helper

@test "clone never clears an existing checkout and keeps failed setup for inspection" {
	mkdir existing
	printf 'private\n' >existing/file
	refuse "cannot create existing" jw clone upstream existing
	[[ $(<existing/file) == private && ! -e existing/.jj ]]
	git init -q -b stable empty
	refuse "trunk()" jw clone empty unfinished
	[[ -d unfinished/.jj && ! -e unfinished/trunk ]]
}

@test "a user alias survives clone and doctor reports the conflict" {
	printf '[aliases]\nws = ["workspace"]\n' >"$JJ_CONFIG"
	run -0 --separate-stderr jw clone upstream project
	[[ $stderr == *"aliases.ws"* ]]
	cd "$output"
	refuse "aliases.ws" jw doctor
	run -0 --separate-stderr jj ws root --name trunk
	[[ $output == "$PWD/trunk" ]]
	[[ $(jw switch trunk) == "$PWD/trunk" ]]
}

@test "clone derives a name from a .git suffix and all root modes survive relocation" {
	mv upstream 'source repo.git'
	run -0 --separate-stderr jw clone "$PWD/source repo.git"
	[[ $output == "$PWD/source repo" ]]
	mv "$output" moved
	cd moved
	local root=$PWD
	jw add task
	mkdir task/nested
	cd task/nested
	[[ $(jw root) == "$root/task" ]]
	[[ $(jj ws root --project) == "$root" ]]
	[[ $(jw root --name trunk) == "$root/trunk" ]]
	run -2 --separate-stderr jw root --name task --project
	[[ -z $output && $stderr == *"cannot be used with"* ]]
}

@test "skill repair checks both copies before installing or replacing either" {
	clone_project
	local agents=.agents/skills/jj-ws/SKILL.md claude=.claude/skills/jj-ws/SKILL.md
	rm "$agents"
	printf 'mine\n' >"$claude"
	refuse "modified skill" jw agent-skill
	refuse "terminal" jw agent-skill --replace
	run -0 jw agent-skill --replace --force --dry-run
	[[ $output == *"$agents"*"$claude"* ]]
	[[ ! -e $agents && $(<"$claude") == mine ]]
	jj ws agent-skill --replace --force
	cmp "$agents" "$claude"
	jw agent-skill --print | cmp - "$agents"
}

@test "explicit skill directories work outside a project but never follow symlinks" {
	jw agent-skill --dir 'local skills'
	local skill='local skills/jj-ws/SKILL.md'
	jw agent-skill --print | cmp - "$skill"
	ln -s 'local skills' redirect
	refuse "symlink" jw agent-skill --dir redirect --replace --force
	jw agent-skill --print | cmp - "$skill"
}
