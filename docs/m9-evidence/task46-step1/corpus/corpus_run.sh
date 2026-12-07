#!/bin/bash
# Run one corpus case of tests/conformance as `conformance` does, without
# the needs= exclusion: stage, run minwine, capture stdout/stderr/exit.
# usage: corpus_run.sh <repo> <case> <outdir>
set -u
repo=$1; case=$2; out=$3
cdir=$repo/tests/conformance/$case
rm -rf "$out"; mkdir -p "$out/prefix/drive_c/app" "$out/work"
exe=$(awk -F' = ' '$1=="exe"{print $2}' "$cdir/case.txt")
cp "$repo/tests/corpus/bin/$exe" "$out/prefix/drive_c/app/" 
for f in $(awk -F' = ' '$1=="files"{print $2}' "$cdir/case.txt"); do cp "$repo/tests/corpus/bin/$f" "$out/prefix/drive_c/app/"; done
awk -F' = ' '$1=="input"{print $2}' "$cdir/case.txt" | while read src dst; do cp "$cdir/$src" "$out/work/$dst"; done
mapfile -t args < <(awk -F' = ' '$1=="arg"{print $2}' "$cdir/case.txt")
( cd "$out/work" && timeout 120 "$repo/target/debug/minwine" run --prefix "$out/prefix" --system32 "$repo/target/guest/system32" \
  --env USERNAME=minwine --env 'USERPROFILE=C:\work' --env 'TEMP=C:\work' --env 'TMP=C:\work' \
  --work-dir "$out/work" "$out/prefix/drive_c/app/$(basename "$exe")" "${args[@]}" < /dev/null > "$out/stdout" 2> "$out/stderr" )
echo $? > "$out/exit"
