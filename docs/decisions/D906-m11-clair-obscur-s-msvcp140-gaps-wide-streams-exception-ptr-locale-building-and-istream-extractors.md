# D906. M11: Clair Obscur's msvcp140 gaps: wide streams, exception_ptr, locale building and the istream extractors

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D911, D1177
- **Superseded by:** —

minwine's msvcp140 now exports the 85 `msvcp140.dll` names that Clair
Obscur: Expedition 33 imports and minwine lacked
(`target/clair-work/gap/msvcp140.txt`). All 85 are implemented, with
tests; none is a success stub. Two paths that are not finished fail
visibly instead: a `codecvt<wchar_t>` conversion in a code page other than
the "C" locale, UTF-8 and 1252, and a 65th simultaneous
`_Cnd_register_at_thread_exit` registration. Both end the process with
`STATUS_NOT_IMPLEMENTED`. msvcp140 now imports from kernelbase as well,
for `FormatMessageA`, `LocaleNameToLCID`, `CompareStringA` and
`LCMapStringA`. That changes the import direction D166 and D169 set.

This takes most of the list D881 left fail-closed, and amends D166, D169 and D881. The Concurrency
runtime names, `ctype<wchar_t>` and the wide `operator<<(float)` were
not in this game's list, so they stay unexported.

## What is implemented

- **The `wchar_t` streams** (`wstream.rs`):
  - `basic_streambuf<wchar_t>`: its constructor, destructor, `_Lock`,
    `_Unlock`, `sputc`, `sputn`, `_Pninc`, and the base-class virtuals
    `uflow`, `showmanyc`, `xsgetn`, `xsputn`, `setbuf`, `sync` and
    `imbue`;
  - `basic_ios<wchar_t>`: its constructor, destructor and `setstate`;
  - `basic_ostream<wchar_t>`: its constructor, destructor, `flush` and
    `_Osfx`.

  They use the `char` layouts of `docs/abi.md`, with two-byte elements
  and a `wchar_t` fill character. `eof()` is `0xFFFF`. Their vftables
  have the same slots as the `char` ones.
- **`codecvt<wchar_t, char, _Mbstatet>`** (`wcodecvt.rs`): its
  constructor, destructor and `in`, and the vftable with `do_in`,
  `do_out`, `do_unshift`, `do_length`, `do_always_noconv`,
  `do_max_length` and `do_encoding`. `_Cvt` comes from the "C" locale's
  `_Locinfo`. `do_in` follows the STL's `xlocale`: it calls `_Mbrtowc` for
  each element. When the output area fills, it returns `ok` even if input
  is left over. That is the STL's answer, and the standard would say
  `partial`.
- **`basic_istream<char>`**:
  - the extractors for `short`, `unsigned short`, `int`, `unsigned int`,
    `unsigned long long`, `float` and `bool` (with and without
    `boolalpha`);
  - the two manipulator extractors, `getline(char *, streamsize)` and the
    virtual-base destructor `??_D`;
  - `basic_iostream<char>::swap`.

  The integer field is the new host-tested `crt::iostream::IntField`: it
  follows `basefield`, accepts a `0x` prefix, and with base 0 reads a
  leading `0` as octal.
- **Other `char` stream members**:
  - `basic_ostream<char>`: `operator<<(const void *)` writes 16 uppercase
    hexadecimal digits, as `%p` does; also `tellp` and `seekp(pos_type)`;
  - `basic_streambuf<char>`: `overflow`, `sgetn` and `swap`;
  - `ios_base`: `operator!` and `_Ios_base_dtor`.
- **`ctype<char>`'s eight `do_*` members**: D881's existing functions,
  now exported by name.
- **Locale building**:
  - `_New_Locimp` makes a heap copy that takes a reference to each facet.
  - `_Locimp_Addfac` grows the vector to `id + 1` entries, at least 40.
    It takes a reference to the new facet, then releases the old one.
  - The deleting destructor of a heap `_Locimp` releases its facets and
    frees its vector and name.
