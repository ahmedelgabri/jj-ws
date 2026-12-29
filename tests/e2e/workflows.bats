#!/usr/bin/env bats

load test_helper

run_shell() {
	local shell=$1
	shift
	case "$shell" in
		bash) run -0 --separate-stderr bash --norc -c "$@" ;;
		# nix-darwin can still source machine-local settings from /etc/zshenv with -f.
		zsh) run -0 --separate-stderr env __ETC_ZSHENV_SOURCED=1 zsh -f -c "$@" ;;
		fish) run -0 --separate-stderr fish --no-config -c "$@" ;;
	esac
}

@test "clone, add, switch and remove work through jw and the jj ws alias" {
	clone_project
	local root=$PWD
	run -0 --separate-stderr jj ws add 'two words'
	[[ $output == "$root/two words" && -z $stderr ]]

	run -0 --separate-stderr jw switch 'two words'
	[[ $output == "$root/two words" && -z $stderr ]]
	cd "$output"
	run -0 --separate-stderr jj ws list --json
	[[ -z $stderr ]]
	jq -e --arg path "$PWD" '
		(map(.name) | sort) == ["trunk", "two words"] and
		[.[] | select(.current) | .root] == [$path]
	' <<<"$output"

	cd "$root"
	run -0 --separate-stderr jw rm 'two words' --force --dry-run
	[[ $output == *"$root/two words"* && -z $stderr ]]
	[[ -f 'two words/file' ]]
	run -1 --separate-stderr jj ws rm 'two words' </dev/null
	[[ -z $output && $stderr == *"interactive terminal"* ]]
	[[ -f 'two words/file' ]]
	run -0 --separate-stderr jj ws rm 'two words' --force
	[[ $output == "Removed two words" && -z $stderr ]]
	[[ ! -e 'two words' && -f trunk/file ]]
}

@test "shell integration without the jj wrapper leaves jj ws switch scriptable" {
	clone_project
	jw add 'two words'
	for shell in bash zsh fish; do
		jw init "$shell" --no-jj-wrapper >../integration
		run_shell "$shell" 'source ../integration && jw switch "two words" && pwd && jj ws switch trunk && pwd'
		[[ -z $stderr ]]
		[[ ${lines[0]} == "$PWD/two words" && ${lines[1]} == "$PWD/trunk" && ${lines[2]} == "${lines[0]}" ]]
	done
}

@test "installed completions, manuals and skill match the packaged CLI" {
	local share=${JW%/bin/jw}/share
	jw agent-skill --print | cmp - "$share/jj-ws/SKILL.md"
	jw completion bash | cmp - "$share/bash-completion/completions/jw.bash"
	jw completion zsh | cmp - "$share/zsh/site-functions/_jw"
	jw completion fish | cmp - "$share/fish/vendor_completions.d/jw.fish"
	[[ -s $share/man/man1/jw.1.gz && -s $share/man/man1/jw-migrate.1.gz ]]
}

@test "failed wrapped switches keep the caller in the original directory" {
	clone_project
	for shell in bash zsh fish; do
		jw init "$shell" >../integration
		run_shell "$shell" 'source ../integration && jj ws switch missing || pwd'
		[[ $output == "$PWD" && $stderr == *"unknown workspace: missing"* ]]
	done
}

@test "all three shells load their installed completions" {
	cd "${JW%/bin/jw}/share"
	run_shell bash 'source ./bash-completion/completions/jw.bash && complete -p jw'
	[[ $output == *"_jw"* && -z $stderr ]]
	run_shell zsh 'fpath+=(./zsh/site-functions); autoload -Uz compinit; compinit -D -i && whence -w _jw'
	[[ $output == "_jw: function" && -z $stderr ]]
	run_shell fish 'source ./fish/vendor_completions.d/jw.fish; complete -C "jw sw"'
	[[ $output == switch* && -z $stderr ]]
}

@test "manual generation outside a repository never overwrites an existing directory" {
	jw man pages
	[[ -s pages/jw.1 && -s pages/jw-add.1 && -s pages/jw-migrate.1 ]]
	printf 'custom\n' >pages/jw.1
	run -1 --separate-stderr jw man pages
	[[ -z $output && -n $stderr && $(<pages/jw.1) == custom ]]
}

@test "help, version and invalid arguments do not require a repository" {
	run -0 --separate-stderr jw --version
	[[ $output == 'jw '* && $output == "$(jw -V)" && -z $stderr ]]
	run -0 --separate-stderr jw --help
	[[ $output == *'Usage: jw <COMMAND>'* && -z $stderr ]]
	run -0 --separate-stderr jw help rm
	[[ $output == *'--dry-run'*'--force'* && $output == "$(jw rm -h)" && -z $stderr ]]
	run -2 --separate-stderr jw rm --sweep
	[[ -z $output && $stderr == *"--sweep"* ]]
}
