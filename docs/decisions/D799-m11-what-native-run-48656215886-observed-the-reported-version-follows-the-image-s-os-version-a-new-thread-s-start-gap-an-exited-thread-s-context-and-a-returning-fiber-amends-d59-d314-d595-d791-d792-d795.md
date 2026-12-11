# D799. M11: what native run 48656215886 observed — the reported version follows the image's OS version, a new thread's start gap, an exited thread's context and a returning fiber (amends D59, D314, D595, D791, D792, D795)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D806
- **Superseded by:** —

**Decision.** Native run 48656215886 (workflow `m11-steam-windows.yml`,
a windows-2025 runner, source 5e272034; filed unedited under
`docs/m11-evidence/steam-layer/run-48656215886/`) ran five probes. Four
of the values they observed differ from what minwine did, and minwine
now follows Windows in each. The probes' other observations agree with
minwine and turn earlier inferences into observations. The security
probe's differences are left to a later decision.

## The version a program is told (amends D59, D314, D595, D791)

`m11_version_probe` starts copies of itself with the optional header's
`MajorOperatingSystemVersion` and `MajorSubsystemVersion` set, the minor
versions 0, and with or without a manifest naming Windows 10 in
`supportedOS`.

Observed:

| Variant | GetVersionExW | IsWindows10OrGreater | IsWindows8Point1OrGreater |
|---|---|---|---|
| OS 6.0, subsystem 6.0, no manifest | 6.2, build < 10240 | FALSE, error 1150 | FALSE, error 1150 |
| OS 10.0, subsystem 6.0, no manifest | 10.0, build ≥ 10240 | TRUE | TRUE |
| OS 6.0, subsystem 6.0, Windows 10 manifest | 10.0, build ≥ 10240 | TRUE | TRUE |

`RtlGetVersion` and `PEB.OSVersion` gave 10.0 (build ≥ 10240) in every
variant, as D595 has it. The PEB's image subsystem version follows the
header.

So, without a manifest, the image header's **operating system version**
selects what `GetVersion`, `GetVersionEx` and `VerifyVersionInfo`
report; the subsystem version plays no part (it is 6.0 in both rows
that differ). D59 and D314 said only a manifest selects it.

minwine (`guest-dlls/kernelbase/src/version.rs`, `compat()`): the
reported version is the higher of what the manifest's `supportedOS`
selects (D314) and what the executable's
`MajorOperatingSystemVersion`/`MinorOperatingSystemVersion` names:

- 10.0 or higher gives the real version, 10.0.26100 (D595). Observed.
- below 6.3 gives 6.2.9200 (D59). Observed for 6.0.
- **6.3 giving 6.3.9600 is inferred, not observed**: the run had no 6.3
  variant. It follows the manifest's Windows 8.1 row of D314 by analogy.

God of War 2018 (D791) has OS version 10.0 in its header and no
`supportedOS` manifest; its "You need at least Windows 10." box came
from the version check this rule answers.

### The subsystem-10 variants

The variants with subsystem 10.0 (OS 6.0 or 10.0, no manifest) started,
printed nothing and exited with `0xC000007B` (`STATUS_INVALID_IMAGE_FORMAT`).
`CreateProcessW` succeeded, so the refusal came after the process was
created, in the user-mode loader (inferred from that). The probe's patch
is correct: optional-header offsets 48 and 50 are
`MajorSubsystemVersion` and `MinorSubsystemVersion`, the minor set to 0.
God of War 2018 has subsystem 10.0 and runs on Windows, but unlike the
probe it is a GUI program and has a load configuration directory,
`.pdata` and TLS. The cause is not known. minwine's loader does not
refuse such images until it is; the next native run adds subsystem 6.2,
6.3, 10.0 as a GUI program, and a build with `.pdata`.

## A new thread's initial RSP (amends D792)

`m11_start_context` read a suspended, never-run thread's context with
`GetThreadContext`. Windows' RSP was `0x798` below the thread's
`NT_TIB.StackBase` (`RSP mod 16` = 8, as minwine's); minwine's was
`0x28` below.

minwine (`crates/runtime/src/spawn.rs`): a new thread's start frame
(`RtlUserThreadStart`'s 32-byte home area and return address, D792)
starts `0x770` below the stack's top, so its RSP is `0x798` below the
stack base, both in the context `NtGetContextThread` reports and in the
one the thread starts with.

- **Seen once**, on one runner. Whether it varies with the processor's
  extended state size, the Windows build or the stack's size is not
  observed.
- What Windows keeps in that space (the initial context record and the
  loader's start frame, inferred) is not reproduced; the space is only
  left free.

## An exited thread's context (amends D792)

`GetThreadContext` on a thread that has exited failed with
`ERROR_GEN_FAILURE` (31); minwine's gave `ERROR_ACCESS_DENIED` (5), from
`STATUS_THREAD_IS_TERMINATING`. `NtGetContextThread` and
`NtSetContextThread` on an ended thread now return
`STATUS_UNSUCCESSFUL` (`crates/nt-layer/src/threads.rs`), the status
that maps to 31. The status is inferred from the error.

The probe's `err=2` on Windows' successful `GetThreadContext` and
`SetThreadContext` lines (0 under minwine) is not compared: the probe
does not reset the last error before those calls, so it shows what
earlier calls left.

## A fiber whose function returns (amends D795)

`m11_fibers` observed:

| Case | Windows | minwine before |
|---|---|---|
| a fiber's function returns (it returned 0x77) | thread exit code 0 | 0x77 |
| the running fiber deletes itself | exit code 1 | 1 |
| `ConvertThreadToFiber` on a fiber | NULL, error 1280 (`ERROR_ALREADY_FIBER`) | same |
| `ConvertFiberToThread` on a thread | FALSE, error 1281 (`ERROR_ALREADY_THREAD`) | same |

`RtlUserFiberStart` (`guest-dlls/ntdll/src/thread.rs`) now ends the
thread with exit code 0 whatever the routine left in RAX. D795's other
three values were inferred and are now observed.

## PEB.LoaderLock (D791)

`m11_peb_loader_lock` printed the same lines on Windows and minwine:
`LockCount` `0xfffffffe` while held, `0xffffffff` when free. D791's
`PEB.LoaderLock` is observed as it was inferred.

## The security probe (not decided here)

`m11_security_probe` showed differences in SDDL parsing (spaces,
lowercase aliases, object ACEs, the error codes and the size written on
failure), `CreateWellKnownSid` (missing in minwine, so the rest of the
probe did not run there) and the token's owner, primary group and default
DACL. The runner's token is an elevated administrator's. These are
D793's and D794's areas and get their own decision.

## Tests

- `m11_version_probe` under minwine matches Windows' lines for the three
  variants Windows ran.
- `m11_start_context` and `m11_fibers` print Windows' observed values.
- `m7_selfcheck` checked that `GetThreadContext` on another thread fails
  closed, using a thread created suspended. Since D792 such a thread's
  context is readable, so the check failed (conformance is not part of
  `cargo xtask ci`, which is why it went unseen). It now uses a running
  thread, whose context is still the non-goal.
