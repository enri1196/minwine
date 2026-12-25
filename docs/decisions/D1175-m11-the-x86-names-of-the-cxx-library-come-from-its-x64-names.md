# D1175. M11 WoW64: msvcp140's x86 names, conventions and entries are generated from its x64 export list (amends D1129, D1150)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`msvcp140.dll` and `msvcp140_2.dll` are built for i686 from the same source as
for x64. There is one list of exports, `exports.def`, with the x64 names. The
x86 name, calling convention and argument sizes of each C++ function are
computed from its x64 name, and guest-build generates the x86 entry of the
function from them. Nothing about a C++ function is written down twice, so the
two builds cannot drift apart.

## Names

- `cargo xtask cxx-names` reads each x64 decorated name by the grammar of the
  decoration and writes the x86 one, with its convention, result and arguments,
  to `guest-dlls/msvcp140/exports.x86.tsv` (276 names; 22 of them data).
  `--check` compares, and so does xtask's test `the_committed_tables_are_current`.
- On x86 a pointer loses its `E`, a member's `A` (`__cdecl`) becomes `E`
  (`__thiscall`), `size_t` is `I`, and the back-references count again, as a
  one-letter argument takes no number.
- Four things an x64 name does not say are given in `xtask/src/cxxnames.rs`:
  which `unsigned __int64` is a `size_t`, which callback is `__stdcall`
  (`_Execute_once`'s), the size of each class passed by value, and which
  constructors take the hidden "most derived" flag.
- **Sources of the names:** the decorations clang gives the same declarations
  for `i686-pc-windows-msvc` (the C++ test programs link against them), and the
  export table of Microsoft's x86 `msvcp140.dll` 14.52.37025, which has every
  one of the 319 names. Only the table of names was read; no code of that DLL
  was disassembled, and no Wine file was used (D1).

## Entries

- The Rust functions stay as D169 has them: `extern "C"`, addresses as `u64`, a
  class by value as the address of the callee's copy. On x64 they are the
  exports.
- On x86 guest-build writes `cxx_x86.rs` with one function for each: the
  convention and types of the table, and a call of the Rust function. `this`
  arrives in ECX, the callee pops, and a class by value is on the stack, so its
  address there is the address of the callee's copy.
- `signatures.x86.def` gives the same for the functions whose names say
  nothing: the C exports, and the members only the vftables and the exception
  records name. It is written by hand and is the only such list.
- A name that only one of the lists and the sources has fails the build.
- rustc 1.100 lists a `?` name to the linker with a leading underscore. The
  generated file maps each to the real symbol with `/alternatename`.

## Checks

`check-guest-binaries` (D1129, D1143) covers both DLLs. The import libraries of
the SDK have no decoration to compare a C++ name with, so for these it requires
every name of the table, and in the built code of each function the return that
pops the bytes its name states: `ret n` for a member, and no `ret n` in a free
or static function. A build whose `ret 12` had been changed to `ret 8` fails it.

This amends D1150, which left `msvcp140.dll` 64-bit only, and D1129's list of
checks. It rules out a second, hand-written export list for x86.
