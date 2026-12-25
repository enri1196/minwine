#!/usr/bin/env python3
"""renumber.py [--apply]: give the decisions of the broad API work their new numbers (table in base-api-handoff.md).

Run it once in a checkout BEFORE anything that holds master's decisions is merged in: afterwards D1160 to D1200 can mean either
side's. Without --apply it only prints what it would change. D1155 to D1159 are the 32-bit graphics work's and stay."""
import pathlib, re, subprocess, sys
M = {o: 1270 + i for i, o in enumerate([*range(1160, 1169), 1171, 1172, 1175, 1176, 1199, 1200])}
for n in (5, 7, *range(9, 20)):
    M[1159 + 2 * n], M[1160 + 2 * n] = 1290 + 2 * n, 1291 + 2 * n
git = lambda *a: subprocess.run(["git", *a], capture_output=True, text=True, check=True).stdout
apply = "--apply" in sys.argv
have = {int(m[1]): f for f in git("ls-files", "docs/decisions").split("\n") if (m := re.search(r"/D(\d+)-[^/]*$", f))}
if any(n >= 1201 for n in have): sys.exit("this checkout already holds newer decisions (master's, or renumbered ones): not touched")
skip = re.compile(r"(collation_data|unicode_data|script_data)\.rs$|-evidence/|(base-api-(breadth|handoff)\.md|renumber\.py|docs/decisions/README\.md)$")
ref = re.compile(r"(?<![0-9A-Za-z_])D(1[12][0-9]{2})(?![0-9A-Za-z_])")
changed = 0
for f in filter(None, git("ls-files", "-z").split("\0")):
    p = pathlib.Path(f)
    if skip.search(f) or p.is_symlink() or not p.is_file(): continue
    try: s = p.read_bytes().decode()
    except UnicodeDecodeError: continue
    t = ref.sub(lambda m: f"D{M.get(int(m[1]), int(m[1]))}", s)
    if t != s:
        changed += 1
        if apply: p.write_bytes(t.encode())
print(f"{changed} files with references")
for o, f in sorted(have.items()):
    if o not in M: continue
    name = re.sub(r"(?<![0-9a-z])[dD](1[12][0-9]{2})(?![0-9a-z])", lambda m: m[0][0] + str(M.get(int(m[1]), int(m[1]))), f.rsplit("/", 1)[1])
    print(f"D{o} -> D{M[o]}: {name}")
    if apply: git("mv", f, f"{f.rsplit('/', 1)[0]}/{name}")
