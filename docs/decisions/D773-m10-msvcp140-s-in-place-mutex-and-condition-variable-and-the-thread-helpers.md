# D773. M10: msvcp140's in-place mutex and condition variable, and the thread helpers

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The Witcher 3's first missing function under minwine was
`msvcp140!_Query_perf_frequency` (launch 1), and its Streamline
(`sl.*`), XeSS and XeLL DLLs import the rest of the STL's C thread layer
(`__msvc_threads_core.hpp`, `xthreads.h`). msvcp140 gains, in
`thread.rs`, the in-place mutex and condition variable, the thread
helpers, the clock functions and `_Throw_C_error`, and, in `fiopen.rs`,
the wide `_Fiopen` (launch 4).

## Layouts

The mutex's is the one msvcp140's `lock.rs` already uses for `_Mtx_lock`;
the condition variable's size is the STL's `_Cnd_internal_imp_size`
(inferred from its headers as remembered); `_timespec64` is the UCRT's
(Learn, `timespec_get`).

- `_Mtx_internal_imp_t`, 80 bytes: the type at 0, the critical-section
  storage at 8 (minwine's SRW lock at 0x10), the owner's thread id at
  0x48 and the recursion count at 0x4C. `_Mtx_init_in_situ` and
  `_Mtx_destroy_in_situ` work in the caller's storage, as `_Mtx_lock`
  and `_Mtx_unlock` already did.
- `_Cnd_internal_imp_t`, 72 bytes, the condition variable at 8.
- `_timespec64` is `{ int64 tv_sec; int32 tv_nsec; }` (16 bytes), UTC
  since 1970.

## The functions

- `_Mtx_trylock` is `_Thrd_success` or `_Thrd_busy`, counting a recursive
  mutex's own re-entry; `_Mtx_current_owns` compares the owner with the
  calling thread.
- `_Cnd_wait` and `_Cnd_timedwait` sleep on the SRW condition variable,
  clearing the mutex's owner before and restoring it after.
  `_Cnd_timedwait`'s time is absolute: the wait is for what is left, 0
  if it has passed, and a timeout is `_Thrd_timedout`. `_Cnd_signal` and
  `_Cnd_broadcast` wake one or all.
- `_Thrd_detach` closes the thread's handle; `_Thrd_sleep` sleeps until
  its absolute time; `_Thrd_yield` is `NtYieldExecution`.
- `_Query_perf_counter` and `_Query_perf_frequency` are the performance
  counter's; `_Xtime_get_ticks` is the precise system time in 100 ns
  units since 1970.
- `_Throw_C_error` throws `system_error` through `_Throw_Cpp_error`:
  `_Thrd_nomem` and `_Thrd_timedout` as
  `resource_unavailable_try_again`, `_Thrd_busy` as
  `device_or_resource_busy`, `_Thrd_error` as `invalid_argument`
  (inferred: the open-source STL's `cthread.cpp` as remembered, not
  re-read for this decision); another value ends the process.
- `_Fiopen(const wchar_t *, int, int)` follows the narrow one's mode
  table and opens with `_wfsopen` (D772) and the protection argument as
  the share flag.

## Under minwine (2026-12-10)

`m10_witcher_imports` loads msvcp140 and checks a try-lock owned, a timed
wait for a time 5 s past timing out with the mutex still owned, unlock,
the frequency against `QueryPerformanceFrequency` and the ticks against
the system time; all pass.
