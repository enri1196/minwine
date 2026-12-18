# D969. Export names are not validated when an image is mapped (amends D20)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`pe::exports` no longer fails an image because of its export names. A
name pointer whose string is not a name is left out of the name table:
empty, not printable ASCII, unterminated, or longer than D20's 4,096 bytes.
Its ordinal stays exported. When two pointers give the same name, the
first one in the table keeps it. A DLL name (`Name`) that is not a name
reads as empty. A forwarder string that is malformed is still
`PeError::BadName`, because a forwarder must resolve. This replaces the part
of D20 that refused such images.

## Context

`PsPcSdkAppMgr.exe` (D968) exports 116 names. The packer zeroed 13 of their
name pointers' strings, so the names are empty strings. minwine refused
the image with `name at 0xe2946 is malformed` (run am6 in
`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`).

## Why

Windows' loader does not check export names when it maps an image. Names
are compared only when `GetProcAddress` or an import binding searches the
table. An empty or garbled name then simply never matches. This rule is
inferred from the program loading on Windows; it was not observed
separately.

## Consequences

- `GetProcAddress` and import binding never find a name that was left out.
  On Windows a binary search over a table with garbled entries could
  behave differently for neighbouring names. minwine's table is a map, so
  every valid name stays findable. This is a difference, and no program is
  known to depend on it.
- Tests: `pe`'s `export_names_that_are_no_names_are_left_out` and the
  forwarder case of the export tests.
