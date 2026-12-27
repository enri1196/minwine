# D1406. A test set of DLLs overwrites freed memory

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask guest-dlls --fill-freed [--release]` builds a set of guest DLLs whose heap overwrites each block when it is freed, and looks before the block is used again whether somebody wrote to it. The whole conformance suite runs with that set after every merge of the typing work. The set is for tests only and is never shipped. The user agreed to it on 2026-12-27.

**Why.** Types and owners say who frees a block. They do not see an address that was kept as a number, or memory that the program and minwine share. A use after free mostly goes unnoticed, because the old contents are still there. Overwritten, they are not: a stale pointer becomes `0xFEEEFEEEFEEEFEEE`, and a value that was right by luck is wrong.

## How it works

- `crates/rtl`'s heap tells its `Memory` when a small block was `freed` and when it is about to be `reused`. Both do nothing by default, so the shipped `ntdll` has the same code as before.
- `ntdll`'s build script reads `MINWINE_FILL_FREED`, which only `--fill-freed` sets. `cargo xtask` takes it out of the environment of every other build.
- The set gets no release marker (D821), so no release run, installation or package takes it.
- A freed block that was written to ends the process with `heap: a freed block was written to before its reuse (D1406)` and fail-fast code 50, `0xC0000409`, with the stack of the allocation that found it. The writer is somebody else and earlier.
- Blocks that a thread's cache gets fresh are overwritten too, so a caller that relies on zeros it did not ask for shows.

**What it does not see:** a read of freed memory whose value nobody uses, large blocks (those are unmapped, so touching them crashes in every build), the first 8 bytes of a freed block, which are the heap's link, and memory that is not from the heap.

## What the first run found

1,214 cases at 1199bf65e, in both widths, of which 76 fail on the test PC with any set. No block was written to after its free. Two cases failed that pass with the shipped set:

- `m9_com` and `m9_com_nowindow`: `SysAllocStringByteLen` with an odd count leaves one byte behind the string unwritten. Three native runs show zero there, and minwine had zero only when the block was new. It is repaired with `oleaut32`'s types.

A program that writes to a freed block on purpose is found in both widths, for 24 bytes.

## Ruled out

- **On by default.** It costs a write and a read of every small block, and programs that read what they freed would crash where they do not on Windows.
- **A switch at run time.** The shipped heap would test it at every free.
- **Never using a block again,** which finds more: the suite's programs would run out of memory, and the thread caches would not be tested.
