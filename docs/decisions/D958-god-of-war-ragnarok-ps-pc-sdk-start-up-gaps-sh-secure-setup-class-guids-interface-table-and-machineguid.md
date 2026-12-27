# D958. God of War Ragnarök's PS PC SDK start-up gaps: _SH_SECURE, setup class GUIDs, the interface table and MachineGuid

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D1440
- **Superseded by:** —

After D957, `scePsPcInitialize` stopped at four more places where minwine
answered differently from Windows. minwine fills each one the Windows way:

1. ucrtbase's `_sopen_s` (through `crt::fileinfo::create_args`) accepts
   `_SH_SECURE` (0x80). A file opened only for reading shares
   `FILE_SHARE_READ`. A file opened for writing shares nothing.
2. setupapi's `SetupDiClassGuidsFromNameA/W` know the 24 system-defined
   device setup classes Learn lists, by their `Class` name, case ignored.
3. iphlpapi's `GetIfTable2Ex`, `GetIfTable2`, `GetIfEntry2` and
   `FreeMibTable` answer for a machine that lists no interface, under
   D808's `limit iphlpapi-adapters`.
4. Every registry store has its own random `MachineGuid` under
   `HKLM\SOFTWARE\Microsoft\Cryptography` (seed level 17).

No dependency is added.

## 1. _SH_SECURE

- **Observed.** `PsPcSdk.dll+0x327AE` called `_sopen_s` with oflag 0x8000
  (`_O_BINARY`, read-only), shflag 0x80 and pmode 0x100. A temporary log
  in the worktree's ucrtbase showed `SOP 00008000 00000080 00000100`.
  minwine took 0x80 for an unknown sharing mode and raised the invalid
  parameter handler. The game's handler turned that into
  `0xe000bad3` and exit status `0xFFFF7001`.
- **Decision.** Learn's `_sopen_s` page lists `_SH_SECURE` as "shared read
  access, exclusive write access". minwine maps it to `FILE_SHARE_READ` for
  a read-only open and to no sharing otherwise. The split by access mode
  is **inferred** from that sentence; no native run of ours shows it.
- `m11_pspc_gaps` checks that a second reader is allowed and a writer is
  refused (`EACCES`), and that nothing shares a read-write `_SH_SECURE`
  open.

## 2. SetupDiClassGuidsFromNameA/W

- **Observed.** `PsPcSdk.dll` delay-imports `SetupDiClassGuidsFromNameA`.
  minwine had no such export, so the delay-load helper raised
  `0xC06D007F`. A diagnostic stub logged the call as
  `("processor", NULL, 0, &required)`.
- **Decision.** A table of the 24 classes in Learn's "System-Defined Device
  Setup Classes Available to Vendors". Each has its `Class` name (the
  registry spelling: `Processor`, `MEDIA`, `HIDClass`, ...) and its
  `devguid.h` GUID. Windows reads these names from
  `HKLM\SYSTEM\CurrentControlSet\Control\Class\{guid}`, and minwine's
  registry has no such keys. `*RequiredSize` receives the count of
  matches (0 or 1).
- **Inferred.**
  - A list too short for the matches is FALSE with
    `ERROR_INSUFFICIENT_BUFFER` (Learn describes the count, not the code).
  - A name no class has is TRUE with a count of 0.
  - A NULL name, or a NULL list with a size, is `ERROR_INVALID_PARAMETER`.
  - `m11_pspc_gaps` prints the first two as `observe` lines.
- The SDK then lists the processor class's devices. D764's rule applies,
  so the set is empty.

## 3. The interface table

- **Observed.** `PsPcSdk.dll` resolves `GetIfTable2Ex` and `FreeMibTable`
  from `IPHLPAPI.DLL` through its delay-load thunk. The trace shows
  `LdrGetProcedureAddress "GetIfTable2Ex" -> 0xc000007a`, followed by
  exception `0xC06D007F` and exit `0xFFFF7001`.
- **Decision.**
  - `GetIfTable2Ex` returns `NO_ERROR` and a `MIB_IF_TABLE2` with
    `NumEntries` 0. The table is an 8-byte zeroed block of the process
    heap, which `FreeMibTable` frees.
  - `GetIfTable2` is `GetIfTable2Ex(MibIfTableNormal)`.
  - `GetIfEntry2` returns `ERROR_FILE_NOT_FOUND`, Learn's code for an
    interface not on the machine. A NULL row, or one with both
    `InterfaceLuid` and `InterfaceIndex` zero, is
    `ERROR_INVALID_PARAMETER`.
  - A NULL table or a level above `MibIfTableNormalWithoutStatistics` is
    `ERROR_INVALID_PARAMETER` (Learn).
  - This follows D808 and D880: minwine hands the host's network
    interfaces to no program.
- **Difference from Windows.** A Windows machine always lists at least its
  loopback interface. Reporting interfaces is a later decision, together
  with D808's adapters.

## 4. MachineGuid

- **Observed.** After items 1 to 3, `scePsPcInitialize` failed with
  `SCE_PSPC_ERROR_INTERNAL 0x8a800106` (screenshot of run pspc9).
  - The NT trace shows two
    `NtOpenKeyEx(HKLM, "SOFTWARE\Microsoft\Cryptography") ->
    0xc0000034`. No other call on the SDK's thread failed before its
    error dialog.
  - The working Proton prefix holds a `MachineGuid` there (read only, not
    copied).
  - With the value seeded, the same launch got past that point to the next
    stop. Nothing else changed.
- **Decision.**
  - Seed level 17 adds the key and a `MachineGuid` `REG_SZ`: a random
    version 4 GUID from `/dev/urandom`, in lower case without braces, one
    per store.
  - It is set only where the value is missing. A store keeps its own, and
    a value a program wrote stays.
  - This is the first seed that is not a constant. `seed::apply` writes it
    after the table entries.
- **Inferred.** The value's form (36 characters, lower case, no braces)
  comes from published registry listings, as does the fact that Windows
  generates it once per installation. No native run of ours dumps the key.
- The prefix's system UUID (D797) is not reused. On Windows the two are
  unrelated values.

## Rules out

- A fake success for `CryptProtectData`. It is the next stop (run pspc10).
  How DPAPI's user key is stored is a design question, left to the
  coordinator.
- Patching Sony's files.
- Copying Proton's registry or its `MachineGuid`.
