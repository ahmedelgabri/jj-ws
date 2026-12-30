use std::path::PathBuf;

use anyhow::Result;
use clap::{Command, CommandFactory, Subcommand, ValueEnum};

#[derive(Subcommand)]
pub enum Action {
    /// Print shell functions so switch can change the parent directory
    Init {
        shell: Shell,
        /// Wrap only jw, leaving the jj command alone
        #[arg(long)]
        no_jj_wrapper: bool,
    },
    /// Print shell completions
    Completion { shell: Shell },
    /// Generate man pages in a new directory
    Man { directory: PathBuf },
}

impl Action {
    pub fn run(self) -> Result<()> {
        match self {
            Self::Init {
                shell,
                no_jj_wrapper,
            } => shell.init(no_jj_wrapper),
            Self::Completion { shell } => shell.completion(crate::Cli::command()),
            Self::Man { directory } => {
                std::fs::create_dir(&directory)?;
                clap_mangen::generate_to(crate::Cli::command(), directory)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl Shell {
    fn completion(self, mut cli: Command) {
        use clap_complete::Shell as Generator;
        let shell = match self {
            Self::Bash => Generator::Bash,
            Self::Zsh => Generator::Zsh,
            Self::Fish => Generator::Fish,
        };
        clap_complete::generate(shell, &mut cli, "jw", &mut std::io::stdout());
    }

    fn init(self, no_jj_wrapper: bool) {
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
