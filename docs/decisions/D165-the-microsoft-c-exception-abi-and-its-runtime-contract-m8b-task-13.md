# D165. The Microsoft C++ exception ABI and its runtime contract (M8b Task 13)

- **Status:** active
- **Recorded:** 2026-11-03
- **Milestone:** M8b
- **Amended by:** D1329, D1462
- **Superseded by:** —

Recorded for the user's review on 2026-11-03 and approved by the user on
2026-11-04, with the Task 14 checkpoint. Its Windows-only observations remain
open. This is the separate exception
entry that D103 asks for. It fixes what Task 14 builds in vcruntime140.dll
(`_CxxThrowException`, `__CxxFrameHandler3`, the thread state) and in
vcruntime140_1.dll (`__CxxFrameHandler4`). It implements nothing. D166 covers
the DLL chain and D167 the fixtures.

**Sources.** Microsoft Learn: "x64 exception handling" (`UNWIND_INFO`, the
language-specific handler and its data, `DISPATCHER_CONTEXT`, `RtlUnwindEx`),
"/EH (Exception handling model)", "Mixing C (structured) and C++ exceptions",
"Unhandled C++ exceptions", "terminate", "noexcept (C++)", "Exception
specifications (throw, noexcept)", "setjmp" (longjmp unwinds C++ frames under
MSVC), "_purecall". FH4's design comes from the C++ Team Blog post "Making C++
Exception Handling Smaller On x64" (2019), which places it in
vcruntime140_1.dll. The authoritative table layouts are Microsoft's
`ehdata.h`, `ehdata4_export.h` and `rttidata.h`. They ship with the MSVC
toolset, which is not on this host. LLVM's emitter (`WinException.cpp`) is an
independent implementation that Microsoft's runtime accepts, and it names each
FH3 field in its assembly comments. No Wine code, and no other runtime's code,
is a source. Every layout below was checked against real binaries with
`tools/cxxeh/inspect.py` (D167). Parts that no binary on this host exercises
are marked unverified.

**Common rules.**
- **Addresses.** Every `p…` and `disp…` table field is a 32-bit RVA. The
  function's tables (FuncInfo, the maps, handler, action and continuation
  addresses, and the TypeDescriptor a catch names) are relative to
  `DISPATCHER_CONTEXT.ImageBase`. The ThrowInfo graph (CatchableTypeArray,
  CatchableType, their TypeDescriptors, copy constructors and the
  destructor) is relative to the throwing image's base (exception parameter
  3). Zero means none. `TypeDescriptor.pVFTable` is an absolute VA and is
  never read.
- **Frame offsets.** FH3's `dispCatchObj`, `dispUnwindHelp` and `dispFrame`,
  and FH4's `dispCatchObj`, `dispFrame` and the object offset of destructor
  entries, are byte offsets from the frame's `EstablisherFrame`. A probe
  confirms this: clang's prologue stores -2 at `dispUnwindHelp`, which is
  `EstablisherFrame + 0x28`.
- **Checked reads.** An RVA plus the size read must lie inside
  `SizeOfImage`. A code address must lie in an executable section. A frame
  offset must lie inside the thread's stack (TEB limits). Guest memory is
  read only through the DLL's guarded access (D11). Decoding and matching are
  safe `no_std` Rust in `crates/crt` over a fallible memory trait, unit-tested
  on the host with mock memory, hostile tables included, as D77 does for
  unwind data.
- **Bad input.** Any of the following ends the process with
  `__fastfail(FAST_FAIL_FATAL_APP_EXIT)`, exit status `0xC0000409` like every
  fast fail:
  - a malformed table, an unknown magic, or a state or index out of range;
  - BBT flags or a reserved bit;
  - the FH4 forms no authentic binary has shown (below): `isSeparated`, RVA
    continuations, two continuations, and a catch funclet that returns
    normally from a handler entry with no continuation;
  - an FH4 continuation index past the count;
  - a ThrowInfo marked WinRT (0x10) or /clr pure.

  The handler never continues the search past bad input, because that would
  silently skip destructors. This is minwine's choice: Windows' behaviour on
  corrupt tables is undefined.

