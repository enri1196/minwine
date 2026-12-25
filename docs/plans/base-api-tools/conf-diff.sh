#!/bin/bash
# conf-diff.sh <out dir of conf.sh>: cases that fail now and did not in the baseline, and the other way round.
grep -hE ': FAILED' "$1"/shard* | cut -d: -f1 | sort -u > "$1/fail"; echo "new failures:"; comm -13 /opt/tools/base-fail.txt "$1/fail"; echo "fixed or now runnable: $(comm -23 /opt/tools/base-fail.txt "$1/fail" | wc -l)"
