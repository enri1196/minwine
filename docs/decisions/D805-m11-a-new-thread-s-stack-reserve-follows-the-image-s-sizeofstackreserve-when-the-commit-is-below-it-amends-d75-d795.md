# D805. M11: a new thread's stack reserve follows the image's SizeOfStackReserve when the commit is below it (amends D75, D795)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `NtCreateThreadEx` sizes a new thread's stack with the rule
Learn gives for threads ("Thread Stack Size"), the one `CreateFiberEx`
already uses (D795, `rtl::fiber::stack_sizes`):

- a size of 0 takes the image's `SizeOfStackCommit` or
  `SizeOfStackReserve`;
- a commit at least the reserve makes the reserve the commit rounded up to
  1 MB;
- a commit below the reserve keeps the reserve.

The runtime used the commit as the reserve when no maximum was given.

## What happened (observed)

- God of War (2018) stopped with `0xC00000FD` (stack overflow) in
  `__chkstk`, at rip `0x1403ECCF8`.
- The faulting thread was one of the game's. Its `NtCreateThreadEx` had
  `StackSize` 0x10000 and `MaximumStackSize` 0.
- minwine gave it a 64 KiB reserve. The fault address was that stack's
  guard page.
- The image's `SizeOfStackReserve` is 0x400000 (4 MiB).
- START_GAP (D799) and the guard page handling were not at fault: the
  reserve was too small.

## How it works

- `Runtime::set_thread_start(stack_reserve, stack_commit)` keeps both
  image sizes (`crates/runtime/src/lib.rs`, `dispatch.rs`).
- `spawn.rs` `thread_reserve` takes `NtCreateThreadEx`'s `StackSize` as the
  commit and `MaximumStackSize` as the reserve. Through
  `rtl::fiber::stack_sizes`, a 64 KiB commit in a 4 MiB image gets a 4 MiB
  reserve.
- A size that overflows is refused, as before.

## What is observed and what is inferred

- **Observed:** the overflow, the thread's sizes and the image's sizes, on
  this host. With the rule, run w3 passed the point of the overflow.
- **Learn:** the rule itself, as Learn states it for `CreateThread`.
- **Inferred, not observed on Windows:** that kernelbase passes
  `dwStackSize` without `STACK_SIZE_PARAM_IS_A_RESERVATION` as
  `NtCreateThreadEx`'s `StackSize`, with `MaximumStackSize` 0, and that the
  kernel then applies the rule.

## Tests

`crates/runtime/src/spawn.rs`
`a_commit_below_the_reserve_keeps_the_images_reserve`:
- the 64 KiB and 192 KiB commits keep the 4 MiB image reserve;
- an explicit reserve is kept;
- a commit of 5 MiB, or of 0x481000, gives a 5 MiB reserve;
- an overflow is refused.

## Amends D75 and D795

- D75's thread model sized a new thread's stack from the call alone.
- D795's `stack_sizes` now serves threads as well as fibers.
