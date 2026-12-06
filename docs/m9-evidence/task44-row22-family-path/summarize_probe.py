# ns per round trip from probe-samples.txt (`round exit MWBENCH ...`),
# rounds 0-4 are warmups; quantiles by linear interpolation.
import re, statistics as st, sys
d = {}
for line in open(sys.argv[1]):
    p = line.split()
    if int(p[1]) != 0:
        raise SystemExit("failed launch: " + line)
    if int(p[0]) < 5:
        continue
    m = re.search(r"MWBENCH 1 (\S+) operations=(\d+) ticks=(\d+) frequency=(\d+) checksum=(\d+)", line)
    ops, t, f, c = map(int, m.groups()[1:])
    assert ops == c
    d.setdefault(m.group(1), []).append(t / f * 1e9 / ops)
def q(v, p):
    v = sorted(v); k = (len(v) - 1) * p; i = int(k)
    return v[i] + (v[min(i + 1, len(v) - 1)] - v[i]) * (k - i)
for k, v in d.items():
    print(f"{k:24s} n={len(v)} median={st.median(v):7.1f} iqr={q(v,.75)-q(v,.25):6.1f} p95={q(v,.95):7.1f} min={min(v):7.1f} max={max(v):7.1f}")
