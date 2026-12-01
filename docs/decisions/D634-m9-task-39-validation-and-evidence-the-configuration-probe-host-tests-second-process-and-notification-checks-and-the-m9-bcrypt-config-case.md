# D634. M9 Task 39: validation and evidence: the configuration probe, host tests, second-process and notification checks, and the m9_bcrypt_config case

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D635
- **Superseded by:** —

**Decision.** Task 39's evidence is a native observation probe,
`m9_bcrypt_config_probe`, applied by an entry per run before the code it
governs; host tests in `crates/cng` (and `crates/registry` for the seed)
against the filed native output; a self-checking guest case,
`m9_bcrypt_config` (the name validation matrix row 39 already uses,
`oracle = no`), that also checks a second process's view and
notification; and the ledger, `api-status` and export checks. Native
pushes and runs for Task 39 are authorised by the user; the main session
dispatches them. Recorded in slice 1, before any code. It follows D621's
shape.

**1. `m9_bcrypt_config_probe`** (`tests/guest-progs/m9_bcrypt_config_probe.c`),
in `m9_bcrypt_asym_probe`'s style: kernel32 its only import (`bcrypt.dll`,
advapi32's token and registry functions and ntdll's object queries
resolved at run time, so it runs where they are missing); each family in
its own thread of at most 60 s with its exception caught; output flushed
around each family; `--skip-<family>`; every line `observe
<family>-<key> <values>`, statuses in hex, no address, pid, user name or
host path (pointers inside a returned block as `@<offset>`, function
pointers as their module's base name). Families: `exports` (presence, and
from the export directory forwarders and shared addresses), `token`
(elevation, type, integrity, Administrators membership), `registry`
(both trees in full with SDDL, and their digests), `enum`, `resolve`,
`registered`, `iface`, `ifcall`, `ctx`, `fn`, `provider`, `child` (a
second process's view of a state the first sets up), `notify`, `priv`
(impersonating a restricted token, and a process started with it),
`concurrent` (one thread adding and removing a function while another
enumerates), `props` (the composite keys' properties, D630 item 2),
`precedence` (D631 item 4), `cleanup`, `audit` (D633 item 5) and `hazard`
(last: unmapped pointers; it may end the process). Last line `m9 bcrypt
config probe: done`. "--child <mode>" runs the second process. Run
through `.github/workflows/m9-iocp-windows.yml` with
`programs=m9_bcrypt_config_probe` and `runner=windows-2025` (Windows
Server 2025, build 26100), which builds any program named in `programs`
and needs no list entry; outputs filed unedited in
`docs/m9-evidence/task39-bcrypt-config-r<N>-windows/`. Wine's answers are
not evidence (D1); no value a virtual machine sets is taken (D607).

**2. The runner's configuration is restored.** The probe changes the
configuration only through names of its own (contexts `MinwineProbe39`,
`MinwineProbe39b`, `MinwineProbe39c`, providers "Minwine Probe Provider"
and "Minwine Probe Provider 2" with an image that does not exist, a value
`MinwineProbeValue`, and `HKCU\Software\MinwineProbe39`), except that the
`precedence` family puts its provider first, then last, for SHA256 in
`Default`, taking it out within the family. Each family undoes what it
does and prints whether both trees' digests equal the first ones
(`cfg-restored`, `prov-restored`); a sweep at the start of `ctx` and in
`cleanup` removes leftovers of an aborted run, including anything a
registration may have put into `Default` by itself; `cleanup` prints
`restored=yes|no` and, on `no`, both trees again. The runner is
ephemeral, but no run leaves a change it can see. The `precedence` window
is the one moment other processes on the runner could resolve SHA256 to
the absent image; it lasts one `BCryptEnumProviders`, three opens and a
child process.

**3. Host tests.** The configuration model, its registry encoding, the
resolution and the block layouts in `crates/cng`, tested against the
filed run read with `include_str!` (as D583 item 2 and D621 item 3), so
no expected value is typed by hand; the seed level in `crates/registry`
compared with the run's `registry-*` lines; the notification wiring in
`bcrypt.dll` through the case (item 4). The tables of D633 are checked
against `bcrypt_provider.h`'s entry counts and the run's versions.

**4. `m9_bcrypt_config`** (validation matrix row 39): a guest program and
conformance case, `oracle = no` (D49), self-checking against the run:
the default contexts and registrations a fresh prefix answers, every
query in its three sizing forms, context, function, property and provider
round trips with their errors, resolution order, a second process (a
child of the case) seeing the first's changes, notification as 26100
signals it, the tables' versions and entries, and its own changes undone.
Profiles: `no-display`, then `native-windows` after its run passes
through `m9-inherit-windows` (D241, D521).

**5. Checks per slice.** Targeted (claude.md): the touched crates' tests,
clippy, fmt, `check-lints`, guest DLLs and programs, `api-status --check`,
`decisions --check`, the ledger generator when rules change; `cargo xtask
ci --release` once at the close-out.

**What this rules out.** Hand-written expected values, Wine as evidence,
a `native-windows` claim without a filed run, a probe run that leaves the
runner's configuration changed, and a registration or notification
claimed from a successful status alone.
