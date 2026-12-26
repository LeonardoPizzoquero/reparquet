"""Check with PyArrow and DuckDB that a file made by reparquet holds the same rows.

python tests/other_readers.py PROGRAM [FILE...]   (without files: a table made here)
"""

import random
import subprocess
import sys
import tempfile
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq


def sample(path: Path) -> None:
    """A shuffled table with the common kinds of columns, some of them with nulls."""
    pick = random.Random(7)
    shops = [pick.randrange(60) for _ in range(50_000)]
    table = pa.table(
        {
            "shop": shops,
            "city": [f"city number {shop // 4}" for shop in shops],
            "price": [round(pick.random() * 90, 2) for _ in shops],
            "units": [pick.choice([None, 1, 2, 3]) for _ in shops],
            "sold": pa.array([1_700_000_000 + pick.randrange(10**7) for _ in shops], pa.timestamp("s")),
            "gift": [pick.random() < 0.1 for _ in shops],
        }
    )
    pq.write_table(table, path)


def fingerprint(source: str, table: pa.Table | None = None) -> tuple:
    """A summary of all rows that does not depend on their order."""
    connection = duckdb.connect()
    if table is not None:
        connection.register("rows_read", table)
    query = f"select count(*), sum(hash(t)::hugeint), bit_xor(hash(t)) from {source} t"
    return connection.execute(query).fetchone()


def check(program: str, old: Path, folder: Path) -> None:
    new = folder / f"new-{old.name}"
    subprocess.run([program, str(old), "-o", str(new)], check=True)
    assert pq.read_schema(old).equals(pq.read_schema(new)), "the columns differ"
    duck = [fingerprint(f"read_parquet('{path.as_posix()}')") for path in (old, new)]
    arrow = [fingerprint("rows_read", pq.read_table(path)) for path in (old, new)]
    assert duck[0] == duck[1], "DuckDB sees other rows"
    assert arrow[0] == arrow[1], "PyArrow sees other rows"
    print(f"{old.name}: same rows in PyArrow and DuckDB")


def main() -> None:
    program, *files = sys.argv[1:]
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        if not files:
            files = [str(folder / "sample.parquet")]
            sample(Path(files[0]))
        for file in files:
            check(program, Path(file), folder)


if __name__ == "__main__":
    main()
