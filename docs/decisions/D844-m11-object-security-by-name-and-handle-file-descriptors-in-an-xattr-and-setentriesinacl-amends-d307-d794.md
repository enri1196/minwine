# D844. M11: object security by name and handle, file descriptors in an xattr, and SetEntriesInAcl (amends D307, D794)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D937, D951, D1401, D1421
- **Superseded by:** —

minwine implements `GetNamedSecurityInfoA/W`, `GetSecurityInfo`,
`SetNamedSecurityInfoA/W`, `SetSecurityInfo` and `SetEntriesInAclA/W` in
advapi32 (`guest-dlls/advapi32/src/secinfo.rs`) for files, directories and
registry keys, over two new NT calls, `NtQuerySecurityObject` (174) and
`NtSetSecurityObject` (175). A file keeps the descriptor a set gives it in the
xattr `user.minwine.sd` of its host inode. A file without one reads as the
descriptor Windows would have given it at creation, inherited down from its
nearest ancestor that has one. A set on a filesystem that keeps no user xattrs
fails with `STATUS_NOT_SUPPORTED` (`ERROR_NOT_SUPPORTED`). It never reports a
success it did not store. The ACL merge and the inheritance rules are host-tested
Rust in `rtl::secdesc` (`set_entries`, `inherit`).

## Context

The Last of Us Part I reads and sets its save folder's DACL with
`GetNamedSecurityInfoW`, `SetEntriesInAclW` (Everyone, `GENERIC_ALL`,
`SUB_CONTAINERS_AND_OBJECTS_INHERIT`) and `SetNamedSecurityInfoW`. Before this,
minwine exported none of them. Keys already had descriptors through
`RegGetKeySecurity`/`RegSetKeySecurity` (D307, syscalls 137 and 138). Files had
none.

On Windows the functions are ntmarta's (`api-ms-win-security-provider-l1-1-0`
resolves to ntmarta.dll), reached through advapi32. minwine has no ntmarta.dll,
so advapi32 holds the code. D793 placed sechost's code in advapi32 for the same
reason.

## What was decided

1. **NT calls.** 174 `NtQuerySecurityObject` (Broker, argc 5) and 175
   `NtSetSecurityObject` (Broker, argc 3) are appended. ntdll exports them with
   their `Zw*` aliases. They decode into the same request as 137 and 138. The NT
   layer sends a file object's handle to `nt-layer/src/filesec.rs` and every
   other handle to the key path, which answers `STATUS_OBJECT_TYPE_MISMATCH` for
   anything that is not a key (`limit security-object-types`).
2. **Access.** Each part needs its own right:
   - owner, group and DACL: `READ_CONTROL` to query, `WRITE_OWNER` /
     `WRITE_DAC` to set;
   - the SACL: `ACCESS_SYSTEM_SECURITY`, which no handle is granted, because the
     token holds no `SeSecurityPrivilege` (D798). The NT calls answer
     `STATUS_ACCESS_DENIED`.

   The named Win32 functions answer a SACL request with
   `ERROR_PRIVILEGE_NOT_HELD` (1314) before opening anything. Windows' open
   with `ACCESS_SYSTEM_SECURITY` fails that way without the privilege. This is
   inferred: no native run observed it.
3. **Files' storage.** A set merges the new parts into the file's current
   descriptor. It takes `SE_DACL_AUTO_INHERITED` and `SE_DACL_PROTECTED` from
   the new descriptor's control. `PROTECTED_DACL_SECURITY_INFORMATION` then
   sets the protection and `UNPROTECTED_DACL_SECURITY_INFORMATION` clears it
   (Learn's `SECURITY_INFORMATION`); keys follow the same rule
   (`registry::security::dacl_control`). The result is written to
   `user.minwine.sd` through `/proc/self/fd/N`, as `user.minwine.sparse` is.
   An `ENOTSUP` or `ENOENT` from the xattr call is `STATUS_NOT_SUPPORTED`.
4. **Files without a descriptor.** A query walks up the host path to the first
   ancestor that has one. Above every host directory stands a synthesized root:
   - owner: the token's user;
   - group: the user's domain `-513`;
   - DACL: SYSTEM, Administrators and the user, each `FILE_ALL_ACCESS`, `OI|CI`.

   That root is inferred, a user-profile folder's usual DACL; no native run read
   one. The descriptor is then passed down one level at a time by Learn's ACE
   inheritance rules. Each inherited descriptor has control 0x8404. When nothing
   is inheritable, the token's default DACL applies: the user and SYSTEM with
   `FILE_ALL_ACCESS`, as D802 maps `GENERIC_ALL`.
5. **The inheritance rules** (`rtl::secdesc::inherit`). Documented in Learn's
   "ACE inheritance rules":
   - a file takes the parent's `OI` entries as effective entries flagged
     `INHERITED_ACE`;
   - a folder takes the `CI` entries, keeping `OI|CI` unless `NO_PROPAGATE`;
   - an `OI`-only entry reaches a folder as an inherit-only `OI` entry;
   - an effective entry's generic rights are mapped (`FILE_GENERIC_*`,
     `KEY_*`), and CREATOR OWNER and CREATOR GROUP are replaced;
   - an entry that is both effective and inheritable and holds generic rights or
     a creator SID is split into a mapped effective entry and an unmapped
     inherit-only entry.

   Inferred: only allow and deny entries are inherited (`limit
   acl-inherit-types`), and explicit entries come first.
6. **Owner.** A file's owner may be set to the token's user only. Learn's
   `SetSecurityInfo` allows the user or a group with `SE_GROUP_OWNER`, and the
   token has none. Any other owner is `STATUS_INVALID_OWNER` (0xC000005A,
   added to nt-types and to `rtl::error` as `ERROR_INVALID_OWNER` 1307).
