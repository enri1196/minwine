# D1300. Token objects, object directories, symbolic links and private namespaces

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1301, D1327, D1401, D1417
- **Superseded by:** —

Package P05 of the base API plan gives the NT layer real token objects and a
real object namespace, with the calls that make and change them: numbers 220
to 228 (`crates/nt-layer/src/tokens`) and 229 to 237
(`crates/nt-layer/src/base`). kernel32 gets private namespaces, boundary
descriptors and `CheckTokenMembershipEx`. Decided by the agent building the
package, and flagged for review in the pull request.

## Sources

Prototypes and structures are phnt's and the SDK's; behaviour is Microsoft
Learn's pages of the Win32 forms (`DuplicateTokenEx`, `CreateRestrictedToken`,
`AdjustTokenGroups`, `SetTokenInformation`, `PrivilegeCheck`,
`AccessCheckByType`, `CreatePrivateNamespace`, "Object Namespaces") and the
native run 48656215886 (D802) for the token's contents. No Wine or ReactOS
source was opened. What these do not say is marked *inferred*; the programs
`m11_b_p05_*` print the rules that can be seen from outside as `observe`
lines, for a native run.

## Tokens

- A token is an object of its own (`TokenObject`): user, groups, privileges,
  owner, primary group, default DACL, restricting SIDs, session, integrity,
  and a `ModifiedId` that a change renews. The process has one, a thread that
  impersonates has another; a handle keeps its token alive. This replaces
  D909's impersonation level on the thread, and `NtImpersonateThread` now
  gives a copy of the token.
- **Rights.** A program opens its own token with every right, so
  `OpenProcessToken(TOKEN_ALL_ACCESS)` works (amends D798). Another process's
  token opens without the rights that change it: the change would not reach
  that process (`limit token-adjust-own`).
- **Contents.** The user and groups of native run 48656215886, now with the
  logon SID (amends D802; the default DACL still has no entry for it, `limit
  token-logon-sid`). An elevated token (D1138) keeps the standard user's five
  privileges (`limit elevated-privileges`).
- **Lowering only.** `NtSetInformationToken` lowers the integrity level; a
  higher one is `STATUS_PRIVILEGE_NOT_HELD`, as it needs SeTcbPrivilege, like
  the session. `NtFilterToken` disables SIDs, deletes privileges and adds
  restricting SIDs; access checks then ask twice, once with those. A restricted
  token filtered again keeps the SIDs in both lists (Learn). With none in both
  it stays restricted, and nothing passes the second check; and one restricted
  for every access does not become write-restricted (both *inferred*: a filter
  gives nothing its token lacked). What that rule does not cover is a deny entry
  for a restricting SID that the second list dropped: Learn's intersection no
  longer has the SID, so the entry denies nothing there.
- **`NtPrivilegeCheck`** answers for a `TOKEN_QUERY` handle, which D1273 and
  D1274 lacked: ntdll's private-object functions and `RtlCheckTokenMembership`
  ask it, and `RtlNewInstanceSecurityObject` compares `TokenStatistics`.
  `CheckTokenMembership` takes impersonation tokens (amends D738 item 12 and
  D794).
- *Inferred:* the order and attributes of the group list; `TokenSource`
  "User32"; mandatory policy 3; the dynamic charge; what the anonymous token
  holds and its level; that `NtPrivilegeCheck` takes a primary token; a short
  buffer to set is `STATUS_INFO_LENGTH_MISMATCH`; which rights a
  write-restricted token checks twice; at most 1,024 object types; granted
  rights 0 in a denied entry of a result list; `NtAdjustGroupsToken` with
  neither a state nor a reset is `STATUS_INVALID_PARAMETER`; two tokens are
  equal whatever the order of their groups.

## Names

- **Directories.** `\`, `\BaseNamedObjects`, `\Sessions`, `\Sessions\1` and
  `\Sessions\1\BaseNamedObjects` exist, with the links `Global` and `Local` in
  the two of named objects; `\KnownDlls` stays D984's (amended: a program can
  make directories and links now). A program makes objects in the two of named
  objects and in its own directories. To open another name directly in the root
  stays `STATUS_NOT_IMPLEMENTED`, so that the gap shows; this holds only there. A
  name below one of those is `STATUS_OBJECT_PATH_NOT_FOUND`, and one that Windows
  has in the directories of named objects and minwine does not (`GLOBALROOT`) is
  `STATUS_OBJECT_NAME_NOT_FOUND`.
- **A name in use**, by an object of any type in any process of the family, a
  directory or link included, is `STATUS_OBJECT_NAME_COLLISION` to create without
  `OBJ_OPENIF`, and `STATUS_OBJECT_TYPE_MISMATCH` with it when the type is
  another one (*inferred* for a directory).
- **One name resolver.** Events, mutants, semaphores, timers, sections, jobs,
  completion ports, keyed events and shared GPU objects all find their full
  name through `base::names`, which follows a root handle, directories and
  links. A name with a root directory works for each.
- **Lifetime.** A directory or a link is there while any process of the family
  has a handle to it. The family's catalog knows it by an event under its name
  that carries a mark, so a name is one object of one type for every process,
  and is made by exactly one of those that try at once. A link's name and target
  have 300 units together (`limit link-length`). A listing shows this process's
  objects (`limit directory-listing`).
- **Instances.** What is in a directory or namespace is kept by the instance,
  not by its path: one that was closed everywhere and is made again is empty,
  while handles to objects of the old one keep working (*inferred*). The
  family's catalog has them under the instance alone, so neither the
  directory's path nor its instance takes room from their names.
- **A root directory's handle** needs no right for an object to be found or made
  under it.
- **Permanent objects** need SeCreatePermanentPrivilege, which no user has:
  `OBJ_PERMANENT`, `NtMakePermanentObject` and the directory flags for it are
  `STATUS_PRIVILEGE_NOT_HELD`. `NtMakeTemporaryObject` succeeds with `DELETE`,
  as every object already is temporary. `NtSetInformationSymbolicLink` is
  `STATUS_PRIVILEGE_NOT_HELD`. A shadow directory is `STATUS_NOT_IMPLEMENTED`.
- **Private namespaces** are unnamed directories found by their boundary: its
  name, SIDs and integrity label. The caller must have the SIDs and at least
  the level, else `STATUS_ACCESS_DENIED`. kernel32 keeps the aliases, and an
  object name `alias\x` is opened under the namespace's handle. kernel32's own
  job objects do not take an alias (`limit job-alias`). A destroyed namespace is
  not found by its boundary any more, and stays usable by the handles there are.
- **`NtCompareObjects`** compares objects, not names: a handle duplicated or
  inherited is the same object, two opens of one device or file are two.
- *Inferred:* the rights of the system directories (`DIRECTORY_ALL_ACCESS` is
  refused, creating in `\` is `STATUS_ACCESS_DENIED`); 32 links in one name,
  then `STATUS_OBJECT_NAME_INVALID`; an empty link target is
  `STATUS_INVALID_PARAMETER`; a link named `\` is
  `STATUS_OBJECT_TYPE_MISMATCH`; a missing namespace is
  `STATUS_OBJECT_NAME_NOT_FOUND`; `NtDeletePrivateNamespace` needs `DELETE` and
  succeeds a second time;
  an alias is compared exactly, used once in a process
  (`ERROR_ALREADY_EXISTS`), and has no backslash.

## What this rules out

A security descriptor given to a token, directory, link or namespace is not
kept: there is no security boundary (D89), and nothing asks for it back.
