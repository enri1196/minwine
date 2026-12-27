# D1274. ntdll's security functions: reviewed rules and sources

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1300, D1401, D1417
- **Superseded by:** —

Amends D1273 after an independent review of its functions: where the two
differ, this entry holds. It corrects rules that contradicted phnt's remarks,
completes the list of inferred rules, and replaces tables whose source D1273
or the code named without its having been read. Decided by the agent that
built the package, and flagged for review in the pull request.

## Rules that change

- **Whether a privilege is enabled** is asked by enabling it through
  `NtAdjustPrivilegesToken` with a previous-state buffer that has no room for
  an entry. The call fails, and changes nothing, exactly when the privilege
  is held and disabled, so nothing has to be put back. D1273's way switched
  the privilege on for a moment.
- **That question needs `TOKEN_ADJUST_PRIVILEGES`**, where Windows needs only
  `TOKEN_QUERY`. For a NULL token the token in effect is opened with both. A
  handle of the caller's that has `TOKEN_QUERY` alone makes
  `RtlNewSecurityGrantedAccess` (with `ACCESS_SYSTEM_SECURITY`) and the
  `RtlNewSecurityObject` functions (with a SACL whose privilege is to be
  checked) return `STATUS_NOT_IMPLEMENTED`: "not held" or "access denied"
  would be a false answer. The same holds for an impersonation token, for
  which D1273 has the latter return `STATUS_PRIVILEGE_NOT_HELD`. Both work
  once the NT layer has `NtPrivilegeCheck` or answers `TokenPrivileges`
  (package P05).
- **`RtlAcquirePrivilege` counts the holders of each privilege.** The
  privilege is the process token's here, so the first holder turns it on and
  the last one to release turns it off, unless it was on before the first.
  The state is the list of the privileges held, each once.
- **`RtlConvertToAutoInheritSecurityObject`** fails with `STATUS_INVALID_ACL`
  when an ACL of the object or of its parent has a malformed entry (the
  status is inferred). It used to leave the entry out. `RtlIsUntrustedObject`
  does the same with a malformed label ACL.
- **`RtlAllocateAndInitializeSidEx`** with more than 15 sub-authorities is
  `STATUS_INVALID_PARAMETER` (phnt), where the form with eight arguments has
  `STATUS_INVALID_SID`.
- **`RtlReplaceSidInSd`** puts as many sub-authorities of the new SID as the
  old one has, and leaves the header of the SID in the descriptor, its
  authority included (phnt). A longer new SID is therefore accepted. A shorter
  one is `STATUS_INVALID_SID` (inferred), before anything is changed.
- **An ACL's size** is rounded down to a multiple of 4 and is at most 65532
  (phnt, of `RtlCreateAcl`). `InitializeAcl` follows the same rule, because
  the ACL it made of 63 bytes was one `RtlValidAcl` refuses. That Windows'
  `InitializeAcl` is the same function is inferred.
- **A SID's revision** is valid when its low four bits are 1 (phnt, of
  `RtlValidSid`). This is the rule of every function that takes a SID,
  `IsValidSid` included; only the string form needs the revision to be 1.
- **A claim of type `CLAIM_SECURITY_ATTRIBUTE_TYPE_FQBN`** makes
  `RtlAddResourceAttributeAce` return `STATUS_NOT_SUPPORTED`. `winnt.h`
  defines the type and its structure in memory. For the relative form Learn
  gives the offset of such a structure, whose name is an address, and not how
  the name is stored; [MS-DTYP] 2.4.10.1 does not have the type.

## Known limit

phnt says that `RtlEqualPrefixSid` has a special case for authority 11 with
11 sub-authorities, and not what it does. Such SIDs are compared as any other.

## Sources

D1273 says that its table of signers comes from published descriptions, and
the code said the same of the SID hash and named "Windows Internals" for the
elevated RIDs. None of these was opened: they were written from the general
knowledge of the model that built the package, which cannot say where it has
them from. They are replaced by rules with a source that can be read:

- **`RtlMapSecurityErrorToNtStatus`**: every `SEC_E_X` for which `ntstatus.h`
  has a `STATUS_X`, taken from the SDK's headers by a script, and nine more
  whose name or description on Learn's "SSPI Status Codes" says the same as
  an NTSTATUS. Ten pairs of D1273's table do not meet that and are gone;
  those errors are returned as they are.
- **`RtlTestProtectedAccess`**: a signer dominates itself, and one of Windows'
  own (Windows, WinTcb, WinSystem) also those before it in phnt's
  `PS_PROTECTED_SIGNER`, and apps'. Inferred.
- **`RtlIsElevatedRid`**: the groups whose entry in Learn's "Security
  identifiers" says that members administer or change a domain, a directory,
  accounts or the machine. Inferred.
- **`RtlSidHashInitialize`**: the bit of an entry is in the word its last
  sub-authority selects, modulo 32. The choice is minwine's own. A hash that
  another system made is not one `RtlSidHashLookup` can read, and the NT layer
  gives none.

No source or test file of Wine or ReactOS was opened for this package. Wine
was used as the oracle, for the goldens and the differences D1273 lists, and
the names its `ntdll.dll` exports were read to know which functions could have
a golden.

The test of `RtlCreateServiceSid` uses a name of its own, with a SID computed
by another implementation of SHA-1, in place of `TrustedInstaller`, whose SID
was cited to Learn without a page.

## Inferred rules D1273 does not list

- `RtlValidSid` raises for an address that cannot be read.
- `RtlLengthSecurityDescriptor` of a descriptor that is not valid is the
  header's size.
- `RtlCreateAndSetSD` refuses ACE types other than those it builds with
  `STATUS_INVALID_PARAMETER`.
- `RtlImpersonateSelfEx` adds `TOKEN_IMPERSONATE` to the access asked for.
- `RtlIsUntrustedObject` without a handle is `STATUS_INVALID_PARAMETER`: it
  does not read the object given in its place.
- `RtlQuerySecurityObject`: a SACL none of whose entries was asked for is
  absent, unless `SACL_SECURITY_INFORMATION` was given.
- `RtlSetSecurityObject` splits inheritable entries as for a container, and
  replaces each kind of SACL entry on its own.
- `rtl::acl`: the order of the checks and the statuses of the refusals, the
  ACE flags an adding function takes, and that sizes are multiples of 4 in a
  valid ACL.
- `RtlMapSecurityErrorToNtStatus` returns a code that is no error, or has no
  counterpart, as it is.

## Tests

`rtl::privilege`, `sid`, `acl`, `object_security`, `protection` and
`secerror` on the host; `m11_b_p02_sid_checks`, `m11_b_p02_sd_checks` and
`m11_b_p02_token` in both widths. SeSecurityPrivilege is not among those a
program's token holds, so that an enabled one is recognised is shown on the
host and, for the same question, with SeChangeNotifyPrivilege.
