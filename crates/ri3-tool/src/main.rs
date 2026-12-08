//! The `ri3-tool` program. See `spec/tool.md`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use clap_complete::env::CompleteEnv;
use ri3_tool::cli::Cli;
use ri3_tool::ctx::{Ctx, Env, Ui};
use ri3_tool::error::EXIT_ERROR;

fn main() -> ExitCode {
    // Shell completion: prints the candidates and exits when `COMPLETE`
    // is set, before any other work.
    CompleteEnv::with_factory(Cli::command).complete();
    let cli = Cli::parse();
    if ri3_tool::ctx::current_uid() == Some(0) {
        eprintln!(
            "error: ri3-tool does not run as root\n  \
             run it as your user; it asks sudo for the few system files"
        );
        return ExitCode::from(EXIT_ERROR);
    }
    let env = match Env::from_process() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(e.code);
        }
    };
    let ctx = Ctx::new(env, Ui::new(&cli.common));
    match ri3_tool::run(&cli, &ctx) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{}: {e}", ctx.ui.paint("error", ri3_tool::ctx::Color::Red));
            ExitCode::from(e.code)
        }
    }
}
