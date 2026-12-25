# D802. M11: SDDL, BuildSecurityDescriptor and the token as native run 48656215886 showed them; CreateWellKnownSid and CopySid (amends D793, D794)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D806, D1169
- **Superseded by:** —

**Decision.** `m11_security_probe` ran on Windows in native run
48656215886 (`docs/m11-evidence/steam-layer/run-48656215886/`). Where
its lines differed from minwine's, minwine now follows Windows. Two
exceptions are where the runner is not a model for minwine: its token was
an elevated administrator's, and minwine has no logon session. Those
parts model a standard user and are labelled inferred.

Now that `CreateWellKnownSid` exists, the probe runs to its end under
minwine. Every `sddl.*` and `build.*` line, and every byte dump of a
descriptor without a machine SID, is then the same as Windows'. The token
lines differ only as the next section says.

## SDDL (amends D793)

`ConvertStringSecurityDescriptorToSecurityDescriptorW/A`
(`crates/rtl/src/sddl.rs`, `guest-dlls/advapi32/src/security.rs`).

Observed and now followed:

- **Spaces.** `"D: (A;;GA;;;SY)"` gives the same descriptor as without
  the space. Skipping spaces wherever else a token starts or ends is
  inferred.
- **Lowercase aliases.** `"sy"` is LocalSystem. SID aliases match in
  either case. Rights, ACE types and flags stay as Learn writes them
  (inferred).
- **Object ACEs.**
  - `"D:(OA;;CR;<guid>;;WD)"` gives an `ACCESS_ALLOWED_OBJECT_ACE` (type
    5) of 40 bytes: the mask, the flags word with `ACE_OBJECT_TYPE_PRESENT`,
    the GUID, then the SID.
  - Its ACL has revision 4 (`ACL_REVISION_DS`).
  - `OD`, `OU` and `OL` (types 6, 7, 8) take the same layout, and an
    inherited-object GUID adds `ACE_INHERITED_OBJECT_TYPE_PRESENT` and 16
    bytes (inferred from `winnt.h`'s layout).
  - A GUID field on a non-object ACE, or a malformed GUID, is
    `ERROR_INVALID_ACL` (inferred).
- **Errors.** In each case the size argument is set to 0. A wrong
  revision (1305) leaves it untouched.

  | String | Windows' error |
  |---|---|
  | `X:` (unknown part) | 87 `ERROR_INVALID_PARAMETER` |
  | a part twice | 87 |
  | an ACE with five fields | 87 |
  | an ACE without `)` | 1336 `ERROR_INVALID_ACL` |
  | an unknown right (`QQ`) | 1336 |
  | an unknown ACE type (`Z`) | 1804 `ERROR_INVALID_DATATYPE` |
  | a malformed SID (`S-2-5`) | 1337 `ERROR_INVALID_SID` |
  | an unknown alias (`ZZ`) | 1337 |
  | a domain's alias (`DA`) on a machine in no domain | 1337 |

  D793 gave 87 for all of them and 1332 for the domain alias. Unknown ACE
  flags are `ERROR_INVALID_ACL` (inferred).

## BuildSecurityDescriptor (amends D794)

`crates/rtl/src/secdesc.rs`. D794's merge order, ACE sizes, the old
descriptor's ACEs and the part offsets all matched Windows in the run's
13 cases. One thing differed: the control word. Windows' was
`SE_SELF_RELATIVE | SE_SACL_PRESENT | SE_DACL_PRESENT` (`0x8014`) in
every case:

- the SACL is present, NULL (offset 0), when the old descriptor has none;
- the old descriptor's `SE_DACL_PROTECTED` and `SE_DACL_AUTO_INHERITED`
  are not kept.

minwine now writes that control word.

## The token (amends D794)

`NtQueryInformationToken` (`crates/nt-layer/src/tokens.rs`) now answers
`TokenOwner` (4), `TokenPrimaryGroup` (5) and `TokenDefaultDacl` (6). The
layouts are `winnt.h`'s, as typed `abi_struct!` layouts
(`TokenOwner`, `TokenPrimaryGroup`, `TokenDefaultDacl` in
`nt_types::abi`): a pointer, then what it points to.

What the run's token showed, and what minwine does:

| Class | Windows (runner) | minwine |
|---|---|---|
| owner | BUILTIN\Administrators | the user |
| primary group | the user's domain's RID 513 | the same |
| default DACL | Administrators GENERIC_ALL, SYSTEM GENERIC_ALL, the logon SID GENERIC_READ \| GENERIC_EXECUTE | the user GENERIC_ALL, SYSTEM GENERIC_ALL |

- The runner's token was an elevated administrator's (owner
  Administrators). The user chose that minwine's token model a standard,
  non-elevated user (slice 7 answers). A standard user's token has the
  user as owner and in Administrators' place in the default DACL. This is
  **inferred** from the administrator's token, not observed.
- The primary group is observed: the user's own domain's RID 513, the
  "None" group of a computer in no domain.
- The logon SID (`S-1-5-5-0-…`) is left out, because minwine's token has
  no logon session (`limit token-logon-sid`). D794's group list leaves it
  out too.

## CreateWellKnownSid and CopySid

`guest-dlls/kernelbase/src/security.rs`; advapi32 forwards to them, as
Windows' does through the API sets.

**`CreateWellKnownSid`:**

- It gives the SID of a `WELL_KNOWN_SID_TYPE` from 0 to 71 (`winnt.h`'s
  values; the SIDs are Learn's "Well-known SIDs"; table in
  `rtl::sid::well_known`).
- `WinLogonIdsSid` (21) has no fixed SID and is refused. So are the types
  from 72 on, which minwine does not list (`limit well-known-sid-types`).
- A domain account (types 38–50) puts its RID after `DomainSid`'s
  sub-authorities. A NULL `DomainSid` is the computer's account domain
  (Learn); for minwine that is the prefix user's SID without its RID
  (D794).
- A `*cbSid` too small is `ERROR_INSUFFICIENT_BUFFER` with the size
  needed (Learn).
- An unknown type, a NULL `cbSid` and a `DomainSid` that is not valid are
  `ERROR_INVALID_PARAMETER` (inferred).

**`CopySid`:** copies the source's bytes when they fit, and gives
`ERROR_INSUFFICIENT_BUFFER` otherwise (Learn). A source that is not a
valid SID is `ERROR_INVALID_SID` (inferred).

## Tests

- `m11_security_gaps` checks the SDDL behaviour and errors, the token's
  owner, group and default DACL, and `CreateWellKnownSid`.
- The rtl unit tests check Windows' bytes for `sddl.spaces` and the
  object ACE's layout.
- `m11_security_probe` under minwine matches Windows' lines but for the
  token's owner and default DACL, as above.
- The next native run adds the probe's comparisons that
  `CreateWellKnownSid` unblocked (`build.*` were already printed on
  Windows) and the well-known SIDs' relations.
