# D881. M11: msvcp140's locale data objects, ctype<char>, time_put<char> and stream members; the rest of the batch stays fail-closed

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D906, D1177
- **Superseded by:** —

An application's modules import 128 names from `msvcp140.dll` that
minwine's msvcp140 did not export. Each gets one of D880's outcomes:
implemented with tests, left unexported (it binds to a fail-closed thunk,
D54), or not applicable. There are no success stubs. 65 names are
implemented; 63 stay unexported.

## The data imports first

Seven of the names are data: the `locale::id` objects of
`ctype<char>`, `ctype<wchar_t>`, `codecvt<wchar_t, char, _Mbstatet>`,
`collate<char>`, `numpunct<char>`, `numpunct<wchar_t>` and
`time_put<char, ostreambuf_iterator<char>>`. A data import that binds to
a code thunk is read as data and fails at its first use, as D880 found
for `std::clog`. Each is now a real `locale::id`, one `size_t`:

- `ctype<char>::id` is stamped from `_Id_cnt` at process attach, and the
  classic locale holds a "C" `ctype<char>` at that index, the way
  `codecvt<char, char, _Mbstatet>` was already held (D169).
- The other six are zero until `locale::id::operator size_t` stamps them
  on first use, the header's protocol. Their facets' code is the
  program's own (`numpunct`, `collate`), ours (`time_put<char>`), or not
  provided (the `wchar_t` facets, which stay fail-closed).

Which value each id holds in Microsoft's msvcp140 after its attach is
not observed.

## Implemented

- **`ctype<char>`**: `_Getcat`, both `tolower` members, and the facet
  with its `_Ctypevec` (`_Table` is ucrtbase's "C" class table, captured
  at attach, not owned). The vftable's slot order (the `do_*` overloads
  in Microsoft's reversed order) and `_Table`'s offset 0x18 were read
  from Microsoft's msvcp140.dll 14.51.36247.0: the addresses in its
  exported `??_7` vftables matched against its export names, and the
  one-instruction accessor `ctype<char>::table`. No other code of it was
  read.
- **`locale::facet`**: its constructor, destructor, `_Incref` and
  `_Decref`; **`locale::_Init(bool)`**, the global `_Locimp` with an
  optional reference.
- **`_Locinfo(const char *)` and `~_Locinfo()`**: the locale lock is held
  for the object's lifetime. As the header's comments say ("switch to a
  named locale", "revert locale"), the constructor keeps
  `setlocale(LC_ALL, NULL)` in `_Oldlocname` and stores
  `setlocale(LC_ALL, name)`'s answer, or `*`, in `_Newlocname`; the
  destructor restores a nonempty old name. `_Getfalse`, `_Gettrue`,
  `_Getlconv` (ucrtbase's `localeconv`), `_Yarn<char>::c_str` and
  `_Yarn<char>::operator=(const char *)`.
- **`time_put<char>`**: `_Getcat`, `put` for one specifier and `put`
  with a pattern. `do_put` formats through ucrtbase's `strftime` with a
  leading `!`, which tells an empty field from a failed one; a field over
  255 characters is dropped. The facet carries no `_Tnames` or `_Cvt`:
  the program reaches it only through `put` and its vftable.
- **`basic_streambuf<char>`**: `gbump`, `pbump`, `setg`, both `setp`
  forms, `_Gnavail`, `_Pnavail`, `_Gndec`, `in_avail`, `pubsync`,
  `snextc`, the six-pointer `_Init`, and the base's `pbackfail`,
  `underflow`, `seekoff` and `seekpos`.
- **`basic_istream<char>`**: `get()`, `get(char &)`, `gcount`, `peek`,
  `putback`, `readsome`, `_Ipfx` and `seekg(pos_type)`, as
  [istream.unformatted] describes them.
- **`ios_base`**: `bad`, `eof`, `fail`, `operator bool`, `rdstate`,
  `exceptions() const`, `setf(fmtflags)`, `getloc`; the manipulators
  `setprecision` and `setiosflags`.
- **`basic_ostream<char>`**: the inserters for `short`, `long`,
  `unsigned long` and `long double` ([ostream.inserters.arithmetic]).
- **`_Xinvalid_argument`**, with a ThrowInfo graph for
  `invalid_argument`, and **`_Random_device`** over ucrtbase's `rand_s`.

msvcp140 now also imports ucrtbase's `setlocale`, `localeconv`,
`__pctype_func`, `rand_s` and `strftime`.

## Left fail-closed

These are reached only by modules outside the startup path, or need a
design of their own:

- **The `wchar_t` streams and facets**: the `basic_ios`,
  `basic_streambuf` and `basic_iostream` members for `wchar_t`, the wide
  `operator<<(float)`, `flush` and `_Osfx`, `ctype<wchar_t>::_Getcat` and
  `widen`, and `codecvt<wchar_t, char, _Mbstatet>`'s constructor,
  destructor, `in` and `out`.
- **Locale building**: `_Locimp::_Addfac`, `_Locimp_Addfac` and
  `_New_Locimp`. minwine has one static `_Locimp`; a locale with an
  added facet is a separate change.
- **`collate<char>`'s helpers**: `_Locinfo::_Getcoll`, `_Strcoll` and
  `_Strxfrm`.
- **The Concurrency runtime and `exception_ptr`**: the
  `task_continuation_context` constructor, `_ContextCallback`'s three
  members, `platform::GetCurrentThreadId`, the six `_TaskEventLogger`
  members, `_Schedule_chore`, `_Release_chore`,
  `_ExceptionHolder::ReportUnhandledError`, `_ReportUnobservedException`,
  the seven `__ExceptionPtr*` functions, `_Rethrow_future_exception` and
  `_Throw_future_error`. They need a thread-pool scheduler and copies of
  thrown objects.
- **`_Cnd_register_at_thread_exit` and
  `_Cnd_unregister_at_thread_exit`**: D169's
  `_Cnd_do_broadcast_at_thread_exit` relies on no registration being
  possible.
- **`_Xregex_error`**, `operator<<(const void *)`, and the two `swap`
  members of `basic_streambuf<char>` and `basic_iostream<char>`.
- **vcruntime140's `__RTtypeid` and `__std_type_info_name`**, which the
  same modules import. They are vcruntime140's, not msvcp140's.
  `__std_type_info_name` returns the undecorated type name, cached in the
  caller's list, and vcruntime140 has no undecorator; `__RTtypeid` would
  also need `bad_typeid` and `__non_rtti_object` throw graphs. Both wait
  for a vcruntime140 batch.

## Unobserved on Windows

Inferred from the headers and the C++ standard, and printed as `observe`
lines by the conformance case `m11_msvcp_locale_streams`
(`oracle = no`):

- the ids' values after attach, and whether the classic locale holds a
  `ctype<char>`;
- `_Locinfo`'s `_Oldlocname`;
- a trailing `%` in a `time_put` pattern, copied as it is;
- the exception `_Random_device` throws when `rand_s` fails
  (`out_of_range`), and that `_Locinfo(NULL)` throws `runtime_error`.

No native run was made for this decision.

This decision rules out:

- zeroed buffers in place of the data objects;
- success stubs for the Concurrency runtime or `exception_ptr`;
- locales other than the classic one in this batch.
