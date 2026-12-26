//! The command line.
use std::process::{Command, Output};
use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch};
use parquet::arrow::ArrowWriter;

fn reparquet(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reparquet")).args(arguments).output().unwrap()
}

#[test]
fn help_and_version() {
    for arguments in [&[][..], &["--help"]] {
        let output = reparquet(arguments);
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
    }
    let version = String::from_utf8(reparquet(&["-V"]).stdout).unwrap();
    assert_eq!(version.trim(), concat!("reparquet ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn wrong_commands_say_why() {
    let cases = [
        (&["--fast", "a"][..], "unknown option --fast"),
        (&["a", "--level", "30"], "from 1 to 22"),
        (&["a", "--level"], "needs a value"),
        (&["--json"], "at least one file"),
        (&["a", "b", "-o", "c"], "single file"),
    ];
    for (arguments, message) in cases {
        let output = reparquet(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(String::from_utf8(output.stderr).unwrap().contains(message), "{arguments:?}");
    }
}

#[test]
fn a_file_is_shrunk_once() {
    let folder = std::env::temp_dir().join(format!("reparquet-command-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let old = folder.join("numbers.parquet");
    let numbers = Int64Array::from_iter_values((0..5_000).map(|i| i * 7_919 % 101));
    let batch = RecordBatch::try_from_iter([("n", Arc::new(numbers) as _)]).unwrap();
    let mut writer = ArrowWriter::try_new(std::fs::File::create(&old).unwrap(), batch.schema(), None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();

    let path = old.to_str().unwrap();
    let output = reparquet(&[path, "--json"]);
    assert!(output.status.success());
    let line = String::from_utf8(output.stdout).unwrap();
    assert!(line.starts_with("{\"file\":\"") && line.contains("\"rows\":5000"), "{line}");
    assert!(folder.join("numbers.small.parquet").exists());

    let again = reparquet(&[path]);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8(again.stderr).unwrap().contains("--force"));
    assert!(reparquet(&[path, "--force"]).status.success());
    std::fs::remove_dir_all(&folder).unwrap();
}
