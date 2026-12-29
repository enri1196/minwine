# D1401. Tokens, security descriptors and objects corrected by the native run

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1417, D1421, D1429
- **Superseded by:** —

What native run 51923981536 (Windows Server 2025, build 26100,
`docs/m11-evidence/base-api-waves/r1`) shows of packages P02, P05 and P08
replaces the rules D1273, D1274, D1281, D1282, D1300 and D1301 inferred, took
from Learn or knew only from Wine. It also amends D793, D844 and D909. Decided by
the agent that compared the run, and flagged for review in the pull request.

The sources are the probe `m11_waves_token_probe` (sections `lists`,
`conditions`, `entries` and the others) and the programs `m11_b_p02_*`,
`m11_b_p05_*` and `m11_b_p08_*`. *Inferred* marks what the run does not show.
The runner's token was an elevated administrator's. What follows from that
(elevation 1, more privileges, a session that may be changed) is not copied:
minwine's programs run as a desktop user.

## Conditional entries (amends D793, D909, D1281, D1282)

- A descriptor string may have `XA`, `XD`, `XU` and `ZA` entries. The run shows
  `XA` and `XD`; the other two are \[MS-DTYP\] 2.5.1.1's. The text written back
  has every operand of an operator in parentheses, prefixes in upper case and
  hexadecimal digits in lower case. A malformed condition is `ERROR_INVALID_ACL`,
  there and in `AddConditionalAce`.
- The access checks work a condition out. An allow entry grants only when it
  holds; a deny entry denies unless it does not hold, so an undecided one denies.
  `Member_of` asks the token's groups. No token has claims, so a comparison is
  never decided, and nothing asks for the object's own attributes (`limit
  resource-attributes`).

## The access check (amends D1282, D1300, D1301)

- Generic rights in an entry are not mapped: they are rights of their own, and
  `MAXIMUM_ALLOWED` gives them back.
- A desired access of 0 is denied, and so is `MAXIMUM_ALLOWED` that ends with
  no right.
- `AccessCheckByTypeResultList` gives, for each type denied, the part of the
  access that would be granted. D1300 inferred 0.
- The mandatory policy leaves the rights of the mapping's other generic rights,
  `READ_CONTROL` and `SYNCHRONIZE` among them.
- A NULL descriptor is an error, not a fault.

## Entries by trustee (amends D844, D1281, D1282)

- `SetEntriesInAcl` keeps the old list's order. New deny entries go before it, new
  allow entries after its last explicit deny entry. Rights are added to every old
  explicit entry of the trustee with the same inheritance flags. The entries of one
  call are not merged with each other. `NOT_USED_ACCESS` is refused.
- `GetEffectiveRightsFromAcl` refuses a list out of the canonical order or with a
  conditional entry (1336) or an object entry (1608). An inherited deny entry is
  accepted: Learn says it is refused.
- `GetAuditedPermissionsFromAcl`: an entry that audits both outcomes counts for
  neither.
- `GetExplicitEntriesFromAcl` leaves inherited entries out.
- `GetTrusteeName` gives a pointer for a SID too, against Learn; that it is
  `ptstrName` is inferred.
- `LookupSecurityDescriptorParts` succeeds for a SID without a name; that the name
  is the SID's string is inferred.

## Tokens (amends D1300)

- `NtFilterToken` with `LUA_TOKEN` makes only a full token a limited one: the
  elevation type of a user with one token stays 1. Flags without a meaning are ignored. A filter that
  leaves no restricting SID in both lists, or that would make a restricted token a
  write-restricted one, is `STATUS_INVALID_PARAMETER`.
- `TokenHasRestrictions` is one byte. `TokenElevation` takes a buffer of exactly
  its size. Class 40 (`TokenIsRestricted`) is `STATUS_INVALID_INFO_CLASS` for a 32-bit
  program.
- `ImpersonateLoggedOnUser` gives the thread any impersonation token as it is, one
  below `SecurityImpersonation` too. `TOKEN_IMPERSONATE` is asked for before the
  token's kind.
- An instance of a pipe that waits for a client is `ERROR_CANNOT_IMPERSONATE`.

## ntdll's functions (amends D1273, D1274)

- `RtlMapSecurityErrorToNtStatus`, `RtlIsElevatedRid`, `RtlSidHashInitialize` with
  `RtlSidHashLookup`, and `RtlTestProtectedAccess` follow the values the run printed
  for every code, RID, SID and pair of signers it asked for. D1274's rules for the
  four are gone, and a hash is now Windows' own.
- A second integrity label of a boundary descriptor is `STATUS_DUPLICATE_OBJECTID`,
  before its SID is looked at.
- `RtlAddMandatoryAce`'s argument order, phnt's, is confirmed. It reads the SID last.
- `RtlValidRelativeSecurityDescriptor` requires an owner and a group, not the ACLs.
- `RtlAbsoluteToSelfRelativeSD` of a self-relative descriptor stores the length only
  for a short buffer. `RtlReplaceSidInSd` accepts a shorter new SID; what is replaced
  then is inferred.
- `IsTokenRestricted` leaves the last error alone. `IsValidAcl` sets it, against
  Learn; which value it is, and `IsValidSecurityDescriptor`'s, are inferred.

## Objects (amends D1300, D1301)

- `NtAcquireProcessActivityReference` is `STATUS_ACCESS_DENIED`: Windows gave none,
  not even to an administrator. D1301's reference that holds nothing is gone, and
  so is its record kind 21 in the child bootstrap. The number is not used again.
- A session's notification with a payload is `STATUS_INVALID_PARAMETER_6`. An unknown
  directory flag is `STATUS_INVALID_PARAMETER_5`.
- An alias used twice is `ERROR_DUP_NAME`. Opening a private namespace there is none
  of is `STATUS_OBJECT_PATH_NOT_FOUND`.
- Resuming with a state change object that holds no suspension is
  `STATUS_INVALID_PARAMETER`. An unknown action on a thread does nothing and
  succeeds; that it is refused for a process is inferred.
- `EaSize` is the length of the attributes' list, 0x28 for the run's two. The run
  does not tell this from other sums (inferred). A NULL list is
  `STATUS_INVALID_USER_BUFFER`.
- `STATUS_FILE_CLOSED` is `ERROR_HANDLE_EOF`.
- An audit call with an answer for each type needs types
  (`ERROR_INVALID_PARAMETER`). A close or delete whose opening asked for no audit
  succeeds.

## Differences that stay

`SetFileSecurity` on a symbolic link succeeds on Windows. Linux keeps no user xattr on
a link, so it stays `ERROR_NOT_SUPPORTED` (D1282).

A descriptor string with a condition, and `AddConditionalAce` with a `SID()`, leave the
last error 0 on success on Windows. minwine leaves it as it was.

## Not confirmed

The run does not settle what follows. The programs ended early on Windows, or did
not print it:

- `m11_b_p08_tree` ended with heap corruption. The program gave
  `FreeInheritedFromArray` entries it had not filled in; that this was the cause is
  not proven. The rules of the tree calls stay unconfirmed.
- `m11_b_p02_sd_checks` ended in `RtlAddSIDToBoundaryDescriptor` with a NULL
  descriptor, the program's fault. What stood after it is unconfirmed.
- `m11_b_p05_calls` was not run, and the atom checks had no window station.
- The programs named their objects in session 1's directory, which was not there, so the
  races for directories, links and events, their inheritance, and most rules of names
  stay unconfirmed. The programs now ask for their own session's names.
- `CreatePrivateNamespace` with a security descriptor failed on Windows with an error
  that was not printed.
