# D1176. M11 WoW64: the C++ library in 32-bit programs: object layouts, vftables, exceptions and how it is tested (amends D169)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A 32-bit program's streams, locales, strings, mutexes and exceptions have
Microsoft's x86 layouts. Every x64 case of `msvcp140.dll` has a 32-bit twin
built from the same source.

## Layouts

`guest-dlls/msvcp140/src/layout.rs` gives each field both offsets. The x86 ones
are what clang's `-fdump-record-layouts` gives for `i686-pc-windows-msvc` over
the same public declarations.

- Sizes, x64 then x86: `ios_base` 0x48, 0x38; `basic_ios` 0x60, 0x48;
  `basic_streambuf` 0x68, 0x38; `basic_filebuf` 0x98, 0x58; `basic_ostream`
  0x70, 0x50; `basic_istream` 0x78, 0x60; `basic_iostream` 0x80, 0x68; `locale`
  0x10, 8; `_Locimp` 0x38, 0x20; `_Locinfo` 0x68, 0x34; `std::string` 0x20,
  0x18; `_Mtx_internal_imp_t` 0x50, 0x30; `_Cnd_internal_imp_t` 0x48, 0x28;
  `std::function` 0x40, 0x28; `system_error` 0x28, 0x14.
- `ios_base` is 8-aligned on x86 for its `streamsize` members, so 4 bytes follow
  its vfptr. `fpos` is 0x18 on both.
- The virtual base is found through the vbtable and the vtordisp is the 4 bytes
  before it, as on x64.

## Tables, exceptions and calls out

- The vftables and the exception records name the generated `__thiscall`
  entries (D1175).
- A thrown object's records hold addresses, not image offsets, and the
  exception has three parameters (D1150). `exception_ptr` keeps the record that
  way.
- A call of a virtual function of the program's own object, such as a
  `streambuf` the program derived, goes out as `__thiscall`.
- `std::function` passed by value to `_CallInContext` holds a small callable in
  itself: "stored locally" compares with the address of the argument on the
  stack.
- `operator<<(const void *)` writes 8 digits on x86.

## Tests

- The three C++ programs (`msvcp140_abi`, `msvcp140_untested`,
  `m11_msvcp_gaps`) are compiled for the x86 ABI, so the compiler makes their
  calls and layouts. `guest-progs` translates their `.def` import list with the
  same generator.
- The three C programs (`m11_msvcp_clair_gaps`, `m11_msvcp_clair_gaps2`,
  `m11_msvcp_locale_streams`) call by x64 name through
  `tests/guest-progs/msvcp_call.h`. On x86 it makes each call from
  `exports.x86.tsv` and fails the program if the function pops the wrong
  number of bytes.
- `m11_mfc_crt`, and with `learn`, run over the 32-bit `ucrtbase.dll`.

What no Windows run has shown yet: that these programs pass on native Windows
with its 32-bit `msvcp140.dll`. Run under minwine, Microsoft's DLL agrees with
them but for the differences of D1177, which both widths have.
