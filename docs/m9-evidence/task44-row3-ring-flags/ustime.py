"""Task 44 row 3: user and system time (clock ticks, from /proc/<pid>/task/<tid>/stat)
of each runtime thread, last sample before exit, summed over ROUNDS launches.
  python3 -I ustime.py ROUNDS SYSTEM32 BINARY EXE [VAR=VAL...]"""
import collections, os, re, subprocess, sys, time
rounds, sys32, binary, exe = int(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3], os.path.abspath(sys.argv[4])
env = dict(os.environ, **dict(a.split("=", 1) for a in sys.argv[5:]))
work = os.path.abspath("target/t44r3-cost/ustime")
os.makedirs(work, exist_ok=True)
tot = collections.defaultdict(lambda: [0, 0])
for r in range(rounds):
    p = subprocess.Popen([binary, "run", "--prefix", work + "-prefix", "--system32", sys32, "--work-dir", work, exe],
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=env)
    last = {}
    while p.poll() is None:
        try:
            for tid in os.listdir(f"/proc/{p.pid}/task"):
                try:
                    s = open(f"/proc/{p.pid}/task/{tid}/stat").read()
                except OSError:
                    continue
                comm = s[s.index("(") + 1:s.rindex(")")]
                f = s[s.rindex(")") + 2:].split()
                last[tid] = (re.sub(r"-\d+$", "", comm), int(f[11]), int(f[12]))
        except OSError:
            pass
        time.sleep(0.002)
    out = p.stdout.read()
    assert p.returncode == 0 and "MWBENCH" in out, out
    for comm, u, s in last.values():
        tot[comm][0] += u
        tot[comm][1] += s
hz = os.sysconf("SC_CLK_TCK")
for comm, (u, s) in sorted(tot.items()):
    print(f"{comm:16} user {u * 1000 / hz:8.0f} ms  system {s * 1000 / hz:8.0f} ms  over {rounds} launches")
