<p align="center">
  <img src="assets/flambe.svg" alt="flambe logo" width="520">
</p>

# flambe

`flambe` captures profiler samples as folded stacks and lets agents or humans
render, summarize, and query those samples without rerunning the workload.

```bash
flambe capture -- ./target/release/my-binary
flambe render
flambe summary
flambe query functions
flambe diff baseline.folded
```

For Cargo targets:

```bash
cargo flambe capture --bin my-binary -- --arg value
```

## Artifacts

`flambe capture` writes complete folded stacks to `flambe.folded` by default.
That file is the reusable sample artifact for every analysis command.

`flambe render` reads `flambe.folded` and writes a full text flamegraph to
`flambe.txt` by default:

```text
# flambe text flamegraph

total_samples: 50
unique_stacks: 3
max_stack_depth: 3
unknown_frame_occurrences: 0

samples  percent  self  self_percent  frame
50  100.00%  0  0.00%  main
  40  80.00%  0  0.00%  parse
    30  60.00%  30  60.00%  hash
    10  20.00%  10  20.00%  alloc
  10  20.00%  10  20.00%  write
```

Override paths with `-i` and `-o`:

```bash
flambe capture -o profile.folded -- ./target/release/my-binary
flambe render -i profile.folded -o profile.txt
flambe summary -i profile.folded -o summary.txt
flambe query -i profile.folded functions
```

## Commands

`capture` runs the platform profiler and writes folded stacks. Raw backend
artifacts are deleted after a successful run unless `--keep-raw` is set; when
kept, they are written below `.flambe/`.

Useful capture options:

```bash
flambe capture --time-limit 10s -- ./target/release/my-binary
flambe capture --event cpu-clock -- ./target/release/my-binary
```

`render` writes the full unpruned prefix-aggregated text flamegraph.

`summary` prints compact hotspot tables to stdout unless `-o` is provided. It
includes top leaf frames by self samples, top symbols by inclusive samples, top
exact call paths, and a capped folded-stack appendix. `--top`,
`--min-percent`, and `--max-stacks` affect only summary output.

`query` answers targeted questions over `flambe.folded`:

```bash
flambe query functions
flambe query time --symbol parse
flambe query tree --from parse
flambe query paths --containing parse
```

Query matching defaults to substring matching. Add `--exact` to match complete
function names or paths.

`diff` compares two folded-stack captures symbol by symbol, for example before
and after an optimization:

```bash
flambe capture -o baseline.folded -- ./target/release/my-binary
# ... make changes, rebuild ...
flambe capture -- ./target/release/my-binary
flambe diff baseline.folded
```

Because two captures rarely contain the same number of samples, each symbol is
normalized to percent of its own profile's total; deltas are reported in
percentage points. Rows are ranked by the larger of the absolute self and
inclusive deltas. `--top` and `--min-percent` control how many rows are shown.

```text
self_delta  incl_delta  self_base%  self_cur%  incl_base%  incl_cur%  function
+30.00%  +30.00%  60.00%  90.00%  60.00%  90.00%  hash
```

## JSON output

`summary`, `query`, and `diff` accept `--format json` for machine-readable
output:

```bash
flambe summary --format json
flambe query functions --format json
flambe diff baseline.folded --format json
```

Every JSON document carries a top-level `schema_version` field, which is
incremented on breaking changes to the output shape.
