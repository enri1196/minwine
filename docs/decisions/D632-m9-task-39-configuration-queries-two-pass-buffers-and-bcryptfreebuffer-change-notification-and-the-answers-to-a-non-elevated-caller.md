# D632. M9 Task 39: configuration queries, two-pass buffers and BCryptFreeBuffer, change notification, and the answers to a non-elevated caller

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D635, D637
- **Superseded by:** —

**Decision.** The nine query functions return one self-contained block in
Windows' layout, sized and filled in the three documented ways, and a
block the function allocates is freed by `BCryptFreeBuffer`. Configuration
change notification and the answers to a caller without administrator
rights follow what 26100 shows. Recorded in slice 1, before any code.

**Context.**
- Learn (read 2026-12-01): `BCryptEnumContexts`,
  `BCryptQueryContextConfiguration`, `BCryptEnumContextFunctions`,
  `BCryptQueryContextFunctionConfiguration`,
  `BCryptEnumContextFunctionProviders`,
  `BCryptQueryContextFunctionProperty`, `BCryptEnumRegisteredProviders`
  and `BCryptQueryProviderRegistration`: `ppBuffer` NULL puts the size in
  `*pcbBuffer` and returns `STATUS_BUFFER_TOO_SMALL`; `*ppBuffer` NULL
  makes the function allocate, to be freed with `BCryptFreeBuffer`;
  otherwise the caller's buffer of `*pcbBuffer` bytes, which must hold
  everything, or `STATUS_BUFFER_TOO_SMALL`; on return `*pcbBuffer` is the
  bytes copied. `BCryptResolveProviders` differs: `ppBuffer` NULL returns
  `STATUS_SUCCESS` with the size. The two configuration queries treat
  `ppBuffer` as a one-element array.
- The structures (`bcrypt.h`): `CRYPT_CONTEXTS`,
  `CRYPT_CONTEXT_FUNCTIONS`, `CRYPT_CONTEXT_FUNCTION_PROVIDERS` and
  `CRYPT_PROVIDERS` are a count and an array of string pointers (16 bytes
  on x64); `CRYPT_CONTEXT_CONFIG`/`CRYPT_CONTEXT_FUNCTION_CONFIG` two
  ULONGs; `CRYPT_PROVIDER_REG` (32 bytes) points to `CRYPT_IMAGE_REG` (24)
  and those to `CRYPT_INTERFACE_REG` (24); `CRYPT_PROVIDER_REFS` (16) to
  `CRYPT_PROVIDER_REF` (56) and those to `CRYPT_PROPERTY_REF` (24) and
  `CRYPT_IMAGE_REF` (16). The probe asserts these sizes at compile time.
- `BCryptRegisterConfigChangeNotify(HANDLE *)`: "deprecated beginning with
  Windows 10"; the event "is unnamed and must be a manual-reset event" and
  "is signaled when any CNG configuration data has changed";
  `BCryptUnregisterConfigChangeNotify(HANDLE)` removes it. Neither page
  says whether the event is a registry watch, who signals it for another
  process's change, or whether unregistering closes the handle.
- Learn names `STATUS_ACCESS_DENIED` only for
  `BCryptSetContextFunctionProperty` ("does not have write access").
- minwine's processes report medium integrity (D543:
  `GetTokenInformation` answers `TokenIntegrityLevel` only), while its
  registry grants every access as to an elevated administrator (D305,
  "no ACL denies").

**1. Layout.** One block per answer: the structure, then its arrays,
then the strings, with pointers into the block; the order, alignment,
padding and the size reported in each of the three ways are Windows', **to
check (probe, enum, resolve, registered)**: the probe prints each
allocated block as `words=` (in-block pointers as `@<offset>`), compares
the caller-buffer layout with the allocated one (`same-layout=`), and
prints the size query, one byte short, larger, `pcbBuffer` NULL and a
garbage size on entry. The layout is computed by `crates/cng` into a byte
slice with offsets, and `bcrypt.dll` adds the block's address (D569
item 1's pattern).

**2. Ownership.** A block the function allocates comes from the process
heap if the probe's `heap=` shows Windows' blocks are process-heap blocks
(**to check (probe, enum)**), as `BCryptEnumAlgorithms`' are (D574
item 7); `BCryptFreeBuffer` frees it there, so the Task 35 export needs no
change. A caller's block is never freed by `bcrypt.dll`.

**3. Errors.** NULL `pcbBuffer`, unknown and NULL names, wrong tables,
interfaces 0, 7, 8, 9 and the NCrypt identifiers, modes and flags outside
the documented ones answer as 26100 does, **to check (probe, enum,
resolve, registered, ctx, fn)**.

**4. Notification.** The handle `bcrypt.dll` returns is an event of the
type, state and access the probe shows (**to check (probe, notify)**:
`NtQueryObject` type and access, `NtQueryEvent` type and state, handle
flags). Which changes signal it, through the API in this process, a
direct registry write below the configuration, a provider registration,
another process's change, an unrelated write, and whether
unregistering closes the handle or leaves it signalled, are **to check
(probe, notify)**. If direct registry writes and other processes' changes
signal it, minwine arms `NtNotifyChangeKey` on the configuration keys
with that event (D306 reports other processes' commits); if only this
process's calls do, `bcrypt.dll` sets it itself; if nothing does on 26100
(the deprecation), minwine returns the same kind of handle and does not
signal it either.

**5. Non-elevated callers.** What 26100 answers to a caller impersonating
a restricted token (Administrators deny-only, no privileges, medium
integrity) and to a process started with that token, for each read and
write function, and the configuration keys' SDDL, are **to check (probe,
priv)**. minwine has no token-based access check on registry keys (D305),
so which answer its processes get is **open for the user**: (a) the
elevated administrator's, coherent with D305's registry, so configuration
writes succeed and later queries see them; or (b) the non-elevated
caller's, coherent with D543's medium label, so writes fail as on Windows
for a standard user and the configuration is read-only to programs.
Recommended: (a), since the registry is the gate Windows checks and
minwine's registry treats the user as an elevated administrator; the
non-elevated answers stay recorded for the day minwine models other
identities.

**What this rules out.** A layout or size of minwine's own, a block freed
by a different allocator than the one that made it, a notification
mechanism not shown on 26100, and an access answer that differs between
the registry and `bcrypt.dll` for the same caller.
