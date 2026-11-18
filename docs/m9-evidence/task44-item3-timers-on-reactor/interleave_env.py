"""Run guest benchmark exes under one minwine build in two environment modes,
alternating, and report ns/op medians (MWBENCH protocol 1) plus the
MWTIMER lateness (us) and MWIOREADS lines. Usage:
  python3 -I interleave_env.py ROUNDS MINWINE SYSTEM32 NAME=VAR=VAL NAME=VAR=VAL EXE...
"""
import os, re, statistics, subprocess, sys, tempfile

rounds = int(sys.argv[1])
minwine, sys32 = sys.argv[2], sys.argv[3]
modes = []
for spec in sys.argv[4:6]:
    name, var, val = spec.split("=", 2)
    modes.append((name, var, val))
exes = sys.argv[6:]
bench = re.compile(r"MWBENCH 1 (\S+) operations=(\d+) ticks=(\d+) frequency=(\d+) checksum=(\d+)")
timer = re.compile(r"MWTIMER p50=(\d+) p99=(\d+) max=(\d+)")
reads = re.compile(r"MWIOREADS (\d+)")
res = {}
work = tempfile.mkdtemp(prefix="interleave-")
for r in range(rounds):
    order = modes if r % 2 == 0 else modes[::-1]
    for exe in exes:
        for name, var, val in order:
            prefix = os.path.join(work, name + "-prefix")
            wd = os.path.join(work, name + "-work")
            os.makedirs(wd, exist_ok=True)
            env = dict(os.environ, **{var: val})
            p = subprocess.run([minwine, "run", "--prefix", prefix, "--system32", sys32, "--work-dir", wd, exe],
                               capture_output=True, text=True, timeout=600, env=env)
            m = bench.search(p.stdout)
            if p.returncode != 0 or not m:
                print("FAILED", name, exe, p.returncode, p.stdout[-300:], p.stderr[-300:])
                sys.exit(1)
            wid, ops, ticks, freq, _ = m.groups()
            res.setdefault((wid, name, "ns/op"), []).append(int(ticks) / int(freq) * 1e9 / int(ops))
            t = timer.search(p.stdout)
            if t:
                for k, v in zip(("late-p50-us", "late-p99-us", "late-max-us"), t.groups()):
                    res.setdefault((wid, name, k), []).append(int(v))
            q = reads.search(p.stdout)
            if q:
                res.setdefault((wid, name, "io-reads"), []).append(int(q.group(1)))
for (wid, name, k), v in sorted(res.items()):
    v.sort()
    print(f"{wid:22} {name:5} {k:12} median {statistics.median(v):12.1f}  min {v[0]:12.1f}  max {v[-1]:12.1f}  n={len(v)}")
