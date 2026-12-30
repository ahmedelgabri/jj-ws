#!/usr/bin/env bats

load test_helper

terminal() {
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" "$@"
	[[ $output == *$'\e[?1049h'*$'\e[?1049l'* ]]
}

@test "interactive add and switch keep picker output out of captured paths" {
	clone_project
	terminal 0 bash -c 'jw add >../created' -- 'New workspace name' $'alpha\r' 'trunk()' $'\r'
	[[ $(<../created) == "$PWD/alpha" && -f alpha/file ]]
	terminal 0 bash -c 'jw switch >../selected' -- 'alpha' $'\r'
	cmp ../created ../selected
}

@test "list and live status navigate workspaces and restore the terminal" {
	clone_project
	jw add alpha
	terminal 0 jw list --tui -- 'Commit' q
	[[ $output == *Workspace*Change*State* ]]
	printf 'edited\n' >alpha/edited.txt
	terminal 0 jw status --tui -- 'edited.txt' G 'trunk' $'\e'
}

@test "Enter without a marked item or at review cancels removal" {
	clone_project
	jw add alpha
	terminal 1 jw rm -- 'alpha' $'\r'
	[[ $output == *cancelled* && $output != *confirm* ]]
	terminal 1 jw rm alpha -- 'confirm' $'\r'
	[[ $output == *cancelled* && -f alpha/file ]]
}

@test "marking workspaces and confirming removes only the reviewed selection" {
	clone_project
	jw add alpha
	jw add beta
	jw add gamma
	terminal 0 jw rm -- 'gamma' $'\t' '[1]' $'\t' 'gamma' $'\r' 'confirm' y
	[[ ! -e alpha && ! -e beta && -f gamma/file && -f trunk/file ]]
}

@test "Escape or Ctrl-C cancels real pickers without printing a path" {
	clone_project
	terminal 1 bash -c 'jw switch >../selection' -- trunk $'\e'
	[[ $output == *cancelled* && ! -s ../selection ]]
	terminal 1 jw add -- 'New workspace name' $'alpha\r' 'trunk()' $'\x03'
	[[ $output == *cancelled* && ! -e alpha ]]
}

@test "interactive removal preview never deletes or asks for confirmation" {
	clone_project
	jw add task
	terminal 0 jw rm --dry-run -- task $'\t' '[1]' $'\r'
	[[ $output == *"$PWD/task"*pending* && $output != *confirm* && -f task/file ]]
}

@test "a small terminal can exit the browser but cannot approve an unseen review" {
	clone_project
	jw add task
	terminal 0 bash -c 'stty cols 30 rows 6 && exec jw list -t' -- resize q
	terminal 1 bash -c 'stty cols 30 rows 6 && exec jw rm task' -- Resize y
	[[ $output == *cancelled* && -f task/file ]]
}

@test "NO_COLOR suppresses colors and TERM=dumb refuses interactive screens" {
	clone_project
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" 0 jw list --
	[[ $output == *Workspace*Change*State*trunk* && $output != *$'\e'* ]]
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" 1 env TERM=dumb jw list -t --
	[[ $output == *"interactive terminal"* && $output != *$'\e'* ]]
}

@test "Ctrl-C during migration review leaves a Git checkout untouched" {
	cd upstream
	terminal 1 jw migrate -- confirm $'\x03'
	[[ $output == *cancelled* && ! -e .jj && ! -e ../upstream.jw-backup ]]
	[[ -z $(git status --porcelain) ]]
}

@test "skill replacement requires its own affirmative answer" {
	clone_project
	local skill=.agents/skills/jj-ws/SKILL.md
	printf 'custom\n' >"$skill"
	terminal 1 jw agent-skill --replace -- confirm $'\e'
	[[ $(<"$skill") == custom ]]
	terminal 0 jw agent-skill --replace -- confirm y
	jw agent-skill --print | cmp - "$skill"
}
