# D311. Registry commits skip the file check while the shared sequence and files generation stand (amends D304)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A commit's catch-up (D304 "Commits", step 2) no longer looks
up `<hive>.hive` and `<hive>.log` by path, or rereads the journal header,
when two things are unchanged since the process last found its files
current: the hive's published sequence, and a new per-hive **files
generation** in `registry/shared` (offset 76 + 64·h, a `u32` in the slot's
unused bytes). Every replacement of a hive's files raises the generation
under the hive's exclusive lock: the checkpoint's rename of `<hive>.hive`,
its rename of the new journal, and recovery's replacement of the journal of
an interrupted checkpoint. The commit still takes the in-process mutex and
the exclusive OFD lock, and still `fstat`s the journal it holds. When the
journal is longer than the process's position (a record written by a process
that died before publishing it, or a torn tail), it reads the header and
applies or cuts as before. D304's guarantees do not change: a commit is in
the journal and published when the call returns, no update is lost, and
recovery is unchanged.

## Why it holds

- Files are replaced only under the exclusive lock, and every minwine of
  this format replaces them either in a checkpoint, after the commit that
  triggered it has published its sequence, or when repairing an interrupted
  checkpoint. A process whose sequence equals the published one has
  therefore seen every replacement since its last look, or loaded after it.
- The generation covers what the sequence argument does not: a checkpoint
  written without a commit (`Hive::write_checkpoint`, the tests' hook) and
  the journal replaced by a repair. A build that predates the generation
  never raises it. Its replacements are still covered by the sequence
  argument, and the page's layout and version stay as they were, so the two
  builds can share a prefix.
- Reads already relied on the sequence alone (D304 "Reads").

## A fix found on the way

A process that caught up, without the exclusive lock, between an interrupted
checkpoint's two renames held the new checkpoint with the old journal. Its
next commit appended to that old journal, and the next process to load
discarded the record, because the checkpoint was newer than the journal's
base. That was a lost update. Such a state is now marked, and the next
commit loads again with the exclusive lock, which replaces the journal
first. The test is
`a_process_that_caught_up_between_a_checkpoint_s_renames_loses_no_commit`
in `crates/registry/tests/prefix.rs`.

## Measured

The `registry-set` workload (one `RegSetValueExW` of a changing `REG_DWORD`)
took 3,873 ns per operation under minwine against 2,625 under Wine 11.21 on
2026-11-15 (`cargo xtask bench --engines minwine,wine --samples 10
registry-set`). The commit alone took about 2,150 ns, and a third of that
was the two path `stat`s, the header `pread` and their path allocations.
The same change set made other cuts that need no decision: kernelbase's
`RegSetValueExW` and `RegFlushKey` no longer ask for the handle's tags (one
NT call fewer), the NT layer answers `KeyHandleTagsInformation` without
building the key's whole view, and CRC-32C goes eight bytes at a time.
After them, the same command gave 1,768 ns against Wine's 2,573. A run of
the four registry workloads (`target/bench/77695a50299b-dirty/cachyos-pc/
1794748897827077428-498757`) gave `registry-set` 1,698 against 2,720,
`registry-query` 1,171 against 8,375, `registry-enum` 904 against 2,823 and
`registry-hkcr` 2,438 against 8,493 ns per operation (medians of 10
samples). Three of that run's ten `registry-set` samples were slower (2,359
to 4,724 ns) while other builds ran on the host. A commit that passes the
checkpoint threshold `fsync`s under the lock, and that is the likely cause.

## Rules out

- A server process or an in-memory registry with lazy saves: commits stay in
  the journal before they return (D304).
- Trusting the cached files on the sequence alone when this build replaces
  files without a commit.
