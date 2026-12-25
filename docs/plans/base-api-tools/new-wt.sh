#!/bin/bash
# new-wt.sh Pnn: a package worktree whose build directories start warm (same sources, same mtimes).
# If origin has a wp/Pnn (work begun earlier), it is merged in; settle conflicts in the worktree.
set -e; m=/home/user/minwine; w=/home/user/wt/$1; mkdir -p /home/user/wt; cd $m
git worktree add -q -b wp/$1 $w HEAD
git ls-files -z | rsync -a --files-from=- --from0 $m/ $w/          # contents are HEAD's; this carries the mtimes
mkdir -p $w/target; for d in deps tools downloads; do ln -s $m/target/$d $w/target/$d; done
cp -a $m/target/guest $m/target/guest-progs $m/target/debug $w/target/
cp -a $m/guest-dlls/target $w/guest-dlls/
cp $m/.codegraph/codegraph.db $w/.codegraph/
mkdir -p /opt/tools/scratch/$1
(cd $w && . /opt/tools/env.sh && /opt/tools/heavy cargo build -q --release -p xtask)
cd $w && if git fetch -q origin wp/$1 2>/dev/null; then git merge --no-edit FETCH_HEAD || echo "CONFLICTS with origin/wp/$1: settle them in $w"; fi
codegraph sync 2>&1 | tail -n 1; git status --short | head
