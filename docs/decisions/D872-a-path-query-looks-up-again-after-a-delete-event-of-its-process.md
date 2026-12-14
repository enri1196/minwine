# D872. A path query looks up again after a delete event of its process (amends D867)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtQueryAttributesFile` and `NtQueryFullAttributesFile` record, under the NT-layer lock and before their unlocked host lookup (D867), a process-local count of delete events kept by the process's share catalog membership. A delete event is a delete disposition set or cleared (classic or POSIX), a delete-on-close file object's close, or a pending delete carried out (a name unlinked). Each is counted under the catalog lock, in the same locked step as the change. When the query takes the lock again, its catalog check compares the count, read under the catalog lock. If the count is unchanged, the query ends as D867 decided. If it moved, the query repeats `Vfs::stat_sparse` under the NT-layer lock and answers from that lookup (its error status when the name is gone), then runs the catalog check as before.

**The race it closes.** Thread B of a process holds a file whose delete is pending. Thread A queries the file's name. A's unlocked lookup finds the host file. B then closes its handle under the NT-layer lock: `Locked::release` unlinks the name and frees the catalog entry. A's catalog check finds no entry and A returns `STATUS_SUCCESS` with the attributes of a file that no longer has the name. Windows can answer only `STATUS_DELETE_PENDING`, before the close, or `STATUS_OBJECT_NAME_NOT_FOUND`, after it (D292 rule 5). A variant with the same cause: A's lookup finds `a.txt` (inode I), B renames I to `c.txt` and sets its disposition, and A answers `STATUS_DELETE_PENDING` for `a.txt`, a name that never named a pending file. Before D867 the lookup and the check ran under one lock, so threads of one process could not see either. With this decision each case counts a delete event between the lookup and the check, the query looks the name up again, and it answers `STATUS_OBJECT_NAME_NOT_FOUND`.

**Where the count moves** (`crates/nt-layer/src/share.rs`):

- `Rec::dispose`: a disposition set (classic or POSIX) or cleared;
- `Locked::release`: a delete-on-close record closing (the delete becomes pending), a POSIX setter's close unlinking the name, and the last record's close unlinking a name with a pending delete. `release` runs for a close (`Rec::close`), the process's exit (`Catalog::leave`), and the sweep of a dead member (`reap`, from `sweep_entry`, `sweep_all` and `repair`);
- `Locked::repair`: an entry with a pending delete and no records left, unlinked after a member died holding the lock.

The catalog's `unlink_name` is the only place the NT layer unlinks a name for a pending delete. The counter is an `AtomicU64` field of `Catalog`, this process's membership. It is not in the shared map, so the catalog's layout does not change. A query made before the process had a catalog records 0, and a catalog made later counts from 0.

**Renames are not counted.** A rename alone does not change what the catalog says about a file: the entry follows the inode, and the recorded name follows the rename (D295). A rename between the lookup and the check therefore leaves an answer that was right when the lookup ran. A rename can produce a wrong answer only together with a disposition set, a close or an unlink, and each of those counts.

**Why the check reads the count under the catalog lock.** Every count is made under the catalog lock, with its change. A check that reads an unchanged count under that lock knows that no in-process delete event came between the lookup and the check. This holds even for a record dropped outside the NT-layer lock, such as the last reference of a file object held by a blocking operation. The repeated lookup runs under the NT-layer lock, as every lookup did before D867.

**Consequences.**

- The common case is unchanged: one unlocked lookup and one catalog lock, the same statuses in the same order, and nothing written on failure. A missing name still ends at the unlocked lookup.
- A query that overlaps a delete event of its process makes its host lookup a second time, under the NT-layer lock. Delete events are rare next to path queries.
- A new test, `a_delete_event_during_a_path_query_repeats_its_lookup` (`crates/nt-layer/src/tests/m9_share.rs`), covers each case between the lookup and the check: a close carrying out a delete marked before the lookup (also with no catalog at the lookup), a disposition set, a rename followed by a disposition, a rename alone, and no event at all. Without the comparison its first case answers `STATUS_SUCCESS`.

**Rules out.** Answering a path query from a host lookup that a delete event of its own process overtook, and moving the share catalog's layout for this. Another process sharing the prefix can still close or delete between the lookup and the check, through the shared catalog. That window predates D867 (it existed under one lock too) and is not decided here.
