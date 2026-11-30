# bcrypt matrix generator (M9 Task 35, D574, D589). Plain text in, plain text out; not an xtask command.
#
# Input: the stdout of a native `m9_bcrypt_probe` run (D573), filed unedited. Output: the frozen
# Windows 11 24H2 (build 26100) algorithm, provider, open-flag, pseudo-handle and property matrix
# that `crates/cng` is built and tested against, one tab-separated record per line:
#
#   alg           <index> <name> <class> <flags>         BCryptEnumAlgorithms(0) order
#   enum          <mask> <status> <count> <names,...>     each operation mask probed ("-" on failure)
#   enum-case     <probe key> <values...>                 the other enumeration arguments
#   provider      <alg> <status> <count> <provider>       BCryptEnumProviders(alg)
#   provider-case <probe key> <values...>
#   open          <alg> <case>=<status>...                BCryptOpenAlgorithmProvider per provider/flag
#   open-case     <probe key> <values...>
#   pseudo        <value> <values...>                     every pseudo-handle value probed
#   pseudo-wide   <probe key> <values...>                 the wider sweep (values honoured, summary)
#   prop          <variant> <alg> <property> <size> <value> [short=<size>]
#   prop-status   <variant> <alg> <status> <properties,...> <size>
#   prop-case     <probe key> <values...>
#   refuse        <probe key> <values...>                 what a refusal writes to *pcbResult
#   bigbuf        <probe key> <values...>                 bytes past a value in larger buffers
#   setprop       <probe key> <values...>
#
# `variant` is `alg` (a plain open), `hmac` (BCRYPT_ALG_HANDLE_HMAC_FLAG) or `reusable`
# (BCRYPT_HASH_REUSABLE_FLAG). Every `prop` record stands for the same four answers, which the
# generator checks: the size query (NULL output) returns STATUS_SUCCESS with <size>, the exact
# size and a larger buffer succeed with <size>, and a buffer one byte short returns
# STATUS_BUFFER_TOO_SMALL with <size> and writes nothing; where the short buffer's size differs
# (ML-DSA's and Composite-ML-DSA's AlgorithmName report 0, D589), the record ends with
# `short=<size>`. A line that breaks the rule stops the generator (exit 1). A `prop-status` record's last field is what the refused size query left in
# *pcbResult: `untouched`, or the size the probe printed on its own line for each of those
# properties (the post-quantum algorithms write 0, D589); the generator stops when the
# properties of one record disagree. Buffer offsets (`off=`) and enumeration layout lines are
# left out: D574 states the layout rule they follow. Nothing is dropped (D588).
#
# Usage, from the repository root (D589):
#   awk -f docs/m9-cng-matrix.awk \
#       docs/m9-evidence/task35-bcrypt-r7-windows/m9_bcrypt_probe/m9_bcrypt_probe-stdout.txt \
#       > docs/m9-cng-matrix.tsv

function unesc(s) {
  gsub(/\\u0020/, " ", s)
  gsub(/\\u005c/, "\\", s)
  return s
}

# The fields from `from` on, tab-separated.
function rest(from,   i, s) {
  s = ""
  for (i = from; i <= NF; i++)
    s = s (i > from ? "\t" : "") $i
  return s
}

# The value of `key=` among the fields from `from` on ("" if absent).
function val(key, from,   i) {
  for (i = from; i <= NF; i++)
    if (index($i, key "=") == 1)
      return substr($i, length(key) + 2)
  return ""
}

function emit(s) { out[++nout] = s }

BEGIN {
  FS = " "
  bad = 0
  nout = 0
}

# The probe printed one status outside a line before `setprop-msgblock` (" cfb=0x0observe ...").
{
  p = index($0, "observe ")
  if (p > 1) {
    pre = substr($0, 1, p - 1)
    gsub(/^ +| +$/, "", pre)
    emit("setprop\tmsgblock-setup\t" pre)
    $0 = substr($0, p)
  }
}

$1 != "observe" { next }

{ key = $2 }

# ---------------------------------------------------------------- enum
key ~ /^enum-mask0x[0-9a-f]+-[0-9]+$/ {
  m = key; sub(/^enum-mask/, "", m); sub(/-[0-9]+$/, "", m)
  name = val("name", 3)
  if (m == "0x0")
    emit("alg\t" nalg++ "\t" name "\t" val("class", 3) "\t" val("flags", 3))
  list[m] = list[m] (list[m] == "" ? "" : ",") name
  cnt[m]++
  next
}
key ~ /^enum-mask0x[0-9a-f]+$/ {
  m = key; sub(/^enum-mask/, "", m)
  order[++nmask] = m
  est[m] = val("st", 3)
  next
}
key ~ /^enum-mask0x[0-9a-f]+-(layout|free)$/ { next }
key == "enum-collected" { next }
key ~ /^enum-/ { emit("enum-case\t" key "\t" rest(3)); next }

