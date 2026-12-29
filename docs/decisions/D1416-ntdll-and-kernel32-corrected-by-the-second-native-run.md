# D1416. ntdll and kernel32 corrected by the second native run

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1426, D1427, D1428, D1429
- **Superseded by:** —

What native run 52106714478 (Windows Server 2025, build 26100,
`docs/m11-evidence/base-api-waves/r2`) shows of ntdll's packages P01, P03 and P04
and of kernel32's P07 replaces the rules that D1275, D1276, D1277, D1304, D1305,
D1400 and D1413 inferred, took from Learn or phnt, or knew only from Wine. It
also amends D740 (item 3), D745, D771, D882 and D1119. Where the run and Learn
disagree, the run holds. Decided by the agent that compared the run, and flagged
for review in the pull request.

The sources are the programs `m11_b_p01_ntdll_*`, `m11_b_p03_*`, `m11_b_p04_*` and
`m11_b_p07_*` and the probe `m11_waves_open_probe`, each in both widths. *Inferred*
marks what the run does not show. No other run is planned.

## The loader (amends D745, D1119, D1277)

- **An export that is not there** is `STATUS_ENTRYPOINT_NOT_FOUND`, no longer
  `STATUS_PROCEDURE_NOT_FOUND`; `GetProcAddress` still says `ERROR_PROC_NOT_FOUND`.
  An unknown flag of `LdrGetProcedureAddressEx` changes nothing.
- **A `;` in a DLL directory's name** ends the name when a data file is searched for.
- `LdrGetFailureData` is all zero after a `LoadLibrary` that found nothing.

## Paths, environment and isolation (amends D1277)

- `RtlReplaceSystemDirectoryInPath` returns a status, not phnt's length.
- `RtlNtPathNameToDosPathName` refuses a `FilePart` that points outside the path.
  Windows refused each call of the program; that this is the reason is inferred.
