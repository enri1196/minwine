# D794. M11: the token's user is the prefix's user SID, and BuildSecurityDescriptor with ACL merging (amends D307, D543, D738)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D802, D844, D1300, D1421
- **Superseded by:** —

**Decision.** The user decided (slice 6 brief): the process token's user
is the prefix's own user SID. That is the SID the registry store already
makes once per prefix (`crates/registry/src/store.rs` `new_sid`):

- it has the form `S-1-5-21-a-b-c-1001`, with random sub-authorities;
- HKEY_USERS' user hive is keyed by it.

This is how Windows does it: one machine SID made at install, and the
first local user gets RID 1001. Every process of a prefix therefore
shows the same user, and the token, HKCU and every security descriptor
minwine builds agree on it. The value is the store's own random one, not
copied from any machine or VM. D738's `limit token-user` is lifted where
it applied.

With it, `BuildExplicitAccessWithNameW/A`, `BuildTrusteeWithNameW/A` and
`BuildSecurityDescriptorW/A` are implemented. Both God of War games'
crash client calls them, and both games now get past this point (see
"How far the games get").

## The token

- **`NtQueryInformationToken(TokenUser)`** (`crates/nt-layer/src/tokens.rs`)
  gives `TOKEN_USER`: a `SID_AND_ATTRIBUTES` with the SID right after it,
  and attributes 0. Learn says the user's attributes are not used. For
  the store's SID that is 16 + 28 bytes. `GetTokenInformation` passes it
  through.
- **`CheckTokenMembership(NULL, sid)`** also answers TRUE for the token's
  user (kernelbase `security.rs`). It reads the user through
  `NtOpenProcessToken`/`NtQueryInformationToken`, as a program would.
- **`EqualSid`, `GetLengthSid` and `IsValidSid`** join the SID helpers in
  kernelbase, and advapi32 forwards to them, as Windows' does through the
  API sets. The test and the crash-client path need them.
- **Not modelled yet:** the token's owner, primary group, logon SID and
  default DACL (classes 4, 5, 6 and the group list). They stay
  `STATUS_NOT_IMPLEMENTED`. `m11_security_probe` prints Windows' owner,
  primary group and default DACL as relations, for a later slice.

## Trustees and BuildSecurityDescriptor

- **`BuildTrusteeWithNameW/A` and `BuildExplicitAccessWithNameW/A`** fill
  the structs as Learn describes:
  - form `TRUSTEE_IS_NAME`, type `TRUSTEE_IS_UNKNOWN`;
  - no multiple trustee;
  - the caller's name pointer kept.

  They use typed `abi_struct!` layouts (`Trustee`, `ExplicitAccess` in
  `nt_types::abi`).
- **A trustee's SID:**
  - a `TRUSTEE_IS_SID` trustee gives its own SID;
  - `CURRENT_USER` (Learn's special name) gives the token's user;
  - any other name is `ERROR_NONE_MAPPED` (`limit trustee-names`), since
    minwine has no account database to look names up in;
  - other forms, and a multiple trustee, are `ERROR_INVALID_PARAMETER`
    (inferred).
- **`BuildSecurityDescriptorW/A`** (advapi32 `security.rs` over
  `rtl::secdesc`) returns a self-relative descriptor in `LocalAlloc`
  memory and its size:
  - the old descriptor may be self-relative or absolute;
  - the owner and group are the trustees' when given, otherwise the old
    descriptor's;
  - the old SACL is copied;
  - the old descriptor's protected, auto-inherited and auto-inherit-request
    bits are kept;
  - the access entries are merged into the old DACL.

  The limits:
  - audit entries are `ERROR_CALL_NOT_IMPLEMENTED` (`limit
    build-sd-audit`);
  - more than 32 access entries in one call is `ERROR_NOT_ENOUGH_MEMORY`
    (`limit build-sd-entries`, a stack bound);
  - `NOT_USED_ACCESS` entries are skipped.

## The merge

What Learn documents (`ACCESS_MODE`, "Order of ACEs in a DACL"):

- **`GRANT_ACCESS`** combines the rights with the trustee's existing
  allowed rights.
- **`SET_ACCESS`** discards the trustee's existing entries.
- **`DENY_ACCESS`** adds to the trustee's denied rights.
- **`REVOKE_ACCESS`** removes the trustee's allow entries.
- **The result keeps canonical order:** explicit deny entries, then
  explicit allow entries, then inherited entries.

What is inferred, not observed:

- **Where new entries go.** They come before the old explicit entries of
  their class. In the crash client's call the user's GENERIC_ALL entry
  therefore comes first, before SYSTEM and ALL APPLICATION PACKAGES.
- **What "existing" covers:**
  - only explicit entries with the same inheritance flags;
  - inherited entries are never changed;
  - `GRANT_ACCESS` leaves the trustee's deny entries alone.
- **A NULL old DACL** counts as an empty one.
- **The part order** is SACL, DACL, owner, group, as D793.
- **The error codes:** `ERROR_INVALID_ACL` for a malformed old ACL,
  `ERROR_INVALID_PARAMETER` for an unknown mode.

## Native evidence wanted

The user has authorised probe runs on the GitHub windows-2025 runner. The
workflow `.github/workflows/m11-steam-windows.yml` runs
`m11_security_probe`, which prints Windows' answers as relations:

- the crash client's `BuildSecurityDescriptorW` result;
- each `ACCESS_MODE` case, including merge, set-replaces, three-entry
  order, the kept owner and group, inherited, NULL and protected old
  DACLs, and an owner trustee;
- `TOKEN_USER`'s layout;
- the token's owner, primary group and default DACL.

Its rule for SIDs: a SID under S-1-5-21 prints as "user",
"domain-<rid>" or "other-domain-<rid>", never in full. The run's evidence
will turn the inferred points above into checks.

## Tests

- `tests/conformance/m11_token_user` (self-checking, no display):
  - TokenUser is `S-1-5-21-a-b-c-1001`, laid out as Learn describes;
  - `HKEY_USERS\<that SID>` opens;
  - `CheckTokenMembership` is TRUE for the user;
  - `BuildExplicitAccessWithNameW` fills a name trustee;
  - `BuildSecurityDescriptorW` over the crash client's descriptor gives a
    self-relative descriptor with the SACL kept and three DACL entries,
    the user's first;
  - another name is `ERROR_NONE_MAPPED`.
- `rtl::secdesc`: the crash client's merge, each mode, no old
  descriptor, the kept owner and protected bit, and refusals.
- `nt_layer::tokens`: TokenUser's layout.
