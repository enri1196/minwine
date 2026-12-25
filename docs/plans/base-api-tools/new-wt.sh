#!/bin/bash
# new-wt.sh Pnn: a package worktree whose build directories start warm (same sources, same mtimes).
# A wp/Pnn begun earlier is not merged here: renumber it first (base-api-handoff.md, "Decision numbers").
set -e; m=/home/user/minwine; w=/home/user/wt/$1; mkdir -p /home/user/wt; cd $m
git worktree add -q -b wp/$1 $w HEAD
git ls-files -z | rsync -a --files-from=- --from0 $m/ $w/          # contents are HEAD's; this carries the mtimes
mkdir -p $w/target; for d in deps tools downloads; do ln -s $m/target/$d $w/target/$d; done
cp -a $m/target/guest $m/target/guest-progs $m/target/debug $w/target/
cp -a $m/guest-dlls/target $w/guest-dlls/
cp $m/.codegraph/codegraph.db $w/.codegraph/
mkdir -p /opt/tools/scratch/$1
(cd $w && . /opt/tools/env.sh && /opt/tools/heavy cargo build -q --release -p xtask)
cd $w; ! git ls-remote --exit-code origin refs/heads/wp/$1 >/dev/null || echo "origin has wp/$1: renumber it, then merge it here"
codegraph sync 2>&1 | tail -n 1; git status --short | head
