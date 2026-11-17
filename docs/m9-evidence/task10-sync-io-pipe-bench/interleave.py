"""Run guest benchmark exes under two minwine builds, alternating, and report
ns/op medians (MWBENCH protocol 1). Usage:
  python3 -I interleave.py ROUNDS NAME=MINWINE:SYSTEM32 NAME=MINWINE:SYSTEM32 EXE...
"""
import os, re, statistics, subprocess, sys, tempfile

rounds = int(sys.argv[1])
builds = []
for spec in sys.argv[2:4]:
    name, rest = spec.split("=", 1)
    exe, sys32 = rest.split(":", 1)
    builds.append((name, exe, sys32))
exes = sys.argv[4:]
line = re.compile(r"MWBENCH 1 (\S+) operations=(\d+) ticks=(\d+) frequency=(\d+) checksum=(\d+)")
res = {}
work = tempfile.mkdtemp(prefix="interleave-")
for r in range(rounds):
    order = builds if r % 2 == 0 else builds[::-1]
    for exe in exes:
        for name, minwine, sys32 in order:
            prefix = os.path.join(work, name + "-prefix")
            wd = os.path.join(work, name + "-work")
            os.makedirs(wd, exist_ok=True)
            p = subprocess.run([minwine, "run", "--prefix", prefix, "--system32", sys32, "--work-dir", wd, exe],
                               capture_output=True, text=True, timeout=600)
            m = line.search(p.stdout)
            if p.returncode != 0 or not m:
                print("FAILED", name, exe, p.returncode, p.stdout[-300:], p.stderr[-300:])
                sys.exit(1)
            wid, ops, ticks, freq, _ = m.groups()
            ns = int(ticks) / int(freq) * 1e9 / int(ops)
            res.setdefault((wid, name), []).append(ns)
for (wid, name), v in sorted(res.items()):
    v.sort()
    p95 = v[min(len(v) - 1, int(round(0.95 * (len(v) - 1))))]
    print(f"{wid:16} {name:8} median {statistics.median(v):10.1f} ns/op  min {v[0]:10.1f}  p95 {p95:10.1f}  n={len(v)}")
