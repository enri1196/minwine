# minwine benchmark results

The durable per-commit store of `cargo xtask bench` (D101). Each run is
`results/<commit>/<host>/<run>/` with `metadata.txt`, `samples.tsv`,
`summary.tsv` and `report.md`, added by `cargo xtask bench-publish` from a
clean checkout; `index.tsv` lists them. Launch logs stay with the run.
