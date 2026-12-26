# AGENTS.md

Guidance for AI coding agents (and humans) working **on** this repository.
To **use** reparquet as a tool, read [`llms.txt`](llms.txt) and the [skill](skills/reparquet/SKILL.md).

## Project in one paragraph

reparquet rewrites a Parquet file so that it is smaller. It is a Rust library with a command and Python bindings. It searches for the row
order and the column encodings that compress best, measures the candidates with the real writer, and checks the new file
against the old one before it keeps it.

## Checks (all must pass before a commit)

| Command | What it checks |
|---|---|
| `cargo fmt --all --check` | formatting |
| `cargo clippy --workspace --all-targets -- -D warnings` | lint |
| `cargo test --release` | Rust tests; far slower without `--release` |
| `pip install -e ".[dev]"` then `pytest` | Python tests; install again after a change in Rust |
| `ruff check . && ruff format --check . && mypy` | Python lint, formatting, types |
| `python tests/other_readers.py PROGRAM` | PyArrow and DuckDB see the same rows (needs `pyarrow` and `duckdb`) |

The release profile links slowly. For local work, set `CARGO_PROFILE_RELEASE_LTO=off` and
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`. On Windows, set `CARGO_TARGET_DIR` to a short path.

## Layout

| Path | Contents |
|---|---|
| `src/lib.rs` | public API and options |
| `src/table.rs` | the table as ranks, one number for each value |
| `src/cost.rs` | estimated bits of one row below another, and what is learned from measured sizes |
| `src/order/leading.rs` | leading columns, chosen one at a time |
| `src/order/walk.rs` | the walk to the most similar row |
| `src/encoding.rs` | the encodings, and the real size of a column under each |
| `src/plan.rs` | which orders are tried and which one wins |
| `src/file.rs` | chunks, writing, and the check of the new file |
| `src/cli.rs` | the command |
| `python/` | bindings, Python API and their tests |

## Conventions

- **No row may be lost.** Never weaken the check in `src/file.rs`, and never let a file take its name before it.
- **The real writer decides.** Estimates only choose what is measured.
- **Use encodings that common readers know.** A new one must be read by PyArrow and DuckDB in `tests/other_readers.py`.
- The same input must give the same output. Break ties by row number, not by thread.
- **Benchmark honesty.** The tables in the README are open now, so a better result on them proves nothing new. A new
  claim needs tables that nobody looked at, a goal written before the run, and one run. Report where reparquet helps less.
- English in code and documentation; `README.pt-BR.md` mirrors `README.md`. Conventional Commits.

## Definition of done

1. All checks pass. 2. New behaviour has tests; fixes have a regression test. 3. README (both languages), `llms.txt` and the
skill are updated if the command or the API changed.
