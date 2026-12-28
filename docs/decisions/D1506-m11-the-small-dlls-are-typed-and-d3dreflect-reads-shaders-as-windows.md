# D1506. M11: the small DLLs are typed, and D3DReflect reads shaders as Windows

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

d3dcompiler_47, usp10, msacm32, atiadlxx, amdxc64, dwmapi, winspool, msftedit, uiautomationcore, display-class and the
XInput DLLs take and give types that say what they mean. The defects that this showed are repaired, and what they answer
follows native runs D39 to D47 (`docs/m11-evidence/typed/`). This amends D437, D599, D752, D807, D858 and D905.

**Types.** `HPrinter`, `PrinterDefaults`, `Margins`, `Ratio`, `TimingInfo`, `Slot` (a gamepad's number), the six XInput
records and atiadlxx's context are types of their own; a provider, a callback and a window procedure are functions with
their signature. The reflection's interfaces are in `guest_common::com::shader`, its chunks in `nt_types::abi`.

## Defects of the DLLs before

Each part is one of `m11_typed_small` and fails with the DLLs before, in both widths where the DLL has both.

| DLL | before | shown by |
|---|---|---|
| d3dcompiler_47 | A shader that says it has 0xFFFFFFFF variables made the count of the objects wrap, and D3DReflect took memory without end. | `reflect-many` |
| d3dcompiler_47 | Counts and places that are not in the shader were taken, and gave names and types of nothing. Now `E_INVALIDARG`, and the program's place stays. | `reflect-claims` |
| usp10 | A cache whose place cannot be written was lost, one for each call. Two threads that shaped with one new cache each made one, and one of the two was lost. | `cache-read-only`, `cache-two` |
| usp10 | `ScriptFreeCache` looked at the mark of a block that another thread could have freed. | by reading |
| msacm32 | Preparing, converting and unpreparing wrote the whole header back as it had been read, so what another thread had written into `dwUser` meanwhile was lost. | `header-fields` |
| msacm32 | A stream was kept before its handle was written, and stayed when that failed. | by reading |
| atiadlxx | Two threads that ended one context both did, and the second could end a new one. A context whose place cannot be written stayed, and after sixteen there were none. | `amd` |

## What D3DReflect says of real shaders

D807 had its layouts from shipped shaders, and named them inferred. Run D43 had Microsoft's compiler make 22 shaders of
the models 4 and 5, of level 9 and of 5.1, and printed all that Windows' reflection says of them. The layouts are right.
These answers were not (`m11_d3dreflect_shaders`, which ended with an exception on the DLL before):

- The resources, buffers and variables of a shader of model 5.1, whose chunk has other lengths and another mark.
- A type's `GetSubType`, `GetBaseClass`, `GetNumInterfaces`, `GetInterfaceByIndex`, `IsOfType` and
  `ImplementsInterface`, and a variable's `GetInterfaceSlot`. The questions to a type of nothing are `E_FAIL`.
- The system value of what a pixel shader gives out, which the shader has as 0: target, depth, coverage and the depths
  that only grow or shrink.
- `GetMinFeatureLevel` of a shader for level 9 is 9_1, 9_2 or 9_3; of one that needs a feature of 11.1, 11_1.
- `IsSampleFrequencyShader` is a field of the statistics, not a matter of how an input is interpolated.
- `GetRequiresFlags` has `D3D_SHADER_REQUIRES_EARLY_DEPTH_STENCIL` for `[earlydepthstencil]`.

## What is answered now as Windows does

| call | before | now | run |
|---|---|---|---|
| `D3DReflect` without bytes, with another size than the container's, or with none | `E_INVALIDARG`, `E_FAIL` or a reflection | `D3DERR_INVALIDCALL` 0x8876086C | D39 |
| `D3DReflect` for another interface; without a place | `E_NOINTERFACE`; `E_INVALIDARG` | `E_INVALIDARG`; `E_FAIL` | D39 |
| `D3DReflect` that fails | wrote NULL | leaves the place | D39 |
| `DwmSetWindowAttribute` | 4 bytes, and values of the SDK's enumerations | 4 bytes and more, but of exactly 4 for 17 and the colours. Every value, but for the corners (up to 4) and the colours (24 bits, the default, and none for the border and the caption). 40 takes zeros of 8 bytes and more. Fewer than 4 bytes are `E_INVALIDARG` for each. | D40, D45, D46 |
| `DwmExtendFrameIntoClientArea` for a window that does not exist | `E_HANDLE` | `E_INVALIDARG` | D46 |
| `DwmGetColorizationColor` with a NULL place | `E_POINTER` | `E_INVALIDARG` | D39, D40 |
| `DwmGetCompositionTimingInfo` with another `cbSize` | `E_INVALIDARG` | `MILERR_MISMATCHED_SIZE` 0x88980090 | D39 |
| `ScriptFreeCache(NULL)` | `E_INVALIDARG` | `S_OK` | D39 |
| `UiaHostProviderFromHwnd` for a window that does not exist | `E_INVALIDARG` | `UIA_E_ELEMENTNOTAVAILABLE` 0x80040201 | D39 |

The tests are `m11_typed_small`, `m11_d3dreflect_shaders`, their 32-bit twins, `m11_typed_small_amd` and
`m11_dwm_values`. `m11_d3dreflect`, `dwm_attrs`, `t46_usp10` and `m11_hogwarts_dlls` expected some of the old answers, and
name the runs now.

## Deviations

- A container's checksum is not looked at; Windows answers `E_FAIL` for a wrong one. `ID3D12ShaderReflection` is still
  not answered (D807).
- `QueryInterface` of a reflection without a place is `E_POINTER`, as for every object of ours; Windows says `E_FAIL`.
- A type that is a member of itself uses up Windows' stack. Ours reflects 32 levels of it.
- Where Windows raises an exception ours answers with an error: `IsEqual`, `IsOfType` and `ImplementsInterface` of NULL,
  an interface past a type's last, margins at NULL, a printer or a stream without a place for its handle, a format to
  suggest without one. `DWMWA_SYSTEMBACKDROP_TYPE` with a value of 0x80000000 and more is `S_OK`.
- The attributes 13, 16 and 39 stay `E_NOTIMPL` for a value that asks for something (D437, D599).
- `OpenPrinter` without a name gives the print server on Windows; ours has none (D753). `UiaHostProviderFromHwnd` stays
  `E_NOTIMPL` for a window (D858). A stream's converted length is up to a frame shorter than Windows' (D1189).

**Inferred.** That each of the two features which make the level 11_1 does so alone; the system value of a stencil
reference that a pixel shader gives out, which the compiler of level 5 does not make; that attribute 40 looks at its
first four bytes alone.
