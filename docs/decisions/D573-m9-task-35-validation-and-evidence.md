# D573. M9 Task 35: validation and evidence

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D574, D588, D589
- **Superseded by:** —

**Decision.** Task 35's evidence is a native observation probe, host
tests of the new crate, nt-layer and sys code, a self-checking guest
conformance case checked against the native evidence, Wine goldens only
where Wine matches Windows, and a check that python's real startup
reaches the device. Pushes and native probe runs for Task 35 are
authorised by the user (2026-11-30) without asking each time; the main
session pushes and dispatches. Recorded in slice 1, before any code.

**1. `m9_bcrypt_probe`** (`tests/guest-progs/m9_bcrypt_probe.c`): an
observation-only program in `m9_xaudio2_probe`'s style: kernel32 is its
only import, `bcrypt.dll` and ntdll's functions are resolved at run time
(so it also runs where they are missing), each family in its own thread
of at most 60 s with its exception caught, every line `observe
<family>-<key> <values>`, statuses in hex, no address, pid, random byte or
host path (offsets into a returned buffer and relations such as
"differs: yes" only). Its families settle the points D569 to D572 mark
**to check (probe, ...)**: handles, enum, providers, open, props,
setprop, pseudo, types, heap, rng, fips, freebuf, cng, cng-other,
cng-sweep, close and hazard (last, as it may end the process). Its last
line is `m9 bcrypt probe: done`. It runs natively through
`.github/workflows/m9-iocp-windows.yml` with `programs=m9_bcrypt_probe`
(the workflow and its `run.ps1` take any program with no arguments and
need no change). Its outputs go unedited to
`docs/m9-evidence/task35-bcrypt-probe-r<N>-windows/`, and the entry that
applies each run is recorded after the run and before the code it
governs. It has no conformance case.

**2. Host tests.**
- `crates/cng`: every table invariant (each advertised algorithm has a
  class, a provider and every property the probe showed; enumeration per
  mask in Windows' order; pseudo-handle map; flag masks), the property
  get/set rules, and the enumeration layout. The tables are checked
  against the filed native run itself: a test reads the run's stdout
  (`include_str!` of the evidence file) and compares each `enum`,
  `providers`, `pseudo` and `props` line with the tables, after D570 item
  2's filter, so no expected value is typed by hand.
- nt-layer: `NtDeviceIoControlFile` and `\Device\CNG` against
  `guest_mem::VecMemory` (claude.md's definition of done: null, huge,
  past-the-mapping and read-only buffers, bad, stale, pseudo and
  wrong-type handles, every disposition and access mask, IoStatusBlock,
  event, APC and completion port), and injected entropy failures (D571
  item 5).
- sys: the getrandom loop with injected partial returns, EINTR and
  errors, plus a real call that fills 64 MiB (more than one getrandom
  call) and differs from a second fill.

**3. `m9_bcrypt_object`** (validation matrix row 35): a guest program and
conformance case, `oracle = no` (no Wine golden: D49), self-checking
against the values the native run shows (enumeration lists, property
values, statuses of the negative cases, pseudo-handles, the FIPS answer
for the prefix's default, `BCryptGenRandom`'s sizes and flags with
"nonzero" and "differs" checks). Its header cites D568 to D573 and the
run ids; its `case.txt` names the evidence. Once it passes natively it
claims `native-windows` as other M9 cases do (D241, D521). Profiles:
`no-display` and, after its run, `native-windows`.

**4. Wine.** Wine's answers are compared with the native run. A Wine
golden (`cargo xtask oracle`) is recorded only for a case whose every
line Wine answers as Windows does; none is planned before that
comparison, and Wine's tables or code are never read for values.

**5. python.** The corpus python program (D194) is run under minwine
after the DLL exists: its startup must reach `BCryptGenRandom` through
the real `bcrypt.dll` (no logging thunk for it in the runtime's log) and
the device (a count of `\Device\CNG` IOCTLs in a test-only log line or
the runtime's trace), and its `os.urandom` call must succeed. The
corpus manifest's `needs=M9` for python is changed only by the task that
makes the whole program pass.

**6. Checks per slice.** Targeted only (claude.md, 2026-11-28): the
touched crates' tests, clippy, fmt, `check-lints`, the guest DLL and
binary checks, `api-status --check`, `decisions --check`; `cargo xtask ci
--release` once at the close-out.

**What this rules out.** Hand-written expected values, goldens from
Wine where Wine differs, a statistical randomness test offered as proof,
a native-windows claim without a filed run, and claiming python works
from a successful build.
