"""Cost counts per runtime thread, for D723 (untimed runs). Copied from
docs/m9-evidence/d723-reactor-timer-cost/cost.py for Task 44 row 3, with an
environment per build and an optional tmpfs work directory; only `proc` is used.

  python3 -I cost.py proc ROUNDS SYSTEM32 NAME=BINARY... -- EXE...
      Polls /proc/<pid>/task/*/{comm,status,schedstat} every 2 ms while each
      run lasts and keeps each thread's last sample, taken at most 2 ms
      before the process ended (the workloads exit right after their
      measured loop and report). Prints, per workload, build and thread
      role, the medians over the rounds of voluntary and involuntary
      context switches and CPU time, per operation of the workload.
  python3 -I cost.py strace SYSTEM32 OUTDIR NAME=BINARY... -- EXE...
      Runs each workload once under `strace -f`, keeps the trace in OUTDIR,
      names each thread from its prctl(PR_SET_NAME) and prints, per
      workload, build and role, the system calls per operation, in all and
      by call.
A role is a thread name with any number dropped (guest-thread-16 ->
guest-thread); the process's first thread is "main". Operations are the MWBENCH line's.
"""
import collections, os, re, statistics, subprocess, sys, tempfile, time

bench = re.compile(r"MWBENCH 1 (\S+) operations=(\d+)")


def parse(argv):
    # Task 44 row 3: NAME=BINARY[,VAR=VAL...] (an environment per build) and
    # EXE[@tmpfs] (a work directory on /tmp's tmpfs instead of the cwd's file system).
    sep = argv.index("--")
    builds = []
    for s in argv[:sep]:
        name, rest = s.split("=", 1)
        parts = rest.split(",")
        builds.append((name, parts[0], dict(p.split("=", 1) for p in parts[1:])))
    return builds, argv[sep + 1:]


def role(name):
    return re.sub(r"-\d+$", "", name)


def run_args(binary, sys32, work, name, exe):
    tmpfs = exe.endswith("@tmpfs")
    exe = os.path.abspath(exe.removesuffix("@tmpfs"))
    prefix = os.path.join(work, name + "-prefix")
    wd = os.path.join("/tmp/t44r3/cost-tmpfs" if tmpfs else work, name + "-work")
    os.makedirs(wd, exist_ok=True)
    return [binary, "run", "--prefix", prefix, "--system32", sys32, "--work-dir", wd, exe]


def sample(pid):
    out = {}
    base = f"/proc/{pid}/task"
    try:
        tids = os.listdir(base)
    except OSError:
        return out
    for tid in tids:
        try:
            comm = open(f"{base}/{tid}/comm").read().strip()
            st = open(f"{base}/{tid}/status").read()
            sched = open(f"{base}/{tid}/schedstat").read().split()
        except OSError:
            continue
        vol = int(re.search(r"^voluntary_ctxt_switches:\s+(\d+)", st, re.M).group(1))
        inv = int(re.search(r"^nonvoluntary_ctxt_switches:\s+(\d+)", st, re.M).group(1))
        out[tid] = (comm, vol, inv, int(sched[0]))
    return out


def proc(argv):
    rounds, sys32 = int(argv[0]), argv[1]
    builds, exes = parse(argv[2:])
    work = os.path.abspath("target/t44r3-cost")  # btrfs, as the bench harness's run directory
    res = collections.defaultdict(list)
    for r in range(rounds):
        for exe in exes:
            for name, binary, benv in builds[r % len(builds):] + builds[:r % len(builds)]:
                p = subprocess.Popen(run_args(binary, sys32, work, name, exe), stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, text=True, env=dict(os.environ, **benv))
                last = {}
                while p.poll() is None:
                    for tid, v in sample(p.pid).items():
                        last[tid] = v
                    time.sleep(0.002)
                out = p.stdout.read()
                m = bench.search(out)
                if p.returncode != 0 or not m:
                    print("FAILED", name, exe, p.returncode, out[-300:])
                    sys.exit(1)
                wid, ops = m.group(1), int(m.group(2))
                per = collections.defaultdict(lambda: [0, 0, 0])
                for comm, vol, inv, cpu in last.values():
                    # The process's first thread keeps the binary's name.
                    t = per["main" if comm == os.path.basename(binary)[:15] else role(comm)]
                    t[0] += vol
                    t[1] += inv
                    t[2] += cpu
                for ro, (vol, inv, cpu) in per.items():
                    res[(wid, name, ro)].append((vol / ops, inv / ops, cpu / ops / 1000))
            print(f"round {r + 1}/{rounds} {exe} done", file=sys.stderr, flush=True)
    print(f"{'workload':24} {'build':6} {'thread':16} {'vol cs/op':>10} {'invol cs/op':>11} {'cpu us/op':>10}  n")
    for (wid, name, ro), v in sorted(res.items()):
        med = [statistics.median(x[i] for x in v) for i in range(3)]
        print(f"{wid:24} {name:6} {ro:16} {med[0]:10.3f} {med[1]:11.3f} {med[2]:10.2f}  {len(v)}")


def strace(argv):
    sys32, outdir = argv[0], argv[1]
    builds, exes = parse(argv[2:])
    os.makedirs(outdir, exist_ok=True)
    work = tempfile.mkdtemp(prefix="strace-")
    line = re.compile(r"^(\d+)\s+(?:<\.\.\. )?([a-z_0-9]+)[( ]")
    named = re.compile(r'^(\d+)\s+prctl\(PR_SET_NAME, "([^"]+)"')
    print(f"{'workload':24} {'build':6} {'thread':16} {'calls/op':>9}  by call (per op)")
    for exe in exes:
        for name, binary in builds:
            trace = os.path.join(outdir, f"{os.path.basename(exe)[:-4]}.{name}.strace")
            p = subprocess.run(["strace", "-f", "-qq", "-o", trace, "--"] + run_args(binary, sys32, work, name, exe),
                               capture_output=True, text=True, timeout=900)
            m = bench.search(p.stdout)
            if p.returncode != 0 or not m:
                print("FAILED", name, exe, p.returncode, p.stdout[-300:], p.stderr[-300:])
                sys.exit(1)
            wid, ops = m.group(1), int(m.group(2))
            names, counts = {}, collections.defaultdict(collections.Counter)
            for l in open(trace):
                n = named.match(l)
                if n:
                    names[n.group(1)] = n.group(2)
                if "resumed>" in l:
                    continue
                c = line.match(l)
                if c:
                    counts[c.group(1)][c.group(2)] += 1
            per = collections.defaultdict(collections.Counter)
            for tid, cnt in counts.items():
                # The process's first thread sets no name: "main".
                per[role(names.get(tid, "main"))].update(cnt)
            for ro in sorted(per):
                cnt = per[ro]
                total = sum(cnt.values())
                top = ", ".join(f"{k} {v / ops:.2f}" for k, v in cnt.most_common(6))
                print(f"{wid:24} {name:6} {ro:16} {total / ops:9.2f}  {top}")
            os.remove(trace)


if __name__ == "__main__":
    {"proc": proc, "strace": strace}[sys.argv[1]](sys.argv[2:])
