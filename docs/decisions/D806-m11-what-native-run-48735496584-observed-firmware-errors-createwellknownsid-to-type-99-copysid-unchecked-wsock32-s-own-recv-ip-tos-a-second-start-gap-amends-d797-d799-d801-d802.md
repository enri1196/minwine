# D806. M11: what native run 48735496584 observed: firmware errors, CreateWellKnownSid to type 99, CopySid unchecked, wsock32's own recv, IP_TOS, a second start gap (amends D797, D799, D801, D802)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D809, D1074, D1442, D1441, D1645
- **Superseded by:** —

**Decision.** minwine follows what native run 48735496584 showed
(windows-2025, commit 2b7e86ed). The run is filed unedited as
`docs/m11-evidence/steam-layer/run-48735496584/`. All six probes exited 0
with no FAIL line. Its values are compared as relations, and no value
that belongs to the runner's VM is copied.

## Version (D799): no change; the next probe variants

- **Observed, as in run 48656215886.** With no manifest, OS 10.0 gives
  10.0 at subsystem 6.0 and 6.2. Subsystem 6.3 and 10.0 do not start
  (`0xC000007B`), for console and GUI programs and for the `.pdata` build
  alike.
- **God of War (2018)** has subsystem 10.0 and runs on Windows. Its
  headers against the probe's (llvm-readobj):

  | Field | God of War | probe |
  |---|---|---|
  | DllCharacteristics | DYNAMIC_BASE, HIGH_ENTROPY_VA, NX_COMPAT, TERMINAL_SERVER_AWARE (0x8160) | the same (0x8160) |
  | GUARD_CF | no | no |
  | Load config directory | present, size 0x100 | **none** |
  | File characteristics | 0x822 (with NET_RUN_FROM_SWAP) | 0x22 |
  | SizeOfStackReserve / Commit | 0x400000 / 0x1000 | 0x100000 / 0x1000 |
  | MajorImageVersion | 0 | 0 |
  | CheckSum | 0 | 0 |
  | Linker | 14.16 | 14.0 |
  | Win32VersionValue | 0 | 0 |

- **The difference that stands out** is the load configuration directory.
  That Windows refuses an image of subsystem 6.3 or later without one is
  **inferred**, not observed.
- **Proposed next variants** (`m11_version_probe`, OS 10.0 and subsystem
  10.0, each changing one field):
  1. a load config directory of size 0x100, as God of War's;
  2. a minimal one (size 0x70);
  3. `IMAGE_FILE_NET_RUN_FROM_SWAP`;
  4. linker version 14.16;
  5. SizeOfStackReserve 4 MiB;
  6. a computed checksum.
- minwine's loader still refuses nothing; that waits for the run that
  explains the refusal.

## Start gap (amends D799)

- `m11_start_context` showed `stack-base-minus-rsp` **0x88** in this run,
  where run 48656215886 showed 0x798, on the same runner image and probe.
- The gap is therefore not a constant. What it depends on (the
  processor's extended state, the build) is not observed.
- minwine keeps 0x798, the larger observed gap: the space is only left
  free.

## Firmware (amends D797)

Observed, and now minwine's (`nt-layer` `firmware.rs`, kernelbase
`firmware.rs`):

- **`'FIRM'`**, enumerated or got, is 0 with `ERROR_INVALID_FUNCTION`
  (1). Learn says the provider is "not supported for UEFI systems". It was
  an empty list and `ERROR_NOT_FOUND`.
- **An unknown provider** is the same, 0 with `ERROR_INVALID_FUNCTION`. It
  was `ERROR_INVALID_PARAMETER`.
  - The status behind it, `STATUS_INVALID_DEVICE_REQUEST`, is
    **inferred**.
- **A missing `'ACPI'` table** is 0 with `ERROR_NOT_FOUND`, as before.
- **A short, NULL or zero-size buffer** gives the size with
  `ERROR_INSUFFICIENT_BUFFER`, as before.
