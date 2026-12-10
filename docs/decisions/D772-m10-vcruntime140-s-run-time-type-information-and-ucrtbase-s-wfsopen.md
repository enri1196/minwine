# D772. M10: vcruntime140's run-time type information, and ucrtbase's _wfsopen

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** Almost every MSVC-built DLL of The Witcher 3 imports
`vcruntime140!__std_type_info_destroy_list`, and the start-up called
`__std_type_info_hash` (launch 3) and, through msvcp140's wide `_Fiopen`
(D773), `ucrtbase!_wfsopen` (launch 4). vcruntime140 gains the
`type_info` functions and `__RTDynamicCast`, over a host-tested
implementation in `crt::cxxeh::rtti`, and forwards `wcschr`, `wcsrchr`
and `wcsstr` to ucrtbase. ucrtbase gains `_wfsopen` and its `_o_` twin.

## The type_info functions

`type_info` keeps a pointer to an undecorated name (built on demand) and
the decorated name (`__std_type_info_data`: the pointer at 0, the
decorated name from 8).

- `__std_type_info_compare` is the sign of `strcmp` of the decorated
  names (equal pointers are equal at once).
- `__std_type_info_hash` is the 64-bit FNV-1a of the decorated name
  after its leading `.`, then `h ^ (h >> 32)` (inferred: Microsoft documents only that equal
  types hash alike; the program prints the hash of `.?AVfoo@@` for the
  native run).
- `__std_type_info_destroy_list` empties the module's list of
  undecorated names (an `SLIST_HEADER`, `RtlInterlockedFlushSList`) and
  frees each node.

## __RTDynamicCast

Over the x64 RTTI an object's vtable reaches (Microsoft's ABI: the
complete object locator, class hierarchy descriptor and base class
descriptors, all image-relative, typed in `crt::abi` beside the EH
records `crt::cxxeh` already reads):

- the complete object is found from the locator's offset;
- with single inheritance the target is the first visible base of that
  type;
- with multiple or virtual inheritance the source sub-object is found
  first; an upcast within its bases wins, else a down- or cross-cast to
  the one unambiguous, visible base of the target type;
- no match is NULL for a pointer cast. A failed reference cast should
  throw `std::bad_cast`; minwine cannot construct one in vcruntime140 yet,
  so it ends the process with `STATUS_NOT_IMPLEMENTED` (partial).

`crt::cxxeh::rtti`'s unit tests build the descriptors in memory and check
the down-, up- and cross-casts, the refusals and the hash.

## _wfsopen

`_fsopen` with a wide name and mode (D182's share modes), and
`_o__wfsopen` as its alias (D154).

## Under minwine (2026-12-10)

`m10_witcher_imports` checks compare and hash on equal and different
names and that `_SH_DENYWR` refuses a second writer with `EACCES` and
lets a reader open; all pass.

## Rules out

- Leaving `__RTDynamicCast` out: `sl.common.dll` and the XeSS DLLs
  (`libxess`, `libxess_fg`, `igxess`, `XeFX`) import it, and a missing
  export ends the process when called.
