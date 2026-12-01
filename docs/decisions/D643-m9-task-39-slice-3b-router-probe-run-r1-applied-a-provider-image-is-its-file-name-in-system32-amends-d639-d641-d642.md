# D643. M9 Task 39 slice 3b: router probe run r1 applied: a provider image is its file name in System32 (amends D639, D641, D642)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D644, D645
- **Superseded by:** —

**Decision.** bcrypt.dll loads a registered provider's image as the file
name of its `UM\Image` from the system directory, whatever directory the
registration gives. minwine's loader follows that rule. The router probe
registers a copy of the test provider placed in System32. Run r1 never
reached the provider because it registered the DLL by its full path next
to the program.

**Context.**
- Router probe run r1:
  - Location: `docs/m9-evidence/task39-bcrypt-router-r1-windows/m9_bcrypt_router_probe/`.
  - Provenance: GitHub run 46746990065, windows-2025, 10.0.26100, built
    from 85187a0.
  - Result: 99 lines, exit 0, `done`, empty stderr, restored.
  - Every registration succeeded, and `setup-dll exists=yes`. But every
    open through the provider answered `STATUS_DLL_NOT_FOUND`
    [`hash-open-exact st=0xc0000135 … loaded=no`, `unnamed-open`, and each
    family's `-open`]. The DLL was never loaded.
- Config probe r2 [`r2-open-*`]:
  - `version.dll` registered by bare name answers 0xC0000139: loaded, no
    table.
  - `version.dll` registered as `<System32>\version.dll` answers
    0xC0000139.
  - `<System32>\version.dll.absent` answers 0xC0000135.
- `CRYPT_IMAGE_REG`'s Learn page (`target/m9/task-39/docs/sdk-api/ns-bcrypt-crypt_image_reg.md`,
  SHA-256 `ff86f441…`) says `pszImage` "contains only the file name of
  the provider module".
- A full path in the program's directory is not loaded, although that
  directory heads the standard DLL search order. So 26100 neither takes
  the path as given nor searches the program's directory. Two rules fit
  r1, r2 and the documentation:
  - (a) Only the file name is kept, and it is loaded from System32.
  - (b) A full path is honoured only inside System32.
- A missing signature would not answer `STATUS_DLL_NOT_FOUND`. r1 says
  nothing about signing; r2 of the router probe will (item 3).

**1. The rule** (amends D639 items 3 and 5, D641 item 2). The image is the
last path component of `UM\Image` (after the last `\` or `/`), loaded as
`<NtSystemRoot>\System32\<name>` by full path through `LdrLoadDll`. The
program's directory and the search path are never used.
`cng::config::open::file_name` gives the name, and bcrypt.dll's `NtLoader`
builds the path from `KUSER_SHARED_DATA.NtSystemRoot`.

This is rule (a), the documented one. Rule (b) differs only for a full
path whose directory is not System32 but whose file name is in System32.
Under (a) it loads; under (b) it answers 0xC0000135. To check (probe,
image: `nodir-full`).

D639 item 3's "so 26100 takes a full path" is corrected: the full path
loaded there was System32's own. D636 item 2's "whether 26100 takes a full
path" is answered the same way.

**2. The probe** (amends D642 items 2 and 4).
- **Setup.** The setup family copies `m9_bcrypt_testprov.dll` from the
  program's directory to `<System32>\minwine_m9_bcrypt_testprov.dll` with
  `CopyFileW`, overwriting a leftover. It prints the copy's status and
  existence. Every registration names that bare file name. The runner is
  elevated and is discarded after the job.
- **New `image` family**, after setup. It registers `Minwine Router
  Provider Image` (the provider answers an unknown name with its full
  tables) four ways in turn:
  - by the copy's bare name;
  - by its full System32 path;
  - by a path whose directory does not exist but whose file name is the
    copy's (`<drive>:\MinwineNoSuchDirectory\…`);
  - by r1's full path next to the program.

  Each registration is opened by name, closed and unregistered, and
  `loaded=` is printed.
- **Cleanup.** The cleanup family unregisters that name too, deletes the
  copy with `DeleteFileW`, and prints the deletion's status. The digest
  line gains `copy-removed=yes|no`.
- **Under minwine.** `--system32` makes the guest's System32 the given
  directory. A run with `--system32 target/guest/system32` therefore
  copies into `target/guest/system32` and deletes the copy at cleanup. A
  run with `--skip-cleanup` leaves the copy there, and it must be deleted
  by hand.

**3. To check (probe, image and every family) in r2.**
- Whether 26100 loads an unsigned image from System32. If it refuses one,
  for example with `STATUS_INVALID_IMAGE_HASH`, that is a finding for the
  user, and the router's evidence cannot come from a test provider.
- Which of rule (a) or (b) holds.
- Every point D641 marks "to check".

**Also seen in r1, for the slice that applies r2.** `BCryptEnumAlgorithms`
lists the toy hash once it is registered [`setup-enum algorithms=0x0:19
toy=yes`]; minwine still lists Task 35's 18 (D641 item 3). r1 also lists
`BCryptEnumProviders`' six names in registration order.

**What this rules out.**
- Loading a provider image from the program's directory or the search
  path.
- Honouring a full path outside System32 before r2 shows it.
- Leaving the probe's copy in System32.
