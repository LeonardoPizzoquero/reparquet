import json
import random
import subprocess
import sys

import pyarrow as pa
import pyarrow.parquet as pq
import pytest

import reparquet


@pytest.fixture
def shops(tmp_path):
    pick = random.Random(3)
    shop = [pick.randrange(50) for _ in range(20_000)]
    table = pa.table(
        {"shop": shop, "city": [f"a long city name {s // 4}" for s in shop], "units": [s % 7 for s in shop]}
    )
    path = tmp_path / "shops.parquet"
    pq.write_table(table, path)
    return path


def rows(path):
    table = pq.read_table(path)
    return table.sort_by([(name, "ascending") for name in table.column_names])


def test_the_file_gets_smaller_and_keeps_its_rows(shops):
    report = reparquet.shrink(shops)
    assert report.path == shops.with_name("shops.small.parquet")
    assert report.bytes_after == report.path.stat().st_size < shops.stat().st_size
    assert report.rows == 20_000
    assert 0 < report.saving < 1
    assert not report.copied
    assert [name for name, _ in report.encodings] == ["shop", "city", "units"]
    assert rows(report.path).equals(rows(shops))


def test_keep_order(shops, tmp_path):
    report = reparquet.shrink(shops, tmp_path / "same.parquet", keep_order=True)
    assert report.row_orders == ("original",)
    assert pq.read_table(report.path).equals(pq.read_table(shops))


def test_errors_are_python_errors(shops, tmp_path):
    with pytest.raises(OSError, match=r".+"):
        reparquet.shrink(tmp_path / "missing.parquet")
    text = tmp_path / "text.parquet"
    text.write_text("not a Parquet file")
    with pytest.raises(ValueError, match=r".+"):
        reparquet.shrink(text)
    with pytest.raises(ValueError, match="another file"):
        reparquet.shrink(shops, shops)


def test_command(shops):
    run = [sys.executable, "-m", "reparquet.cli", str(shops), "--json"]
    result = subprocess.run(run, capture_output=True, text=True, check=True)
    assert json.loads(result.stdout)["rows"] == 20_000
    assert subprocess.run(run, capture_output=True, check=False).returncode == 1


def test_version():
    assert reparquet.__version__.count(".") == 2
