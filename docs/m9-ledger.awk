# M9 API ledger generator (M9 Task 01). Plain text in, plain text out; not an xtask command.
#
# Inputs:
#   stdin      `cargo xtask api-status --list '*'` rows: dll, name, target, status
#   rules      docs/m9-scope-rules.tsv (ownership, first match wins)
#   scope      api/scope.txt (tier lines, plan lines, noref lines)
#   status     api/status.txt (status of our own noref DLLs, which have no reference list)
#
# Output: one row per tracked obligation: dll, name, tier, target, status, owner, disposition,
# family, rule. Tracked means a `tier core|later` DLL. The coverage model's reference rows come
# from stdin; the `noref` implementation DLLs (kernelbase, vcruntime140_1, msvcp140) come from
# api/status.txt plus the literal `plan` rules, with each target resolved by first-match `plan`.
#
# Usage, from the repository root:
#   cargo xtask api-status --list '*' > target/m9/task-01/post-change-reference-rows.tsv
#   { printf 'dll\tname\ttier\ttarget\tstatus\towner\tdisposition\tfamily\trule\n';
#     awk -v rules=docs/m9-scope-rules.tsv -v scope=api/scope.txt -v status=api/status.txt \
#         -f docs/m9-ledger.awk target/m9/task-01/post-change-reference-rows.tsv | LC_ALL=C sort; } \
#     > docs/m9-api-scope.tsv
#
# Exit status is 1 when a tracked row has no owner rule, when an M9-target row is matched only by a
# post-M9 rule, or when an owner rule conflicts with the coverage target (M10/M11). Summary counts
# go to stderr. Dispositions are derived here from the target; see docs/m9-scope-rules.tsv.

# Scope glob (with `|` alternation) as an anchored, case-insensitive ERE.
function glob_re(g,   parts, np, k, out, s, i, c) {
  g = tolower(g)
  np = split(g, parts, "|")
  out = ""
  for (k = 1; k <= np; k++) {
    s = ""
    for (i = 1; i <= length(parts[k]); i++) {
      c = substr(parts[k], i, 1)
      if (c == "*") s = s ".*"
      else if (c == "?") s = s "."
      else if (index(".[]()+^$\\{}", c)) s = s "[" c "]"
      else s = s c
    }
    out = (k == 1 ? s : out "|" s)
  }
  return "^(" out ")$"
}

# Coverage-model names: drop the CRT `_o_` alias prefix and leading underscores before matching.
function norm(s) {
  sub(/^_o_/, "", s)
  sub(/^_+/, "", s)
  return s
}

function tier_of(d,   i) {
  for (i = 1; i <= nt; i++) if (d ~ tre[i]) return tval[i]
  return "out"
}

function bad(d, n, t, msg) {
  errs++
  print "M9 ledger error: " d "!" n " target=" t " :: " msg > "/dev/stderr"
}

# First-match `plan` target for a (dll, name), mirroring xtask/src/coverage.rs.
function plan_target(d, n,   i) {
  for (i = 1; i <= np; i++) if (tolower(d) ~ pdre[i] && n ~ pnre[i]) return ptg[i]
  return "unplanned"
}

# Ownership, disposition and output for one tracked row.
function process(d, n0, t, st, tier,   n, hit, i, owner, disp) {
  n = norm(n0)
  hit = 0
  for (i = 1; i <= nr; i++) {
    if (tolower(d) ~ rdre[i] && n ~ rnre[i]) { hit = i; break }
  }
  if (hit == 0) { bad(d, n0, t, "no ownership rule"); return }
  owner = rown[hit]
  if (owner == "POST") {
    if (t == "M9") { bad(d, n0, t, "M9 target matched only by post-M9 rule " rid[hit]); return }
    disp = "post-M9"
  } else if (t == "M9") disp = "M9"
  else if (t == "wontfix") disp = (rfam[hit] == "apc-alertable" ? "M9-reopen-wontfix" : "wontfix-kept")
  else if (t ~ /^M[0-8]$/) disp = "M9-owned-earlier"
  else if (t == "later" || t == "unplanned") disp = "M9-bounded"
  else { bad(d, n0, t, "owner " owner " conflicts with target " t); return }
  print d, n0, tier, t, st, owner, disp, rfam[hit], rid[hit]
  owners[owner]++
  disps[disp]++
  tiers[tier]++
}

