//! The `reparquet` command.
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = std::env::args().skip(1);
    reparquet::cli::run(arguments, &mut std::io::stdout().lock(), &mut std::io::stderr().lock()).into()
}
