# D795. M11: fibers, ConvertThreadToFiber to ConvertFiberToThread, each fiber with its own stack, registers and FLS (amends D75)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D799, D805, D1445
- **Superseded by:** —

**Decision.** kernelbase now implements the fiber family, and kernel32
forwards to it, as on Windows (`api-ms-win-core-fibers-l2-*` is
kernelbase's): `ConvertThreadToFiber`, `ConvertThreadToFiberEx`,
`CreateFiber`, `CreateFiberEx`, `SwitchToFiber`, `DeleteFiber`,
`ConvertFiberToThread` and `IsThreadAFiber`. ntdll exports
`RtlUserFiberStart`, where a new fiber starts. `GetCurrentFiber` and
`GetFiberData` are `winnt.h` inlines: they read `NT_TIB.FiberData`
(`gs:[0x20]`) and the fiber's first pointer, which the `Teb` struct now
names (`fiber_data`).

God of War (2018) calls `kernel32!CreateFiber` once it is past its
Windows-version check (D791, trial run e2). Before this entry the
function was not exported and the game stopped there.

Nothing here is observed: there was no native run. Each rule below is
labelled documented (Learn), inferred, or minwine's own.

**Documented (Learn: "Fibers", "Thread Stack Size" and each function's
page).**

- A fiber's state is its stack, the registers a call preserves, and its
  fiber data. `SwitchToFiber` saves the running fiber's state and loads
  the target's.
- When fibers switch, FLS switches with them. `FlsCallback` runs when a
  fiber is deleted, when a thread exits and when an index is freed.
- If a fiber's function returns, the thread running the fiber exits.
- If the running fiber calls `DeleteFiber`, its thread calls
  `ExitThread`.
- `ConvertFiberToThread` frees what `ConvertThreadToFiber` allocated.
- Stack sizes of zero take the executable's defaults. The commit size
  rounds up to a page and the reserve to the allocation granularity. If
  the commit size is at least the reserve size, the reserve becomes the
  commit size rounded up to 1 MB. The rule lives in `rtl::fiber`, with
  unit tests.
- `CreateFiber`'s `dwStackSize` is the commit size.

**Inferred (phnt's names and layouts, the error names; not observed).**

- Besides `FiberData`, a switch saves and loads the TEB's `StackBase`,
  `StackLimit`, `DeallocationStack` (0x1478), `FlsData` (0x17C8) and
  `GuaranteedStackBytes` (0x1748). Exception dispatch bounds its walk by
  `StackBase`/`StackLimit`, so an exception on a fiber's stack unwinds
  that stack.
- `IsThreadAFiber` answers from `SameTebFlags.HasFiberData` (bit 2 at
  0x17EE). The flag is set from `ConvertThreadToFiber` until
  `ConvertFiberToThread`. `FiberData` is not used for the answer,
  because on a thread that is no fiber it is a union with `Version`.
- A second `ConvertThreadToFiber` fails with `ERROR_ALREADY_FIBER`
  (1280). `ConvertFiberToThread` on a thread that is no fiber fails with
  `ERROR_ALREADY_THREAD` (1281). An unknown flag fails with
  `ERROR_INVALID_PARAMETER`.
- When the running fiber deletes itself, the thread's exit code is 1.
- A fiber whose function returns ends its thread with the function's
  RAX as the exit code. The function is `VOID`, so Learn gives no code;
  RAX is what a thread's start routine returns.
- A new fiber starts with MXCSR 0x1F80 and x87 control word 0x27F, the
  process-start values of the x64 conventions.
- Floating-point state. Learn says that without
  `FIBER_FLAG_FLOAT_SWITCH` the floating-point state "on x86 systems" is
  not switched; it says nothing for x64. The x64 calling convention keeps
  MXCSR's control bits and the x87 control word across a call, and
  `SwitchToFiber` is a call. So minwine saves and loads MXCSR and the
  control word on every switch, with the flag or without it. The flag is
  checked and kept on the fiber.

**Minwine's own.**

- A fiber is a process-heap block. Only its first pointer, the
  parameter, is the program's (`GetFiberData`). The rest (the saved TEB
  fields, the flags, whether it is a thread's own fiber, and the register
  context) is laid out by kernelbase's `fiber.rs`.
- `minwine_fiber_switch` (kernelbase assembly) saves RBX, RBP, RSI, RDI,
  R12 to R15, XMM6 to XMM15, MXCSR, the x87 control word, the return
  address and RSP. It then loads the target's set and jumps. It is a leaf
  until it loads RSP, so nothing unwinds through it.
- `RtlUserFiberStart` is Windows' ntdll export name. Its interface on
  Windows is neither documented nor observed, so the entry is minwine's
  own: R12 holds the start routine and R13 its parameter, and RSP is as
  after a call, with a zero "return address" at the top of the fresh
  stack. Its frame has `RtlUserThreadStart`'s `__except` (D79), so an
  exception no fiber frame handles reaches the unhandled-exception
  filter, as it does on a thread's stack.
- A new fiber's stack is reserved whole and committed except for its
  lowest page, as a thread's stack is (`build_thread`). minwine has no
  `PAGE_GUARD` growth, so a deep recursion runs into committed memory.
- `DeleteFiber` on another fiber runs its FLS callbacks and frees its
  FLS array (`RtlProcessFlsData`), its stack and its block. The stack of
  a thread's own fiber, from `ConvertThreadToFiber`, is the thread's
  stack. The runtime frees it when the thread ends, so `DeleteFiber`
  leaves it.
- `ConvertFiberToThread` frees the running fiber's block. The thread
  keeps running on the stack it is on, with that fiber's FLS values.

**FLS.** Each fiber keeps its own `FlsData`, the array ntdll's `RtlFls*`
allocate on first set and list for `RtlFlsFree`. A thread's values at
`ConvertThreadToFiber` become its fiber's values. A new fiber starts
with none: `FlsGetValue` gives 0 until it sets one. `RtlFlsFree` still
clears an index in every listed array, so it reaches the values of
fibers that are not running. A thread that ends on a fiber runs that
fiber's callbacks (`RtlExitUserThread`, D783). Fibers that were not
deleted keep their arrays.

**x64 has no per-fiber exception list.** Dispatch walks the unwind
tables of the stack the TEB bounds. `NT_TIB.ExceptionList` stays unused.

**Not done.**

- The thread's activation-context stack is not switched. phnt's `FIBER`
  suggests Windows keeps one per fiber (inferred). All fibers of a
  thread share it.
- A fault in a fiber stack's lowest page is not reported as a stack
  overflow. The host's guard range (`sys::signals::arm`) is the thread
  stack's, so the fault reaches the guest as an access violation.
- `SetThreadStackGuarantee` still records nothing, so
  `GuaranteedStackBytes` is always 0. It is switched anyway.
- A thread that is no fiber has 0 at `gs:[0x20]`. Whether Windows puts
  a version value there is not observed, and the host's TEB is
  unchanged.
- When a thread ends on a fiber's stack (a returning function, or
  `DeleteFiber` on itself), that stack is not freed.

**Test.** `m11_fibers` is self-checking. It covers:

- conversion, `GetCurrentFiber` and `GetFiberData`;
- two new fibers;
- three ping-pong round trips, where each side loads its own values into
  every nonvolatile register and XMM6 to XMM15 before switching, and
  finds them again;
- each side's own MXCSR and x87 control word;
- the thread's `NT_TIB` stack fields coming back;
- each fiber's own FLS value, and the callback on `DeleteFiber`;
- a 768 KiB recursion on a fiber's stack, which finishes by switching
  back;
- a thread ended by a returning fiber function, and one ended by a fiber
  that deletes itself (with its FLS callback at exit);
- `ConvertFiberToThread`.

What this entry infers is printed as "observe" lines: the result and
error of a second conversion and of a conversion back, and the exit codes
of the two threads. Under minwine those are null/1280, 119 (the
function's RAX, 0x77), 1, and FALSE/1281.

**Amends D75.** D75 moved fibers to later and made `IsThreadAFiber`
answer FALSE. Both change here.
