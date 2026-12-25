# D169. Building msvcp140: the ABI form, the objects and what stays open (M8b Task 14)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** D906, D1176, D1177
- **Superseded by:** —

Recorded on 2026-11-04, before the code, for the user's review. **Approved by
the user on 2026-11-04.** Its Windows-only items remain open. It makes the
choices D166 left to Task 14 for `guest-dlls/msvcp140`. Sources: the C++
standard ([iostreams], [locales], [thread], [syserr]) for behaviour;
Microsoft Learn ("x64 calling convention", "/vd (Disable Construction
Displacements)", "vtordisp pragma", "fopen", "printf", "_fsopen") for the
Microsoft rules; the pinned `microsoft/STL` headers (D166, commit
`e1ed302683e5e822f663fbb0f44cee7e9ddc6af0`) for layouts only, cited by
header in `docs/abi.md`. No code is copied from them, nothing of them enters
the build, and `stl/src` was not read.

- **The `_MSVC_STL_VERSION` discrepancy.** D166 asked for "the
  `_MSVC_STL_VERSION` 143, non-ABI-break form". The pinned `yvals_core.h`
  says `_MSVC_STL_VERSION 145` and `_MSVC_STL_UPDATE 202611L`. Read in
  full, the headers have no ABI-break or vNext switch: `_MSVC_STL_VERSION`
  is defined once and tested nowhere in `stl/inc`, and the layouts that
  differ from what a fresh design would choose are kept and marked
  "TRANSITION, ABI" (`_Locbase`, `locale::id`, `_Mtx_internal_imp_t`,
  `fpos::_Fpos`, `codecvt_base` deriving from `facet`). 143 and 145 are the
  STL's numbers for the Visual Studio 2022 and 2026 toolsets; both ship
  `msvcp140.dll` (`yvals.h`, `_CRT_MSVCP_CURRENT`), whose exported ABI does
  not change between them. **So msvcp140 targets the layouts as the pinned
  headers state them, with no macro form to choose.** D166's "143" is read as
  "the msvcp140 ABI that glslang's toolset (19.44, STL 143) uses", which is
  the same ABI. Every layout below that glslang's machine code also touches
  was checked against it (the offsets in `docs/abi.md`), and all agree. The
  conditional members are taken in their non-`_CRTBLD`, non-`_M_CEE`,
  non-`_DEBUG` form, which is what a `/MD` program's inlined code sees, and
  the `_CRTBLD`-only member functions (`ipfx`, `opfx`, `locale::empty`) are
  not exported, as D166's list does not name them.
- **Virtual inheritance.** `basic_istream` and `basic_ostream` are declared
  under `#pragma vtordisp(push, 2)` (`istream`, `__msvc_ostream.hpp`,
  `iosfwd`), so each has a 4-byte vtordisp before its virtual `basic_ios`;
  `basic_iostream` inherits it. Constructors of classes with virtual bases
  take the hidden "most derived" `int` after the declared parameters, and
  construct the virtual base only when it is nonzero (Learn, "x64 calling
  convention" for the registers; the MS ABI rule as glslang's call sites
  show it: `basic_ostream(sb, false)` is called with R9D = 0 from the
  inlined `ofstream`). A destructor whose vftable slot lives in the virtual
  base receives `this` pointing at the virtual base as the class's own
  layout places it (`+0x10` ostream, `+0x18` istream, `+0x20` iostream),
  and finds the real virtual base through the vbptr. Our constructors and
  destructors write the vtordisp as (real offset - static offset) when they
  install their vftable, and our vftable entries subtract it, so they are
  right in a derived object's construction window too.
