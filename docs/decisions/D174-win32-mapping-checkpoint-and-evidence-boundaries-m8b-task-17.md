# D174. Win32 mapping checkpoint and evidence boundaries (M8b Task 17)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04 at ee55437, before implementation. **Approved by the
user on 2026-11-04.** The user deferred the Windows 10 run while arranging
a way to run it; no Windows 10 evidence or D173 approval is implied. This checkpoint
implements approved D170/D171; it does not approve or implement D173's
proposed amendments. The user has separately selected Server 2025 for
K1/K2/K3: successful NT flush outputs preserve the input size and return
Information zero, failed flushes publish their status in the IO block,
and kernel-address flush errors use INVALID_PARAMETER. Server 2022's
different outputs remain a known difference. No Windows 10 evidence exists.
For K3's huge private-memory flush, the implementation uses the guest
range size as the size limit (threshold unobserved); D170's mapped-range
clamping remains unchanged pending D173.

- A focused kernelbase mapping module calls only our ntdll imports. The
  eight exports and their kernel32 forwarders ship together. Reuse the
  event name, inheritance and ANSI conversion helpers by widening their
  visibility to crate scope; their behavior remains D75's.
- D170's create access, SEC_COMMIT default, size, existing-name and
  LastError rules apply. Open translates COPY to READ. EXECUTE translation
  is an additional observed wrapper detail (D173's silent points), but is
  left pending with D173 rather than silently approved here.
- D170's map translation remains the approved rule, including COPY winning
  mixed requests and rejecting zero/EXECUTE-only access. These conflict
  with probe group 6; Task 17 cannot close until D173 item 23 and its
  NOACCESS prerequisite are approved and implemented. Likewise, NT flush
  error categories and range bounds stay D170's pending items 12-15.
- The missing NTSTATUS-to-DOS codes explicitly required by D170 are added
  to rtl's existing sorted table; probe group 10 confirms their values.
- k32_file_mapping uses D49 self-checks, prints observations and exits
  zero only when every enabled assertion holds. Observed Windows checks
  and documented, unobserved D170 checks are labeled separately. No Wine
  golden covers an unobserved behavior. Additional probe-agreed golden
  cases may be recorded only after comparing every covered value, labeled
  as Wine output and carrying probe line references (D172).
- Supporting VirtualQuery, file position, close, duplicate and file I/O
  paths remain in their existing layers. Shared writes must be visible
  through another view or a reopened file; COW writes must stay private.

Review questions: approve D173's wrapper/access/NOACCESS, exact size bound
and flush amendments before completing the contradictory conformance
coverage; retain its explicit choices as choices, not Windows observations.
Recommend approving the observed amendments, with modifier views and
shared-to-COW protection changes left visibly unsupported as proposed.
The fixed probe and a Windows 10 build 19045 run remain pending.
