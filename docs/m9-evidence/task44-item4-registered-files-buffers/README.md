# Task 44 input: registered files and registered buffers for the reactor's I/O

Measured on 2026-11-17 on `feat/full_io_uring` (`7920a8d`), at the user's
request ("it is worth getting some numbers for 3 and 4"). This is item 4 of
the io_uring follow-ups that D360 left open. These are measurements only.
Nothing in minwine changed.

## The question

The reactor (D257) issues each asynchronous read or write as
`IORING_OP_READ`/`WRITE` with:

- the file's descriptor;
- a staging `Vec` owned by the request (`crates/sys/src/uring.rs`, `Op::Read`
  and `Op::Write`: "no SQPOLL, IOPOLL, registered buffers or files").

io_uring offers two features that remove per-operation work:

- **Registered files** (`IORING_REGISTER_FILES`, `IOSQE_FIXED_FILE`) avoid
  looking up the descriptor and taking a file reference on every operation.
- **Registered buffers** (`IORING_REGISTER_BUFFERS`, `READ_FIXED`/
  `WRITE_FIXED`) avoid mapping and pinning the user buffer on every
  operation.

To adopt either, the reactor would need new machinery:

- a file table with slot management as handles open and close;
- a pool of registered staging buffers in place of the per-request `Vec`;
- memory pinned against `RLIMIT_MEMLOCK`.

The host micro-benchmark below bounds what that machinery could buy before
any of it is built.

## Benchmark

`fixedbench.rs` (`fixedbench.Cargo.toml`: `io-uring =0.7.15`, the version of
D360's harness) runs one ring on one thread, with a second idle thread so the
process is multi-threaded, as minwine's is.

- **Operation:** 4 KiB reads or writes at a cycling offset of a 64 KiB file
  whose page cache is warm.
- **Queue depth:** 1 (one `submit_and_wait` per operation, minwine's common
  case) and 32.
- **Variants:** plain; registered file; registered buffer; both. They are
  rotated over the rounds.
- **Files:** one on btrfs (the work tree) and one on tmpfs (`/dev/shm`).
- **Runs:** 8 rounds, twice (`r1.txt`, `r2.txt`), reporting medians.

Host: AMD Ryzen 7 9800X3D, Linux 7.3.4-1-cachyos, rustc 1.97.0, release
build.

## Results (median ns per operation, r1 / r2)

| file, operation, depth | plain | registered file | registered buffer | both |
|---|---|---|---|---|
| btrfs read, 1 | 199.0 / 198.1 | 191.9 / 191.6 | 214.9 / 213.1 | 206.2 / 207.6 |
| btrfs read, 32 | 134.1 / 133.6 | 126.6 / 126.5 | 150.0 / 150.1 | 141.8 / 142.3 |
| btrfs write, 1 | 3,161 / 3,156 | 3,113 / 3,185 | 3,208 / 3,116 | 3,195 / 2,979 |
| btrfs write, 32 | 944 / 905 | 912 / 893 | 944 / 905 | 933 / 945 |
| tmpfs read, 1 | 2,503 / 2,431 | 2,487 / 2,558 | 2,561 / 2,464 | 2,455 / 2,544 |
| tmpfs read, 32 | 339 / 328 | 333 / 322 | 347 / 333 | 345 / 323 |
| tmpfs write, 1 | 2,460 / 2,421 | 2,405 / 2,411 | 2,333 / 2,455 | 2,462 / 2,416 |
| tmpfs write, 32 | 275 / 284 | 272 / 278 | 297 / 295 | 295 / 306 |

**Reading the numbers.**

- **Registered files save about 7 ns per operation** on reads served inline
  from the page cache: 3.5% at depth 1 and 5.5% at depth 32 on btrfs, the
  same in both runs. Where the operation is punted to io-wq, the saving is
  lost in the noise: btrfs writes and all tmpfs I/O, as D360 found.
- **Registered buffers are slower for buffered I/O.** Reads take 15 to 16 ns
  more, and nothing else improves. Registered buffers save the pinning of
  user pages, which only `O_DIRECT` does per operation. A buffered read
  copies from the page cache either way, and the copy through a registered
  buffer's `bvec` is slower here. minwine opens no file with `O_DIRECT`:
  `FILE_FLAG_NO_BUFFERING` is not mapped to it.
- **The ring operation is a small part of minwine's cost.** A 4 KiB overlapped
  read through minwine (`iocp-read`, `docs/m9-evidence/task44-item3-timers-on-reactor/r2.txt`)
  costs about 2,800 ns. The ring operation inside it is about 200 ns. The
  best case here, 7 ns, is 0.25% of the whole read, well below that
  benchmark's 5% run-to-run noise. The rest of the cost lies elsewhere: the
  thread hop, the NT-layer lock, publication, the event and the wait.

## Outcome for Task 44

- **Registered files:** no measurable gain end to end for the machinery they
  need (a file table, slot reuse as handles close, updates through
  `IORING_REGISTER_FILES_UPDATE`). This is a candidate for rejection.
- **Registered buffers:** slower for the buffered I/O minwine does, and they
  pin memory. Not worth it unless minwine maps `FILE_FLAG_NO_BUFFERING` to
  `O_DIRECT`, which would need its own measurement.
- **Not measured here:** provided-buffer rings (for pipe and socket reads of
  unknown length), SQPOLL and IOPOLL, which item 2 of Task 44 also lists.

## Files

- `fixedbench.rs`, `fixedbench.Cargo.toml`: the harness. Build it as its own
  crate (`src/main.rs`) and run it with `fixedbench <rounds> <btrfs file>
  <tmpfs file>`.
- `r1.txt`, `r2.txt`: the two runs.
