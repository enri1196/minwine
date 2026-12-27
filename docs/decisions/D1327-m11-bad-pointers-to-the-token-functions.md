# D1327. Bad pointers to the token functions

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1326, D1417
- **Superseded by:** —

What a review of package P05 found after it was merged. Decided by the agent
building package P18, and flagged for review in the pull request. It amends
D1300 and D1301.

- **No `PRIVILEGE_SET`.** `NtAccessCheck`, `NtAccessCheckByType` and
  `NtAccessCheckByTypeResultList` with a NULL `PrivilegeSet` are
  `STATUS_ACCESS_VIOLATION` (`ERROR_NOACCESS`), whatever the length and the
  access asked for are, and the length stays as it was. Microsoft Learn marks
  the parameter optional and names no error for a missing one, so this rule is
  *known only from Wine*, as the review saw it there; no Wine source was
  opened. Before, a short length was `STATUS_BUFFER_TOO_SMALL` with the length
  written, and a generic access `STATUS_GENERIC_NOT_MAPPED`. The checks of the
  token come first, as before (inferred).
- **`STATUS_NO_SUCH_LOGON_SESSION`**, which `TokenLinkedToken` gives for a user
  with one token, is `ERROR_NO_SUCH_LOGON_SESSION` (1312): the two names are the
  pair of Microsoft's list.
- **`NtSetInformationToken` from 32-bit code** with a value that cannot be read
  is `STATUS_ACCESS_VIOLATION`, as from 64-bit code.
- **A bad output pointer** of `DuplicateToken`, `DuplicateTokenEx` and
  `CreateRestrictedToken` is `ERROR_NOACCESS` and leaves no handle: the NT call
  stores the handle itself (inferred; before, the function made the handle and
  then faulted).
- **A NULL pointer faults in every build.** In a debug build of the guest DLLs,
  `core::ptr::copy`, `write_bytes` and a slice at NULL panic, which ended the
  process with `STATUS_INTERNAL_ERROR` and nothing said. `guest-common`'s `copy`
  and `fill` call `memmove` and `memset` by name, and `bytes` and `units` read
  the address first. Release builds behave as before.