- **`_Locinfo` and collation**:
  - `_Locinfo_ctor` and `_Locinfo_dtor` (the static forms), `_Getcoll`
    and `_Getctype`;
  - `_Strcoll` and `_Strxfrm`. In the "C" locale they compare and copy
    bytes. In a named locale they use `CompareStringA` with
    `SORT_STRINGSORT`, and `LCMapStringA` with `LCMAP_SORTKEY`.
- **`exception_ptr`** (`exptr.rs`):
  - the eight `__ExceptionPtr*` functions and
    `_Rethrow_future_exception`;
  - the object has the layout of `shared_ptr<const EXCEPTION_RECORD>`:
    the record, then a control block that is minwine's own (a count, the
    copied record, the copied object);
  - a C++ object is copied with its first catchable type's copy
    constructor, or with its bytes when the type is simple or has no copy
    constructor;
  - the ThrowInfo's destructor runs when the last reference goes;
  - a rethrow copies the object into its own frame and raises the copied
    record, so the handler destroys that copy;
  - a null pointer throws `bad_exception`;
  - with no memory, the result is one immortal `bad_alloc` pointer;
  - `_Rethrow_future_exception` owns its by-value argument, so it drops
    that reference before the raise.
- **Thrown errors**:
  - `_Throw_future_error` throws `future_error`, a `logic_error` whose
    text comes from `_Future_error_map`;
  - `_Xregex_error` throws `regex_error`, a `runtime_error` that carries
    `_Err` and the STL's texts;
  - `_XGetLastError` throws a `system_error` in the new
    `system_category`. That category's name is "system". Its message
    comes from `FormatMessageA`, or is "unknown error". Its condition
    comes from `_Winerror_map`.

  Each type has its own vftable, ThrowInfo and TypeDescriptor.
- **Threads**:
  - `_Execute_once` is `RtlRunOnceExecuteOnce`;
  - `_Cnd_register_at_thread_exit` and `_Cnd_unregister_at_thread_exit`
    use a table of 64 registrations. `_Cnd_do_broadcast_at_thread_exit`
    now handles the calling thread's registrations: it sets the flag to
    1, unlocks the mutex and broadcasts the condition variable;
  - the shared-pointer spin lock is one process-wide flag.
- **Vftables as data**: the eight `??_7` names are exported as `DATA`
  aliases of the tables that msvcp140 already constructs with
  (`basic_ios`, `basic_iostream`, `basic_istream`, `basic_ostream`,
  `basic_streambuf<char>`, `ctype<char>`), plus two new tables:
  - `ios_base`, whose one slot is the deleting destructor;
  - `_Facet_base`, a deleting destructor and two `_purecall` slots.

  A `.drectve` `-export:name=label,DATA` line exports each one.

## Observed, inferred, and where it came from

Nothing here has been observed on Windows. The behaviour was read from
the STL sources (`excptptr.cpp`, `xonce.cpp`, `locale.cpp`,
`xstrcoll.cpp`, the headers) for behaviour only. No code was copied.
The conformance case `m11_msvcp_clair_gaps` (`oracle = no`) checks the
C++ standard's rules and these choices. It prints the inferred answers
as `observe` lines:

- `do_encoding`;
- the value a `float` overflow stores;
- the grown vector's length;
- the collation code page;
- `_XGetLastError`'s message.

Inferred and not observed:

- the `_Locimp` copy and `MINCAT` of 40;
- `_Strcoll` and `_Strxfrm` in a named locale, which are not tested;
- `do_encoding` answering 1 for a single-byte page;
- `unsigned short` extraction clamping to `USHRT_MAX`;
- the limit of 64 at-thread-exit registrations, minwine's own (the STL
  grows its table).

## Known limits

- A rethrown object larger than 1 KiB is copied to the heap, and that
  block is not freed after the handler has destroyed the object.
- `_XGetLastError`'s text is whatever minwine's `FormatMessageA` gives. A
  run gave "unknown error" for `ERROR_ACCESS_DENIED`, where Windows says
  "Access is denied.".
- `basic_ostream<char>`'s existing `??_D` destroys only the ostream part,
  not `basic_ios`. The new `basic_istream` `??_D` destroys both. The
  ostream one was left as it was, because it is outside this batch.

## What this rules out

- Success stubs for any of the 85.
- Any copy of the STL's code. If that is ever wanted, it needs a licence
  decision first.
