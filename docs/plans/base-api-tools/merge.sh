#!/bin/bash
# merge.sh Pnn "<subject>" "<body>": merge a finished package as ONE commit (its own history stays local), with the generated files made anew.
set -e; cd /home/user/minwine; . /opt/tools/env.sh; B=/opt/tools/bin-xtask
[ -z "$(git status --porcelain)" ] || { echo "main tree not clean"; exit 1; }
[ -z "$(git -C /home/user/wt/$1 status --porcelain)" ] || { echo "$1 not clean"; exit 1; }
git merge --squash wp/$1 > /opt/tools/log/merge-$1.log 2>&1 || true
gen="api/STATUS.md docs/m9-api-scope.tsv docs/decisions/README.md"
for f in $gen; do git checkout -q HEAD -- $f; done
u=$(git diff --name-only --diff-filter=U); [ -z "$u" ] || { echo "conflicts:"; echo "$u"; exit 2; }
bad=$(git diff --cached --name-only | grep -E '^(guest-dlls/(vulkan-1|xaudio2_9|msvcp140)/|crates/vulkan/|api/scope.txt|docs/plan)' || true); [ -z "$bad" ] || echo "WARNING, off-limits files: $bad"
awk '$1!~/^#/ && NF>1 {k=$1" "$2; if (s[k]++) print "duplicate status line: " k}' api/status.txt
for d in guest-dlls/*/exports.def; do awk -v d=$d '/^[A-Za-z_?@]/ && !/^(LIBRARY|EXPORTS)/ {if (s[$1]++) print d ": duplicate export " $1}' $d; done
[ -z "${SCOPE_EDIT:-}" ] || eval "$SCOPE_EDIT"
$B decisions --index; $B api-status --write; $B decisions --check; $B api-status --strict | tail -n 1
git add -A; git commit -q -m "$2" -m "$3" -m "${TRAILERS:?set TRAILERS to the attribution lines of this session}"; git log --oneline -1; git show --stat --format= HEAD | tail -n 1; codegraph sync | tail -n 1
