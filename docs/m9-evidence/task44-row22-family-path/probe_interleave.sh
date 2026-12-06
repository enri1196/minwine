#!/bin/bash
# Interleaved minwine-only rounds: the three manifest programs and the probe.
# Paths are the session's scratch directory (/tmp/t44-probe) and the tree.
set -u
R=/home/enrico/Projects/minwine
P=/tmp/t44-probe
MW=$R/target/release/minwine
S=$R/target/guest/system32
mkdir -p $P/prefix $P/work
progs="$R/target/guest-progs/bench_event.exe $R/target/guest-progs/bench_event_process.exe $R/target/guest-progs/bench_event_named.exe $P/out/probe_event_alertable.exe"
for round in $(seq 0 34); do
  for exe in $progs; do
    out=$(timeout 60 "$MW" run --prefix $P/prefix --system32 $S --work-dir $P/work "$exe" 2>>$P/stderr.log)
    st=$?
    echo "$round $st $out"
  done
done
