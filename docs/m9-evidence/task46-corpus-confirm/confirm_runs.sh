#!/bin/bash
# Task 46 corpus confirmation (D742): each case three times from a fresh
# prefix, then once in the prefix the third run left (--keep-prefix), all
# through `cargo xtask conformance`, which compares exit, stdout, stderr and
# the work tree with the case's goldens. Run from the repository root with
# the needs= tags already dropped from tests/corpus/manifest.txt.
# usage: confirm_runs.sh <evidence dir> <case>...
set -u
ev=$1; shift
for c in "$@"; do
  for run in fresh1 fresh2 fresh3 retained; do
    flag=(); [ "$run" = retained ] && flag=(--keep-prefix)
    d="$ev/$c/$run"; mkdir -p "$d"
    start=$(date +%s%N)
    timeout 600 cargo xtask conformance "${flag[@]}" "$c" > "$d/runner.txt" 2>&1
    rc=$?
    end=$(date +%s%N)
    o=target/conformance/$c
    cp "$o/stdout" "$d/stdout"; cp "$o/stderr" "$d/stderr"
    ( cd "$o/work" && find . -type f -print0 | sort -z | xargs -0 -r sha256sum ) > "$d/work.sha256"
    echo "$c $run $rc $(( (end - start) / 1000000 ))" >> "$ev/runs.txt"
  done
done
