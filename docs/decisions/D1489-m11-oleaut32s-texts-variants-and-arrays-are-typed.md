# D1489. M11: oleaut32's texts, VARIANTs and arrays are typed, and what native runs D11 to D23 say (amends D321, D1320)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1492
- **Superseded by:** —

**Decision.** oleaut32 is converted to D1480's types in three groups. This is the first: strings, VARIANTs, arrays, conversions, arithmetic, formats, locales, names, times, `DispInvoke`'s helpers, the active objects and the class objects (`bstr`, `variant`, `safearray`, `convert`, `arith`, `format`, `locale`, `names`, `time`, `color`, `dispatch`, `active`, `class`, `late`). `handle.rs` names the handles, `system.rs` owns files and registry keys. `old.rs` gives the controls and the type libraries these functions with numbers, and goes away with the last group.

**An example.** `SafeArrayGetElement` was `(psa: Ptr, indices: Ptr, pv: Ptr)`. It is `(psa: GuestPtr<SafeArray>, indices: GuestPtr<i32>, pv: GuestPtr<u8>)`.

## Defects

Each fails in `m11_typed_oleaut32` on the DLL before, in both widths but for the one that is named; Windows passes the same checks (run D23) unless the table says otherwise.

| what was wrong | now | shown by |
|---|---|---|
| A VARIANT still had its object while the object was released. Its code could clear the VARIANT again: a second release. | It is empty first, as on Windows. The pointer stays. | `clear-again`, `clear-crash` |
| Two threads that lock one array at once lost locks: an array in use could be destroyed. | One step each. Windows loses some (run D12), so this check is ours. | `lock-race` |
| An array was locked while `SafeArrayDestroy` and `SafeArrayRedim` let its elements go: after a crash in one's `Release`, which the program caught, it was locked for ever. | It is not locked, as on Windows. | `destroy-unlocked` |
| The description of an array's records was used without a reference, and could go away meanwhile. | It is held while a record is put or got. | `record-elements` |
| A record in a VARIANT was copied with `RecordCreateCopy` and freed with `RecordDestroy`, which was inferred. | `GetSize`, a block of oleaut32's and `RecordCopy`; `RecordClear`, then the block is freed. | `records` |
| A copy was made, and the source's code called, before the destination was looked at. | A destination that cannot be cleared calls nothing. | `refused` |
| A bad address for the result lost a new string or a reference. | The address is tried first. Windows loses the string too, but not the reference (run D21): `bad-places` is ours in that. | `bad-places`, `copy-nowhere` |
| `SysReAllocString` and `SysReAllocStringLen` freed the old string before the new one was stored. | After. Windows frees it first as well (run D15): the check is ours. | `old-text` |
| Numbers were written byte by byte: another thread could read half of one. 64 bits only; in 32 bits a value of 8 bytes is written in two steps, as on Windows. | One store. | `number-whole` |
| A copy of a string that is NULL was NULL. | Empty in a VARIANT; NULL in an array of strings. | `null-texts` |
| `VarBstrCmp` left out the last byte of an odd count without a locale. | Compared. | `odd-texts` |
| An array could be locked more than 65535 times. | `E_UNEXPECTED`. | `lock-limit` |
| `SafeArrayPtrOfIndex` of an array without data gave an address. | `E_INVALIDARG`. | `without-data` |
| A default property that fails, and one that is an object: every function said `DISP_E_TYPEMISMATCH`, and held the object while it was asked. | See below. | `failed-invoke`, `more-invokes`, `operands` |
| Both operands were asked for their property before either was looked at. | See below. | `pairs`, `beside-decimal`, `two-refused` |

A VARIANT, an array's description and an array of arguments are read once, as a whole: what was looked at is what is used.

## Operands, by runs D16 to D22

- When the property fails, `VariantChangeType` and the `Var…FromDisp` functions clear what `Invoke` left, and are `DISP_E_TYPEMISMATCH`. The arithmetic functions, `VarCat`, `VarCmp` and `VarFormat` answer `Invoke`'s own error, and do not look at what it left.
- A property that is a `VT_UNKNOWN`, or such an operand, is `DISP_E_BADVARTYPE` in `VarAdd`, `VarSub`, `VarMul`, `VarDiv` and `VarCmp`, and `DISP_E_TYPEMISMATCH` elsewhere.
- These five look at the types of both operands before they ask an object: arrays and records first, then `VT_UNKNOWN` and the integers that Basic has not. The four sums also refuse errors, but only after a string beside one is a number unless it is `VarAdd`; and `VT_NULL` beside a `VT_DISPATCH` is Null without a question; in `VarAdd` beside a string too.
- Then the left operand has its value taken and the right one after it. What makes the left one no operand, such as a string that is no number, ends it before the right one is asked. `VarAdd`, `VarCat` and `VarCmp` take a string as it is.
- `VarCmp` takes a `VT_INT` on the left alone. On the right it is `DISP_E_BADVARTYPE` beside anything; `crates/automation` had it on both sides.

## Deviations

- `VarNeg`, `VarCat` and `VarFormat` lose the object that a default property gives (run D17). Ours release it. A program sees a `Release` more.
- `SafeArrayLock` does not lose locks.

**Inferred.** That `VarMul` and `VarDiv` ask in `VarAdd`'s order beside every type: run D19 has `VarAdd` and `VarSub`, and runs D18, D20 and D22 the others beside some.

## What stays

- A crash in the `Release` of the old value of a VARIANT that is being copied over loses the finished copy: a fault that the program's handler takes runs none of oleaut32's code.
- An array that is made larger or smaller while another thread uses its data is the program's race, as on Windows.
- `SetRecordInfo` takes the new description's reference before it lets the old one go; Windows does it the other way round.

## Speed

Nanoseconds of a call before and after, best of three interleaved runs each, on one machine:

| | 64 bits | 32 bits |
|---|---|---|
| `VariantCopy` of a number | 3.2, 3.8 | 4.1, 5.0 |
| `VariantCopy` and clear of a string | 18.9, 20.8 | 23.9, 26.7 |
| `VariantChangeType`, integer to double | 18.7, 9.5 | 34.4, 28.2 |
| `VariantChangeType`, integer to string | 55.0, 46.7 | 100, 94 |
| `VarAdd` | 51.4, 56.6 | 79.5, 74.7 |
| `VarCmp` | 44.8, 42.7 | 72.0, 62.4 |
| `SafeArrayPutElement` | 4.4, 10.7 | 8.0, 12.2 |
| `SafeArrayGetElement` | 4.3, 10.8 | 7.8, 12.5 |
| `SafeArrayAccessData` and `UnaccessData` | 1.9, 7.9 | 3.1, 9.3 |
| `SafeArrayCopy` and destroy | 251, 250 | 420, 412 |

What the three array functions lose is the two locked instructions that count a lock. The others were wrong without them.

## What calls what under a lock

oleaut32 has no lock of its own in this group. An array's count is raised while an element is put, got or copied, which calls the element's object or description, as on Windows; it is not raised while elements are let go.

## What this rules out

No code of this group takes a number for an address, a handle or an interface pointer, and none outside `ptr.rs` and `imports.rs` is `unsafe`. A value of the program's is not looked at twice.
