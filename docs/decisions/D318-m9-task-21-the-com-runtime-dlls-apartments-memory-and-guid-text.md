# D318. M9 Task 21: the COM runtime: DLLs, apartments, memory and GUID text

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D1481
- **Superseded by:** —

**Decision.** COM is three new guest DLLs laid out as Windows 10's:
`combase.dll` implements the runtime, `ole32.dll` forwards to it and keeps
its own functions, `oleaut32.dll` holds the automation types (D321). Each
thread's apartment state is combase's, in a per-thread record found
through a TLS slot; there is no new NT call and no host state. Every value
below was measured in the native probe runs r1 to r5
(`docs/m9-evidence/task21-com-probe-r{1,...,5}-windows/`, the
`m9-inherit-windows` workflow on Windows Server 2025, build 10.0.26100).
The user chose the layout on 2026-11-15, before any code.

**The DLLs** (run r2's exports family). The API sets
`api-ms-win-core-com-l1-1-*` and `api-ms-win-downlevel-ole32-l1-1-0`
resolve to combase, as `api/apiset.txt` says. ole32 forwards to combase
every function of the `com` rule except `CoInitialize`, `OleInitialize`
and `OleUninitialize`, which are ole32's own, as are `OleRun`,
`ReleaseStgMedium`, `RegisterDragDrop`, `RevokeDragDrop`, `DoDragDrop`,
`IsEqualGUID`, `CoLoadLibrary` and `CoFreeLibrary` on Windows (D321 says
which this task implements). combase also implements `CreateStreamOnHGlobal`
and `GetHGlobalFromStream` (ole32 forwards them) and `CreateErrorInfo`,
`GetErrorInfo` and `SetErrorInfo`, which oleaut32 exports as its own
functions at ordinals 202, 200 and 201 (D321). Bases: combase
`0x3FF8_0A00_0000`, ole32 `0x3FF8_0B00_0000`, oleaut32 `0x3FF8_0C00_0000`
(`docs/abi.md`); combase imports ntdll and kernelbase, ole32 and oleaut32
also combase.

**Initialization** (run r1, repeated by r2 to r5).
- `CoInitializeEx(reserved, flags)`: a non-NULL reserved or a flag outside
  `COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE |
  COINIT_SPEED_OVER_MEMORY` is `E_INVALIDARG`. The first call makes the
  apartment (`S_OK`), each later one in the same model counts (`S_FALSE`);
  the other model is `RPC_E_CHANGED_MODE` and counts nothing.
  `CoInitialize(NULL)` is the STA form (`S_FALSE` in an STA, the error in
  the MTA), `CoInitialize` with a non-NULL argument `E_INVALIDARG`;
  `OleInitialize` the same, in an STA only (D321).
- `CoUninitialize` undoes one count; the last one leaves the apartment;
  calls past it do nothing.
- `CoGetApartmentType`: NULL outputs `E_INVALIDARG`; an uninitialized
  thread `CO_E_NOTINITIALIZED` with type -1 and qualifier 0, unless the
  implicit MTA exists: some thread is in the MTA, or an MTA usage cookie
  is held; then `S_OK`, `APTTYPE_MTA`, `APTTYPEQUALIFIER_IMPLICIT_MTA`.
  An STA made while the process has no main STA becomes it
  (`APTTYPE_MAINSTA`, 3) for as long as it lives (the init and activate
  families' threads, one after the other); an STA made while the main
  STA lives is `APTTYPE_STA` (0).
- `CoIncrementMTAUsage` gives a distinct cookie per call and holds the
  MTA; `CoDecrementMTAUsage` releases one. A NULL, bogus or already
  released cookie ends the process: run r5's children exit with
  `STATUS_ACCESS_VIOLATION` (NULL, bogus, NULL out-pointer to Increment)
  and `STATUS_FAIL_FAST_EXCEPTION` (released). minwine ends the process
  the same way: an access violation for the NULL and bogus cookies (they
  are dereferenced), `RaiseFailFastException` for a released one, which
  a cookie table detects.
- `CoGetCurrentProcess` is a per-process number that is not the pid and
  does not change. `CoAddRefServerProcess`/`CoReleaseServerProcess` count
  1, 2, 1, 0 and then wrap (`0xFFFFFFFF`). `CoGetContextToken` is
  `CO_E_NOTINITIALIZED` outside any apartment (the implicit MTA counts),
  else a nonzero token per apartment. `CoGetCallerTID` outside a call is
  `S_OK` with 0. `CoSetCancelObject(NULL)` is `S_OK`; an object without
  `ICancelMethodCalls` is `E_NOINTERFACE` and keeps no reference; one with
  it is kept (one reference) as the thread's cancel object until the next
  call.

**Thread exit.** A thread that ends without `CoUninitialize` loses its
apartment state at `DLL_THREAD_DETACH`: its count leaves the MTA (or its
STA ends), its registered class objects are revoked and released. Windows
does the same work in the same notification.

**Memory** (run r2). `CoTaskMemAlloc`/`Realloc`/`Free` are the process
heap (`HeapSize` is the requested size, blocks are 16-aligned),
`CoTaskMemAlloc(0)` gives a block, `CoTaskMemRealloc(p, 0)` frees and
returns NULL, `CoTaskMemRealloc(NULL, n)` allocates, an impossible size
returns NULL. They need no apartment. `CoGetMalloc(1)` returns one static
IMalloc whose `AddRef`/`Release` answer 1; `CoGetMalloc(0)` is
`E_INVALIDARG` with NULL out; a NULL out-pointer faults.
`IMalloc::GetSize` and `DidAlloc` answer -1 for NULL, `DidAlloc` 1 for the
heap's blocks and 0 for other memory.

**GUID text** (run r2, without any apartment).
- `StringFromGUID2` writes `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` in
  upper case and returns 39; a buffer under 39 units returns 0 and is not
  written. `StringFromCLSID`/`StringFromIID` return it in CoTaskMem; NULL
  arguments are `E_INVALIDARG`.
- `CLSIDFromString`: NULL is `S_OK` with `GUID_NULL`; an empty string
  `CO_E_CLASSSTRING` with nothing written. Text starting with `{` is parsed
  field by field: Data1 is zeroed and accumulated in place, Data2, Data3
  and each Data4 byte are stored when complete; the first bad character
  stops it with `CO_E_CLASSSTRING`, leaving the rest as it was; the
  closing brace must end the string. Any other text is a ProgID
  (`CLSIDFromProgID`); one that is not found zeroes the GUID and is
  `CO_E_CLASSSTRING`. Upper and lower case hex are both accepted.
- `IIDFromString`: NULL is `S_OK` with `GUID_NULL`; a length other than 38
  is `E_INVALIDARG` with nothing written; malformed 38-unit text is
  `CO_E_IIDSTRING` with the same partial writes as `CLSIDFromString`, and
  no ProgIDs.
- `CLSIDFromProgID` and `CLSIDFromProgIDEx` (the same answers in-process):
  the activation context's ProgID section first, then `HKCR\<ProgID>\CLSID`,
  following `CurVer`, case-insensitively; not found (empty, GUID text) is
  `CO_E_CLASSSTRING` with the GUID zeroed; NULL arguments `E_INVALIDARG`.
  `ProgIDFromCLSID` reads `HKCR\CLSID\{...}\ProgID` (or the context's
  `comClass` progid attribute; the `progid` element is not returned, run
  r4), CoTaskMem; none is `REGDB_E_CLASSNOTREG` with NULL out.
  `CLSIDFromString` does not see the context's ProgIDs (run r4).
- `CoCreateGuid` is a version-4 GUID from the process's random source;
  NULL is `E_INVALIDARG`.

**Rules out:** any Wine COM code or data; out-of-process servers,
DCOM and `CoInitializeSecurity` (outside this in-process milestone, plan
§8); host state for apartments.
