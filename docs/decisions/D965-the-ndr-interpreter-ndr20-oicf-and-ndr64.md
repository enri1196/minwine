# D965. The NDR interpreter: NDR 2.0 /Oicf and NDR64 formats parsed into one type graph, the codes implemented, and the rest failing visibly

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`crates/rpc/src/ndr` parses MIDL's `/Oicf` procedure and type format
strings (`fmt20.rs`) and its NDR64 format structures (`fmt64.rs`) into one
type graph, and one engine marshals and unmarshals over it in either
transfer syntax (C706 chapter 14 for NDR 2.0, MS-RPCE 2.2.5 for NDR64). A
format code outside the list below fails the call with
`RPC_S_INTERNAL_ERROR` and a `rpcrt4: format code ... is not implemented`
log line; never with a guess.

## Implemented

- **Procedures.** `/Oicf` headers with `Oi_HAS_RPCFLAGS`, the explicit
  primitive handle (`FC_BIND_PRIMITIVE`) or the stub descriptor's
  implicit one, `Oi2` flags and extensions (`HasNewCorrDesc`: 6-byte
  correlation descriptors). NDR64 `NDR64_PROC_FORMAT` with handle types
  explicit primitive and implicit primitive.
- **NDR 2.0 types:** the base types (`FC_BYTE` to `FC_HYPER`,
  `FC_ENUM16/32`, `FC_INT3264/UINT3264`, `FC_ERROR_STATUS_T`, floats);
  `FC_RP`, `FC_UP`, `FC_OP` (simple and full forms); `FC_STRUCT`,
  `FC_CSTRUCT`, `FC_BOGUS_STRUCT`, `FC_FORCED_BOGUS_STRUCT` with members
  `FC_POINTER`, `FC_EMBEDDED_COMPLEX`, `FC_ALIGNM2/4/8`,
  `FC_STRUCTPAD1..7`, `FC_PAD`; `FC_CARRAY`, `FC_CVARRAY`, `FC_SMFARRAY`,
  `FC_LGFARRAY` (without `FC_PP`), `FC_BOGUS_ARRAY`; `FC_C_CSTRING`,
  `FC_C_WSTRING` and their `FC_STRING_SIZED` form; `FC_ENCAPSULATED_UNION`.
  Correlations: normal, pointer, top-level and constant, operators none,
  `FC_DEREFERENCE`, `FC_DIV_2`, `FC_MULT_2`, `FC_SUB_1`, `FC_ADD_1`.
- **NDR64 types:** base codes 1 to 8, `0x0b`, `0x0c`, `0x10`, `0x11`,
  `0x13`; `FC64_RP/UP/OP`; `FC64_STRUCT`, `FC64_CONF_STRUCT`,
  `FC64_BOGUS_STRUCT`, `FC64_FORCED_BOGUS_STRUCT`,
  `FC64_CONF_BOGUS_STRUCT`, `FC64_FORCED_CONF_BOGUS_STRUCT` with member
  codes base, `FC64_POINTER`, simple regions, `FC64_EMBEDDED_COMPLEX`,
  `FC64_STRUCTPADN`, `FC64_BUFFER_ALIGN`, `FC64_END`; `FC64_FIX_ARRAY`
  (no pointers), `FC64_CONF_ARRAY`, `FC64_CONFVAR_ARRAY`, the four bogus
  arrays (no offset descriptor); `FC64_CONF_CHAR_STRING`,
  `FC64_CONF_WCHAR_STRING` (sized or not); `FC64_ENCAPSULATED_UNION`.
  Expressions: `VAR`, `CONST32`, `CONST64`, `NOOP`, and `OPER` with
  `OP_DEREFERENCE`.
- These are every code the Sony binaries' 470 procedures use, in both
  syntaxes (D963), plus the neighbours a MIDL-shaped stub needs.

## Not implemented (fail visibly)

Object procedures (`Oi_OBJECT_PROC`, NDR64 `IsObject`), full pointers
(`Oi_FULL_PTR_USED`, `FC_FP`), pipes, interface pointers (`FC_IP`),
context handles and the non-primitive handle types (generic, context,
auto), `FC_PP` pointer layouts in arrays, user marshal (`FC_USER_MARSHAL`),
transmit/represent as, non-encapsulated unions, ranges, NDR64 expression
operators other than dereference, NDR64 bogus array offset descriptors,
conformant `[out]`-only structures, `[comm_status]`/`[fault_status]`
parameters (the client always raises).

## Rules of the engine

- Embedded pointees are deferred and written after their structure or
  array (C706); top-level `[ref]` pointers have no wire representation; a
  pointer to a pointer marshals the inner one as top-level.
- NDR 2.0 counts and referents are 4 bytes; NDR64's are 8, aligned 8.
- **Client.** Before marshalling, the fixed-size pointees of `[out]`-only
  parameters are zeroed, so the pointers embedded in them read as NULL and
  the unmarshaller allocates their pointees with the stub descriptor's
  `pfnAllocate`. The return value is widened to 64 bits.
- **Server.** The argument area is zeroed process-heap memory of the
  procedure's stack size; `[in]` data is unmarshalled into memory from
  `pfnAllocate`; `[out]`-only objects are allocated zeroed (at least their
  `ServerAllocSize`); after the manager returns, everything reachable from
  the parameters is freed once through `pfnFree`. A failed unmarshal frees
  what it allocated.
- Strings must end with their terminator within their length; offset plus
  length must not pass the maximum count; a negative or over-32-bit size
  is `RPC_S_INVALID_BOUND`; a NULL `[ref]` pointer
  `RPC_X_NULL_REF_POINTER`; short or inconsistent stub data
  `RPC_X_BAD_STUB_DATA`; an unknown union arm `RPC_S_INVALID_TAG`; an
  `enum16` over 0x7FFF `RPC_X_ENUM_VALUE_OUT_OF_RANGE` (Learn's codes).
- Format strings are parsed on every call (no cache yet).
