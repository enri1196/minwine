# D1148. usp10, setupapi, winhttp, gdiplus and rpcrt4 for 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The i686 set gains usp10, setupapi, winhttp, gdiplus and rpcrt4 (D1134,
D1147: 45 DLLs, now 50). The first four have every export of their 64-bit
build. rpcrt4 has the UUID, string-binding and binding-handle functions only.

**setupapi.** `SP_DEVICE_INTERFACE_DATA` and `SP_DEVINFO_DATA` are 28 bytes.
`SP_DEVICE_INTERFACE_DETAIL_DATA_W`'s `cbSize` is 6: `setupapi.h` packs its
structures to one byte in 32-bit builds. A program that passes 8, the x64
value, gets `ERROR_INVALID_USER_BUFFER`.

**winhttp.** `HANDLE_CREATED` and `HANDLE_CLOSING` give a 4-byte handle and
the length 4, `REQUEST_ERROR` an 8-byte `WINHTTP_ASYNC_RESULT`, and
`WINHTTP_OPTION_CONTEXT_VALUE` takes 4 bytes.

**rpcrt4.** The stub interpreter (D965, D967) and the server runtime (D964,
D966) are left out of the i686 build. Both read the x64 argument area, one
8-byte slot an argument, and 8-byte pointers in the program's structures.
MIDL's x86 stubs have 4-byte slots, structures by value on the stack and
results in ST0 or EDX:EAX, and no target program has been seen to use them.
Guessing at that from the x64 code would give wrong calls. The missing names
are absent, so `GetProcAddress` gives NULL and a static import is a logging
thunk (invariant 5). `RpcMgmtIsServerListening` on a binding works. The
x64-only structures and assembly moved from `rpcrt4/src/abi.rs` and `ptr.rs`
to `src/stub/`.

**Tests.** `tests/guest-progs/crt32.h` has the few CRT functions that the
self-checking `level: crt` programs use, so they can be built for i386 before
there is a 32-bit CRT DLL. Cases `m11_wow64_usp10`, `_setupapi`, `_winhttp`,
`_winhttp_inline`, `_winhttp_options`, `_winhttp_write` and `_gdiplus` run
their 64-bit case's source; `m11_wow64_rpc` is new. The x86 layouts of the
structures above follow the SDK headers; no native run was made.
