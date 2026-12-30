# D1642. Programs are called by ntdll and kernel32, never by host code

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Every function that Windows calls in a program finds a caller in a Windows
module, and no host address in its registers. A thread's first function, the
exe's entry point among them, is called by kernel32's `BaseThreadInitThunk`,
which ntdll's `RtlUserThreadStart` calls, which nothing calls: its return address
is 0. Whatever else the runtime calls in 64-bit guest code (TLS callbacks,
`DllMain`, a window procedure, a Steam callback) is called by a routine of
ntdll's, whose own return address is 0.

## Why

A 64-bit program that searches memory down from its return address, in steps of
64 KB, for the header of the module that called it crashed: the address was in
minwine's executable, which is no module of the process, and the search ran into
memory that is not there. That is a common way to find kernel32 or ntdll without
an import. `m11_thread_entry` showed, before this change:

| called | return address in | above it |
|---|---|---|
| entry point, thread routine | ntdll | host code |
| TLS callback and `DllMain`, thread attach | ntdll | host code |
| TLS callback and `DllMain`, process attach, process detach, thread detach | host code | |

and host addresses in RBX, RBP and R12 to R15 in all of them. After it: kernel32,
ntdll, 0 for the first row and ntdll, 0 for the others, and no such register.

The callers' names are those of public Windows stack traces. No native run was made; the
exact routines of ntdll that call a `DllMain` on Windows (`LdrpCallInitRoutine`
and others) are not reproduced, only their module.

## How

- `sys::entry` zeroes every register that holds no argument, XMM4 to XMM15
  included, before it goes to guest code.
- A thread's start writes 0 as the return address and jumps to the code. RSP is
  what it was, so start contexts (D1106) do not change.
- Any other call makes the frame of ntdll's private `minwine_call_from_host`,
  0x90 bytes with room for sixteen arguments, and jumps to it with the function in
  RAX. It calls the function and leaves through the gate page's second word,
  which holds the address of the runtime's return point. The runtime takes its
  own stack from the thread's entry-frame slot, so nothing in the guest's
  registers matters to it.
- kernel32 gives ntdll its `BaseThreadInitThunk` at its process attach, through
  the private `minwine_thread_init_thunk`. A process without kernel32 has
  `RtlUserThreadStart` call the function itself, as before.
- 32-bit programs have the thunk too: a thread's first function there is called by
  kernel32, and that by ntdll.
- A walk of the stack for an exception or an unwind ends at the return address of 0
  of these two ntdll functions, as it did at host code (D79): unhandled, or
  `STATUS_INVALID_UNWIND_TARGET`. It goes on past any other 0, as before and as on
  Windows: a function without unwind data has the walk go through whatever its
  frame holds, and it still reaches the thread's own handler (`m11_mapdll`,
  D981). The crash and exit stacks
  (D843, D853) now end with "a zero return address".

## What is still not as on Windows

- In a 32-bit program, a TLS callback, a `DllMain` and the other functions the
  runtime calls return to the transition page (D1128), which is in no module. It is
  guest memory, no host address, but a search down from it finds no header.
- The gate page's two words, by design (D32): a program that reads that page
  finds them.
- The registers a call may change (RCX, R8 to R11, XMM0 to XMM5) after a gate call
  hold what the host left there, and compiled guest code sometimes stores them in
  its frame. Clearing them costs every system call and is not done here.

## Rejected

- Mapping something readable at the host address, or making the host executable
  look like a module: the search would find a module that is not Windows'.
- Only the thread start: the callbacks of a program's own TLS directory run before
  its entry point and had the host address itself as their return address.