# ---------------------------------------------------------------- providers
key ~ /^providers-alg-/ {
  name = key; sub(/^providers-alg-/, "", name)
  emit("provider\t" name "\t" val("st", 3) "\t" val("count", 3) "\t" unesc(val("name", 3)))
  next
}
key ~ /^providers-/ { emit("provider-case\t" key "\t" unesc(rest(3))); next }

# ---------------------------------------------------------------- open
key ~ /^open-alg-/ {
  name = key; sub(/^open-alg-/, "", name)
  emit("open\t" name "\t" rest(3))
  next
}
key ~ /^open-name-/ {
  name = key; sub(/^open-name-/, "", name)
  emit("open-case\t" key "\t" rest(3))
  next
}
key ~ /^open-/ { emit("open-case\t" key "\t" rest(3)); next }

# ---------------------------------------------------------------- pseudo
key ~ /^pseudo-0x/ {
  v = key; sub(/^pseudo-/, "", v)
  emit("pseudo\t" v "\t" rest(3))
  next
}

key ~ /^pseudo-wide-/ { k = key; sub(/^pseudo-wide-/, "", k); emit("pseudo-wide\t" k "\t" rest(3)); next }

# ---------------------------------------------------------------- props
key ~ /^props-(alg|hmac|reusable)-/ {
  variant = key; sub(/^props-/, "", variant); sub(/-.*/, "", variant)
  body = key; sub(/^props-(alg|hmac|reusable)-/, "", body)
  if (body ~ /-status-0x[0-9a-f]+$/) {
    st = body; sub(/^.*-status-/, "", st)
    name = body; sub(/-status-0x[0-9a-f]+$/, "", name)
      np = split($3, pl, ",")
    sz = ""
    for (i = 1; i <= np; i++) {
      k = variant SUBSEP name SUBSEP pl[i]
      v = (k in refsz) ? refsz[k] : "untouched"
      if (i > 1 && v != sz) {
        printf "m9-cng-matrix: %s writes different sizes\n", key > "/dev/stderr"
        bad = 1
      }
      sz = v
    }
    emit("prop-status\t" variant "\t" name "\t" st "\t" $3 "\t" sz)
    next
  }
  # The property is the last `-` component; algorithm names may contain `-`.
  prop = body; sub(/^.*-/, "", prop)
  name = substr(body, 1, length(body) - length(prop) - 1)
  q = val("q", 3); x = val("x", 3); s = val("s", 3); b = val("b", 3)
  split(q, qa, ":"); split(x, xa, ":"); split(s, sa, ":"); split(b, ba, ":")
  # A refused size query that wrote the size prints its own line (D589); its
  # `prop-status` record carries the size.
  if (x == "" && qa[1] != "0x0" && qa[1] != "0xc0000023" && qa[2] != "untouched" && qa[1] !~ /^exc:/) {
    refsz[variant SUBSEP name SUBSEP prop] = qa[2]
    next
  }
  if (!(qa[1] == "0x0" && xa[1] == "0x0" && ba[1] == "0x0" && sa[1] == "0xc0000023" && \
        qa[2] == xa[2] && xa[2] == ba[2] && sa[2] != "untouched" && sa[3] == "none")) {
    printf "m9-cng-matrix: %s breaks the property rule\n", key > "/dev/stderr"
    bad = 1
    next
  }
  v = $0; sub(/^.* v=/, "", v)
  emit("prop\t" variant "\t" name "\t" prop "\t" qa[2] "\t" unesc(v) (sa[2] != qa[2] ? "\tshort=" sa[2] : ""))
  next
}
key ~ /^props-/ { emit("prop-case\t" key "\t" rest(3)); next }

# ---------------------------------------------------------------- refusals and larger buffers
key ~ /^refuse-/ { k = key; sub(/^refuse-/, "", k); emit("refuse\t" k "\t" rest(3)); next }
key ~ /^bigbuf-/ { k = key; sub(/^bigbuf-/, "", k); emit("bigbuf\t" k "\t" rest(3)); next }

# ---------------------------------------------------------------- setprop
key ~ /^setprop-/ {
  k = key; sub(/^setprop-/, "", k)
  emit("setprop\t" k "\t" unesc(rest(3)))
  next
}

END {
  print "# m9-cng-matrix.tsv: Windows 11 24H2 (build 26100)'s bcrypt matrix, frozen by D589. Generated; do not edit."
  print "# Source: " FILENAME
  print "# Generator: awk -f docs/m9-cng-matrix.awk <source>"
  for (i = 1; i <= nout; i++)
    if (out[i] ~ /^alg\t/)
      print out[i]
  for (i = 1; i <= nmask; i++) {
    m = order[i]
    if (est[m] == "0x0")
      print "enum\t" m "\t" est[m] "\t" cnt[m] + 0 "\t" list[m]
    else
      print "enum\t" m "\t" est[m] "\t-\t-"
  }
  for (i = 1; i <= nout; i++)
    if (out[i] !~ /^alg\t/)
      print out[i]
  exit bad
}
