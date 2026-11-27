//! `wsl-doctor` — diagnose common WSL2 problems.
//!
//! Thin binary: parse arguments, collect a snapshot from the real system, run
//! the checks, print, and exit with the report's code. All logic lives in the
//! `probe` and `doctor` crates.

use std::io::Write;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use doctor::render::{Lang, render_json, render_text};

/// Exit code when the program itself fails (not a diagnosis result).
const EXIT_FAILURE: u8 = 2;

#[derive(Parser)]
#[command(name = "wsl-doctor", version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check for common WSL2 problems. Exits 1 if any warning is found.
    Check {
        /// Print machine-readable JSON instead of text (independent of language).
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Check { json } => check(json),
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
        // `var_os`: a non-UTF-8 value still counts as set, so precedence holds.
        let env = |key| std::env::var_os(key).map(|v| v.to_string_lossy().into_owned());
        let lang = Lang::from_env_values(
            env("LC_ALL").as_deref(),
            env("LC_MESSAGES").as_deref(),
            env("LANG").as_deref(),
        );
        render_text(&report, lang)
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

fn fail(message: &str) -> ExitCode {
    // Ignore a failure to write to stderr: there is nowhere left to report it.
    let _ = writeln!(std::io::stderr(), "wsl-doctor: {message}");
    ExitCode::from(EXIT_FAILURE)
}
