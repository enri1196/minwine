# D181. Approved Task 21 scope reconciliation and retained missing APIs (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D767, D768, D902, D1119, D1329
- **Superseded by:** —

Recorded 2026-11-05 before phase-2 implementation. The user approved P1
through P11 individually in the phase-2 assignment. Membership is exactly
`target/m8b/task21/disposition.tsv` (`move_group`); no additional deferral
is authorized. Counts are DLL/name exposure rows, including API sets.

| Group | Exposure rows | Exact host/name rules | Destination |
|---|---:|---:|---|
| P1 | 128 | 64 | M9 |
| P2 | 64 | 32 | M9 |
| P3 | 2974 | 1489 | later |
| P4 | 54 | 54 | later |
| P5 | 202 | 202 | later |
| P6 | 119 | 94 | M9 |
| P7 | 238 | 162 | later |
| P8 | 20 | 15 | M11 |
| P9 | 8 | 5 | M11 |
| P10 | 1 | 1 | later |
| P11 | 1 | 1 | wontfix |

Apply the phase-1 exact-name exceptions before existing broad rules, preserving
FIRST-match semantics. The unchanged generator simulation expects 3,809
intended exposure changes and zero unrelated changes. Verify the actual delta
against that frozen baseline, separately identifying these existing corrections:

- D122 restores msvcrt `acos`, `asin`, `cosh`, `log10`, `sinh`, `tan`,
  `tanh` to M8 (incoming-d122.tsv). Their partial status is unchanged.
- D117 moves `ReadFileEx` and `WriteFileEx` from M4 to M9 on kernelbase
  and kernel32, with inherited contract targets. They remain fail-closed stubs;
  no APC delivery or synchronous substitute is implemented.

P6 explicitly narrows the advanced resource/UI language parts of D60/D100;
core resource reads, enumeration, messages and version obligations remain M8.
P3/P4 retain the CRT subset, all D122 targets, existing exports and required
corpus imports. P9 retains visibility of Python's GetNumaHighestNodeNumber
import despite its M11 destination. `later` remains explicitly unscheduled
(plan §5.1). The seventh disposition class is pending the user's choice between
`missing-retained` and the provisional `stub-retained` report bucket. Preserve
phase-1 classification_note verbatim; introduce no new api/status.txt keyword.

Re-derive retained missing APIs from the frozen TSV, then implement resources,
version, CRT, and remaining families in that order, with passing real tests at
each checkpoint. Math names (including `_except1`, `_fpieee_flt` and `_o_`
math exposures) are deferred to math review: no math source or test changes.
Missing/partial APIs are never promoted by bookkeeping alone. Tasks 18/19 and
Task 21 remain PROGRESS; no native Windows execution is available or claimed.
IMPLEMENTED remains 7. No new dependency, host library call, or syscall ABI.

Resource implementation follows existing ntdll image/guest-pointer access and
kernelbase wrappers. Initially support loaded PE32+ modules; data-file loading,
MUI satellites and full Windows language fallback remain explicitly partial
until implemented and tested. Public input, output and callback contracts come
from Microsoft Learn pages read 2026-11-05:

- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-findresourceexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-lockresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-sizeofresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-freeresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcenamesexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcelanguagesexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcetypesexw
- https://learn.microsoft.com/en-us/windows/win32/debug/pe-format

The resource directory has three levels (type, name, language); counted UTF-16
names require temporary terminated callback strings. Resource HGLOBALs are
image-backed, not heap blocks; FreeResource is the documented obsolete FALSE
no-op. Precise undocumented Ldr ABI/error/fallback behavior and invalid resource
handle codes remain unverified Windows choices, recorded as partial rather
than inferred from Wine. Normal common behavior uses xtask oracle goldens.

D181 version checkpoint design (before implementation): share the standalone,
safe allocation-free `crates/pe/src/resource_file.rs` module with kernelbase by
`#[path]`, since the complete host `pe` crate requires std/goblin and cannot be
linked into a no_std DLL. This adds no dependency and keeps PE file parsing in
crates/pe. The module has explicit PeError variants; guest file I/O and pointer
copies stay in kernelbase. Read an ordinary file, never execute it to retrieve
version information. Initially support PE32+ RT_VERSION/ID 1 and a neutral/US
English/first language choice. Copy the VS_VERSION_INFO block with bounded
truncation; sizing and optional handle-zeroing follow Learn. ANSI paths use
existing ACP conversion. MUI merge/search order/ANSI query conversion are still
partial. Invalid flag/buffer error details without native evidence are explicit
unverified choices. VerFindFile initially supports private application files;
shared-system placement, search-path breadth and in-use detection stay missing.
Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfoexw
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfosizeexw
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfow
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-verfindfilew

Resource checkpoint evidence: k32_resources_subset and ntdll_resources_subset
passed; the former independently asserts public fixture contracts, the latter
asserts the explicit undocumented subset/error choices. k32_resources remains
a separate oracle case awaiting capture: wineboot failed because wineserver
bind is denied (Operation not permitted). This is an environmental failure,
not an observed Wine/Windows behavior difference. No golden was invented.

D181 CRT checkpoint design (before implementation): UCRT alone owns the missing
aligned heap/environment/calendar exports in the frozen retained set; it contains
no missing direct msvcrt export. Preserve independent CRT errno, callbacks and
environment. Checked allocation/layout arithmetic goes in safe no_std crt;
UCRT stores its own aligned allocation header and marshals guest memory. Realloc
preserves the original on failure and recalloc zeroes only newly added bytes.
Invalid parameters use UCRT's existing handler. Requested-size accounting,
zero-size offset behavior and mismatched allocation metadata remain partial
until Windows evidence; no cross-CRT forwarding or new-mode completion claim.

_putenv updates the UCRT environment tables, synchronizing an already-created
wide table through existing ACP conversion, without changing msvcrt state.
Initial-environment snapshot and OS synchronization breadth remain partial.
_getmaxstdio/_setmaxstdio enforce the real stream-table limit; this checkpoint
supports 20..512, not Windows' documented extension to 8192. Requests above
512 fail visibly rather than advertising unavailable slots. Calendar asctime
formatting is pure crt logic, with per-thread narrow/wide buffers in UCRT.
The initial coverage uses self-checking cases under the explicitly recorded
subset policy; oracle capture is still unavailable due to Wine's denied socket.
Sources read 2026-11-05 (failed bare URLs were retried with view=msvc-170):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-malloc
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-free
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-msize
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-malloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-realloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-recalloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-realloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-recalloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/putenv-wputenv?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setmaxstdio
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/asctime-s-wasctime-s

D181 remaining-message checkpoint: implement bounded RtlFindMessage over the
loaded-image resource reader, returning the original MESSAGE_RESOURCE_ENTRY.
Microsoft documents the table and entry layout, but a primary standalone
RtlFindMessage ABI/error specification was not found. Its type/name-1 lookup,
NT signature and missing-ID status are explicitly unverified Windows choices;
keep partial, with a self-checking synthetic-image case. No Wine code is used.
RtlLoadString and RtlFormatMessage/Ex remain missing rather than guessing their
undocumented argument/parse-context semantics. Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-message_resource_data
- https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-message_resource_entry
- https://learn.microsoft.com/en-us/windows/win32/debug/pe-format
