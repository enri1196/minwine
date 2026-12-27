# D274. M9 Task 13: bootstrap details settled in implementation (amends D271)

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D1301
- **Superseded by:** —

**Decision.** Five points of D271 are settled as follows while implementing
`runtime::children` and `nt_layer::inherit`; the rest of D271 stands.

1. **One descriptor per object, shared by its handles.** D271 refused a
   descriptor index used by two records. Two inheritable handles to one file
   object or one section (duplicates) must stay one object in the child, so
   they share one index: the exporter gives each object one descriptor, and
   the decoder requires every record naming an index to describe the same
   object (identical kind and fields); the importer builds one object per
   index. Every descriptor sent must be named by a record, or be index 0 (the
   metadata) or 1 (the arena).
2. **The arena is descriptor 1.** The family section's index must be 1, and the
   exporter places the arena there; record indices start at 2.
3. **Known sections carry the critical flag.** A known tag whose critical bit is
   clear is malformed (all version-1 sections are critical); only unknown
   non-critical tags are skipped.
4. **The file record's event.** After the host name, a file record carries the
   event's slot and generation and a `u32` flag (1: present). An asynchronous
   file has exactly one event and a synchronous one none, with slot and
   generation 0.
5. **`OBJ_INHERIT` on `NtCreateFile`.** The NT layer now records `OBJ_INHERIT`
   from a file create's object attributes in the handle entry (kernelbase's
   `CreateFile` already passes it for `bInheritHandle`); before, a file handle
   was never inheritable. Events, mutexes, semaphores, sections and ports
   already recorded it.

Recorded 2026-11-12 from the tests `runtime::children::tests` (a corrupted
byte that changed nothing showed the unused event fields of point 4; a cleared
critical flag was accepted before point 3) and `runtime/tests/bootstrap.rs` (a
file created with `OBJ_INHERIT` was missing in the child before point 5).
