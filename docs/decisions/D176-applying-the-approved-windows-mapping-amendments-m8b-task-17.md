# D176. Applying the approved Windows mapping amendments (M8b Task 17)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04 before implementation, after the user approved the
updated D173, including items 24-28 and its recommended choices. This is
an implementation record of that authorization, not a new approval gate.

- Keep section creation's seven base protections separate from views,
  which also accept NOACCESS. Put the base-protection compatibility table
  in nt-types so NT map checks and runtime protect/commit bounds agree.
  Validate modifier compatibility, then refuse supported-looking modifier
  views with NOT_SUPPORTED (D173 2b); shared-to-COW conversion likewise
  remains visibly unsupported (16a). Other modifiers stay invalid.
- Carry CommitSize through the existing NtMapViewOfSection decode, without
  adding/renumbering a syscall. Check it against the computed page-rounded
  view size, as approved. Exact byte bounds precede rounding; large sizes,
  zero bits and map flags follow D173. NtAllocateVirtualMemory's unrelated
  zero-bits behavior is unchanged.
- Add a read-only Host source-kind query, implemented from the backing's
  existing anonymous flag and mirrored by the mock. Flush can distinguish
  a file from a pagefile view without syscalls or changing VM ownership.
  Flush plans carry their status as well as rounded base, unchanged size
  and optional data work; observed boundary failures can therefore copy
  back the rounded base and IO error without doing I/O. Invalid process/
  parameter failures retain their earlier output handling; unobserved I/O
  failures keep D170's status and are not claimed as Windows observations.
- Preserve D170's native named-create ordering, unobserved on Windows.
  The Win32 wrapper checks a non-pagefile file handle through ntdll object
  basic information before returning an existing mapping (D173 27).
  NtQueryObject validates existence, without a host call from the DLL.
- The observed failed Win32 VirtualProtect old-protection value is 1.
  For mapped-view protect failures, the NT dispatcher publishes that value
  through its guarded copy-out. This is an internal choice for the raw NT
  output (not probed), supporting the observed wrapper result while retaining
  pointer-fault handling and D170's unobserved NT protection statuses.
- Amend meaningful NT/runtime tests and replace superseded D170 guest
  assertions. Add focused oracle=no Windows checks for D173, including
  access, size, translation, lifetime and real shared/file effects. Keep
  the existing narrow Wine golden and its Windows provenance; record no
  new golden for a Wine disagreement or unobserved behavior. All statuses
  remain honest about unsupported features and reporting differences.
- Preserve existing evidence/doc changes, IMPLEMENTED=7, the single-process
  architecture and the non-math validation contract. Do not commit or push
  unless separately instructed. Windows 10 and the residual probe gaps
  stay explicit; none is fabricated from Wine or from a successful API call.
