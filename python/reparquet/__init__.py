"""Make Parquet files smaller without losing a row."""

from __future__ import annotations

from dataclasses import dataclass
from os import PathLike
from pathlib import Path

from reparquet import _reparquet
from reparquet._reparquet import __version__

__all__ = ["Report", "__version__", "shrink"]


@dataclass(frozen=True)
class Report:
    """What was done to a file."""

    path: Path
    """The new file."""
    rows: int
    bytes_before: int
    bytes_after: int
    copied: bool
    """Nothing helped, so the new file is a copy of the original."""
    row_orders: tuple[str, ...]
    """How the rows of each chunk were ordered. Most files are one chunk."""
    encodings: tuple[tuple[str, str], ...]
    """The name and the encoding of every top-level column."""

    @property
    def saving(self) -> float:
        """The share of bytes that was saved: 0.3 for a file that is 30% smaller."""
        return 1 - self.bytes_after / self.bytes_before


def shrink(  # noqa: PLR0913 - each one is a setting
    source: str | PathLike[str],
    target: str | PathLike[str] | None = None,
    *,
    level: int = 9,
    keep_order: bool = False,
    row_group_rows: int = 1 << 20,
    chunk_rows: int | None = None,
) -> Report:
    """Write the rows of ``source`` to a smaller Parquet file.

    The original is not changed, and the new file is compared with it row by row. Without ``target``, the new file has
    the name of the original with ``.small.parquet``. A file that is already there is replaced.

    :param level: Zstandard level, from 1 to 22.
    :param keep_order: leave the rows where they are and choose only the encodings.
    :param row_group_rows: rows of each row group.
    :param chunk_rows: rows held in memory and ordered together (default: about 128 million values).
    :raises OSError: a file could not be read or written.
    :raises ValueError: the file is not Parquet, or a setting is wrong.
    """
    path = Path(source).with_suffix(".small.parquet") if target is None else Path(target)
    rows, before, after, copied, orders, encodings = _reparquet.shrink(
        Path(source), path, level, keep_order, row_group_rows, chunk_rows
    )
    return Report(path, rows, before, after, copied, tuple(orders), tuple(encodings))
