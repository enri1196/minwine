"""Task 44 row 3: interleaved timing of minwine builds and ring-flag modes.

  python3 -I interleave_flags.py WARMUPS SAMPLES SYSTEM32 OUTDIR MODE... -- WORKLOAD...

MODE is NAME=BINARY[,VAR=VAL...]: a minwine binary and the environment it
runs with (MINWINE_RING_FLAGS selects the prototype's setup flags).
WORKLOAD is LABEL=EXE@FS, FS being `btrfs` (a work directory under the
repository's target/, as the bench harness uses) or `tmpfs` (under /tmp).

Each round runs every workload once per mode, the modes in an order rotated
per round; the first WARMUPS rounds are recorded but left out of the
statistics. Every launch must exit 0 with a valid MWBENCH line whose
checksum equals its operation count, or the run stops.

Writes OUTDIR/samples.tsv (every launch) and OUTDIR/summary.tsv (median,
q1, q3, IQR, p95, min, max over the samples, and the median's ratio to the
first mode's), quantiles interpolated as xtask's bench does.
"""
import os, re, subprocess, sys, time

warmups, samples = int(sys.argv[1]), int(sys.argv[2])
sys32, outdir = os.path.abspath(sys.argv[3]), sys.argv[4]
sep = sys.argv.index("--")
modes = []
for spec in sys.argv[5:sep]:
    name, rest = spec.split("=", 1)
    parts = rest.split(",")
    modes.append((name, parts[0], dict(p.split("=", 1) for p in parts[1:])))
workloads = []
for spec in sys.argv[sep + 1:]:
    label, rest = spec.split("=", 1)
    exe, fs = rest.rsplit("@", 1)
    workloads.append((label, os.path.abspath(exe), fs))
roots = {"btrfs": os.path.abspath("target/t44r3-work"), "tmpfs": "/tmp/t44r3/work-tmpfs"}
bench = re.compile(r"MWBENCH 1 (\S+) operations=(\d+) ticks=(\d+) frequency=(\d+) checksum=(\d+)")
timer = re.compile(r"MWTIMER p50=(\d+) p99=(\d+) max=(\d+)")
reads = re.compile(r"MWIOREADS (\d+)")
os.makedirs(outdir, exist_ok=True)
raw = open(os.path.join(outdir, "samples.tsv"), "w")
raw.write("round\twarmup\tworkload\tmode\tmetric\tvalue\n")
res = {}
rounds = warmups + samples
for r in range(rounds):
    k = r % len(modes)
    order = modes[k:] + modes[:k]
    for label, exe, fs in workloads:
        for name, binary, env in order:
            base = os.path.join(roots[fs], name)
            prefix, wd = os.path.join(roots["btrfs"], name, "prefix"), os.path.join(base, "work-" + label)
            os.makedirs(wd, exist_ok=True)
            t0 = time.monotonic()
            p = subprocess.run([binary, "run", "--prefix", prefix, "--system32", sys32, "--work-dir", wd, exe],
                               capture_output=True, text=True, timeout=600, env=dict(os.environ, **env), cwd=wd)
            wall = (time.monotonic() - t0) * 1e3
            m = bench.search(p.stdout)
            if p.returncode != 0 or not m or m.group(2) != m.group(5):
                print("FAILED", r, label, name, p.returncode, p.stdout[-300:], p.stderr[-300:], flush=True)
                sys.exit(1)
            ops, ticks, freq = int(m.group(2)), int(m.group(3)), int(m.group(4))
            vals = {"ns-per-op": ticks / freq * 1e9 / ops, "lifetime-ms": wall}
            t = timer.search(p.stdout)
            if t:
                vals.update(zip(("late-p50-us", "late-p99-us", "late-max-us"), map(int, t.groups())))
            q = reads.search(p.stdout)
            if q:
                vals["io-reads"] = int(q.group(1))
            for metric, v in vals.items():
                raw.write(f"{r + 1}\t{int(r < warmups)}\t{label}\t{name}\t{metric}\t{v}\n")
                if r >= warmups:
                    res.setdefault((label, metric), {}).setdefault(name, []).append(v)
    raw.flush()
    print(f"round {r + 1}/{rounds} done", file=sys.stderr, flush=True)


def quantile(s, q):
    h = (len(s) - 1) * q
    lo = int(h)
    hi = min(lo + 1, len(s) - 1)
    return s[lo] + (h - lo) * (s[hi] - s[lo])


with open(os.path.join(outdir, "summary.tsv"), "w") as out:
    out.write("workload\tmetric\tmode\tn\tmedian\tq1\tq3\tiqr\tp95\tmin\tmax\tratio_to_" + modes[0][0] + "\n")
    for (label, metric), per in res.items():
        first = quantile(sorted(per[modes[0][0]]), 0.5)
        for name, _, _ in modes:
            s = sorted(per[name])
            med, q1, q3 = quantile(s, 0.5), quantile(s, 0.25), quantile(s, 0.75)
            ratio = med / first if first else float("nan")
            out.write(f"{label}\t{metric}\t{name}\t{len(s)}\t{med:.1f}\t{q1:.1f}\t{q3:.1f}\t{q3 - q1:.1f}\t"
                      f"{quantile(s, 0.95):.1f}\t{s[0]:.1f}\t{s[-1]:.1f}\t{ratio:.3f}\n")
print(open(os.path.join(outdir, "summary.tsv")).read())