**FH3** (`__CxxFrameHandler3`, vcruntime140). The handler data is the RVA of a
FuncInfo:

```text
FuncInfo (40)        u32 magic (low 29 bits 0x19930520/21/22; top 3 bits BBT, must be 0)
                     i32 maxState, u32 pUnwindMap, u32 nTryBlocks, u32 pTryBlockMap,
                     u32 nIPMapEntries, u32 pIPtoStateMap, i32 dispUnwindHelp,
                     u32 pESTypeList (magic >= ...21), i32 EHFlags (magic ...22, else 0)
UnwindMapEntry (8)   i32 toState (-1 .. own state - 1), u32 action (0: none)
TryBlockMapEntry (20) i32 tryLow, tryHigh, catchHigh, nCatches; u32 pHandlerArray
HandlerType (20)     u32 adjectives, u32 pType (0: catch (...)), i32 dispCatchObj,
                     u32 addressOfHandler, u32 dispFrame
IPtoStateMapEntry (8) u32 ip (RVA, ascending), i32 state
```

- **Flags.** EHFlags: 1 means `/EHs`, 4 means the function is noexcept.
  Adjectives: 1 const, 2 volatile, 4 unaligned, 8 reference, 0x40 catch
  (...), 0x80 bad_alloc compatibility. 0x80000000 (/clr) is out of scope.
- **Try block order.** `[tryLow, catchHigh]` ranges nest or are disjoint. A
  try block inside another's try body comes earlier in the map. One inside
  another's catch handler comes later and lies in that block's catch states
  (`tryHigh + 1 .. catchHigh`).
- **State.** A frame's state comes from the last IP-to-state entry with
  `ip <= ControlPc`, and is -1 before the first entry. For a calling frame,
  `ControlPc` is the return address. Compilers keep that address in the
  call's state: clang puts a `nop` after a call that ends a state (probe).
  For a frame whose catch is running, an active catch record replaces the
  state (below).
- **Funclets.** Catch handlers and cleanup actions are funclets, each with
  its own `RUNTIME_FUNCTION` whose handler data names the same FuncInfo. A
  funclet is called with RDX = the parent's `EstablisherFrame` and RCX = 0.
  Every catch funclet of clang and of MSVC (glslang) saves RDX and none
  reads RCX. A catch funclet returns the continuation address in RAX. A
  frame whose function entry starts at some `addressOfHandler` is that catch
  funclet. Its parent's `EstablisherFrame` is the u64 at the funclet's
  `EstablisherFrame + dispFrame`.
- **Not used.** The runtime neither reads nor writes `dispUnwindHelp`: the
  catch record replaces it. A nonzero `pESTypeList` is accepted and not
  enforced, as Learn documents for MSVC's `throw(type)`.

**FH4** (`__CxxFrameHandler4`, vcruntime140_1). The handler data is the RVA of
a FuncInfo4. A compressed unsigned integer's first byte gives its length in
its low bits: `xxxxxxx0` is 1 byte, `xxxxxx01` 2, `xxxxx011` 3, `xxxx0111` 4,
and the value is those bytes read little-endian, shifted right by the length.
`00001111` is followed by a 4-byte value. RVAs are plain 4-byte fields.

