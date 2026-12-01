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

#[derive(Subcommand)]
enum Command {
    /// Check for common WSL2 problems. Exits 1 if any warning is found.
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
        Some(Command::Check { json }) => check(json),
        Some(Command::Fix {
            check_id,
            dry_run,
            memory,
        }) => fix(&check_id, dry_run, memory),
        Some(Command::Undo { dry_run }) => undo(dry_run),
    }
}

/// The TUI needs a terminal on both ends; otherwise show the help instead.
fn tui() -> ExitCode {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        let help = Cli::command().render_help();
        let _ = writeln!(std::io::stderr(), "{help}");
        return ExitCode::from(EXIT_FAILURE);
    }
    // The TUI steps aside for these; they are the same flows as the
    // commands, never with --dry-run, and confirm with [y/N] as usual.
    let mut flow = |request| match request {
        cockpit::Request::Fix { check_id, memory } => run_fix_command(&check_id, false, memory),
        cockpit::Request::Undo => run_undo_command(false),
    };
    match cockpit::run(lang(), &mut flow) {
        Ok(code) => exit(code),
        Err(err) => fail(&format!("the terminal UI failed: {err}")),
    }
}

fn check(json: bool) -> ExitCode {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(err) => return fail(&format!("cannot read the current directory: {err}")),
    };
    let snapshot = probe::static_snapshot(&probe::System::real(), &cwd);
    let report = doctor::run_all(&snapshot);
    let text = if json {
        match render_json(&report, &snapshot) {
            Ok(mut text) => {
                text.push('\n');
                text
            }
            Err(err) => return fail(&format!("cannot serialize the report: {err}")),
        }
    } else {
        render_text(&report, lang())
    };

    let mut stdout = std::io::stdout().lock();
    if let Err(err) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        return fail(&format!("cannot write the report: {err}"));
    }
    ExitCode::from(u8::try_from(report.exit_code()).unwrap_or(EXIT_FAILURE))
}

fn fix(check_id: &str, dry_run: bool, memory: Option<String>) -> ExitCode {
    exit(run_fix_command(check_id, dry_run, memory))
}

fn undo(dry_run: bool) -> ExitCode {
    exit(run_undo_command(dry_run))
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
    "cannot find the state directory (neither XDG_STATE_HOME nor HOME is set)";

/// Runs `f` with the real stdout, stdin, and whether stdin is a terminal.
fn with_terminal(f: impl FnOnce(&mut Terminal<'_>) -> i32) -> i32 {
    let stdin = std::io::stdin();
    let interactive = stdin.is_terminal();
    let mut out = std::io::stdout().lock();
    let mut input = stdin.lock();
    let mut term = Terminal {
        out: &mut out,
        input: &mut input,
        interactive,
        lang: lang(),
    };
    f(&mut term)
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
