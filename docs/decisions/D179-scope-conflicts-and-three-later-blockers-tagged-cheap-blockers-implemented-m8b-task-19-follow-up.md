# D179. Scope conflicts and three later blockers tagged, cheap blockers implemented (M8b Task 19 follow-up)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D302, D327, D445, D742, D747, D908
- **Superseded by:** —

Recorded 2026-11-05. The user approved the proposals in the Task 19 review:
`needs=` tags for the scope conflicts, `AddDllDirectory` without any change to
the `LdrLoadDll` guest ABI, and the cheap items implemented. Every entry below
is a choice or a finding with its own evidence; nothing here is a Windows
observation that native runs have confirmed.

**Exclusions (`needs=`, under the policy in the corpus decisions).** Each case
is excluded only for the milestone that owns the first reached function, with
the plan's own wording (`docs/plan.md`):

| Case | First reached function | Owner |
|---|---|---|
| corpus-7za | advapi32 `OpenProcessToken` | M9: "the registry (`advapi32`, prefix-backed hives)" |
| corpus-busybox | advapi32 `CryptAcquireContextA` | M9 (advapi32 breadth); crypto hashing is M11 if the owner is revised |
| corpus-bat | combase (static import) | M9: "COM basics (`CoInitializeEx`, `CoCreateInstance`)" |
| corpus-fd | combase (static import) | M9 (COM basics) |
| corpus-curl | normaliz (static import) | M11: "`winhttp`/`ws2_32` networking" with IDN normalization |
| corpus-rg | bcryptprimitives (static import) | M11: "`bcrypt`/`crypt32` hashing" |
| corpus-gojq | bcryptprimitives (static import) | M11 |

These cases stay in the corpus manifest with the tag; none is deleted or
weakened. The tags are the only manifest change.

**Implemented (kernelbase, plus kernel32 forwarders).**
- `PathCchSkipRoot` (`api-ms-win-core-path-l1-1-0` routes to kernelbase). The
  root rule is `crt::pathroot` (host tests): drive roots, UNC roots and rooted
  paths. Device prefixes (`\\?\`, `\\.\`) have no modelled root and report
  none. The documentation names no error for a NULL argument and says nothing
  for a path without a root; both are unverified choices (`E_INVALIDARG` for
  NULL; no root returns `S_OK` with the start pointer).
- `GetActiveProcessorCount`. One processor group: group 0 and
  `ALL_PROCESSOR_GROUPS` (0xffff, `winnt.h`) return the host's active
  processors, read from `NtQuerySystemInformation`. Another group returns 0 with
  `ERROR_INVALID_PARAMETER`; the documentation names no error for it, so that
  choice is unverified.
- `DeviceIoControl`. Every control code fails with `ERROR_NOT_SUPPORTED`,
  `FSCTL_SET_SPARSE` (0x900C4) included. The sparse attribute cannot be set on a
  host file. The documentation for `FSCTL_SET_SPARSE` names no error for a
  filesystem without sparse support, so the code is unverified. Lz4 ignores the
  result. This moves `DeviceIoControl` from `later` to M8 in `api/scope.txt`;
  `NtDeviceIoControlFile` stays `later`.
- `AddDllDirectory` and `RemoveDllDirectory`. Eight slots hold heap copies of
  absolute directories; a cookie is the slot number plus one. `LoadLibraryExW`
  tries those directories for a bare name when the search includes
  `LOAD_LIBRARY_SEARCH_USER_DIRS` (or the default set does), then falls back to
  the loader's own search. Trying user directories first is unverified. The
  loader's guest ABI is unchanged: the directories are used by kernelbase, which
  passes full paths to `LdrLoadDll`. A full table is `ERROR_NOT_ENOUGH_MEMORY`
  (unverified). An invalid cookie is `ERROR_INVALID_PARAMETER` (unverified).

Status rows are `partial` with the choices in comments. No `tested` claim is
made: no guest case exercises these new functions yet.

**Decided 2026-11-05 (user approval): `rand_s` keeps `rdrand` for M8b.** The
host-random NT entry is deferred to M9, where `advapi32`'s `RtlGenRandom`
(`SystemFunction036`) needs the same host source. Until then `rdrand` stays, with
its unverified `ENOMEM` behaviour.

**Not done: `rand_s` source.** The follow-up proposed host `getrandom`. The
ucrtbase guest reaches the host only through ntdll system calls, and no
existing call returns host random bytes. Adding one would change the NT system
call table, which is a guest ABI change this follow-up was not approved to
make. `rand_s` therefore keeps `rdrand` (D178), with its unverified `ENOMEM`
behaviour on a CPU without it. A decision on a new entry is needed before this
changes.

**Three new blockers, tagged by user decision.** After the implementations
above, three cases reached functions the plan places in later milestones. The
user decided on 2026-11-05 that all three wait for M9:

- corpus-lz4: `kernel32!CreateIoCompletionPort`. The plan names "I/O completion
  ports" for M9, so the tag matches the plan.
- corpus-ninja: `kernel32!QueryInformationJobObject`. Job objects are process
  control, and the plan names `CreateProcess` for child processes in M9. The
  plan does not name job objects; the tag is the user's decision.
- corpus-python: `bcrypt!BCryptGenRandom`, reached after version, ws2_32, bcrypt
  and advapi32 load as fail-closed modules. The plan puts bcrypt hashing in
  M11, not M9. The tag is the user's decision and is recorded as such; whether
  to move it to M11 remains open for review.

**Corpus after this follow-up** (`target/m8b/task19/followup/corpus-final.log`):
9 pass (b3sum, glslang, hexyl, jq, lua54, nasm, sqlite3, xz, zstd), and 10 are
excluded with `needs=M9` or `needs=M11` as listed above. None fails.

**Sources read for these entries** (Microsoft Learn, retrieved 2026-11-05):
- https://learn.microsoft.com/en-us/windows/win32/api/pathcch/nf-pathcch-pathcchskiproot
- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_set_sparse
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-adddlldirectory
- https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getactiveprocessorcount
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/rand-s
