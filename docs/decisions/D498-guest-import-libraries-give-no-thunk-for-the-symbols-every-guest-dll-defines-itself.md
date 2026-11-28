# D498. Guest import libraries give no thunk for the symbols every guest DLL defines itself

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** When `guest-build` generates an import library
`libminwine_<dll>.a` from a sibling DLL's `exports.def`, it runs dlltool
on a copy of that file in which every export named after a symbol
`guest-common/src/intrinsics.rs` defines in every guest DLL (D11) is
marked `DATA`: `memcpy`, `memmove`, `memset`, `memcmp`, `bcmp`,
`strlen`, `___chkstk_ms`, `rust_eh_personality` and `_Unwind_Resume`.
The import library then defines only `__imp_memcpy` for them, never a
`memcpy` thunk, so no guest DLL imports them from another guest DLL by a
plain call; each links its own private copy. What vcruntime140, ucrtbase
and msvcrt export does not change: their `memcpy = memcpy` lines stay in
their own `exports.def` and still become `-export:` directives (D12), as
Windows' DLLs export them (D164).

**Why.** The debug guest build (`cargo xtask guest-dlls` without
`--release`) did not link: vcruntime140 and msvcp140 (which import
ucrtbase) and vcruntime140_1 (which imports vcruntime140) failed with
`duplicate symbol: memcpy` (and `memmove`, `memset`, `memcmp`). The
mechanism:

- rustc places a crate's `#[link(kind = "dylib")]` libraries
  (`-lminwine_ucrtbase`, `-lminwine_vcruntime140`) right after the
  crate's own object files and before the upstream rlibs, so
  `libguest_common-*.rlib` comes later on the link line.
- In a debug build the crate's own objects call `memcpy` and friends
  (compiler-emitted copies), so these symbols are still undefined when
  lld reaches the import library, which lists them because ucrtbase and
  vcruntime140 export them. lld loads those members.
- guest-common's object holding the `global_asm!` intrinsics is then
  loaded from its rlib for other symbols it defines, and defines
  `memcpy` again: a duplicate.
- The import libraries built on the host where this was found come from
  GNU binutils' `x86_64-w64-mingw32-dlltool`, the first dlltool on its
  PATH. Its long-format members define `memcpy` as a real `jmp` thunk in
  `.text`, so the clash is a hard error. With llvm-mingw's dlltool
  (short import members; D15's pin, used in CI) lld let the local
  definition win and the link succeeded, observed on 2026-11-28. CI
  builds only `--release`.
- A release build has `lto = "fat"` and `codegen-units = 1`: all Rust
  code, guest-common included, is one object ahead of the libraries that
  already defines `memcpy`, so no import member is loaded.

`DATA` removes the cause in both profiles and with either dlltool. The
lines stay rather than being dropped because GNU dlltool numbers the
import hints by position in the `.def`: dropping `memcpy` and its
neighbours shifted every later ucrtbase hint (`setvbuf` from 694 to
690). With `DATA` the members and hints are unchanged, and the release
DLLs were byte-identical before and after (SHA-256 of all 26), so their
exports and imports did not change.

**Ruled out.**

- Giving `profile.dev` the release LTO settings: it hides the clash
  instead of removing it, and slows every debug build.
- Dropping the lines from the copied `.def`: it changes the hints, as
  above.
- Changing which dlltool `guest-build` runs: llvm-dlltool writes a hint
  of 0 for every import where GNU dlltool writes the export's index, so
  the release import tables built on that host would change. Which
  dlltool `guest-build` should take when PATH holds both is left open.
- Choosing the names per importing DLL: the list is exactly the global
  symbols of `intrinsics.rs`, and a `guest-build` unit test fails if the
  two drift apart.
