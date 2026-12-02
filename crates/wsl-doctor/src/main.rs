//! `wsl-doctor` — diagnose common WSL2 problems and fix some of them.
//!
//! Thin binary: parse arguments, collect a snapshot from the real system, then
//! hand off to `doctor` (check), `remedy` (fix, undo) or, with no arguments on
//! a terminal, `cockpit` (the TUI). All logic lives in the library crates.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};
use doctor::render::{Lang, render_json, render_text};
use remedy::cli::{FixRequest, Terminal, run_fix, run_undo};
use remedy::{FixOptions, RealExecutor, state_dir};

/// Exit code when the program itself fails (not a diagnosis result).
const EXIT_FAILURE: u8 = 2;

#[derive(Parser)]
#[command(name = "wsl-doctor", version, about)]
struct Cli {
    /// Without a command, the TUI starts (on a terminal only).
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug, PartialEq, Eq)]
enum Command {
    /// Check for common WSL2 problems. Exits 1 if any warning is found.
    #[command(
        after_help = "Exit codes:\n  0: no warning, and every check was done\n  1: at least one warning\n  2: wsl-doctor itself failed\n  3: no warning, but some checks could not be done (see UNKNOWN): run again\n     if Windows was slow; it stays 3 where git or the Windows programs\n     are missing, or outside WSL2"
    )]
    Check {
        /// Print machine-readable JSON instead of text (independent of language).
        #[arg(long)]
        json: bool,
    },
    /// Fix a problem found by `check`: preview, confirm, back up, apply.
    Fix {
        /// The check to fix, e.g. git-autocrlf.
        check_id: String,
        /// Show what would change; change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Memory limit for wslconfig-memory, e.g. 8GB.
        #[arg(long)]
        memory: Option<String>,
    },
    /// Undo the most recent fix, if nothing changed since.
    Undo {
        /// Show what would change; change nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        None => tui(),
        Some(command) => exit(run_command(command)),
    }
}

/// Runs one command and returns its exit code.
fn run_command(command: Command) -> i32 {
    match command {
        Command::Check { json } => check(json),
        Command::Fix {
            check_id,
            dry_run,
            memory,
        } => run_fix_command(&check_id, dry_run, memory),
        Command::Undo { dry_run } => run_undo_command(dry_run),
    }
}

/// The command the TUI's `f` or `u` runs: `fix` or `undo` exactly as typed
/// by hand, never as a dry run, so they preview and ask `[y/N]` as usual.
fn tui_command(request: cockpit::Request) -> Command {
    match request {
        cockpit::Request::Fix { check_id, memory } => Command::Fix {
            check_id,
            dry_run: false,
            memory,
        },
        cockpit::Request::Undo => Command::Undo { dry_run: false },
    }
}

/// The TUI needs a terminal on both ends; otherwise show the help instead.
fn tui() -> ExitCode {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        let help = Cli::command().render_help();
        let _ = writeln!(std::io::stderr(), "{help}");
        return ExitCode::from(EXIT_FAILURE);
    }
    // The TUI steps aside while these run on the plain terminal.
    let mut flow = |request| run_command(tui_command(request));
    match cockpit::run(lang(), &mut flush_stdin, &mut flow) {
        Ok(code) => exit(code),
        Err(err) => fail(&format!("the terminal UI failed: {err}")),
    }
}

fn check(json: bool) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(err) => return fail_code(&format!("cannot read the current directory: {err}")),
    };
    let snapshot = probe::static_snapshot(&probe::System::real(), &cwd);
    let report = doctor::run_all(&snapshot);
    let text = if json {
        match render_json(&report, &snapshot) {
            Ok(mut text) => {
                text.push('\n');
                text
            }
            Err(err) => return fail_code(&format!("cannot serialize the report: {err}")),
        }
    } else {
        render_text(&report, lang())
    };

    let mut stdout = std::io::stdout().lock();
    if let Err(err) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        return fail_code(&format!("cannot write the report: {err}"));
    }
    report.exit_code()
}

