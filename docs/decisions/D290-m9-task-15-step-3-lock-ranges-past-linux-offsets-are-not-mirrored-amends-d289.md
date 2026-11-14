# D290. M9 Task 15 step 3: lock ranges past Linux offsets are not mirrored (amends D289)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The part of a byte-range lock at or past offset 2^63 − 1 is not
mirrored on the lock description (D289): a lock `[o, o + l)` is mirrored as
`[o, min(o + l, 2^63 − 1))`, and not at all when that is empty. D289 mirrored a
range reaching past the Linux offsets to their end and a range starting past
them as the last Linux byte. Within a process the table still decides every
range exactly (D288 rule 5); across processes, locks at and above 2^63 − 1 are
not coordinated (a recorded difference, replacing D289's "conflict across
processes").

**Why.** Writing the code showed that D289's collapse is wrong within one
process as well: two file objects of a process have two lock descriptions, so
two distinct ranges above 2^63 that the table grants (`ex-h2-8000-1-plus-1 0`,
D288) met on the last Linux byte and the kernel refused the second. The kernel
cannot say whether a refusal came from the process's own description or from
another process's, so the collapse cannot be corrected afterwards. No read or
write reaches those bytes (a Linux file ends before 2^63 − 1), so the checks of
D288 rule 7 lose nothing; only lock-against-lock conflicts above 2^63 − 1
between processes are lost. The whole-file idiom (`[0, 2^64 − 1)`) is still
mirrored up to 2^63 − 1, so it stops every read and write of another process.

**Also recorded here** (behaviour the code settles, not new choices):

- A file object whose lock description cannot be made (no reopen mode the
  file allows), or whose file system refuses OFD locks, keeps its locks within
  the process; an error of the query of a read or write is no conflict (D289).
- A write-only lock description mirrors shared locks as write locks (D289), so
  another file object of the same process that shares the range, or reads it,
  is refused by the kernel too: the difference D289 records for files the user
  can only write reaches within the process.

Amends D289 by header.
