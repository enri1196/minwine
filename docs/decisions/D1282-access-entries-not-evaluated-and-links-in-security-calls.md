# D1282. Access entries that are not evaluated deny, and security calls do not follow a tree's links (amends D909, D1281)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1284, D1301, D1401, D1417
- **Superseded by:** —

An access control entry the check cannot evaluate no longer counts for
nothing: it denies when it is a deny entry, and grants nothing when it is an
allow entry. `TreeSetNamedSecurityInfo` and `TreeResetNamedSecurityInfo` set
only objects that stand in the tree, never what a link leads to. The rest of
this entry corrects and completes D1281 after its review. Decided by the agent
that built the package P08, and flagged for review in the pull request. Where a
rule says *inferred*, no source states it and a native run should settle it.

## The access check (amends D909)

D909 skipped object, callback and conditional entries. A skipped deny entry
lets a later allow entry grant what it denies. `rtl::access::effect` now says
what each entry does:

| entry | effect | source |
|---|---|---|
| allow, callback (conditional) | nothing | \[MS-DTYP\] 2.4.4.17.3: an UNKNOWN condition does not grant |
| deny, callback (conditional) | denies | the same: an UNKNOWN condition denies |
| allow, object, no object type | grants | Learn: "the same semantics as the plain entry" |
| allow, object, with a type | nothing | the check is given no types |
| deny, object, no object type | denies | Learn, as above |
| deny, object, with a type | denies | inferred: \[MS-DTYP\] 2.5.3.2 looks the type up in the caller's list, and this check has none |

Conditions stay unevaluated: no token carries claims. `AccessCheck`,
`NtAccessCheck` and `GetEffectiveRightsFromAcl` use the same function.
D1281 credits the skip to D1273; the decision was D909.

## Links in a tree (amends D1281)

D1281 said that a tree sets reparse points and does not follow them. The code
opened each by its name, and an open follows the link (D833), so the target got
the descriptor. A host symlink without minwine's mark is worse: it is
transparent (D97, D833), so no query tells it from a directory, and the walk
went on into the host's own folders.

- Every object below the root is opened as itself (`secinfo::open_own`). A link
  key is opened with `REG_OPTION_OPEN_LINK` and gets the parts.
- A link to a file or directory cannot hold a descriptor: descriptors are user
  xattrs, which Linux does not keep on a symlink. It is reported to the progress
  function as failed with `ERROR_NOT_SUPPORTED`, and what it leads to is neither
  changed nor walked. Windows would set the link's own descriptor.
- The same holds for a transparent symlink, and for a folder of the prefix that
  is kept elsewhere, such as `System32`. Programs cannot tell these from plain
  directories: the file id, the listing, the attributes and the object's name
  are the target's. So the NT layer answers it in a private control,
  `FSCTL_MINWINE_OWN_NAME` (0x93404, `docs/abi.md`): whether the last part of the
  name the handle was opened by is the file itself.
- As no link is followed, the walk cannot loop, and no set of visited files is
  kept.
- The root is the object `SetNamedSecurityInfo` sets under that name, so a root
  that is a link is followed (inferred).

## The rest of the tree calls (amends D1281)

- An initial setting that is not one of `ProgressInvokeNever`, `EveryObject`,
  `OnError` and `PrePostError` is `ERROR_INVALID_PARAMETER` (inferred): the
  other two answer a call that has not been made. It is ignored when there is
  no progress function.
- `ProgressRetryOperation` does an object again only after it failed. After a
  success, or before the operation, it changes nothing (inferred).
- A directory or key whose contents cannot be reached is reported as that
  object's failure, with the error. At the root it is the call's result.
  D1281's code passed over two such cases with `ERROR_SUCCESS`.

## Files named to `GetFileSecurity` and `SetFileSecurity`

Learn's "Symbolic Link Effects on File Systems Functions" says that both act on
the symbolic link. They now open the link itself. `GetFileSecurity` gives the
descriptor the link inherits. `SetFileSecurity` is `ERROR_NOT_SUPPORTED`, for
the reason above, instead of changing the target.

## Trustees and explicit entries

- `SetEntriesInAcl` and `BuildSecurityDescriptor` take a trustee of the form
  `TRUSTEE_IS_OBJECTS_AND_SID` and make an object entry, so that what
  `GetExplicitEntriesFromAcl` returns can be given back. Entries merge only
  with entries of the same object types (inferred).
- The deny entries an ACL already has stay before its allow entries, and that
  now includes object and conditional ones.
- `TRUSTEE_IS_OBJECTS_AND_NAME` is still `ERROR_INVALID_PARAMETER`: its types are
  names in a directory's schema, and there is no directory (`limit
  trustee-objects`).
- `GetTrusteeName` is NULL for `TRUSTEE_IS_SID` only, which is all Learn says.
  For the object forms it is `ptstrName`, the pointer to their structure, by
  Learn's `TRUSTEE` page (inferred).
- `GetInheritanceSource` takes a CREATOR OWNER or CREATOR GROUP entry for the
  source of an entry only when that entry is for the object's owner or group.
  D1281's comparison let it stand for any trustee.
- `GetWindowsAccountDomainSid`: Learn lists no error at all. Every error it gives
  here is inferred. A NULL buffer said to be large enough is
  `ERROR_INVALID_PARAMETER`; too small a size is `ERROR_INSUFFICIENT_BUFFER` with
  the size, whatever the buffer.

## Changes to existing behaviour that D1281 does not state

- **A 32-bit query with a NULL buffer and length 0** reaches the 64-bit handler
  with length 0, for every information class translated through `out`
  (`crates/nt-abi/src/wow64/info.rs`). Before, the length grew by the room the
  translation adds, so a short class was answered into no buffer.
- **`TokenGroupsAndPrivileges` (class 13) from a 32-bit program** is
  `STATUS_NOT_IMPLEMENTED`. It was translated as a `TOKEN_GROUPS`, which it is
  not. `TokenRestrictedSids` (11), which is one, was refused and is translated.
- **`RtlNtStatusToDosError`** translates eight more statuses, for every caller:

  | status | Win32 error |
  |---|---|
  | `STATUS_UNKNOWN_REVISION` | 1305 |
  | `STATUS_INVALID_PRIMARY_GROUP` | 1308 |
  | `STATUS_NO_SUCH_PRIVILEGE` | 1313 |
  | `STATUS_BAD_INHERITANCE_ACL` | 1340 |
  | `STATUS_ALLOTTED_SPACE_EXCEEDED` | 1344 |
  | `STATUS_INVALID_GROUP_ATTRIBUTES` | 1345 |
  | `STATUS_BAD_DESCRIPTOR_FORMAT` | 1361 |
  | `STATUS_CANNOT_IMPERSONATE` | 1368 |

## Limits that remain

- An object's inherited entries are worked out from its container's plain ones.
  A container's object and conditional entries, deny entries among them, are not
  passed down.
- Effective rights leave out allow entries that are not evaluated, so they may
  be fewer than Windows gives.
