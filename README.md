<p align="center">
  <img src="assets/flambe.svg" alt="flambe logo" width="520">
</p>

# flambe

`flambe` is a cargo-flamegraph-style profiler wrapper that writes text reports
for agents and humans instead of SVG flamegraphs.

```bash
cargo flambe --bin my-binary -- --arg value
flambe -- ./target/release/my-binary
```

The report is written to `flambe.txt` by default and contains:

- workload and environment metadata
- warnings about low sample counts or missing symbols
- top leaf frames by self samples
- top frames by inclusive samples
- top call paths
- capped raw folded stacks for exact agent inspection

Useful options:

```bash
cargo flambe --bin my-binary --time-limit 10s --top 40 -o profile.txt
flambe --keep-raw --max-stacks 100 -- ./target/release/my-binary
```

Raw artifacts are deleted after a successful run unless `--keep-raw` is set.
When kept, they are written below `.flambe/`.
