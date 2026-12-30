# D1127. M11 WoW64: the 32-bit ABI of the shared guest crates comes from pointer-width parameter types taken from the SDK, and modules are ported to i686 one at a time (amends D1126)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1129, D1330, D1332, D1432
- **Superseded by:** —

**Decision.** The guest crates reach the 32-bit ABI through two pointer-width integer types and an i686 build that holds only the modules already ported:
- **Types.** `nt-types` defines `Ptr` and `SPtr`, which are `u64` on 64-bit targets and `u32` on 32-bit ones. Every pointer-sized parameter of an export and of an `imports!` declaration is typed with one of them.
- **Classification.** Each parameter is classified from the SDK's own declaration of the function.
- **Porting order.** A module is compiled into the i686 build only once it is ported. Until then its exports are missing from the 32-bit DLL, and a 32-bit program that imports one gets the logging thunk (invariant 5).
- **Who decided.** I made this call while the user was away. They had told me on 2026-12-16 to keep pushing until slice 1 is finished. The PR flags the decision for their review.

**What was found.** D1126 expected the compiler to find each place where the two architectures differ. It does not find two of them:
- **Parameters.** Exports and `imports!` declarations take pointers, handles and `SIZE_T` as `u64`. Under i686 `stdcall` a `u64` parameter takes 8 stack bytes, so a 32-bit caller's arguments would be read wrongly, and the code still compiles. Measured on 2026-12-16 against the SDK classes below:
  - ntdll: 420 of 495 classified exports need a pointer-sized parameter;
  - kernelbase: 680 of 760;
  - kernel32: 71 of 74.
- **Layouts.** `nt_types::abi` structures spell pointer fields as `u64` with x64 offsets. On i686 they keep those offsets, which are wrong for 32-bit callers, and still compile.

**Types (in `nt-types`, re-exported by guest-common).**
- `Ptr` is for pointers, `SIZE_T`, `ULONG_PTR`, `DWORD_PTR`, `WPARAM`, and module and memory handles (`HMODULE`, `HINSTANCE`, `HGLOBAL`, `HLOCAL`). `wide(p) -> u64` zero-extends it.
- `SPtr` is for kernel and registry handles (`HANDLE`, `HKEY` and the `DECLARE_HANDLE` kinds) and for `LONG_PTR`, `INT_PTR`, `LPARAM`, `LRESULT` and `SSIZE_T`. `wide_s(h) -> u64` sign-extends it.
  - Sign-extension matches Windows' own thunks: on 64-bit Windows, `INVALID_HANDLE_VALUE`, the pseudo-handles and `HKEY_LOCAL_MACHINE` are sign-extended values.
  - Shared code then compares them with the same `u64` constants on both targets.
- `narrow(x: u64) -> Ptr` truncates.
- On 64-bit targets all three are identities, so the x64 build compiles and behaves as before.

**Exports.**
- A pointer-sized parameter becomes `Ptr` or `SPtr`, and the body starts by widening it (`let p = wide(p);`). The body keeps its `u64` arithmetic on both targets.
- A 32-bit SDK parameter that an export took as `u64` becomes `u32` or `i32` and is widened with `u64::from`. On x64 this truncates an undefined upper half, as Windows does (CLAUDE.md, "Win64 ABI").
- A typed `GuestPtr<T>` parameter becomes `Ptr` and is wrapped in the body.
- 64-bit SDK parameters (`ULONGLONG`, `LARGE_INTEGER` by value) stay `u64` or `i64`.
- Return types do not change. On i686 a `u64` return travels in EDX:EAX, and a 32-bit caller reads EAX.

**`imports!`.** A declaration uses the same parameter types as the export it names. The macro gives its Rust wrapper a `u64` in place of each `Ptr` and `SPtr` and narrows it, so the code that calls the wrapper does not change.

**Where the classes come from.** The i686 clang AST of the SDK declarations (D31's references):
- the pinned llvm-mingw's mingw-w64 headers (public domain);
- its DDK headers, with `Zw*` read as `Nt*`;
- phnt, where the first two have no declaration.

The headers are read in scratch space at conversion time; nothing is committed from them. Rules:
- a parameter whose type is a pointer, or one of the typedefs above, is pointer-sized;
- `LARGE_INTEGER` and the `*64` and `LONGLONG` types are 64-bit;
- everything else is 32-bit or narrower.

On 2026-12-16 the classes covered 500 of ntdll's 549 own exports, 807 of kernelbase's 870 and 74 of kernel32's 76. The rest are x64-only (function tables, unwinding), CRT functions or minwine-private, and are classified by hand.

**The check that keeps it right.** On a Windows target, `rustc` decorates an i686 `stdcall` function as `_Name@N`, where N is its argument bytes. The import libraries of the pinned llvm-mingw carry the SDK's N for each function (for example `_WriteFile@20`). A guest-binary check compares the two for every `stdcall` export of the i686 set. It fails on a difference, so a parameter left at 8 bytes, or a 64-bit one narrowed by mistake, is caught. Sign-extension versus zero-extension is not visible in N. It is kept right by the classification, and the host's `decode32` (D1125) sign-extends handle arguments of NT calls on its own.

**Callbacks.** Guest code calls program callbacks through guest-common's `Signature` (D682). On i686, `Signature` is implemented only for argument types that have a 32-bit meaning (`u32`, `i32` and narrower, `f32`, `f64`, and an explicit 64-bit wrapper). A callback still typed with a `u64` argument therefore fails to compile for i686, and it is fixed when its module is ported.

**Structures.**
- A structure whose layout differs gets its i686 offsets and size next to the x64 ones in `abi_struct!`.
- A reserved blob whose length differs takes it from `nt_types::pick(x64, x86)`.
- The i686 offsets are written from the SDK, as D688 rule 5 requires. Each value is taken from clang's record layout of the same structure for i686.
- A structure with pointer fields and no i686 layout does not exist in an i686 build. Code that uses it then fails to compile, which the porting order below relies on.
- The host builds the 32-bit structures it writes (PEB32, TEB32, the process parameters, the loader data; D1125) with explicit `*32` types, as D1125 says.

**Porting order (amends D1126's "Order of the set").**
- Modules are ported one at a time. An unported module is compiled out of the i686 build with `#[cfg(not(target_arch = "x86"))]` at its `mod` line in the crate root.
- `check-guest-binaries` requires each i686 DLL's exports to be a subset of its `exports.def`, and reports how many are missing. The missing ones are the 32-bit DLL's pending exports.
- Slice 1 (D875) ports what process start, `GetStdHandle`, `WriteFile` and `ExitProcess` need. Each later slice ports what its programs import, measured with `api-status --corpus` (D1126).
- A forwarder in `exports.def` whose target is pending resolves to the logging thunk, like any other missing export.

**Rules out.**
- Changing `u64` to `usize`: that would change the x64 types of every body.
- Newtype wrappers around pointers, for the same reason.
- An i686 build that compiles everything with x64 layouts and is fixed later. Its wrong arguments would be silent.
- A second, i686-only copy of a module.
