# reparquet

[![ci](https://github.com/LeonardoPizzoquero/reparquet/actions/workflows/ci.yml/badge.svg)](https://github.com/LeonardoPizzoquero/reparquet/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Makes Parquet files smaller without losing a row. [Português](README.pt-BR.md)

```console
$ reparquet yellow_tripdata_2024-01.parquet
yellow_tripdata_2024-01.small.parquet: 49961641 -> 32727018 bytes (-34.5%), 2964624 rows, row order: leading columns, 151.9 s
```

Parquet compresses each column on its own, so a file shrinks when similar values are close together. reparquet searches
for the row order that does this best, and for the best encoding of every column. The result is an ordinary Parquet file
that any reader opens.

**The order of the rows changes.** If it matters to you, use `--keep-order`: only the encodings change then.

## Results

Fifteen real tables that the program had never seen, measured once with a frozen version. Both sides use Zstandard level
9 and the same row groups, so the difference comes from the order and the encodings alone.

| Table | Rows | Before | After | Change |
|---|---:|---:|---:|---:|
| Dengue cases, Brazil, 2024 | 905,779 | 3.98 MB | 1.70 MB | **-57%** |
| Dengue cases, Brazil, 2013 | 495,534 | 2.21 MB | 0.97 MB | **-56%** |
| Polling places, Brazil | 219,982 | 13.98 MB | 6.62 MB | **-53%** |
| Candidates, Paraná, 2012 | 31,546 | 2.28 MB | 1.41 MB | **-38%** |
| Crimes, Chicago, 2024 | 200,000 | 9.51 MB | 5.96 MB | **-37%** |
| Air quality, Beijing | 420,768 | 5.56 MB | 3.70 MB | **-33%** |
| Candidates, Rio Grande do Sul, 2004 | 24,991 | 1.62 MB | 1.15 MB | **-29%** |
| Fuel stations, Brazil | 45,949 | 2.51 MB | 1.81 MB | **-28%** |
| Earthquakes, one month | 10,741 | 0.65 MB | 0.50 MB | **-24%** |
| Web analytics (ClickHouse hits) | 1,000,000 | 72.73 MB | 56.38 MB | **-22%** |
| Meteors, SonotaCo, 2012 | 27,237 | 8.96 MB | 7.09 MB | **-21%** |
| Forest cover | 581,012 | 6.43 MB | 5.18 MB | **-19%** |
| Census addresses, Alagoas | 369,961 | 6.33 MB | 5.37 MB | **-15%** |
| Meteor orbits, GMN | 107,595 | 36.43 MB | 31.19 MB | **-14%** |
| Bank customers | 45,211 | 0.29 MB | 0.27 MB | **-9%** |

The mean is **-30%**. On the same tables, sorting by every column with the fewest values first, the usual advice, gives
-12% and makes four of them larger. Choosing the encodings and leaving the rows alone gives -14%.

"Before" is the table written by PyArrow at level 9. Files written with other settings change more or less than this.
PyArrow and DuckDB read every result and found the same rows, and PyArrow read them as fast as before.

### When it helps less

- Tables that are already in a good order, such as one measurement per minute. The program notices and keeps the order.
- Columns of measured decimals, where hardly any value repeats.
- In three of the fifteen tables, all the gain came from the encodings.

## Install

```console
pip install reparquet          # or: uvx reparquet orders.parquet
```

The [releases](https://github.com/LeonardoPizzoquero/reparquet/releases) have the program alone, without Python. With Rust 1.88
or later: `cargo install --git https://github.com/LeonardoPizzoquero/reparquet`.

## Use

```console
reparquet orders.parquet                      # writes orders.small.parquet
reparquet orders.parquet -o out.parquet       # another name
reparquet *.parquet --level 19                # slower, smaller
reparquet orders.parquet --keep-order         # the rows stay where they are
reparquet orders.parquet --json               # one JSON object per file, for scripts and agents
```

From Python:

```python
import reparquet

report = reparquet.shrink("orders.parquet", "small.parquet")
print(f"{report.saving:.0%} smaller")
```

From Rust:

```rust
let report = reparquet::shrink("orders.parquet", "small.parquet", &reparquet::Options::default())?;
println!("{} -> {} bytes", report.bytes_before, report.bytes_after);
```

## What it promises

- **The same rows.** The new file is read back and compared, row by row, before it takes its name.
- **Never larger.** If nothing helps, the output is a copy of the original.
- **The original is not touched**, and the same input gives the same output.
- The columns, their types and the notes of the file are kept.

## Limits

- It takes time: from one second for a small table to about three minutes for a million rows with 105 columns. It suits
  files that are written once and read many times.
- It holds about 128 million values in memory at once. Larger tables are ordered in pieces, which can save less.
- The codec is always Zstandard. Bloom filters and the sorting information of the original file are not carried over.
- Sorting can also help or hurt filters. If your queries depend on rows sorted by a column, such as a date, keep the order.

## How it works

1. Every value is replaced by its rank, so that comparing two rows is fast.
2. Several orders are built: a few leading columns chosen one at a time, and a walk that always goes to the most similar
   row among 24 sorted lists, the "multiple lists" heuristic of
   [Lemire, Kaser and Gutarra (2012)](https://arxiv.org/abs/1207.2189).
3. Each order is written for real, with every encoding of every column, and measured. What was learned about the cost of
   each column improves the next orders.
4. The best three are measured again at the final level, and the smallest is written.

Other tools: [parquet-linter](https://github.com/XiangpengHao/parquet-linter) chooses encodings and codecs for reading
speed, and does not change the order. Microsoft's V-Order reorders rows too, inside its own products. Neither was measured
here.

## License

MIT
