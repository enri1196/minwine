# Native run A40 of the typing work

Run 52506133557 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1429, ntdll's SIDs, ACLs, security descriptors, tokens, names and registry helpers:

- **`m11_ntdll_security_probe`** and its 32-bit form give the same answers.
  - `RtlValidSid`, `RtlValidAcl` and `RtlValidSecurityDescriptor` answer FALSE for what cannot be read, and raise nothing.
    A SID is read to the last sub-authority that its header counts: with one page missing there, it is not valid. A list
    is read as far as its entries' headers go: one is valid though its end cannot be read, and though half of the SID of
    its entry cannot. `RtlValidRelativeSecurityDescriptor` raises.
  - `RtlLengthSecurityDescriptor(NULL)` raises 0xC0000005 in both widths.
  - `RtlLengthSid` needs the first two bytes, `RtlLengthSidAsUnicodeString` and `RtlEqualSid` of two different counts the
    header. `RtlGetAce` and `RtlFirstFreeAce` need no more than the headers that they walk over.
  - `RtlAdjustPrivilege` with a bad place for the old state raises when the privilege is changed already; it leaves no
    handle. A thread without a token and a privilege that is not held are refused first.
  - `RtlCheckTokenMembershipEx` answers 0xC0000005 for a SID that cannot be read to its end.
  - `RtlAddResourceAttributeAce` refuses NULL as the place for the length with 0xC000000D, and adds nothing when the
    place is bad. Such a place raises before the SID is looked at. For a list of revision 9 the length is set to 0.
  - `RtlCopySecurityDescriptor(NULL)` and `RtlMakeSelfRelativeSD(NULL, NULL)` raise, and `RtlMakeSelfRelativeSD` takes a
    descriptor of revision 2.
- **`m11_ntdll_security`** and its 32-bit form: Windows does not pass 14 of the 26 parts, and in 32 bits a 15th,
  `sid-equal`: it leaves blocks and handles behind, copies a SID whose count is not that of its size, writes behind a
  buffer, and in `acl-claim` and `boundary-leaks` damages its heap. Those parts are minwine's own from now on (the
  argument `own`). `RtlOpenCurrentUser` answers a bad place with a status.
- **`m11_ntdll_loader`** and its 32-bit form: `nul-in-a-name` passes. In `changed-mapping`
  `LdrGetDllHandleByMapping` does not find a DLL whose time stamp was changed in memory; minwine goes by what is there and
  finds it. The part is minwine's own from now on.