BEGIN {
  FS = "\t"
  OFS = "\t"
  errs = 0
  nt = 0; nr = 0; np = 0; nn = 0; ns = 0
  # 1. tiers, plans and noref DLLs from api/scope.txt
  while ((getline line < scope) > 0) {
    if (line ~ /^[ \t]*tier[ \t]/) {
      split(line, f, /[ \t]+/)
      nt++; tre[nt] = glob_re(f[2]); tval[nt] = f[3]
    } else if (line ~ /^[ \t]*plan[ \t]/) {
      sub(/#.*/, "", line)
      k = split(line, f, /[ \t]+/)
      if (k < 4) continue
      np++; pdre[np] = glob_re(f[2]); pnre[np] = glob_re(f[3]); ptg[np] = f[4]
      if (f[2] ~ /^[A-Za-z0-9_.-]+$/ && f[3] !~ /[*?|]/) { lit[f[2] SUBSEP f[3]] = f[4]; litd[f[2]] = 1; if (!(f[2] in litdlls)) { nlitd++; litdlls[f[2]] = 1 } }
    } else if (line ~ /^[ \t]*noref[ \t]/) {
      split(line, f, /[ \t]+/)
      noref[tolower(f[2])] = 1
    }
  }
  close(scope)
  # 2. ownership rules
  while ((getline line < rules) > 0) {
    if (line ~ /^#/ || line ~ /^[ \t]*$/) continue
    n = split(line, f, "\t")
    if (n != 5) {
      errs++
      print "M9 ledger error: bad rule line (" n " fields): " line > "/dev/stderr"
      continue
    }
    nr++
    rid[nr] = f[1]; rdre[nr] = f[2]; rnre[nr] = f[3]; rown[nr] = f[4]; rfam[nr] = f[5]
  }
  close(rules)
  # 3. status of noref implementation DLLs (api/status.txt), keyed by dll and name
  while ((getline line < status) > 0) {
    if (line ~ /^#/ || line ~ /^[ \t]*$/) continue
    split(line, f, /[ \t]+/)
    if (f[1] in noref) { sst[f[1] SUBSEP f[2]] = f[3]; snames[++ns] = f[1] SUBSEP f[2] }
  }
  close(status)
}

# Reference rows from stdin (the coverage model).
{
  d = $1; n0 = $2; t = $3; st = $4
  tier = tier_of(tolower(d))
  if (tier == "out") next
  if (tolower(d) == "kernel32.dll") refk[n0] = t
  process(d, n0, t, st, tier)
}

END {
  # 4. noref implementation DLLs: every status row plus every literal plan name of that DLL.
  for (i = 1; i <= ns; i++) {
    split(snames[i], f, SUBSEP)
    if (!((snames[i]) in seen)) {
      seen[snames[i]] = 1
      t = plan_target(f[1], f[2])
      if (t == "unplanned" && (f[2] in refk)) t = refk[f[2]]
      st = sst[snames[i]]
      process(f[1], f[2], t, st, tier_of(tolower(f[1])))
    }
  }
  for (key in lit) {
    split(key, f, SUBSEP)
    if ((key) in seen) continue
    seen[key] = 1
    if (!(tolower(f[1]) in noref)) continue
    t = plan_target(f[1], f[2])
    if (t == "unplanned" && (f[2] in refk)) t = refk[f[2]]
    process(f[1], f[2], t, "missing", tier_of(tolower(f[1])))
  }

  # 5. private bridges: new M9 internal obligations with no Windows export. Owner is the task that
  # defines the bridge; the ABI or format is recorded in that task's execution record.
  nb = split("platform-request-family|T03|guest-callback-frame|T03|window-queue-bridge|T04|sent-message-bridge|T23|io-request-family|T09|io-reactor-bridge|T10|timer-scheduler-bridge|T08|child-bootstrap-protocol|T13|iocp-packet-bridge|T12|com-marshal-bridge|T21|audio-service-bridge|T31|xaudio2-service-bridge|T34|input-device-bridge|T28", b, "|")
  for (k = 1; k <= nb; k += 2) {
    print "minwine-private", b[k], "private", "n/a", "missing", b[k + 1], "M9-private-new", "private-bridge", "static"
    owners[b[k + 1]]++
    disps["M9-private-new"]++
  }
  printf "tracked tier rows: core=%d later=%d\n", tiers["core"], tiers["later"] > "/dev/stderr"
  for (x in disps) printf "disposition %-20s %d\n", x, disps[x] > "/dev/stderr"
  for (x in owners) printf "owner %-6s %d\n", x, owners[x] > "/dev/stderr"
  printf "errors: %d\n", errs > "/dev/stderr"
  if (errs > 0) exit 1
}
