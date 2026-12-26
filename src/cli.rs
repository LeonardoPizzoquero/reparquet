//! The command: `reparquet orders.parquet`.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use crate::{Options, Report, shrink};

const HELP: &str = "\
reparquet makes Parquet files smaller without losing a row. It searches for the row order and the column encodings
that compress best. The result is an ordinary Parquet file, compressed with Zstandard.

Usage:
  reparquet FILE... [-o OUTPUT] [--level N] [--keep-order] [--json]

Options:
  -o, --output FILE        where to write, for a single file (default: the name of FILE with .small.parquet)
  -l, --level N            Zstandard level, 1 to 22 (default: 9)
      --keep-order         leave the rows where they are and choose only the encodings
      --row-group-rows N   rows of each row group (default: 1048576)
      --chunk-rows N       rows held in memory and ordered together (default: about 128 million values)
      --force              replace the output if it exists
      --json               print one JSON object for each file
  -h, --help               this text
  -V, --version            the version

The new file is read back and compared with the old one before it takes its name. If it would not be smaller, it is a
copy of the original. The original is never changed.

Exit code: 0 if every file worked, 1 if some failed, 2 if the command is wrong.
";

struct Command {
    files: Vec<PathBuf>,
    output: Option<PathBuf>,
    options: Options,
    force: bool,
    json: bool,
}

/// Run the command with these arguments, without the name of the program.
pub fn run(arguments: impl IntoIterator<Item = String>, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let arguments: Vec<String> = arguments.into_iter().collect();
    let asked = |short: &str, long: &str| arguments.iter().any(|a| a == short || a == long);
    if arguments.is_empty() || asked("-h", "--help") {
        let _ = out.write_all(HELP.as_bytes());
        return ExitCode::SUCCESS;
    }
    if asked("-V", "--version") {
        let _ = writeln!(out, "reparquet {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let command = match parse(arguments) {
        Ok(command) => command,
        Err(message) => {
            let _ = writeln!(err, "reparquet: {message}");
            return ExitCode::from(2);
        }
    };
    let mut failed = false;
    for file in &command.files {
        let started = Instant::now();
        match one(file, &command) {
            Ok((output, report)) => {
                let seconds = started.elapsed().as_secs_f64();
                let line =
                    if command.json { json(file, &output, &report, seconds) } else { text(&output, &report, seconds) };
                let _ = writeln!(out, "{line}");
            }
            Err(message) => {
                failed = true;
                let _ = writeln!(err, "reparquet: {}: {message}", file.display());
            }
        }
    }
    ExitCode::from(u8::from(failed))
}

fn one(file: &Path, command: &Command) -> Result<(PathBuf, Report), String> {
    let output = command.output.clone().unwrap_or_else(|| file.with_extension("small.parquet"));
    if output.exists() && !command.force {
        return Err(format!("{} exists; use --force to replace it", output.display()));
    }
    let report = shrink(file, &output, &command.options).map_err(|e| e.to_string())?;
    Ok((output, report))
}

fn parse(arguments: Vec<String>) -> Result<Command, String> {
    let mut command = Command { files: vec![], output: None, options: Options::default(), force: false, json: false };
    let mut rest = arguments.into_iter();
    while let Some(argument) = rest.next() {
        let mut value = || rest.next().ok_or(format!("{argument} needs a value"));
        match argument.as_str() {
            "-o" | "--output" => command.output = Some(value()?.into()),
            "-l" | "--level" => command.options.level = number(&argument, &value()?, 1, 22)? as u32,
            "--row-group-rows" => command.options.row_group_rows = number(&argument, &value()?, 1, usize::MAX)?,
            "--chunk-rows" => command.options.chunk_rows = Some(number(&argument, &value()?, 1, usize::MAX)?),
            "--keep-order" => command.options.keep_order = true,
            "--force" => command.force = true,
            "--json" => command.json = true,
            other if other.starts_with('-') => return Err(format!("unknown option {other}; see --help")),
            _ => command.files.push(argument.into()),
        }
    }
    if command.files.is_empty() {
        return Err("name at least one file".into());
    }
    if command.output.is_some() && command.files.len() > 1 {
        return Err("--output works with a single file".into());
    }
    Ok(command)
}

fn number(option: &str, text: &str, least: usize, most: usize) -> Result<usize, String> {
    let value = text.parse().ok().filter(|n| (least..=most).contains(n));
    value.ok_or(if most == usize::MAX {
        format!("{option} needs a number from {least}, not {text}")
    } else {
        format!("{option} needs a number from {least} to {most}, not {text}")
    })
}

/// The names of the orders, without repeating the ones of neighbouring chunks.
fn orders(report: &Report) -> Vec<&'static str> {
    let mut names: Vec<&str> = report.orders.iter().map(|o| o.name()).collect();
    names.dedup();
    names
}

fn text(output: &Path, report: &Report, seconds: f64) -> String {
    let change = 100.0 * (report.bytes_after as f64 / report.bytes_before as f64 - 1.0);
    let sizes = format!("{} -> {} bytes ({change:+.1}%)", report.bytes_before, report.bytes_after);
    let how = if report.copied {
        "already small, copied".into()
    } else {
        format!("row order: {}", orders(report).join(", "))
    };
    format!("{}: {sizes}, {} rows, {how}, {seconds:.1} s", output.display(), report.rows)
}

fn json(file: &Path, output: &Path, report: &Report, seconds: f64) -> String {
    let quote = |text: &str| {
        use std::fmt::Write;
        let mut quoted = String::from('"');
        for c in text.chars() {
            match c {
                '"' | '\\' => quoted.extend(['\\', c]),
                c if c < ' ' => {
                    let _ = write!(quoted, "\\u{:04x}", c as u32);
                }
                c => quoted.push(c),
            }
        }
        quoted + "\""
    };
    let orders: Vec<String> = orders(report).iter().map(|o| quote(o)).collect();
    let encodings: Vec<String> =
        report.encodings.iter().map(|(name, e)| format!("[{},{}]", quote(name), quote(e.name()))).collect();
    format!(
        "{{\"file\":{},\"output\":{},\"rows\":{},\"bytes_before\":{},\"bytes_after\":{},\"copied\":{},\"row_orders\":[{}],\"encodings\":[{}],\"seconds\":{seconds:.2}}}",
        quote(&file.display().to_string()),
        quote(&output.display().to_string()),
        report.rows,
        report.bytes_before,
        report.bytes_after,
        report.copied,
        orders.join(","),
        encodings.join(","),
    )
}