```text
FuncInfo4      u8 header: 0x01 isCatch, 0x02 isSeparated, 0x04 BBT, 0x08 UnwindMap,
               0x10 TryBlockMap, 0x20 EHs, 0x40 NoExcept, 0x80 reserved;
               [BBT] compressed flags; [UnwindMap] u32 pUnwindMap4;
               [TryBlockMap] u32 pTryBlockMap4; u32 pIPtoStateMap4 (or the separated table);
               [isCatch] compressed dispFrame
UnwindMap4     compressed count; per entry compressed (back << 2 | kind);
               kind 1 DtorWithObj and 2 DtorWithPtrToObj: u32 action, compressed object offset;
               kind 3 RVA: u32 action; kind 0: nothing
TryBlockMap4   compressed count; per entry compressed tryLow, tryHigh, catchHigh, u32 pHandlerMap4
HandlerMap4    compressed count; per entry u8 flags (0x01 adjectives, 0x02 type, 0x04 catch object,
               0x08 continuations are RVAs, 0x30 continuation count 0 to 2, 0xC0 reserved),
               [0x01] compressed adjectives, [0x02] u32 pType, [0x04] compressed dispCatchObj,
               u32 handler, then each continuation (u32 RVA, or compressed offset from the function start)
IPtoStateMap4  compressed count; per entry compressed IP delta (the first from the part's start),
               compressed state + 1
separated      compressed count; per part u32 start RVA, u32 RVA of its IPtoStateMap4
```

- **States are unwind-map indices.** An entry's `back` counts from its own
  first byte back to the first byte of the entry it unwinds to. Landing on
  the map's first byte (its count) means -1.
- **Actions.** Kind 1 calls the destructor with RCX = `EstablisherFrame +
  offset`. Kind 2 passes the u64 stored there. Kind 3 calls a cleanup funclet
  as FH3 does.
- **Function parts.** Every catch funclet starts its own non-chained
  `RUNTIME_FUNCTION`. In FH3 (clang and MSVC) that function part names
  `__CxxFrameHandler3` with the parent's FuncInfo. In FH4, MSVC gives a catch
  funclet with no exception handling of its own **no language handler**: its
  `UNWIND_INFO` has flags 0. Only a funclet that has its own try blocks or
  cleanups names `__CxxFrameHandler4`, with a FuncInfo4 that has `isCatch`
  and `dispFrame`. MSVC also folds identical catch bodies, so one funclet can
  serve several handler entries (the same address appears in several entries).
  An exception raised in a funclet with no handler passes through that frame
  to the consolidation callback's frame and then to the parent (below).
- **Continuations.** When a handler entry lists one continuation, its funclet
  returns index 0 into the list, and the continuation is a byte offset from
  the function's start. A handler entry with no continuation belongs to a
  catch that never returns normally (it rethrows). Such a funclet returning
  normally is a fast fail.
- **Actions, checked statically in glslang.** A kind 3 action is a cleanup
  funclet that reads the parent frame from RDX. It is either framed, with its
  own `.pdata`, or a leaf tail call without it. For kind 2, the frame slot
  holds a pointer: in a constructor, the slot is the home slot where the
  prologue saved `this` (`mov [rsp+8], rcx`, frame + 0x30), and the action
  receives the pointer stored there. Kind 1 passes the object at frame +
  offset (the fixture's `Obj`, whose action is `??1Obj@@QEAA@XZ`).
- **Verified**, by decoding with no failure and mutation tests, against:
  - glslang (MSVC 19.44.35228, 925 function parts);
  - `cxxeh_fh4.exe` (MSVC 19.51.36260 with `/d2FH4`, 6 FuncInfo4).

  The FH4 image also ran on Windows against Microsoft's vcruntime140_1
  14.51.36247 with every check `yes`. What is verified:
  - header bits 0x01, 0x08, 0x10, 0x20 and 0x40;
  - compressed integers;
  - unwind kinds 0 to 3 and the back-distance rule;
  - try maps, including a try block nested in another's try body;
  - handler flags 0x01 (adjectives), 0x02 (type) and 0x04 (catch object);
  - zero or one function-relative continuation;
  - non-separated IP maps;
  - catch funclets with and without a FuncInfo4 of their own;
  - folded funclets.
- **Unsupported.** No authentic binary shows `isSeparated` (0x02), BBT (0x04),
  RVA continuations (0x08) or two continuations, so the runtime fast-fails on
  them, and `tools/cxxeh/inspect.py` reports them as failures. If a program
  ever needs one, it is added with a fixture that shows it. glslang uses none
  of them.

**The throw** (vcruntime140, both formats). The ThrowInfo graph:

```text
ThrowInfo (16)       u32 attributes (1 const, 2 volatile, 4 unaligned, 8 pure, 0x10 WinRT),
                     u32 pmfnUnwind (destructor, RCX = object; 0 if trivial), u32 pForwardCompat,
                     u32 pCatchableTypeArray
CatchableTypeArray   i32 count, u32 pCatchableType[count] (the thrown type first, then its bases)
CatchableType (28)   u32 properties (1 simple, 2 by reference only, 4 has a virtual base,
                     8 WinRT, 0x10 std::bad_alloc), u32 pType, PMD {i32 mdisp, pdisp, vdisp},
                     i32 size, u32 copyFunction
TypeDescriptor       u64 pVFTable, u64 spare, char name[] (".H", ".?AUObj@@", ".PEAUBase@@")
```

- **The record.** `_CxxThrowException(object, info)` builds the exception
  record and raises it with ntdll's `RtlRaiseException` (D103's import
  direction):
  - code `0xE06D7363`, flags `EXCEPTION_NONCONTINUABLE`;
  - four parameters: `0x19930520`, the object, the ThrowInfo, and the base
    of the image that holds it (`RtlPcToFileHeader`).

  Windows raises it through kernelbase's `RaiseException`, so the
  `ExceptionAddress` differs. It has not been observed on Windows (open).
