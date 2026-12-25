#!/bin/bash
# verify-wave.sh <out dir>: the lead's per-wave checks, in the main checkout. Prints one line per check.
cd /home/user/minwine; . /opt/tools/env.sh; X=/opt/tools/bin-xtask; o=$1; mkdir -p "$o"
run(){ n=$1; shift; s=$SECONDS; if "$@" > "$o/$n.log" 2>&1; then r=ok; else r="FAILED ($?)"; fi; echo "$n: $r, $((SECONDS-s)) s"; }
run fmt cargo fmt --all --check; run fmt-guest cargo fmt --manifest-path guest-dlls/Cargo.toml --all --check
(run lints $X check-lints; run unsafe $X check-guest-unsafe; run nt-deps $X check-nt-layer-deps; run decisions $X decisions --check; run strict $X api-status --strict) &
run guest-dlls /opt/tools/heavy $X guest-dlls --release; wait
(run clippy64 /opt/tools/heavy $X guest-clippy --target x86_64-pc-windows-gnu; run clippy32 /opt/tools/heavy $X guest-clippy --target i686-pc-windows-gnu) &
run binaries $X check-guest-binaries; run progs /opt/tools/heavy $X guest-progs; wait
run clippy-host /opt/tools/heavy cargo clippy --workspace --all-targets -- -D warnings
run tests /opt/tools/heavy cargo test --workspace --no-fail-fast
grep -E '^test .*\.\.\. FAILED' "$o/tests.log" | sort > "$o/tests.fail"
