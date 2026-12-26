//! The `reparquet` command.
use std::process::ExitCode;

fn main() -> ExitCode {
    reparquet::cli::run(std::env::args().skip(1), &mut std::io::stdout().lock(), &mut std::io::stderr().lock())
}
