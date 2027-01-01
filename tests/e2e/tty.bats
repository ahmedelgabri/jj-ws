#!/usr/bin/env bats

load test_helper

terminal() {
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" "$@"
	[[ $output == *$'\e[?1049h'*$'\e[?1049l'* ]]
}

approve() {
	terminal 0 jw "$@" -- confirm y
	[[ $output != *"DRY RUN"* && $output != *$'\e[?1049h'*$'\e[?1049h'* ]]
}

@test "interactive add and switch keep picker output out of captured paths" {
	clone_project
	terminal 0 bash -c 'jw add >../created' -- 'New workspace name' $'feature/alpha\r' 'trunk()' $'\r'
	[[ $(<../created) == "$PWD/feature-alpha" && -f feature-alpha/file ]]
	terminal 0 bash -c 'jw switch >../selected' -- 'alpha' $'\r'
	cmp ../created ../selected
}

@test "list and live status navigate workspaces and restore the terminal" {
	clone_project
	jw add alpha
	terminal 0 jw list --tui -- 'Commit' q
	[[ $output == *Workspace*Change*State* ]]
	printf 'edited\n' >alpha/edited.txt
	terminal 0 jw status --tui -- 'edited.txt' G 'trunk' g 'alpha' $'\e'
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

@test "migration dry runs show the plan without prompting or writing" {
	cd upstream
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" 0 env -u NO_COLOR jw migrate -n --force --
	[[ $output == *$'\e['*"Migration plan"*"DRY RUN"*Project*Backup*Workspace* ]]
	[[ $output == *"$PWD/trunk"*"1. "*"Back up"*"Initialize jj"*experimental*pending* ]]
	[[ $output != *confirm* && ! -e .jj && ! -e ../upstream.jw-backup ]]
	run -0 python3 "$BATS_TEST_DIRNAME/terminal.py" 0 jw migrate -n --
	[[ $output == *"Migration plan"*experimental* && $output != *$'\e'* ]]
}

@test "migration presents paths, steps, warning and confirmation in one review" {
	cd upstream
	approve migrate
	[[ $output == *Migration*plan*Project*Backup*Workspace*'1.'*Back*up*experimental*confirm* ]]
	[[ -f trunk/file && -d ../upstream.jw-backup/repository/.git ]]
}

@test "an incomplete or cancelled migration review leaves a Git checkout untouched" {
	cd upstream
	terminal 1 bash -c 'stty rows 8 && exec jw migrate' -- review y
	[[ $output == *cancelled* && $output != *confirm* && ! -e .jj && ! -e ../upstream.jw-backup ]]
	terminal 1 jw migrate -- confirm $'\x03'
	[[ $output == *cancelled* && ! -e .jj && ! -e ../upstream.jw-backup ]]
	[[ -z $(git status --porcelain) ]]
}

@test "one review covers both missing and modified skills" {
	clone_project
	local skill=.agents/skills/jj-ws/SKILL.md missing=.claude/skills/jj-ws/SKILL.md
	rm "$missing"
	printf 'custom\n' >"$skill"
	terminal 1 jw agent-skill --replace -- confirm $'\e'
	[[ $(<"$skill") == custom && ! -e $missing ]]
	approve agent-skill --replace
	[[ $output == *Install*"$missing"*Replace*"$skill"*confirm* ]]
	jw agent-skill --print | cmp - "$skill"
	cmp "$skill" "$missing"
}

@test "each workspace repair needs only the confirmation shown with its target" {
	clone_project
	jw add task
	(
		cd task
		jj --quiet workspace rename wrong
		approve rename task
		[[ $output == *wrong*task*confirm* ]]
	)
	printf 'edit\n' >task/file
	jw status task
	jj --quiet restore --from 'trunk()' --into task@
	approve update-stale task
	[[ $output == *Update*stale*project/task*confirm* ]]
	cmp task/file trunk/file
	mv task ../moved
	approve forget task
	[[ $output == *Forget*project/task*confirm* && -f ../moved/file ]]
	jw doctor
}