- **Rethrow.** `throw;` calls `_CxxThrowException(NULL, NULL)`. That raises
  the same shape with a null object and ThrowInfo, and the frame handler
  substitutes the thread's current exception. With no current exception it
  calls terminate (Learn: "throw with no operand"). The record an SEH filter
  sees on a rethrow on Windows is not yet captured (open).
- **Names** are compared as strings. Rust's MSVC panic runtime deliberately
  uses the undecorated name `rust_panic` (hexyl, b3sum, bat), so no C++
  type matches a Rust panic.

**Catch matching** (search phase). Frame F in state S searches its try blocks
in map order, using each one whose `tryLow <= S <= tryHigh`. Within a try
block it takes the handlers in order, and the first match wins.
- **C++ exceptions.** An exception is a C++ exception when its code is
  `0xE06D7363`, it has 4 parameters and parameter 0 is `0x19930520` to
  `…22`. A handler matches it if it is a `catch (...)`, or if some
  CatchableType, in array order, meets all of these:
  - its TypeDescriptor equals the handler's, by pointer or by name;
  - it is not by-reference-only, or the handler is a reference;
  - a const, volatile or unaligned throw has a handler with the same
    qualifier.

  The first CatchableType that matches gives the adjustment. The full rule
  for adjective 0x80 with property 0x10 (bad_alloc compatibility) is not
  documented (open). Until a Windows observation exists it matches like an
  ordinary handler of its type.
- **Other exceptions** (any other code or magic) are matched only by
  `catch (...)`, and only in a function without the EHs flag (FH3 EHFlags
  bit 0, FH4 0x20). Under `/EHs`, `catch (...)` does not catch structured
  exceptions (Learn "/EH"). Both clang and `/EHsc` set the flag.
  `_set_se_translator` is out of scope: it is not exported, so it fails
  closed.
- **noexcept.** If a noexcept frame (FH3 EHFlags 4, FH4 0x40) has no match,
  the handler calls terminate from the search phase, before anything is
  unwound. The C++ standard leaves that order implementation-defined, and
  Windows' order has not been observed (open). clang instead calls
  `__std_terminate` from a cleanup.

