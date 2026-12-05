"""interleave_env2.py from docs/m9-evidence/task44-item3-timers-on-reactor-r2/,
with one minwine binary per mode, so two builds alternate: old against new.
Each mode may also set environment variables. Usage:
  python3 -I interleave_bin.py ROUNDS SYSTEM32 NAME=BINARY[,VAR=VAL]... -- EXE...
Prints medians, minima and maxima per workload, mode and metric. MWIOPENDED lines
(the share of reads that pended) and MWLOCK lines (the uncommitted lock-stats instrumentation) are read from
stderr when present.
"""
import os, re, statistics, subprocess, sys, tempfile

rounds = int(sys.argv[1])
sys32 = sys.argv[2]
sep = sys.argv.index("--")
modes = []
for spec in sys.argv[3:sep]:
    name, rest = spec.split("=", 1)
    parts = rest.split(",")
    env = {}
    for a in parts[1:]:
        k, v = a.split("=", 1)
        env[k] = v
    modes.append((name, parts[0], env))
exes = sys.argv[sep + 1:]
bench = re.compile(r"MWBENCH 1 (\S+) operations=(\d+) ticks=(\d+) frequency=(\d+) checksum=(\d+)")
timer = re.compile(r"MWTIMER p50=(\d+) p99=(\d+) max=(\d+)")
reads = re.compile(r"MWIOREADS (\d+)")
pended = re.compile(r"MWIOPENDED (\d+) of (\d+)")
lockl = re.compile(r"MWLOCK (\S+) acquired=(\d+) contended=(\d+) wait_ns=(\d+)")
res = {}
work = tempfile.mkdtemp(prefix="interleave-")
for r in range(rounds):
    k = r % len(modes)
    order = modes[k:] + modes[:k]
    for exe in exes:
        for name, minwine, menv in order:
            prefix = os.path.join(work, name + "-prefix")
            wd = os.path.join(work, name + "-work")
            os.makedirs(wd, exist_ok=True)
            env = dict(os.environ, **menv)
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
                for key, v in zip(("late-p50-us", "late-p99-us", "late-max-us"), t.groups()):
                    res.setdefault((wid, name, key), []).append(int(v))
            q = reads.search(p.stdout)
            if q:
                res.setdefault((wid, name, "io-reads"), []).append(int(q.group(1)))
            q = pended.search(p.stdout)
            if q:
                res.setdefault((wid, name, "io-pended-pct"), []).append(100 * int(q.group(1)) / max(1, int(q.group(2))))
            for role, acq, cont, wait in lockl.findall(p.stderr):
                res.setdefault((wid, name, f"lock-{role}-acq"), []).append(int(acq))
                res.setdefault((wid, name, f"lock-{role}-cont"), []).append(int(cont))
        print(f"round {r + 1}/{rounds} {os.path.basename(exe)} done", file=sys.stderr, flush=True)
for (wid, name, key), v in sorted(res.items()):
    v.sort()
    print(f"{wid:24} {name:6} {key:22} median {statistics.median(v):12.1f}  min {v[0]:12.1f}  max {v[-1]:12.1f}  n={len(v)}")