- `RtlAppendPathElement` uses the separator the path has, else the element's, else
  `\`. `RtlDosSearchPath_U` gives a full name no extension.
- `RtlCreateEnvironmentEx` refuses no flag. `RtlSetEnvironmentStrings` takes a
  block without its last NUL.
- `RtlDosApplyFileIsolationRedirection_Ustr` gives the characters before the file
  part, asks for `MAX_PATH` characters however short the name is, and is
  `STATUS_BUFFER_TOO_SMALL` without a place for the answer. A name in the system
  directory is redirected only with flag 1 (from ReactOS's tests of Windows, as in
  D1277).

## The rest of ntdll (amends D771, D1275, D1276, D1277, D1400)

- **Debugging aids.** `RtlAssert` and `RtlApplicationVerifierStop` raise nothing
  without a debugger. `RtlReportSilentProcessExit` succeeds.
- **Encoded pointers of a process** and its cookie: a handle with only the limited
  query right is refused. That `PROCESS_VM_WRITE` is what it lacks is phnt's word.
- **Locks and containers.** Readers that wait for a resource go before a waiting
  writer. A handle table gives out the whole of its last page.
- **Heaps.** `RtlProtectHeap` leaves large blocks alone. A successful `HeapCompact`
  keeps the last error.
- **Text.** `RtlEthernetStringToAddress` takes `-` and `:`, also mixed; a single
  digit is no pair, and a separator after the sixth pair is wrong. A counted OEM
  string has `?` for a character without a byte. `_atoi64` and `_wtoi64` set
  `errno` out of range (one of the two is seen).
- **System.** `RtlRaiseCustomSystemEventTrigger` without an id is
  `STATUS_INVALID_PARAMETER`. `RtlGetSessionProperties` gives 0 for every session.
  `RtlCheckPortableOperatingSystem` without the value is `STATUS_NOT_FOUND`.
- **Named objects of a token.** `RtlGetTokenNamedObjectPath` takes a SID that is no
  package's; that it then gives the ordinary directory is inferred.
- **Event tracing.** A provider group that is no GUID is `ERROR_GEN_FAILURE`.

## Volumes and DOS devices (amends D882, D1304)

- `GetDriveType` of a folder with a separator at its end is its volume's; one
  without has no root.
- `GetVolumeInformation` needs the separator (`ERROR_INVALID_NAME`), and a folder
  that is no volume's root is `ERROR_DIR_NOT_ROOT`. A name that does not fit is
  `ERROR_BAD_LENGTH`, or `ERROR_MORE_DATA` when not even the fixed part fits.
- `GetVolumePathName` without room is `ERROR_INVALID_PARAMETER`, without a path
  `ERROR_INVALID_NAME`, with too little room `ERROR_FILENAME_EXCED_RANGE`.
- A letter defined for a folder has no volume name, and one defined for a volume
  is not among the volume's paths.
- `DefineDosDevice`: a target that is none of the name's is `ERROR_FILE_NOT_FOUND`;
  a name may end with a colon, and one with a backslash is an error.

## LZ files, backup and mailslots (amends D1304, D1413)

- `LZSeek` goes past the end, and `LZRead` reads nothing there. `GetExpandedName`
  sets the last error; the wide form always returns 0.
- `BackupRead` gives the security, the data, then the extended attributes, and a
  sparse file in blocks. The place of a reparse point is inferred.
- `BackupSeek` goes nowhere in a sparse block that is written, or in one whose
  offset is not read yet: D1413 passed over the rest.
- A mailslot's name of 300 characters is `ERROR_PATH_NOT_FOUND`; that the limit is
  `MAX_PATH` is inferred.

## Names, programs, error reports and ports (amends D740, D1305)

- **Computer names** may have characters outside Learn's standard set. A name that
  cannot be converted is `ERROR_INVALID_COMPUTERNAME`.
- **`GetBinaryType`** goes by the headers and the target system in them; a file
  without a header is a program by the extensions `.com` and `.exe`.
- **Restart.** The command line has 1,023 characters at most. Flags up to 0x80 are
  kept. `GetApplicationRestartSettings` without a buffer succeeds with the size.
- **Recovery.** The interval comes back in milliseconds, as it was given. Without a
  callback the answer is `ERROR_NOT_FOUND`'s, not `S_FALSE`.
- **`WerRegisterFile`** looks at neither the file nor its name, only at the length.
- **`BuildCommDCB`** has the strings, defaults and refusals of the probe's section
  `dcb`; a wrong definition is `ERROR_INVALID_PARAMETER` and changes nothing.
- **`CommConfigDialog`** and the default configurations fail with
  `ERROR_INVALID_PARAMETER`, Windows' answer for a port that is not there, and no
  longer with `ERROR_NOT_SUPPORTED`. Only the dialog's is seen.

## Inferred before, now confirmed

- D1276: a resource's failed wait raises its status.
- D1277: `RtlDosSearchPath_U` and `_Ustr`; what a root is for the two length
  functions (eleven paths); `RtlComputePrivatizedDllName_U`'s extension and first
  dot; `RtlOwnerAcesPresent`; `RtlQueryUnbiasedInterruptTime(NULL)`; the refusal of
  critical processes without the global flag.
- D1304: the other LZ rules, and most answers for mailslots.
- D1305: the limits and duplicates of the `WerRegister` functions.
- D740: `S_OK` for unregistering nothing.
- D1400: the places of the state and the count in `A_SHA_CTX`.

## Not settled

**Windows does otherwise, and minwine keeps its answer:**

- Nine functions are refused with `STATUS_NOT_SUPPORTED`, which Windows does not
  answer; what they do is not documented: `RtlSetImageMitigationPolicy`,
  `RtlQueryImageMitigationPolicy`, `RtlLockCurrentThread`, `RtlUnlockCurrentThread`,
  `RtlDebugPrintTimes`, `RtlGetLocaleFileMappingAddress`,
  `LdrSetImplicitPathOptions`, `RtlComputeImportTableHash` and
  `LdrProcessInitializationComplete`.
- Windows keeps user values and flags of heap blocks (`limit heap-user-value`).
- Unload traces: the third answer leads to another array there, and the first
  function's array had no entry for the DLL.
- `RtlLockModuleSection` of an address in no module, and `RtlNtdllName`'s text in a
  32-bit process, differ. Windows' 32-bit ntdll has no
  `LdrGetKnownDllSectionHandle`; minwine's keeps it.
- Defining `C:` once more works there for an administrator. Defining no name
  succeeds there too, and what it defines is not known.
- Windows loses sparse blocks that are written in pieces, goes on from another place
  after `BackupSeek` in a sparse block that is read, and converts α to `a` in ANSI
  names (best fit). Named streams and object identifiers are not kept here.
- Leftovers of failed or finished calls are not copied: the one character
  `GetExpandedNameW` leaves, last errors 4390, 234 and 5 after a success, and what
  `RtlDosApplyFileIsolationRedirection_Ustr` writes when no key is found.
- `ReadFile` without an `OVERLAPPED` on a handle that skips its event never returned
  on Windows. It returns here.

**Not reached, since the program ended or crashed on Windows before it:**

- `m11_b_p04_loader_checks` after its modules: relocations, checksums, the data
  table, API sets and delay loads.
- `m11_b_p07_filenames` after `FindFirstFileNameW` with a NULL length: short names,
  `CheckNameLegalDOS8Dot3`, bandwidth and `ReplaceFile`.
- `m11_b_p07_volumes` after `FindVolumeClose(INVALID_HANDLE_VALUE)`: refusals, labels
  and mounted folders.
- `m11_b_p07_report` after `WerRegisterAppLocalDump(NULL)`, and the lengths of custom
  metadata.
- `RtlGetFullPathName_UstrEx` after its first call, and
  `RtlCreateProcessParametersWithTemplate` with a template of offsets.
- The 64-bit `m11_b_p04_system_checks` after the event trigger; the 32-bit one shows it.
- Computer names after a restart, and the alternate names.
- Hash tables after they are made, memory zones, lookaside lists, and
  `RtlQueryAtomInAtomTable` without a name's pointers.

**Seen, but by too few examples:** the order of two mappings of one DOS device, the
fragments behind a short LZNT1 chunk, restart flags above 0xFF (refused here), and
the thread's proxied identity.

## The machine's own answers

The run's user is an administrator on a server. Setting the time zone or a critical
process works there, the elevation flags are 0xF, and the device family is a
server's. minwine models a person's desktop with an ordinary token, so the tests
accept these and minwine does not copy them.

## Ruled out

- Copying a crash, a hang or a lost block because Windows has it.
- Asserting a call that crashes on Windows.