**Copying and destroying objects.**
- **The catch object** is at the parent's `EstablisherFrame + dispCatchObj`.
  The matched CatchableType adjusts the object's address `o` as the MS ABI's
  PMD rule says: `p = o + mdisp`, then if `pdisp >= 0`, `p += pdisp +
  *(i32 *)(*(u64 *)(o + pdisp) + vdisp)`. A thrown pointer is adjusted as a
  value, and null stays null. How the object is stored:
  - a reference stores `p`;
  - a pointer stores the adjusted pointer;
  - a simple type, or one without a copy function, copies `size` bytes;
  - otherwise the runtime calls `copyFunction(dst, p)`, adding R8 = 1 when
    the type has a virtual base (the constructor's most-derived flag).

  The copy is made after the frames in between are unwound and before the
  funclet runs, the order in which the C++ standard initializes a handler's
  parameter. Whether Microsoft's runtime copies before unwinding has not
  been observed (open), and an observation wins. The fixture does not assert
  this order.
- **Destroying the catch object** is the funclet's own code. The handler
  entry carries no destructor for it: in clang's output, the by-value copy
  is destroyed inside the funclet.
- **The exception object** is destroyed exactly once, with `pmfnUnwind(RCX =
  object)`. That happens when its catch completes, or when a different
  exception leaves that catch. A `throw;` does not destroy it: it passes the
  object on. The object lives in the thrower's stack frame. That memory
  stays intact until continuation, because the catch funclet runs below the
  frames being unwound (ntdll, below).
- **Escapes.** An exception that leaves the copy constructor, or leaves a
  destructor during unwinding, calls terminate.
- **`std::exception` data.** `__std_exception_copy(from, to)` copies the
  message with `malloc` when `_DoFree` is set; otherwise it shares the
  pointer. `__std_exception_destroy` frees the message when `_DoFree` is set
  and then sets `{NULL, false}` (the declarations of `vcruntime_exception.h`).
  The result of an allocation failure is open.

**Cleanup state.** Unwinding frame F from state S to target T follows
`toState` from S and calls each state's action until it reaches T. T is -1
for a frame unwound through. For the catching frame, T is the state its try
block unwinds to, the `toState` of `tryLow`. The new state is recorded before
each action is called, so a collided unwind resumes after that action and
never runs it twice. A vcruntime frame calls the actions. Its own handler
calls terminate when a C++ exception escapes an action, and lets other
exceptions pass. Unwinds for other reasons get the same treatment: a
`longjmp`, a caller's `__except`, the exit unwind. They run the frames'
actions down to -1, as Learn's "setjmp" documents for MSVC.

**Thread state, rethrow, nested exceptions.**
- **Per-thread state.** vcruntime140 allocates an FLS slot with ntdll's
  `RtlFlsAlloc` at attach. The block comes from the process heap on first
  use, and the FLS callback frees it. It holds:
  - the current exception record and context;
  - the processing-throw count;
  - the uncaught-exception count;
  - the head of the thread's catch-record chain.

  `__current_exception()` and `__current_exception_context()` return the
  addresses (`void **`) of the first two; the CRT's unhandled-exception
  filter writes them. vcruntime140_1 reaches this state only through
  vcruntime140's public exports, as Microsoft's vcruntime140_1 does: it
  imports `__current_exception` and `__processing_throw`.
- **Catch records.** The consolidation callback (below) pushes a catch record
  in its own stack frame before it calls a catch funclet. The record holds:
  - the parent's `EstablisherFrame` and function;
  - T, the parent's state while the catch runs;
  - the exception record;
  - the previous current exception and context.

  While a record for F is active, F's state for search and unwind is T. So
  an exception thrown in the catch body is not caught by the same try block
  ([except.handle]), and F's objects that the first unwind destroyed are not
  destroyed again. Records nest for a catch inside a catch. A record is
  popped when its funclet returns or is left by an exception. While a catch
  runs, the current exception is the one it handles, and the previous one is
  restored afterwards. So after an exception thrown and caught inside a catch
  block, a `throw;` rethrows the outer exception (fixture).
- **Nested exceptions.** An exception raised inside a catch funclet is
  dispatched normally (D86's `NESTED_CALL`). The walk goes from the funclet
  to the callback frame, then ntdll's consolidation frame, then F and its
  callers. An exception raised inside an unwind action calls terminate.
  Threads are independent: only the terminate handler (ucrtbase) is
  process-wide.

**Termination.** `terminate()` is ucrtbase's (D104: today `abort`; the
`set_terminate` handler comes later). It is called when:
- a noexcept frame would be left by an exception;
- an exception escapes an unwind action or a catch object's copy
  constructor;
- `throw;` runs with no current exception;
- the compiler-emitted `__std_terminate` is called;
- no handler exists at all, and the program's unhandled-exception filter is
  the MSVC startup code's, which recognises `0xE06D7363` and calls terminate
  (Learn "Unhandled C++ exceptions").

A program without that startup code, such as the fixtures, ends through
D84's path with exit code `0xE06D7363`. Bad metadata is a fast fail (above).

**Interaction with ntdll** (D77, D78, D86).
- **Search.** `RtlDispatchException` calls the handler with the record,
  `EstablisherFrame`, the context and the `DISPATCHER_CONTEXT`. The handler
  uses its `ControlPc`, `ImageBase`, `FunctionEntry`, `EstablisherFrame`,
  `HandlerData`, `ContextRecord` and `HistoryTable`. It returns
  `ExceptionContinueSearch` when the frame has no match, and never returns
  any other disposition for a C++ exception. On a match it does not return.
  It calls `RtlUnwindEx` with:
  - TargetFrame = F's `EstablisherFrame`;
  - a `STATUS_UNWIND_CONSOLIDATE` record, whose parameter 0 is
    vcruntime's callback and whose other parameters are private;
  - the context and the history table.
- **Unwind.** `RtlUnwindEx` calls each handler with `EXCEPTION_UNWINDING`,
  adding `EXCEPTION_TARGET_UNWIND` at F. Frames in between unwind to -1, and
  F unwinds to T. `RtlRestoreContext` then calls the callback. The callback:
  1. builds the catch object;
  2. pushes the catch record and calls the funclet;
  3. pops the record and destroys the exception object;
  4. returns the continuation, where ntdll resumes with F's context.
- **Required ntdll change (Task 14).** D86 calls the consolidation callback
  directly from `RtlRestoreContext`. Windows calls it from a frame whose
  unwind information restores the target context, so a walk from inside the
  callback reaches F next. With the direct call, a walk from inside a catch
  block passes through `RtlRestoreContext`'s and `RtlUnwindEx`'s frames and
  the dead frames between the throw and F, and their handlers would run
  again. Task 14 gives ntdll a consolidation frame: a machine frame and the
  CONTEXT copy on the stack, described by unwind codes. It adds an rtl unit
  test and a guest case. The callback still runs on the current, deeper
  stack, so the thrower's frames that hold the exception object stay intact.
- **No unwinder of its own.** Every walk is ntdll's
  (`RtlLookupFunctionEntry`, `RtlVirtualUnwind`).
- **Our Rust frames.** C++ exceptions unwind through guest DLL frames as
  D81 says. The vcruntime frames that must clean up are assembly with a
  `.seh_handler` that names a vcruntime-internal handler: the consolidation
  callback and the caller of unwind actions. No Rust frame holds anything
  across a call into a funclet, copy constructor or destructor.

**Host panics never cross guest frames.**
- Guest DLLs are `panic = "abort"`. guest-common's panic handler fast-fails
  with `STATUS_INTERNAL_ERROR` and never unwinds.
- Host code reaches guest code only under the gate rules (D39, D52). The
  gate runs host work inside `catch_unwind`, so a host panic becomes an exit
  with `STATUS_INTERNAL_ERROR`.
- A C++ exception that reaches a host boundary ends the walk there and is
  unhandled (D79).
- vcruntime140, vcruntime140_1 and msvcp140 use no `C-unwind` ABI and no
  Rust unwinding.

**Out of scope** (these exports stay absent and fail closed):
- `_set_se_translator`;
- `std::exception_ptr` (msvcp140's `__ExceptionPtr*`);
- WinRT and /clr exceptions;
- `__CxxFrameHandler` and `__CxxFrameHandler2`: msvcrt's older handlers,
  which 7za imports from msvcrt.dll (D107 scope);
- the internal exports such as `__CxxDetectRethrow`, `__BuildCatchObject`,
  `__TypeMatch` and `_CreateFrameInfo`;
- x86.