- **The standard streams.** `cin`, `cout` and `cerr` are constructed at
  process attach (msvcp140's entry point), in that object form, over three
  stream buffers that have `basic_filebuf<char>`'s layout and virtual
  function semantics for an unconverted file ([filebuf.virtuals]), over
  ucrtbase's `stdin`, `stdout` and `stderr`. They keep no buffer of their
  own (`setg`/`setp` null), so every character reaches ucrtbase's `FILE`:
  that is "synchronized with stdio" ([ios.members.static],
  `sync_with_stdio(true)`), and `printf` and `cout` interleave correctly.
  Microsoft's buffers share the `FILE`'s buffer through
  `_get_stream_buffer_pointers`, which our ucrtbase lacks (D166's ledger);
  that is an optimization with the same observable order. `cin` and `cerr`
  are tied to `cout`, `cerr` has `unitbuf` ([narrow.stream.objects]). The
  buffers' `_Lock`/`_Unlock` are ucrtbase's `_lock_file`/`_unlock_file`.
  Nothing is flushed at detach: there is nothing buffered on our side, and
  ucrtbase flushes its streams at exit.
- **Locales.** One `_Locimp`, the classic and global locale, built at
  process attach, holds one facet: `codecvt<char, char, _Mbstatet>`, which
  gets its `id` from `_Id_cnt` there, as the inlined `_Get_index` would. The
  inlined `use_facet` of a program finds it in `_Facetvec`, or gets a new
  one from `_Getcat`. No exported function constructs a named locale, so
  every locale a program can reach through our exports is classic. Our
  number formatting is that of the classic `num_put`/`numpunct` ([locale.num.put],
  no grouping, `.`), and `basic_ios::widen` is `ctype<char>::widen`'s
  identity. A program that imbues a locale with a `codecvt<char, char>`
  whose `always_noconv()` is false into a standard stream gets a visible
  failure (below); converting file buffers are the program's own inlined
  `basic_filebuf`.
- **Number conversion** is new pure logic in `crates/crt` (`iostream`):
  [facet.num.put.virtuals] stages 1 to 3 over the existing `float` layouts,
  and the parse of [facet.num.get.virtuals] for `double` over `strto`. The
  rounding of a decimal conversion is the current MXCSR mode (Learn,
  "printf": since Windows 10 2004 exact values round to nearest even, the
  current mode honoured). Whether msvcp140's own `sprintf_s` options give
  exactly that is open until Windows is observed.
- **Exceptions.** `_Xbad_alloc`, `_Xlength_error`, `_Xout_of_range`,
  `_Xbad_function_call`, `_Throw_Cpp_error` and `ios_base::failure` (from
  `clear` when `exceptions()` asks for it) are thrown with
  vcruntime140's `_CxxThrowException` and ThrowInfo graphs in `global_asm!`
  (`.rva`), with the properties MSVC itself emits (glslang's own
  `bad_alloc` ThrowInfo: `bad_alloc` has property 0x10, the others 0, each
  with a copy constructor). Messages use `__std_exception_copy`'s owned form,
  as `exception(const char*)` does in `vcruntime_exception.h`.
  `system_error` carries `generic_category()` or `iostream_category()`
  objects of our own, with the `error_category` vftable and `_Addr` values
  (3 and 5) of `system_error`; `message()` returns a Microsoft-layout
  `std::string` (`xstring`'s `_String_val`). `_Syserror_map(e)` returns the
  `errc` enumerator's name with spaces ([syserr], `errc`), "unknown error"
  otherwise; `_Winerror_map(e)` maps the Win32 errors whose meaning is one
  POSIX condition (Learn "System Error Codes" and "errno constants") and
  returns 0 ("no mapping", `system_error`'s `default_error_condition`)
  otherwise. Microsoft's exact texts and table are open until observed.
- **RTTI.** Our vftables have no complete object locator (the slot before
  them is 0). vcruntime140 has no `__RTtypeid` or `__RTDynamicCast` yet, so
  no program can use one; a program that calls them fails at the missing
  import, visibly. The ThrowInfo TypeDescriptors are real (their names are
  what catch matching compares, D165); their `type_info` vftable pointer is
  a local table whose one entry fails fast, since TypeDescriptors are never
  destroyed.
- **`_Lockit`.** Eight recursive locks (critical sections), indexed by the
  kind, created at process attach; kinds 0 (locale), 2 (stream) and 3
  (debug) are the ones `yvals.h` names. A kind outside 0 to 7 fails fast
  with `STATUS_NOT_IMPLEMENTED`.
- **Threads.** `_Mtx_lock`/`_Mtx_unlock` work on the inlined
  `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`, `mutex`): an SRW lock at
  its `_M_srw_lock`, the owner in `_Thread_id` (-1 when free) and the depth
  in `_Count`; a second lock of a non-recursive mutex by its owner returns
  `_Busy`, which the inlined `lock()` turns into
  `resource_deadlock_would_occur` ([thread.mutex.requirements.mutex]).
  `_Thrd_join` waits for the handle, stores the exit code and closes it.
  `_Thrd_id` is the TEB's thread id. `_Cnd_do_broadcast_at_thread_exit`
  has nothing to do: the registration function is not exported, so nothing
  can be registered.
- **`_Fiopen`** maps the open mode by [filebuf.members]'s table to an
  `fopen` mode, honours `ate` (seek to the end, close on failure) and the
  Microsoft `_Nocreate`/`_Noreplace` bits, and opens through ucrtbase's
  `fopen`, which shares read and write (`_SH_DENYNO`, the default `prot`).
  Another `prot` needs `_fsopen`, which our ucrtbase lacks: it fails fast with
  `STATUS_NOT_IMPLEMENTED`. The wide `_Fiopen` is not one of the 96 names.
- **Failing visibly.** A path we do not implement ends the process with
  `STATUS_NOT_IMPLEMENTED` through guest-common's `fail_fast`, as other guest
  DLLs do. That covers: a `_Lockit` kind above 7, a `prot` other than
  `_SH_DENYNO`, and a converting `codecvt` imbued into a standard stream.
- **Imports** stay as D166 says: ntdll (critical sections, SRW locks, the
  wait and thread query, `NtClose`), ucrtbase (`malloc`, `free`, the stdio
  functions, `__acrt_iob_func`, `_errno`) and vcruntime140
  (`_CxxThrowException`, `__std_exception_copy`, `__std_exception_destroy`).
- **No `catch (...)` in our I/O functions.** The header's inserters and
  extractors catch any exception from the stream buffer, set `badbit` and
  rethrow only if `exceptions()` has it (`_CATCH_IO_END`). Our Rust frames
  cannot catch a C++ exception, so one thrown by a program's stream buffer
  leaves through our function without setting `badbit`, and the sentry's
  `_Unlock` does not run. The buffers a `/MD` program inlines throw only
  `bad_alloc`; the affected exports are `partial` in `api/status.txt`.
- **Standard streams' `_Stdstr`.** `basic_ios::init(sb, true)` marks the
  stream as standard (`_Stdstr` 1), and `~ios_base` then leaves its storage
  alone, as for Microsoft's standard streams; Microsoft also counts such
  streams so that a program's own `isstd` stream is freed with the last
  one. Only our three objects pass `true` in practice.
- **Wine differs (D49).** Run under Wine 11.21 with Wine's msvcp140, the
  `msvcp140_abi` fixture shows Wine writing `%a` with a precision for
  `fixed|scientific` (the standard specifies none), leaving the value
  unchanged on a failed `double` extraction (the standard stores zero),
  `cerr` not tied or unit-buffered and `cin` not tied ([narrow.stream.objects]
  requires both), a different facet numbering, and then the debugger
  attaching; the case is `oracle = no`, and Wine is not the reference.
- **Open until Windows is observed:** the float rounding options above;
  `_Syserror_map`'s and `_Winerror_map`'s exact contents; the out-of-range
  rule of `operator>>(double&)` (here: `strtod`'s value and `failbit`);
  whether Microsoft's standard streams and ours differ in any observable
  buffering (for example `cout.rdbuf()->in_avail()`).
