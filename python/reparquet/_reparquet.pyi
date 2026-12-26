from pathlib import Path

__version__: str

def shrink(
    source: Path,
    target: Path,
    level: int,
    keep_order: bool,
    row_group_rows: int,
    chunk_rows: int | None,
) -> tuple[int, int, int, bool, list[str], list[tuple[str, str]]]: ...
def run_cli(arguments: list[str]) -> int: ...
