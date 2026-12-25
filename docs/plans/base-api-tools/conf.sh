#!/bin/bash
# conf.sh <repo> <shards> <out> [case...]: run conformance cases in parallel shards; all cases when none is named.
repo=$1; n=$2; out=$3; shift 3; . /opt/tools/env.sh; export WAYLAND_DISPLAY=wayland-1
cd "$repo"; mkdir -p "$out"; cases=("$@"); [ $# = 0 ] && cases=($(ls tests/conformance))
for i in $(seq 0 $((n-1))); do s=(); for j in "${!cases[@]}"; do [ $((j%n)) = $i ] && s+=("${cases[$j]}"); done
 [ ${#s[@]} = 0 ] || /opt/tools/bin-xtask conformance "${s[@]}" > "$out/shard$i" 2>&1 & done; wait
grep -hE '^[A-Za-z0-9_]+: ok' "$out"/shard* | wc -l; tail -q -n 2 "$out"/shard*
