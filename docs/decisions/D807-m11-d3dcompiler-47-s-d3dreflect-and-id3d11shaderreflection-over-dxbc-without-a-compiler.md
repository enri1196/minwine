# D807. M11: d3dcompiler_47's D3DReflect and ID3D11ShaderReflection over DXBC, without a compiler

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D1171, D1506
- **Superseded by:** —

**Decision.** minwine ships its own `d3dcompiler_47.dll` with one export,
`D3DReflect`, and the four reflection interfaces of `d3d11shader.h`:
`ID3D11ShaderReflection` and its constant buffer, variable and type
interfaces. There is no compiler or disassembler.

## Why

- After D805, God of War (2018) stopped at
  `d3dcompiler_47.dll!D3DReflect is not implemented`. The DLL was
  synthesized (`docs/known-dlls.txt`).
- `D3DReflect` is the only function its import table takes from that DLL
  (llvm-readobj).
- DXVK 3.2.1 (D762) does not bring a d3dcompiler, and Windows ships
  `d3dcompiler_47.dll` in System32.

## How it works

- **The container parser.** `crates/dxbc` (no_std) reads a DXBC container
  and its chunks:
  - RDEF with RD11: constant buffers, bindings, variables, types and
    members;
  - the signatures: ISGN, OSGN and PCSG, ISG1, OSG1 and PSG1, and OSG5;
  - STAT, in its SM4 and SM5 lengths;
  - the shader's version token, `dcl_thread_group`, and whether a pixel
    shader input is interpolated per sample (SHDR or SHEX);
  - SFI0's requires-flags word.

  Its layouts are typed `abi_struct!`s in `nt_types::abi`
  (`crates/nt-types/src/abi/d3dcompiler.rs`). The `D3D11_*_DESC`
  structures are the SDK's.
- **`D3DReflect(src, size, riid, out)`.**
  - It copies the blob to the process heap.
  - It plans every sub-object breadth-first in one block, so their
    addresses stay stable for the object's life:
    - one per constant buffer;
    - one per variable;
    - one per type of a variable or a structure member (a member's type
      carries the member's offset).
  - It returns the reflection object.
  - It refuses:
    - a NULL `out`, or a NULL or empty blob, with `E_INVALIDARG`;
    - any interface but `IID_ID3D11ShaderReflection` with
      `E_NOINTERFACE`;
    - a blob that is not a container with `E_FAIL`.
  - The object's `QueryInterface` also answers `IUnknown`.
  - Every name the object hands out points into the copy, which lives
    until the last `Release`.
- **Lookups that match nothing.** An index or name that matches nothing
  gets a shared invalid object, as the SDK documents ("returns a pointer
  to an object that is not valid"). Its `GetDesc` answers `E_FAIL`.
- **Counts and levels.**
  - The instruction counts come from STAT;
    `GetBitwiseInstructionCount` answers 0.
  - The minimum feature level comes from the shader model.
  - The thread group size comes from SHEX.

## What is documented and what is inferred

- **Documented (Learn and `d3d11shader.h`):** the interfaces, their slots
  and the descriptions.
- **Inferred:**
  - the RDEF, signature and STAT layouts, which are minwine's reading of
    shipped containers;
  - every error code for a bad argument;
  - that the container's checksum is not checked;
  - the minimum feature level per shader model.
- **Not answered:** `ID3D12ShaderReflection`, which needs its own IID and
  vtable, and DXIL containers. Both get `E_NOINTERFACE` or `E_FAIL`.
- `tests/guest-progs/m11_d3dreflect.c` prints every value, so a native run
  can settle the inferred parts.

## Tests

- `dxbc` unit tests: a container built from the typed layouts.
- `conformance:m11_d3dreflect` covers:
  - a vs_5_0 container with RDEF: a constant buffer with a structure
    variable and a float4, two bindings, two inputs and one output;
  - a cs_5_0 container with thread group 8 x 4 x 2;
  - the invalid objects and the refusals.

## Placement

- Image base `0x3FF8_3500_0000` (`docs/abi.md`); it imports ntdll only.
- `api/scope.txt` tier `later`, with `plan d3dcompiler_47.dll D3DReflect
  M11`.
