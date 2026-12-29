setup() {
	bats_require_minimum_version 1.5.0
	JW=$(realpath "${JW:-$BATS_TEST_DIRNAME/../../result/bin/jw}")
	[[ -x $JW ]]
	# jj ws resolves jw by name, even when the test supplies an absolute path.
	export PATH="${JW%/*}:$PATH"
	cd -P "$BATS_TEST_TMPDIR" || return
	export HOME="$PWD" XDG_CONFIG_HOME="$PWD/config" XDG_DATA_HOME="$PWD/data" XDG_CACHE_HOME="$PWD/cache"
	export JJ_CONFIG="$PWD/user.toml" JJ_USER=Test JJ_EMAIL=test@example.org
	export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_COUNT=0
	unset GIT_DIR GIT_COMMON_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_CONFIG_PARAMETERS GIT_TEMPLATE_DIR
	git init -q -b stable upstream
	printf 'initial\n' >upstream/file
	printf '.env\n' >upstream/.gitignore
	git -C upstream add file .gitignore
	git -C upstream config user.name Test
	git -C upstream config user.email test@example.org
	git -C upstream commit -qm initial
}

refuse() {
	local reason=$1
	shift
	run -1 --separate-stderr "$@" </dev/null
	[[ -z $output && $stderr == *"$reason"* ]]
}

clone_project() {
	local output
	run -0 --separate-stderr jw clone "$PWD/upstream" 'my project'
	[[ $output == "$PWD/my project" ]]
	cd "$output" || return
}
