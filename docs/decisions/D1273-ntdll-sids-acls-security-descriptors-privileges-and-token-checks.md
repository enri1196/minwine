# D1273. ntdll's SIDs, ACLs, security descriptors, privileges and token checks

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1274, D1300, D1401, D1417, D1429
- **Superseded by:** —

ntdll exports 107 of the 108 functions of package P02 of the base API plan:
SIDs, LUIDs and access masks (`sid.rs`), access control lists (`acl.rs`),
security descriptors (`secdesc.rs`), the descriptors of a program's own
objects (`objsec.rs`), privileges and token checks (`token.rs`) and boundary
descriptors (`boundary.rs`). The rules are in `crates/rtl`, one copy for
ntdll and the Win32 forms; the Win32 forms' results are unchanged. Decided by
the agent building the package, and flagged for review in the pull request.

## Sources

Prototypes and structures are phnt's and the SDK's, behaviour is Microsoft
Learn's pages of the Win32 forms. What neither says is marked *inferred*
below. The self-checking programs print the inferred rules that can be seen
from outside as `observe` lines, for a native run to compare.

`crates/rtl` uses `sha1`, which is already a pinned component of the
workspace, for service SIDs.

## Rules

- **Layouts.** SIDs, ACLs, ACEs and self-relative descriptors are the same in
  both widths. An absolute descriptor is 40 bytes in a 64-bit program and 20
  in a 32-bit one. `RtlSelfRelativeToAbsoluteSD2` therefore needs 20 more
  bytes than it is given on x64 (`STATUS_BUFFER_TOO_SMALL` with the size) and
  none on x86.
- **Results on the process heap**, freed as the documentation says: SIDs,
  copies of descriptors, private objects' descriptors, boundary descriptors,
  the state of `RtlAcquirePrivilege`.
- **`RtlInitializeSidEx`** is variadic, so its thunk is in `ptr.rs`. The x86
  symbol is `_RtlInitializeSidEx@0`, as in the SDK's import library: it pops
  as little as cdecl does (D1127's check compares the two).
- **Private objects** follow Learn's `CreatePrivateObjectSecurityEx`,
  `SetPrivateObjectSecurityEx` and `ConvertToAutoInheritPrivateObjectSecurity`,
  object ACEs by type included. The owner check takes the token's user, its
  default owner, and Administrators in an elevated token (inferred).
- **Tokens** are read through the NT calls there are. Membership is the
  token's user and the groups `CheckTokenMembership` knows (D794, D1138). A
  handle to a primary token is `STATUS_NO_IMPERSONATION_TOKEN`.
- **Whether a privilege is enabled** is asked by enabling it and putting it
  back, because the NT layer does not list a token's privileges.

## Where this differs from Windows

- `RtlAcquirePrivilege` enables the privileges on the process's token in
  every case. Windows gives the thread a token of its own unless
  `RTL_ACQUIRE_PRIVILEGE_PROCESS` is given. An impersonation token's
  privileges cannot be changed (`limit impersonation-privileges`, D909), so
  other threads see the privileges until they are released.
- For the same reason, on an impersonation token `RtlAdjustPrivilege`
  (`Client`), `RtlRemovePrivileges` and `RtlNewSecurityGrantedAccess` with
  `ACCESS_SYSTEM_SECURITY` return `STATUS_NOT_IMPLEMENTED`, and a SACL given
  to `RtlNewSecurityObject` is `STATUS_PRIVILEGE_NOT_HELD`.
- `RtlIsUntrustedObject` returns the NT layer's error for objects other than
  files, whose descriptors `NtQuerySecurityObject` does not give.
- `RtlNewInstanceSecurityObject` returns `STATUS_NOT_IMPLEMENTED`: it compares
  the token's `ModifiedId`, which is `TokenStatistics`, a class the NT layer
  does not answer. It works once that class does; a stub until then.
- `RtlQueryTokenHostIdAsUlong64` is `STATUS_NOT_FOUND`, as no program here has
  a package identity (inferred).

## Differences from Wine

These are in the self-checking cases, not in the goldens (D49):

- Wine puts an ACE `RtlAddAce` is given an index for at the end; Learn says
  before that index.
- Wine does not implement the object ACE functions.
- Wine's `RtlCopySecurityDescriptor` takes a buffer; phnt's gives a new block.
- Wine's `RtlValidRelativeSecurityDescriptor` answers FALSE for valid ones.
- Wine writes the defaulted flag of a DACL that is not present.

## Inferred

- `RtlAddMandatoryAce`'s argument order is phnt's.
- The RIDs `RtlIsElevatedRid` knows, and the slots of `RtlSidHashLookup`.
- The checks of ACE flags, claims and compound ACEs (revision 3 or more).
- `RtlSetControlSecurityDescriptor`'s and `RtlSetAttributesSecurityDescriptor`'s
  refusals beyond the documented bits.
- `RtlValidRelativeSecurityDescriptor`'s required ACLs are asked by their
  present bit, which a NULL ACL has.
- `RtlReplaceSidInSd` needs both SIDs to have the same number of
  sub-authorities.
- Which kinds of SACL entries `RtlQuerySecurityObject` and
  `RtlSetSecurityObject` pick for the label, attribute and scope bits.
- An ACL that lacks something its parent gives is protected by
  `RtlConvertToAutoInheritSecurityObject`.
- Boundary descriptors: the layout (version 1, entry count, total size, flags,
  then entries of type, size and data, aligned to 8), the size limit, one
  integrity label at most, a SID there already is not added again.
- `RtlTestProtectedAccess`'s table of signers, from published descriptions.
- `RtlMapSecurityErrorToNtStatus`'s table: a `SEC_E_*` code becomes the
  `NTSTATUS` of the same meaning, and any other is returned as it is.
- `RtlCheckSandboxedToken` and `RtlIsUntrustedObject` take "below medium
  integrity" as the answer.
- The order of `RtlDefaultNpAcl`'s entries.

## Left out

- `RtlNormalizeSecurityDescriptor`: neither Learn nor phnt says what it
  changes in the descriptor, so a program calling it is told it is missing.

## Tests

`rtl::sid`, `acl`, `claims`, `descriptor`, `object_security`, `boundary`,
`protection` and `secerror` on the host. In both widths, the golden cases
`m11_b_p02_sid` and `m11_b_p02_sd`, and the self-checking `m11_b_p02_sid_checks`,
`m11_b_p02_sd_checks` and `m11_b_p02_token`.
