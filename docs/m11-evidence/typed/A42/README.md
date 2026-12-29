# Native run A42 of the typing work

Run 52508750148 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1429: `m11_ntdll_security_probe` and its 32-bit form, with what A41 left open. The answers of A41 are the same.

- The absolute copy by `RtlCopySecurityDescriptor` has the same owner, group and lists as the original, in a block of a
  self-relative copy's size.
- `RtlSetSecurityObject` takes a change of either form and of any revision, and raises for no change or no object. A list
  keeps the room behind its entries, in `RtlQuerySecurityObject`'s answer too.
- `RtlSelfRelativeToAbsoluteSD` stores no size when all buffers are large enough. It, `RtlSetControlSecurityDescriptor`,
  `RtlQuerySecurityObject` and `RtlNewSecurityObject` do not look at a revision.
- `RtlFirstFreeAce` answers TRUE and no place when the last entry ends behind the list. `RtlGetAce` refuses a list of
  revision 9.
- For a list whose entries cannot be read: `RtlAddAce` 0xC000000D, `RtlAddAccessAllowedAce` 0xC0000077, and
  `RtlSetInformationAcl` sets the revision.
- `LdrOpenImageFileOptionsKey` stores 0 when there is no key.
- `RtlImpersonateSelfEx` leaves the thread impersonating when it raises.
- The two widths differ for `RtlFindAceByType` in a list whose second entry has `AceSize` 0: only the 32-bit one finds it.