/// `wsl-doctor fix`; returns its exit code. Also run from the TUI.
fn run_fix_command(check_id: &str, dry_run: bool, memory: Option<String>) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(err) => return fail_code(&format!("cannot read the current directory: {err}")),
    };
    let Some(journal_dir) = journal_dir() else {
        return fail_code(NO_STATE_DIR);
    };
    let sys = probe::System::real();
    let snapshot = probe::static_snapshot(&sys, &cwd);
    let recheck = || probe::static_snapshot(&probe::System::real(), &cwd);
    let req = FixRequest {
        check_id,
        options: FixOptions { memory },
        dry_run,
    };
    with_terminal(|term| {
        run_fix(
            &req,
            &snapshot,
            &sys,
            &RealExecutor,
            &journal_dir,
            &recheck,
            term,
        )
    })
}

/// `wsl-doctor undo`; returns its exit code. Also run from the TUI.
fn run_undo_command(dry_run: bool) -> i32 {
    let Some(journal_dir) = journal_dir() else {
        return fail_code(NO_STATE_DIR);
    };
    let sys = probe::System::real();
    with_terminal(|term| run_undo(dry_run, &sys, &RealExecutor, &journal_dir, term))
}

const NO_STATE_DIR: &str =
    "cannot find the state directory (neither XDG_STATE_HOME nor HOME is set to an absolute path)";

/// Runs `f` with the real stdout, stdin, and whether both are terminals.
/// A change is confirmed only on a terminal at both ends: the user must see
/// the preview (stdout) and type the answer (stdin).
fn with_terminal(f: impl FnOnce(&mut Terminal<'_>) -> i32) -> i32 {
    let stdin = std::io::stdin();
    let interactive = stdin.is_terminal() && std::io::stdout().is_terminal();
    let mut out = std::io::stdout().lock();
    let mut input = stdin.lock();
    // Drop keys typed before the question showed (e.g. while the snapshot was
    // collected, or in the TUI). Nothing to drop if stdin is not a terminal.
    let mut flush_input = flush_stdin;
    let mut term = Terminal {
        out: &mut out,
        input: &mut input,
        interactive,
        lang: lang(),
        flush_input: &mut flush_input,
    };
    f(&mut term)
}

/// Drops keys typed into the terminal but not read yet (nothing to drop if
/// stdin is not a terminal), so an answer is only what is typed after the
/// question shows.
fn flush_stdin() {
    let _ = rustix::termios::tcflush(std::io::stdin(), rustix::termios::QueueSelector::IFlush);
}

fn journal_dir() -> Option<PathBuf> {
    state_dir(env("XDG_STATE_HOME").as_deref(), env("HOME").as_deref())
}

fn lang() -> Lang {
    Lang::from_env_values(
        env("LC_ALL").as_deref(),
        env("LC_MESSAGES").as_deref(),
        env("LANG").as_deref(),
    )
}

/// `var_os`: a non-UTF-8 value still counts as set, so precedence holds.
fn env(key: &str) -> Option<String> {
    std::env::var_os(key).map(|v| v.to_string_lossy().into_owned())
}

fn exit(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(EXIT_FAILURE))
}

fn fail(message: &str) -> ExitCode {
    exit(fail_code(message))
}

/// Reports `message` on stderr and returns the failure exit code.
fn fail_code(message: &str) -> i32 {
    // Ignore a failure to write to stderr: there is nowhere left to report it.
    let _ = writeln!(std::io::stderr(), "wsl-doctor: {message}");
    i32::from(EXIT_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::{Command, tui_command};

    #[test]
    fn the_tui_runs_fix_and_undo_for_real_never_as_a_dry_run() {
        let fix = tui_command(cockpit::Request::Fix {
            check_id: "wslconfig-memory".into(),
            memory: Some("8GB".into()),
        });
        let undo = tui_command(cockpit::Request::Undo);

        assert_eq!(
            fix,
            Command::Fix {
                check_id: "wslconfig-memory".into(),
                dry_run: false,
                memory: Some("8GB".into()),
            }
        );
        assert_eq!(undo, Command::Undo { dry_run: false });
    }
}
