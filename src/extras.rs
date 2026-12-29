use clap::{Command, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl Shell {
    pub fn completion(self, mut cli: Command) {
        use clap_complete::Shell as Generator;
        let shell = match self {
            Self::Bash => Generator::Bash,
            Self::Zsh => Generator::Zsh,
            Self::Fish => Generator::Fish,
        };
        clap_complete::generate(shell, &mut cli, "jw", &mut std::io::stdout());
    }

    pub fn init(self, no_jj_wrapper: bool) {
        let (jw, jj) = match self {
            Self::Bash | Self::Zsh => (POSIX, POSIX_JJ),
            Self::Fish => (FISH, FISH_JJ),
        };
        print!("{jw}");
        if !no_jj_wrapper {
            print!("{jj}");
        }
    }
}

const POSIX: &str = r#"_jw_switch() {
    local dir
    dir=$(command "$@") || return $?
    case "$dir" in
        /*) cd -- "$dir" ;;
        *) printf '%s\n' "$dir" ;;
    esac
}
jw() {
    if [ "${1-}" = switch ]; then
        _jw_switch jw "$@"
    else
        command jw "$@"
    fi
}
"#;

const POSIX_JJ: &str = r#"jj() {
    if [ "${1-}" = ws ] && [ "${2-}" = switch ]; then
        _jw_switch jj "$@"
    else
        command jj "$@"
    fi
}
"#;

const FISH: &str = r#"function _jw_switch
    set -l dir (command $argv)
    or return $status
    if test (count $dir) -eq 1; and string match -q '/*' -- "$dir"
        cd -- "$dir"
    else
        printf '%s\n' $dir
    end
end
function jw --wraps jw
    if test "$argv[1]" = switch
        _jw_switch jw $argv
    else
        command jw $argv
    end
end
"#;

const FISH_JJ: &str = r#"function jj --wraps jj
    if test "$argv[1]" = ws; and test "$argv[2]" = switch
        _jw_switch jj $argv
    else
        command jj $argv
    end
end
"#;
