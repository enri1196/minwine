# D1281. advapi32's security, token, account and privilege functions

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1282, D1301, D1404, D1401, D1417, D1421
- **Superseded by:** —

Package P08 of the broad API work (D1270) adds 124 of its 133 functions as
thin forms over what exists: ntdll's exports, the shared rules of
`crates/rtl` (D1273, D1274), and `SetNamedSecurityInfo`'s code (D844). The
other 9 need token calls of package P05 and are listed at the end. Decided by
the agent that built the package, and flagged for review in the pull request.

The sources are Microsoft Learn, the SDK's prototypes and \[MS-DTYP\]. No Wine
or ReactOS file was opened. Where a rule below says *inferred*, no source
states it and a native run should settle it; the guest programs print those
answers on `observe` lines.

## Where the functions are

- kernelbase implements what the `api-ms-win-security-base`,
  `core-timezone` and `core-registry` contracts name, and advapi32 forwards:
  `secbase.rs`, `audit.rs`, `timezones.rs`, `registry.rs`.
- advapi32 implements the rest: `ansi.rs`, `privname.rs`, `regkey.rs`,
  `text.rs`, `trustee.rs`, `aclentries.rs`, `inheritance.rs`, `tree.rs`,
  `condition.rs`.
- The logic is in `rtl`, tested on the host: `aclinfo` (what an ACL says),
  `condition` (conditional expressions), `textuni` (`IsTextUnicode`),
  `privilege` (names and display names). ntdll's `RtlIsTextUnicode`, of
  another package, is to use `textuni`.

## Behaviour

- **Audit functions** (`AccessCheckAndAuditAlarm`, `Object*AuditAlarm` and
  their forms, 16) always fail with `ERROR_PRIVILEGE_NOT_HELD`: Learn requires
  `SeAuditPrivilege`, which no token here has, and there is no security log.
  They are `stub`.
- **`TokenRestrictedSids`** (class 11) is answered with an empty list, for
  `IsTokenRestricted`.
- **`ImpersonateLoggedOnUser`** takes impersonation tokens. A primary token
  must be duplicated, which needs `TOKEN_DUPLICATE`; the process token is not
  opened with it (D798), so this is `ERROR_ACCESS_DENIED`.
- **`ImpersonateNamedPipeClient`** is a new control of the pipe's server end,
  `FSCTL_PIPE_IMPERSONATE`. Every process of a prefix runs as one user, so the
  thread gets an impersonation token of that user, always at the level
  `SecurityImpersonation`: the level the client asked for is not kept. Before
  the server has read from the pipe it is `ERROR_CANNOT_IMPERSONATE`, which is
  what that error's text says. The errors of a pipe without a client and of
  the client's end are inferred.
- **`GetKernelObjectSecurity`, `SetKernelObjectSecurity`** serve file objects;
  the NT layer keeps no descriptor for other kinds (D844).
- **Explicit entries** (`GetExplicitEntriesFromAcl`,
  `LookupSecurityDescriptorParts`): one allocation holds the array and what it
  points to, as Learn's single `LocalFree` requires. `ACCESS_MODE` holds one
  audit outcome, so an entry that audits both gives two (inferred). Entries
  that allow, deny and audit nothing are left out (inferred). A SID without a
  name is `ERROR_NONE_MAPPED` (inferred).
- **Effective rights and audits** consider the trustee's SID and the groups
  its account is in: Everyone for every account, and for the prefix's user
  also `BUILTIN\Users` and the machine's `None` group (inferred). As Learn
  says, an inherited access-denied entry is `ERROR_INVALID_ACL`, and owner
  rights, privileges and logon groups do not count. Conditional entries and
  those for an object's property are skipped (inferred).
- **`GetInheritanceSource`** compares each inherited entry with the explicit
  ones of the containers above, the nearest first: type, SID (or a CREATOR
  one), rights before or after the generic mapping, and inheritance flags that
  reach that far. The comparison is inferred from Learn's inheritance rules.
  Not found is the generation gap -1, as Learn says.
- **Trees** (`TreeSetNamedSecurityInfo`, `TreeResetNamedSecurityInfo`): the
  root gets the parts as given; each object below is set after its container,
  its inherited entries worked out again, its explicit ones kept or, for a
  reset, dropped with its protection. What is below an object that could not
  be set is left alone. The root's error is the call's; later ones only reach
  the progress function (inferred). A cancelled walk is `ERROR_CANCELLED`
  (inferred). Reparse points are set and not followed (inferred). A tree
  deeper than 512 levels is reported as `ERROR_FILENAME_EXCED_RANGE`.
- **SACLs** in the last two groups are `ERROR_PRIVILEGE_NOT_HELD`, as in
  `GetNamedSecurityInfo` (D844): no token has `SeSecurityPrivilege`.
- **Conditional entries**: `AddConditionalAce` reads the grammar of
  \[MS-DTYP\] 2.5.1.1 and writes the tokens of 2.4.4.17. Learn's page adds the
  rule for `#`. Names and operators ignore case, as ABNF's strings do. The
  access check still skips conditional entries (D1273), so a condition is kept
  and not evaluated. A malformed condition is `ERROR_INVALID_PARAMETER`
  (inferred). On success `ReturnLength` is the ACL's size (inferred; Learn
  only says "the size of the ACL"). Parentheses nest to 128 levels, minwine's
  own limit.
- **Functions without a Learn page** do what their names and their Rtl
  counterparts suggest, all of it inferred:
  `GetStringConditionFromBinary`, `BuildImpersonateTrustee`,
  `BuildImpersonateExplicitAccessWithName`, `IsTokenUntrusted`,
  `IsValidRelativeSecurityDescriptor`, `MakeAbsoluteSD2`.
- **`IsTextUnicode`** applies Learn's list of tests. The factor of the
  statistical test, and that the text is Unicode when it passes a Unicode test
  and no "not Unicode" one, are inferred.
- **Privilege names** come from the table of D798; display names are Learn's
  "User Right" texts, in English for every thread language.
- **Time zones** are those the registry describes. A new prefix has none, so
  `EnumDynamicTimeZoneInformation` ends at once.

## Left out: waiting for package P05

`DuplicateToken`, `DuplicateTokenEx`, `SetTokenInformation`,
`PrivilegeCheck`, `AdjustTokenGroups`, `CreateRestrictedToken`,
`ImpersonateAnonymousToken`, `AccessCheckByType`,
`AccessCheckByTypeResultList`: each is one NT call that P05 builds
(`NtDuplicateToken`, `NtSetInformationToken`, `NtPrivilegeCheck`,
`NtAdjustGroupsToken`, `NtFilterToken`, `NtImpersonateAnonymousToken`,
`NtAccessCheckByType*`). They are not exported, so a program that looks for
them is told so.

## What `TOKEN_ALL_ACCESS` would need

Programs open their own token with `TOKEN_ALL_ACCESS`, which D798 refuses.
This entry does not change that. Granting it needs an amending decision, the
NT layer's access check for tokens to grant a process its own token's other
rights, and P05's calls behind those rights, or programs would get a handle
whose every use fails.