- **Any `'RSMB'` id** gives the one table, as before.
- **A success** sets the last error to 0. D797 left it as it was.
- **Unchanged by decision:**
  - The runner's ACPI list (FACP, APIC, BGRT, WAET) includes WAET, a
    virtual-machine table. minwine keeps D797's empty ACPI list (the
    user's answer: no ACPI tables until a program needs them).
  - The runner's SMBIOS is 3.1 with 15 structures, types 2, 4, 11, 16,
    17, 19 and 20 among them. That is a VM's table and is not copied.
    minwine keeps its 3.3 table of five structures (types 0, 1, 3, 32 and
    127, the user's answer: no types 2, 4 or 17).

## Security (amends D802)

Observed, and now minwine's (`rtl::sid::well_known`, kernelbase
`security.rs`):

- **`CreateWellKnownSid` types 0 to 99** give the SIDs Windows gave:
  - 74, 76, 78, 79 and 81 to 99 are new;
  - so are the AppContainer authority S-1-15 (84 to 94) and
    `S-1-5-84-0-0-0-0-0` (98).
  - 21, 72, 73, 75, 77, 80 and 83 are `ERROR_INVALID_PARAMETER`, the size
    untouched.
- **A domain type (38 to 50) with a NULL `DomainSid`** is
  `ERROR_INVALID_PARAMETER`, though Learn says NULL means the local
  computer. D802 took the computer's domain. With a domain given, the RID
  goes after its sub-authorities, as before.
- **A NULL `pSid` with enough room** is `ERROR_INVALID_PARAMETER`, the size
  written. It was `ERROR_INSUFFICIENT_BUFFER`.
- **`CopySid` does not check the source.** A SID of revision 9 is copied,
  TRUE, last error 0. It was `ERROR_INVALID_SID`. Too small is still
  `ERROR_INSUFFICIENT_BUFFER`.
- **The token's owner and default DACL** differ: the runner is an
  administrator, with BUILTIN\Administrators and a logon-session ACE.
  minwine keeps the standard user's (the user's answer, D794 and D802).

## wsock32 (amends D801)

- **Ordinals.** The 1.1 ordinals minwine exports are Windows' (ordinal
  base 1; inet_addr 10, inet_ntoa 11, ioctlsocket 12).
- **Own code.** `recv` (16) and `recvfrom` (17) are wsock32's own code on
  Windows, not forwards, so minwine's are too.
  - They call ws2_32's. What Windows' do beyond that is not observed.
- **Absent exports.** The other exports Windows has forward to ws2_32
  functions minwine lacks (getprotoby\*, getservby\*, the WSAAsync\*
  family, the blocking hooks, WEP, WSApSetPostRoutine) or to MSWSOCK
  (24, 1100 to 1142). They stay absent until minwine has their targets.
- **The 1.1 options.**
  - `IP_TTL` (7) is set as ws2_32's 4, as before.
  - `IP_TOS` (8) reads ws2_32's `IP_TOS` (3) back. minwine's ws2_32
    lacked `IP_TOS` (`WSAENOPROTOOPT`); it now maps it to the host's
    (`crates/winsock` `proto.rs`, `nt_types::socket::opt::IP_TOS`).

## Under minwine now

Lines of the native run's `observe` output that minwine prints the same:

| Probe | Match | Differences left |
|---|---|---|
| m11_security_probe | 277 of 281 | the token's owner and default DACL (standard user, the user's answer) |
| m11_wsock32_probe | 35 of 79 | 44 exports minwine does not have; every exported ordinal and both option lines match |
| m11_firmware_probe | 25 of 53 | by decision: the ACPI list and its FACP get, the table's size, the SMBIOS contents. The `'FIRM'`, bad-provider, short-buffer and missing-table errors match |
| m11_version_probe | 45 of 49 | the four refused variants, which minwine runs |
| m11_version_probe_pdata | 18 of 20 | the two refused variants |
| m11_start_context | 3 of 4 | the start gap (0x88 here, 0x798 in minwine) |

## Tests

- `nt_layer::tests::firmware_table_lists_and_refusals`.
- `conformance:m11_firmware`:
  - `enum-firm`, `enum-bad-provider`, `firm-get`, `bad-provider`;
  - `success-error`.
- `rtl::sid` tests: types 80, 84, 98 and 100.
- `conformance:m11_security_gaps`:
  - `wks-no-domain`, `wks-null-sid`, `copysid-unchecked`;
  - `wks-domain-account`, now with the domain given.
- `conformance:m11_wsock32_probe`.
