use anstream::AutoStream;
use clap::Parser;
use keychron_ultra8k::cli::{Cli, run};
use keychron_ultra8k::ui;
use std::io::Write;
use std::process::ExitCode;

/// A reader such as `head` closed the pipe; that is not an error.
fn is_broken_pipe(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let choice = cli.color.into();
    let mut stdout = AutoStream::new(std::io::stdout().lock(), choice);
    let result = run(&cli, &mut stdout);
    let flushed = stdout.flush();
    match result {
        Ok(()) => match flushed {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
            _ => ExitCode::SUCCESS,
        },
        Err(e) if is_broken_pipe(&e) => ExitCode::SUCCESS,
        Err(e) => {
            let mut stderr = AutoStream::new(std::io::stderr().lock(), choice);
            let _ = writeln!(stderr, "{}", ui::error_line(&e));
            ExitCode::FAILURE
        }
    }
}
