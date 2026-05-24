# flambe

`flambe` is a cargo-flamegraph-style profiler wrapper that writes text reports
for agents and humans instead of SVG flamegraphs.

V1 is macOS-first and uses `xcrun xctrace` Time Profiler exports.

```bash
cargo flambe --bin my-binary -- --arg value
flambe -- ./target/release/my-binary
```