7. **The Win32 functions.**
   - They return Win32 errors.
   - Descriptors are self-relative and allocated with `LocalAlloc`; the part
     pointers point into the block.
   - Without `ppSecurityDescriptor`, the parts still come back and the block is
     not freed: the caller has no pointer to free it with.
   - With no out pointer, or a requested part without its pointer and no
     descriptor pointer, the answer is `ERROR_INVALID_PARAMETER`. Wine's tests
     check this, and they ran on Windows.
   - A NULL name is `ERROR_INVALID_PARAMETER`.
   - An `SE_OBJECT_TYPE` outside 1 to 13 is `ERROR_INVALID_PARAMETER`
     (inferred).
   - Services, printers, shares, window objects, the directory service,
     providers and WMI objects are `ERROR_CALL_NOT_IMPLEMENTED`
     (`limit security-object-types`).
   - Files open with `CreateFileW(FILE_FLAG_BACKUP_SEMANTICS)`; a missing path
     gives `CreateFileW`'s error.
   - Keys are named `CLASSES_ROOT`, `CURRENT_USER`, `MACHINE`, `USERS` or
     `CURRENT_CONFIG`, then a backslash and the path, ASCII case ignored. The
     WOW64 types add `KEY_WOW64_32KEY`/`KEY_WOW64_64KEY`. Keys go through
     kernelbase's `RegGetKeySecurity`/`RegSetKeySecurity`, which resolve the
     predefined keys. A remote `\\computer\` name is `ERROR_INVALID_PARAMETER`
     (`limit security-remote-keys`).
8. **SetNamedSecurityInfo's DACL** (Learn's remarks: an unprotected DACL
   inherits from the parent).
   - The protection is the one the call names; with neither flag, the object
     keeps its own.
   - A protected DACL is set as given.
   - An unprotected one becomes the caller's explicit entries followed by what
     the parent's DACL passes down (rule 5), with `SE_DACL_AUTO_INHERITED`. The
     parent is the full path's directory, or the key path's parent.
   - Existing children that have a stored descriptor are not rewritten
     (`limit security-propagation`). Children without one inherit the new DACL
     whenever they are read.
   - `SetSecurityInfo` has no name to find a parent from, so it sets the DACL
     as given (`limit security-handle-inherit`).
9. **SetEntriesInAcl.**
   - Merge: `GRANT_ACCESS`, `SET_ACCESS`, `DENY_ACCESS` and `REVOKE_ACCESS`
     merge into a copy of the old ACL as `BuildSecurityDescriptorW` merges them
     (D794). The order is canonical: explicit denies, explicit allows, then
     inherited entries.
   - Output: the result is allocated with `LocalAlloc`.
   - No entries:
     - with no old ACL, the call succeeds with `*NewAcl = NULL` (Wine's tests
       on Windows);
     - with an old ACL, the old ACL is copied as it is (inferred).
   - Errors and bounds:
     - a NULL `NewAcl` is `ERROR_INVALID_PARAMETER`;
     - the audit modes are `ERROR_CALL_NOT_IMPLEMENTED`
       (`limit set-entries-audit`);
     - at most 32 entries, the bound of D794.
10. **Trustee names (amends D794).** Besides SIDs and `CURRENT_USER`, a
    `TRUSTEE_IS_NAME` trustee may be:
    - one of the English well-known account names in `rtl::account`, alone or
      with its domain (`Everyone`, `CREATOR OWNER`, `CREATOR GROUP`,
      `NT AUTHORITY\SYSTEM`, `LOCAL SERVICE`, `NETWORK SERVICE`,
      `Authenticated Users`, `INTERACTIVE`, `BUILTIN\Administrators`, `Users`,
      `Guests`), ASCII case ignored. Localized names are not known
      (`limit account-names`);
    - the user's own name (`GetUserNameW`'s), with or without a domain.

    Other names stay `ERROR_NONE_MAPPED`. An A form's name is read a byte per
    unit (`limit trustee-names-ansi`).
11. **Keys (amends D307).** Windows' `NtQuerySecurityObject` and
    `NtSetSecurityObject` now reach keys too; they had been post-M9 rows.

## Wine is not the oracle here

`cargo xtask oracle m11_named_security` under Wine 11.23 differed from Windows'
documented behaviour, so the case is self-checking (`oracle = no`, D49) and
keeps no Wine golden. Wine's differences:

- its file DACLs follow the host mode bits: a protected Everyone-only DACL
  reads back as three entries and unprotected;
- new files and folders inherit nothing from the folder's DACL;
- a named request for a SACL answers `ERROR_ACCESS_DENIED` for a get and
  succeeds for a set;
- object types 0 and 99 succeed;
- `SetEntriesInAclW` with a NULL `NewAcl` faults.

The case's expected values are Learn's where Learn states them, as listed in
rule 5. These are D844's inferences, labelled as such in
`tests/guest-progs/m11_named_security.c`:

- the explicit entry keeps its generic mask;
- a set marks an unprotected DACL auto-inherited;
- the SACL and bad-type errors;
- copying an old ACL when there are no entries.

No native run has observed these functions yet.

## Consequences

- ntdll exports `NtQuerySecurityObject`, `NtSetSecurityObject` and their
  aliases (`docs/abi.md`, "M11 security descriptors of files").
- Descriptors stay records only: nothing checks an open against them (D89).
- Programs that import these functions through
  `api-ms-win-security-provider-l1-1-0` resolve to ntmarta.dll, which minwine
  does not have. Only advapi32's own exports are provided.

## Ruled out

- A success that stores nothing. A filesystem without user xattrs gets an
  error.
- A sidecar file or a database for file descriptors. Either would not follow
  renames and hard links as the inode's xattr does.
- A separate ntmarta.dll for these functions alone.
