Evidence for D871 (guest writes inside a remembered owned run skip the
ownership lease).

Measurement host: cachyos-pc (Ryzen 7 9800X3D, 8 cores, 16 threads),
revision b999634d. Work dirs on btrfs under target/ (not tmpfs). Release
builds, same toolchain:

  base       = b999634d (the tree before the change)
  pad        = base + OWNED and OWNED_VERSION on cache lines of their own
  new        = pad + unleased writes, membarrier variant: a write marks its
               slot with a plain store; an ownership change runs
               membarrier(PRIVATE_EXPEDITED), then waits for the slots
               (rejected)
  xchg       = pad + unleased writes, locked-op variant: a write marks its
               slot with a locked add; an ownership change only waits
               (the experimental build, with the membarrier code left dead)
  final      = the locked-op variant as recorded in D871

Probe: tests/guest-progs/probe_desktop_lock_scaling.c, 20,000 operations per
thread, each thread with its own message-only window and queue. Totals
(ops_per_s) at 1, 4 and 16 threads; rounds interleaved base/candidate.
  probe-pad.txt          base vs pad, 3 rounds
  probe-membarrier.txt   base, pad, new, 3 rounds
  probe-final.txt        base vs final, 3 rounds

Workloads: the bench guest programs run directly (MWBENCH lines, 10 MHz
ticks), alternating order every round (ABBA, or rotated for three builds).
  ab-membarrier.txt      base vs new, 16 rounds, 5 workloads
  ab-variants.txt        base, new, xchg rotated, 15 rounds, 3 workloads
  ab-final.txt           base vs final, 16 rounds, 5 workloads

Medians (ticks), ab-final.txt:
  nt-query               161,720 -> 157,401   -2.7%, ranges apart
  post-message           938,601 -> 842,846  -10.2%, ranges apart
  file-read-4k           455,055 -> 445,981   -2.0%
  virtual-alloc-free   1,257,782 -> 1,271,415 +1.1%, ranges overlap
  heap-contention        359,365 -> 368,441   +2.5%, ranges overlap (a lock
                         workload: layout noise up to +-10%, D324)
Medians (ticks), ab-variants.txt, membarrier variant:
  post-message -12.9%, nt-query -2.2%, virtual-alloc-free +9.1%.

Profiles (frame-pointer build, perf record -e cycles:u --call-graph fp
--user-callchain, the whole probe run; perf.data deleted):
  profile-before.txt     base: RwLock::read_contended from sys::mm::lease
                         19%, mm::lease 15%, read_unleased 15% (self)
  profile-membarrier.txt new: no lease symbol left; Mutex::lock_contended
                         41.5%, of it ~32% the desktop lock (window_call's
                         folded lock<Modules>, Runtime::next), 3.6% the atom
                         lock, 5.4% Runtime::local's lock
