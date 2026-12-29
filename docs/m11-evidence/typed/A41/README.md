# Native run A41 of the typing work

Run 52507301678 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1429, ntdll's SIDs, ACLs, security descriptors, tokens, names and registry helpers:

- **`m11_ntdll_security`**, **`m11_ntdll_loader`** and their 32-bit forms pass all checks but those of `own`.
- **`m11_ntdll_security_probe`** and its 32-bit form answer as in A40, and more:
  - `RtlGetAce` and `RtlFirstFreeAce` go by the entries' sizes alone, also ones that are less than a header's or no
    multiple of 4: only an entry that starts at the list's end or behind it is refused. `RtlGetAce` stores its place even
    then.
  - A SID of which only the header can be read is one that is not valid for `RtlConvertSidToUnicodeString`, the functions
    that add an entry, `RtlSidDominates` and `RtlAddSIDToBoundaryDescriptor`; `RtlDeleteAce` refuses a list with an entry
    that cannot be read. `RtlEqualPrefixSid`, `RtlSidHashInitialize`, `RtlReplaceSidInSd` and `RtlQueryInformationAcl`
    raise.
  - A copy by `RtlCopySecurityDescriptor` of an absolute descriptor is absolute, and is made though its owner cannot be
    read.
  - `RtlCopySecurityDescriptor`, `RtlMakeSelfRelativeSD`, `RtlAbsoluteToSelfRelativeSD`, `RtlSelfRelativeToAbsoluteSD2`
    and `RtlLengthSecurityDescriptor` do not look at the revision, and the result has it. The first three raise for NULL,
    `RtlSelfRelativeToAbsoluteSD2` answers 0xC00000EF. `RtlMakeSelfRelativeSD` and `RtlAbsoluteToSelfRelativeSD`
    store the length only when the buffer is short; the probe does not print that of `RtlSelfRelativeToAbsoluteSD2`.
  - `RtlSetSecurityObject` answers 0xC00000E7 for an object whose descriptor is absolute.
  - `RtlCheckTokenMembershipEx` answers 0xC0000005 for a SID without a page and 0xC0000079 for NULL.
  - `RtlOpenCurrentUser` answers a bad place with 0xC0000005; `LdrOpenImageFileOptionsKey`, for an image without a key,
    and `RtlImpersonateSelfEx` raise.
  - `RtlAddResourceAttributeAce` sets the length to 0 first, and refuses NULL for it before it looks at the SID.
