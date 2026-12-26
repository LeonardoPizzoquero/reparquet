---
name: reparquet
description: Shrink Parquet files without losing a row. Use when someone wants smaller Parquet files, cheaper storage or faster downloads of a dataset, or asks which row order or encoding compresses a table best.
---

# Shrink a Parquet file

1. Ask, or find out, whether the order of the rows matters. Files sorted by a date or a key for fast filters should keep
   their order: use `--keep-order`.
2. Run it. The original is not changed.

   ```console
   reparquet data.parquet --json
   ```

3. Read `bytes_before`, `bytes_after` and `row_orders` from the output and report the saving. `copied: true` means that
   nothing helped and the output is the original.
4. Replace the original only if the user asks for it.

`--level 19` is slower and a little smaller. If the program runs out of memory, lower `--chunk-rows` (for example
`--chunk-rows 500000`).

Install: `pip install reparquet`, or run it once with `uvx reparquet data.parquet --json`.
