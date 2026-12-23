# D393. Each thread keeps a small cache of free blocks in front of the process heap

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** D1079
- **Superseded by:** —

`RtlAllocateHeap` and `RtlFreeHeap` on the **process heap** serve blocks of
the small classes (at most 1 KiB, header included) from a cache that
belongs to the calling thread, without the heap's lock. A thread's cache
holds at most 16 blocks per class and 64 KiB in all; it refills 8 blocks at
a time and gives 8 back at a time under the lock, and goes back to the heap
whole when the thread exits (`RtlExitUserThread`, after
`LdrShutdownThread`, so DLL detach notifications and FLS callbacks may
still free into it). Every other heap, every request above 1 KiB, and
`HeapReAlloc`, `HeapSize` and `HeapValidate` keep the locked path of D48
and D73. The user asked for the change on 2026-11-20.

**Context.** D115 sends msvcrt's and ucrt's `malloc` to the process heap,
so a game's allocations from all its threads meet at one lock. A scratch
test of `heap-alloc-free`'s pattern on several threads
(`docs/m9-evidence/heap-thread-cache-arch-vm/heap_mt.c`) found minwine's
throughput **falling** as threads were added: 52.6 ns per operation with
one thread, 205.8 with two, 188.8 with four (Wine 11.22: 110.6, 379.0,
499.2). Spinning before sleeping in the heap lock, as D108 does for
critical sections, made four threads worse (226 → 500 ns): the cost is the
lock's and the free lists' cache lines moving between cores, not sleeping.
Windows' low-fragmentation heap and Wine 11.22's heap (`affinity groups`,
`dlls/ntdll/heap.c`) both keep per-thread or per-affinity front ends for
the same reason.

**How.**

- **The heap** (`crates/rtl/src/heap.rs`, host-tested) gains a fourth block
  state, `CACHED`: free for every heap operation (`HeapFree` of a cached
  block fails as a second free does, `HeapSize` and `HeapValidate` of it
  fail, `HeapReAlloc` refuses it), and on no free list.
  `cache_take` hands out up to n blocks of a class (the free list first,
  then carved) and `cache_give` puts them back, both under the lock.
  `cached_to_busy` turns a cached block into an allocation on its thread.
- **Ownership without the lock.** `Heap::cacheable` checks that a pointer
  is a busy small block of the heap before a free may cache it. It reads
  the segment list between two reads of a new **layout sequence** in the
  heap header, which is odd while a new segment is added (the only time
  the list changes; the current segment's end only grows, so a stale read
  only answers "no"). Any doubt sends the call to the locked path, so a
  foreign pointer is still never read (the guarantee
  `foreign_pointers_are_refused_without_reading_them` tests).
- **The tag swap is atomic.** A free swaps the block's tag from busy to
  cached with a compare-and-swap, so a second free of the same block, or
  one racing it on another thread, fails as before instead of caching it
  twice.
- **The cache** lives in guest memory, allocated from the heap at the
  thread's first use, and its address sits in the TEB at 0x1900, past the
  end of Windows' TEB (0x1838) where no program looks (`docs/abi.md`). Only
  its thread touches it.
- **Flags.** The cache serves `HEAP_ZERO_MEMORY` (it zeroes),
  `HEAP_NO_SERIALIZE` and `HEAP_GENERATE_EXCEPTIONS` (a failed refill falls
  back to the locked path, which raises); any other flag takes the locked
  path.

**Measured** (4-vCPU cloud VM, Arch container, Wine 11.22-1; master
3224324's host build with this change's guest DLLs; rotated rounds;
ns per `HeapAlloc`/`HeapFree` pair; `docs/m9-evidence/heap-thread-cache-arch-vm/`):

| workload | master | this change | Wine 11.22 |
|---|---:|---:|---:|
| `heap-alloc-free` (one thread) | 56.3 | **39.3** | 141.4 |
| `heap-contention` (new, four threads, a third of the requests above 1 KiB) | 199.8 | **128.0** | 543.9 |
| two threads, requests of 16 to 512 bytes only (`heap_mt_small.c`) | 238.2 | **36.5** | — |
| four threads, requests of 16 to 512 bytes only | 224.9 | **42.8** | — |

With only cacheable sizes, two and four threads stop collapsing onto the
lock: 6.5 and 5.3 times master's throughput, close to one thread's rate
(36.0 ns). The requests above 1 KiB in `heap-alloc-free`'s
pattern (2 KiB and 8 KiB) still meet at the lock; caching larger classes
needs a budget per class large enough to help and small enough per thread,
and is left for a measurement on the reference PC's 16 threads.

**Consequences.**

- Memory a thread freed stays in its cache (at most 64 KiB) until it
  allocates it again, the cache is full, or the thread exits. A thread
  ended by `TerminateThread` does not run `RtlExitUserThread`, and its
  cache's blocks stay cached: lost for the heap, as Windows loses a
  terminated thread's resources.
- `HeapLock` does not stop another thread's cached allocations, as it does
  not stop the low-fragmentation heap's on Windows.
- A program's double free of a small block still fails (`FALSE`); a use
  after free of a cached block may see its first 8 bytes overwritten by the
  cache's link, which Windows' heaps do too (their free-list links).
- A new benchmark workload, `heap-contention`, runs four threads of
  `heap-alloc-free`'s pattern and checks the whole process heap with
  `HeapValidate` after they exit.

**Rules out.** A cache for heaps other than the process heap (programs that
create their own heaps mostly do so to keep them single-threaded, and
`HeapDestroy` would need every thread's cache); spinning in the heap lock
(measured above); taking a TLS slot for the cache (programs would see one
`TlsAlloc` index fewer).

Rests on D48, D73, D115.
