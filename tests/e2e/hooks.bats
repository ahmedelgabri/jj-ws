#!/usr/bin/env bats

load test_helper

@test "hooks receive the correct directory and path, without contaminating stdout" {
	clone_project
	tee ../record.sh >/dev/null <<'SH'
echo "$1"
echo "$1:$JW_NAME:$PWD:$JW_PATH" >> "$JW_ROOT/events"
SH
	for event in before-add after-add before-remove after-remove; do
		jj config set --repo "jj-ws.$event" "[\"sh\",\"$HOME/record.sh\",\"$event\"]"
	done
	run -0 --separate-stderr jw add task
	[[ $output == "$PWD/task" && $stderr == $'before-add\nafter-add' ]]
	run -0 --separate-stderr jw rm task --force
	[[ $output == 'Removed task' && $stderr == $'before-remove\nafter-remove' ]]
	diff -u - events <<EOF
before-add:task:$PWD:$PWD/task
after-add:task:$PWD/task:$PWD/task
before-remove:task:$PWD/task:$PWD/task
after-remove:task:$PWD:$PWD/task
EOF
}

@test "failed add hooks distinguish a veto from an already created workspace" {
	clone_project
	jj config set --repo jj-ws.before-add '["false"]'
	refuse "before-add failed" jw add task
	[[ ! -e task ]]
	jj config unset --repo jj-ws.before-add
	jj config set --repo jj-ws.after-add '["false"]'
	refuse "workspace created at $PWD/task" jw add task
	[[ $(jw switch task) == "$PWD/task" ]]
}

@test "an after-remove failure never retries a completed removal" {
	clone_project
	jw add task
	jj config set --repo jj-ws.after-remove '["false"]'
	run -1 --separate-stderr jw rm task --force
	[[ $output == 'Removed task' && $stderr == *'task was already removed'* ]]
	refuse "unknown workspace" jw rm task --force
	[[ ! -e task ]]
}
