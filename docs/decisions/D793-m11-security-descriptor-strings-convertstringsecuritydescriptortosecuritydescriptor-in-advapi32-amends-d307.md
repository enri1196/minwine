# D793. M11: security descriptor strings, ConvertStringSecurityDescriptorToSecurityDescriptor in advapi32 (amends D307)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D802, D951, D1331
- **Superseded by:** —

**Decision.** advapi32 exports
`ConvertStringSecurityDescriptorToSecurityDescriptorW` and its A form
(`guest-dlls/advapi32/src/security.rs`). Each turns a security
descriptor string (SDDL) into a self-relative security descriptor in
`LocalAlloc` memory, which the caller frees with `LocalFree` (Learn).

Both God of War games reach it through their crash client
(`crs-client.dll`), with the string

    D:(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)

which stood between them and their next import (D791 "Where the games
stop"). On Windows the function lives in sechost.dll, and advapi32
forwards to it. Minwine has no sechost, so advapi32 holds it, as D307
places advapi32's own families.

## What it takes

The grammar is Learn's "Security Descriptor String Format", "ACE
Strings" and "SID Strings". The logic is in `rtl::sddl`, tested on the
host. It covers:

- `O:` and `G:` SIDs;
- `D:` and `S:` with the flags `P`, `AI` and `AR`;
- `NO_ACCESS_CONTROL`, which gives a NULL ACL (the part present, offset
  0);
- ACEs of types `A`, `D`, `AU`, `AL` and `ML`, with the seven inheritance
  and audit flags;
- rights as Learn's two-letter names, in hex or in decimal;
- SIDs as `S-1-…` strings, or as the aliases that need no domain (`SY`,
  `BA`, `WD`, `AC`, `ME`, and so on).

`SDDL_REVISION_1` is the only revision; any other is
`ERROR_UNKNOWN_REVISION` (Learn).

## What it leaves out (`limit sddl`)

Each is refused, never guessed:

- object ACEs (a GUID field set), conditional ACEs and resource
  attributes: `ERROR_INVALID_PARAMETER`;
- the aliases of a domain's SIDs (`DA`, `DU`, `LA`, …), which need a
  domain minwine does not have: `ERROR_NONE_MAPPED`.

## Inferred, not observed

- **The order of the parts after the header:** SACL, DACL, owner, group.
  This is the layout `RtlMakeSelfRelativeSD` is described to produce. A
  program reads the parts through the header's offsets, so the order
  matters only to one that compares bytes.
- **The error codes for a malformed string:** `ERROR_INVALID_PARAMETER`
  for syntax, `ERROR_NONE_MAPPED` for an alias.
- **The mask of an `ML` ACE with empty rights:** 0.

A native run of the crash client's string through the function, dumping
the bytes, would settle the first and third.

## Tests

`rtl::sddl` builds:

- the crash client's string, checked byte for byte against the
  `winnt.h` layouts;
- a string with owner, group and flags;
- a NULL DACL, and an empty one;
- the refusals.
