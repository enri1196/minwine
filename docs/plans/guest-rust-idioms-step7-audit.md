# Step 7 audit: typed guest memory

Status: audit for step 7 of `docs/plans/guest-rust-idioms.md` (§2.3, D682
item 6). No code changes. Measured on master at d178eaa0 (2026-12-03).
Step 7's first migration unit lands under a D entry written first, which
settles the rulings in §3.

## 1. Method

**Inputs, extracted from codegraph's index** (`.codegraph/codegraph.db`,
up to date with d178eaa0):
- **Constants.** Every integer `const` under `guest-dlls/` comes from the
  node table, with the functions that use it from the `references`
  edges. The script is in §6.
- **Slice callers.** Codegraph records the callers of `ptr::bytes_mut`,
  `ptr::u16_slice_mut` and `ptr::bytes` as unresolved references, because
  every DLL reaches them through its own `crate::ptr` re-export. It finds
  54 mutable callers in 24 files. A grep cross-check finds the same 54.
- **Literal offsets.** `si + 60`, `p + 0xA4` and the like are not
  symbols, so codegraph cannot see them. A pattern search lists them
  (§6). It finds 1,386 call sites. It misses some forms, which each
  group section lists under "Surprises".

**Classification.** Six agents each audited one group of DLLs, reading and
tracing code with the codegraph tools, and wrote §§A–F below. Every layout
got one class:

| class | meaning | becomes |
|---|---|---|
| value | not a layout: message ids, error codes, flags, limits, element strides | stays; strides become `GuestPtr::add` / `GuestSlice` |
| abi | a structure Windows defines and a program or Windows code can see | `#[repr(C)]` struct with const size and offset asserts |
| private | minwine's own layout that only its DLL reads | a Rust struct owned through `guest-common::heap`, within §3's limits |
| shared | minwine's own layout that another DLL, the host or the program reads | `#[repr(C)]`, with a D entry naming the reader |

**Checks.** Each section's counts add up to its inputs; the sections say
so. I spot-checked three of the defects in §4 against the code.

## 2. Totals

**Constants** (3,136 of types `u32`, `u64`, `usize`, `i64`, `isize`):

| group | crates | value | abi | private | shared |
|---|---|---|---|---|---|
| A | user32, gdi32, imm32, uxtheme, dwmapi, shcore, shell32 | 981 | 9 | 9 | 1 |
| B | comctl32, combase, ole32, oleaut32 | 572 | 53 | 229 | 0 |
| C | kernelbase, kernel32, advapi32, shlwapi, bcrypt, guest-common | 347 | 8 | 19 | 1 |
| D | ntdll, vcruntime-eh, vcruntime140 | 140 | 39 | 80 | 41 |
| E | ucrtbase, msvcrt, msvcp140 | 165 | 132 | 40 | 0 |
| F | mmdevapi, xaudio2_9, winmm, dinput-core, dinput, dinput8, xinput1_4 | 107 | 36 | 125 | 2 |
| **all** | | **2,312** | **277** | **502** | **45** |

- **Layout constants: 824 of the 3,136.** The plan counted 468 by a
  narrower measure.
- **The narrower inventory type filter.** Re-run over every integer type,
  the inventory adds 262 constants: `i32` 219, `u16` 33, `u8` 10. None of
  them is used as an address offset. The `DWLP_*` indexes among them are
  window-data indexes, covered in §A.

**Literal-offset sites:**

| group | sites |
|---|---|
| A | 222 |
| B | 321 |
| C | 410 |
| D | 223 |
| E | 152 |
| F | 58 |
| **all** | **1,386** |

- **What they are.** Most are offsets into a structure. A large minority
  are element strides (`p + 2 * i`), which belong to the value class.
  About 40 are false positives, where the `+ n` is in the value written
  rather than the address.
- **Forms the pattern misses** add roughly 150 more:
  - Windows structures built as local `[u64; N]` arrays;
  - `word(&data, N)` reads;
  - literals inside `ptr::copy` and `ptr::fill` calls;
  - vtable slot numbers;
  - `(offset, value)` tables.

**Slice callers:**

| function | callers | where |
|---|---|---|
| `bytes_mut` and `u16_slice_mut` (mutable) | 54 | user32 9, comctl32 1, kernelbase 5, bcrypt 24, ntdll 2, CRTs 6, audio 7 |
| `ptr::bytes` (read-only) | 95 | after dropping same-named functions such as `Rc::bytes` and `str::bytes` |

A fourth function with an unbounded lifetime is missing from the plan:
bcrypt's `ptr::state<'a, T>() -> &'a mut T`, over key and hash objects in
the program's `pbKeyObject`.

**Migration units:** 75 one-commit units in all:

| group | units |
|---|---|
| A | 13 |
| B | 14 |
| C | 16 |
| D | 12 |
| E | 11 |
| F | 9 |

## 3. Rulings needed before migration

The audit found places where §2.3's "private layouts become ordinary Rust
structs" would break D14 or change what a program sees. The D entry for
step 7 should settle these. Each item gives the recommendation.

1. **Memory a program can reach is never behind a Rust reference.**
   - **Where this applies:**
     - COM objects: the program passes `this`, and the code identifies the
       object through it (combase, mmdevapi, xaudio2, dinput).
     - CRT state whose interior pointers the program holds: errno, `FILE`
       buffers, `lconv`, `tm`.
     - bcrypt's key objects inside the program's buffer.
     - comctl32 and user32 state blocks used across `SendMessageW`, which
       the program can re-enter or destroy during the call.
   - **What the struct type is for:** these memories get a `#[repr(C)]`
     Rust struct type that `GuestPtr<T>` projects into. No `&T` or `&mut T`
     is formed. A field is read again after every call out of the DLL.
   - **What ownership covers:** owners (`Box`/`ComBox` in `ProcessHeap`)
     allocate and free; they do not lend references.
2. **COM objects keep a fixed `#[repr(C)]` head.**
   - The vtable pointers sit at today's offsets, because programs compare
     interface pointers and the code reaches the object as `this - off`.
     Examples: IMMEndpoint at +8, the activation operation's IUnknown at
     +80 (D512).
   - Only the tail after the head (reference counts, state) is free to
     change.
3. **Block sizes a program can observe stay as they are.** Each struct
   that replaces a heap block a program can see in a heap walk gets a size
   assert. Examples:
   - user32: combo 48, dialog 56, list box 84;
   - ntdll: pool object 184, waiter 528, timer queue 56/96;
   - ucrtbase: `Ptd` 624/488;
   - vcruntime: its block, 24.
4. **Handles that are heap addresses stay heap addresses.** HDWP, the find
   handles, registered waits and moveable `HLOCAL`s keep their values and
   their magic-first validation. They do not move to `handles::Table`,
   which would change the handle values programs see.
5. **Where ABI structs live.**
   - **NT and Win32 types:** `nt_types::abi`, including types several
     groups need: RECT, POINT, SIZE, MSG, NMHDR, CREATESTRUCTW,
     DRAWITEMSTRUCT, LOGFONTW, STARTUPINFOW, OVERLAPPED, GUID, PROPVARIANT,
     WAVEFORMATEX.
   - **CRT and STL types:** `crt::abi`, with the STL classes local to
     msvcp140. Group E's proposal.
   - **Formats owned by host crates** (`crates/xaudio2`, `crates/winmm`,
     `crates/wasapi`, the `shell` crate's DROPFILES): they stay in their
     crate as `#[repr(C)]` with asserts. They are not moved. Two copies
     are not allowed; the IAudioClient slot constants that winmm and
     xaudio2_9 both define become one.
   - **`nt_types::layout`:** each module is replaced by its `abi` struct
     as the struct lands. Order: `context`, `exception_record`, `teb`,
     `critical_section`, then `create_process` (§D).
6. **Replacements for slices** (group C unit 1 adds the helpers): `GuestSlice<T>` with `to_vec_in`, `copy_from`, `fill`/`wipe`;
   `read_bytes_into`; `write_bytes`; a wide-string reader.
   - **Documented `unsafe` views, allowed only on hot paths:**
     - bcrypt's five bulk cipher and AEAD paths;
     - ucrtbase `read_raw`'s in-place text translation;
     - mmdevapi `read_packet`;
     - the edit control's text in the program's LOCAL block.
   - **`strftime`:** it needs a streaming sink, since its buffer can be
     `i32::MAX` bytes.
   - **bcrypt's `ptr::state`:** removed with the other unbounded-lifetime
     functions.
7. **Coverage before migration.**
   - **Units with no minwine coverage** get a self-checking case first,
     since a wrong offset there would pass ci:
     - user32 items run only by native probes: GetWindowInfo,
       FlashWindowEx, EnumProps, DrawTextEx, DeferWindowPos,
       SetWindowPlacement, EM_SETTABSTOPS, EM_REPLACESEL;
     - MessageBoxIndirect, the `Imm*` font calls and EM_GETHANDLE;
     - CreateFile2 and GlobalMemoryStatus;
     - property sheets.
   - **Audio units:** the cases play tones, so running them needs the
     user's go-ahead each time.
8. **Shared layouts each get a D entry naming the reader.**
   - **Already recorded:** the pool callback object (D268), the vcruntime
     thread exception block and consolidation record (D168), the BSTR
     block (D321), the activation-context blob (D313, D319), and
     mmdevapi's ENDPOINTS and NOTIFICATIONS pages (D480, D481). Each of
     these entries needs the struct named.
   - **New entries needed:**
     - the console request blocks, read by `crates/nt-layer`
       `console/{input,output}.rs`;
     - user32's property list and HWND snapshot arrays, read by
       `crates/runtime/src/focus.rs`;
     - imm32's `INPUTCONTEXT` block, read by nt-layer;
     - the `[u64; 4]` APC record that `crates/runtime/src/apc.rs` writes;
     - `TP_IO_WIN32_CALLBACK`, read by ntdll's pool.

## 4. Defects found in today's code

These need fixing whether or not step 7 goes ahead. I spot-checked the
first three in the code; the rest are as the group sections report them.

**Fixed by D683** (2026-12-03), all nine. D683 also records:
- **The ninth defect, confirmed.** phnt confirms the dynamic function
  table overlap with `TreeNodeMax`.
- **Two more callers with the `convert.rs` defect:** `RtlUTF8ToUnicodeN`
  and `RtlUTF8StringToUnicodeString`, plus kernelbase's
  `MultiByteToWideChar`.
- **What is left:**
  - a resource call can still race a `FreeLibrary` of its module;
  - a frame's context can be released before `Held` takes its reference.
- **Two minwine heap blocks grew,** which §3 item 3's size list must use:
  - an activation-context frame is now 0x20 bytes;
  - a dynamic function table is now 0xA0.

| where | defect | section |
|---|---|---|
| kernelbase `registry.rs:550` `create_path` | `ptr::u16_slice_mut` makes a `&mut [u16]` over the program's sub-key string, only to read it; `nt_create` reads the same memory while the slice lives. | C |
| ntdll `convert.rs:27,73` (`RtlMultiByteToUnicodeN` UTF-8 path, `RtlConsoleMultiByteToUnicodeN`) | holds a `&[u8]` over the program's source while writing the destination; overlapping buffers are undefined behaviour. | D |
| `nt_types::layout::process_parameters` | no `StartingX`…`ShowWindowFlags` (0x88–0xA8); kernelbase `GetStartupInfoW` reads 0xA4/0xA8 as literals. | C, D |
| ntdll `actctx.rs` `Blob<'static>`, `resource.rs` `Config<'static>` | `'static` slices over memory that a release on another thread or a satellite unmap can free. | D |
| ntdll `RtlCreateActivationContext` | checks the program's data, then copies it: the data can change in between. | D |
| user32 `dialog.rs:142` | the dialog info pointer is stored in 6 bytes, so it assumes 48-bit addresses. | A |
| ntdll dynamic function tables | minwine's fields from 0x70 overlap phnt's `TreeNodeMax` (if phnt has both `TreeNodeMin` and `TreeNodeMax`; to check against phnt before the struct is written). | D |
| ntdll activation-context stack frame | Windows' `ULONG Flags` at 0x10 holds minwine's 64-bit cookie. | D |
| `nt_types::layout::teb` | no `HardErrorMode` (0x16B0). | D |

**Duplicate layouts that should be defined once:**
- **`STARTUPINFOW`:** spelled out in both kernelbase and ucrtbase, and
  read as `[u64; 13]` in `lowio::inherit`.
- **`ACTCTX_SECTION_KEYED_DATA`:** used at 0x48 in combase and 112 in
  comctl32.
- **`CONTEXT_*`:** ucrtbase repeats `nt_types::layout::context`.
- **`CRITICAL_SECTION` size:** repeated in msvcrt and msvcp140.
- **CRT helpers:** msvcrt's `stat` and `unix_time` repeat `crt::fileinfo`.
- **RECT:** defined three times in group A.
- **imm32:** `BLOCK_SIZE` and `LOGFONT_SIZE` repeat nt-layer's.
- **group C:** seven repeats of `nt_types::layout` (§C).

## 5. Order of work

The units in §§A–F are grouped so that each commit can be checked by the
conformance cases it names.

1. **Foundations, host-tested:**
   - group C unit 1: the guest-common helpers;
   - the shared `nt_types::abi` structs of §3 item 5;
   - `crt::abi` (group E units E0 and E1).
2. **NT and process core:**
   - ntdll (§D units 1–11), starting with strings and conversions, which
     fixes the `convert.rs` defect;
   - kernelbase and kernel32 (§C units 2–11);
   - the registry unit fixes `create_path`.
3. **The CRTs:** §E units E2–E9.
4. **COM and controls:** oleaut32, ole32 and combase (§B 1–5), then
   comctl32 (§B 6–14), each control after its case covers it.
5. **user32 and the display DLLs:** §A units 1–12, after §3 item 7's
   cases.
6. **Input before audio:**
   - dinput and xinput (§F 2–3);
   - winmm, mmdevapi and xaudio2_9 (§F 4–9). Running the audio cases
     needs the user's go-ahead.
7. **bcrypt:** §C units 12 and 15, which carry the documented unsafe
   views.
8. **The element-stride sweeps:** §C 13, §E E9, §A 9.
9. **Last:**
   - remove `bytes_mut`, `u16_slice_mut` and bcrypt's `ptr::state`;
   - turn on a `check-lints` rule against the bare `read_*`/`write_*` on
     computed addresses in the migrated areas.

## 6. Reproducing the counts

The constant inventory (run from the repository root):

```python
import sqlite3, re
db = sqlite3.connect('file:.codegraph/codegraph.db?mode=ro', uri=True)
pat = re.compile(r'^\s*(pub(\([a-z]+\))?\s+)?const\s+([A-Z_0-9]+)\s*:\s*'
                 r'(u64|usize|u32|i64|isize)\s*=\s*(.+?);')
n = 0
for nid, name, fp, line in db.execute(
        "select id, name, file_path, start_line from nodes where file_path like "
        "'guest-dlls/%' and language='rust' and kind in ('variable','constant')"):
    m = pat.match(open(fp).read().split('\n')[line - 1])
    n += bool(m and m.group(3) == name)
print(n)  # 3136 at d178eaa0
```

The users of a constant:
`select s.name from edges e join nodes s on s.id = e.source where e.target = ? and e.kind = 'references'`.

The slice callers:

```sql
select file_path, line, reference_name from unresolved_refs
where reference_name like '%bytes_mut' or reference_name like '%u16_slice_mut';
-- 54 rows in 24 files at d178eaa0
```

The literal-offset sites:

```bash
grep -rnE --include=*.rs '\b(read|write|load|store|fetch_add|cas|swap)_(u8|u16|u32|u64|i32|i64)(_[a-z]+)?\([^;]*\+ ?(0x[0-9a-fA-F]+|[0-9]+)\b' guest-dlls | wc -l
# 1386 at d178eaa0
```

---

The group sections follow, as their audits wrote them. Their inputs (`constants.json`, `literal_sites.txt`, `slice_callers.tsv`) are the §6 outputs filtered to the group's crates. Each lists:
- one row per layout: its class, the Windows type or proposed struct, and
  the reader if shared;
- every slice caller and its replacement;
- its migration units;
- its surprises.


## A. Group A: user32, gdi32, imm32, uxtheme, dwmapi, shcore, shell32

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| user32 | 885 | 2 | 5 | 0 | 191 (134 abi / 49 private / 8 shared) | 9 / 0 |
| gdi32 | 7 | 0 | 0 | 0 | 6 (abi) | 0 / 0 |
| imm32 | 24 | 3 | 0 | 1 | 1 (private) | 0 / 0 |
| uxtheme | 16 | 0 | 0 | 0 | 5 (abi) | 0 / 0 |
| dwmapi | 6 | 0 | 0 | 0 | 0 | 0 / 0 |
| shcore | 7 | 0 | 0 | 0 | 5 (abi) | 0 / 0 |
| shell32 | 36 | 4 | 4 | 0 | 14 (13 abi / 1 private) | 0 / 0 |
| **total** | **981** | **9** | **9** | **1** | **222** | **9 / 0** |

Constants: 981 + 9 + 9 + 1 = 1000 = `constants.json` total. Literal sites: 222 = `literal_sites.txt` line count (every line assigned to exactly one layout row below; checked with a script). Slice callers: the 22 rows of `slice_callers.tsv` are 9 real `ptr::u16_slice_mut` callers (dialog 1, edit 8) plus 13 `bytes` rows that are all `user32::rect::Rc::bytes()` (a `[u8; 16]` by value, `rect.rs:35`), not `guest_common::ptr::bytes`; those 13 are dropped. No `ptr::bytes`/`bytes_mut` caller exists in the group (grep cross-check).

The group is almost all message ids, styles and error codes: only 19 of 1000 constants describe a layout. The real layout work is the 222 bare literals, plus the uncounted forms listed under Surprises.

### Layouts
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| user32 accel.rs, dialog.rs, edit.rs, hooks.rs, lib.rs, scroll.rs | MSG reads (`msg + 8/16/24/32/36/40`, local `[u8;48]` copy) | abi | `MSG` (48 bytes) | 0 | 23 | | not in `nt_types::layout`; also built as locals in dialog.rs:651, scroll.rs:622, dialog.rs:1054 |
| user32 rect.rs, geometry.rs; uxtheme lib.rs | `Rc::read/write`, `read_rect`, `adjust`, WM_DPICHANGED rect | abi | `RECT` | 0 | 13 + 3 | | not in layout; gdi32 dc.rs:35 has a third copy (`[0,4,8,12].map`, not matched by the grep) |
| shell32 drop.rs | DragQueryPoint out | abi | `POINT` | 0 | 1 | | |
| user32 lib.rs, state.rs, combo.rs, edit.rs | `cs + 32..56` | abi | `CREATESTRUCTW` (80) | 0 | 6 | | cy/cx/y/x, style, lpszName |
| user32 state.rs | `wcx + 64` | abi | `WNDCLASSEXW` (80) | 0 | 2 | | host writes the rest (class INFO); menu.rs:390 builds one as `[u8;80]` |
| user32 focus.rs, geometry.rs | `at/wp + 32`; `Pos.wp: [u64;5]` | abi | `WINDOWPOS` (40) | 0 | 3 | | host writes it and keeps its address until commit (geometry.rs:752); `Pos.params [u64;7]` = `NCCALCSIZE_PARAMS`, `Pos.mm [u64;5]` = `MINMAXINFO` (local-array forms, 0 sites) |
| user32 focus.rs | FlashWindowEx | abi | `FLASHWINFO` (32) | 0 | 1 | | |
| user32 focus.rs | GetWindowInfo | abi | `WINDOWINFO` (60) | 0 | 8 | | |
| user32 geometry.rs | SetWindowPlacement | abi | `WINDOWPLACEMENT` (44) | 0 | 5 | | |
| user32 lib.rs | BeginPaint `ps + 8` | abi | `PAINTSTRUCT` (72) | 0 | 1 | | host writes the rest |
| user32 mouse.rs | TrackMouseEvent | abi | `TRACKMOUSEEVENT` (24) | 0 | 4 | | |
| user32 accel.rs | `ENTRY`, `key_at` | abi | `ACCEL` (6, packed: fVirt u8, key u16 @2, cmd u16 @4) | 1 | 1 | | `key_at`'s `+ 2` is a computed form the grep missed; table kept by host (nt_types::window::accel) |
| user32 combo.rs | forward_owner_draw `lp + 4/8/16/24` | abi | `DRAWITEMSTRUCT`, `DELETEITEMSTRUCT`, `COMPAREITEMSTRUCT` | 0 | 4 | | CtlID @4 shared by all three |
| user32 combo.rs | CB_GETCOMBOBOXINFO | abi | `COMBOBOXINFO` (64) | 0 | 4 | | |
| user32 scroll.rs | `si + 4..24` | abi | `SCROLLINFO` (28) | 0 | 11 | | |
| user32 scroll.rs | fill_barinfo `sbi + 20..36` | abi | `SCROLLBARINFO` (60) | 0 | 5 | | |
| user32 draw.rs | `params + 4..16` | abi | `DRAWTEXTPARAMS` (20) | 0 | 5 | | |
| user32 msgbox.rs | indirect `p + 8..64` | abi | `MSGBOXPARAMSW` (80) | 0 | 7 | | HELPINFO built as `[u8;40]` (msgbox.rs:398, uncounted) |
| user32 cursor.rs | LookupIconIdFromDirectoryEx | abi | `GRPICONDIR` header (6) + `GRPICONDIRENTRY` (14, packed) | 0 | 6 | | stride `dir + 6 + 14*i` computed into a local (missed form); needs `packed` |
| user32 dialog.rs, msgbox.rs | template face (`tpl + at + 2i`), `Writer` | abi | `DLGTEMPLATE`/`DLGTEMPLATEEX` unit stream | 0 | 2 | | parsing is in `crates/controls` (`Words`); stays a u16 stream, not a struct |
| user32 dialog.rs | `PRIVATE`, `DWLP_*` | abi | `DLGWINDOWEXTRA` (30 bytes of window extra: DWLP_MSGRESULT 0, DWLP_DLGPROC 8, DWLP_USER 16, system bytes 24..30) | 1 | 0 | | reached through the LONG bridge, not guest memory; `DWLP_MSGRESULT`/`DWLP_DLGPROC` (and msgbox `DWLP_USER`) are i32 consts missing from constants.json |
| user32 listbox.rs | LB_GETSELITEMS out | abi | caller's `INT[]` | 0 | 1 | | GuestSlice<i32> |
| user32 edit.rs | `Text` (LOCAL text) | abi | edit control text `HLOCAL` (NUL-terminated WCHAR, EM_GETHANDLE/EM_SETHANDLE) | 0 | 3 | | program-owned memory; must stay a moveable LocalBlock |
| user32 clipboard, combo, draw, edit, listbox, msgbox, proc, text | WCHAR stride on program buffers (`p + 2*i`) | abi | `WCHAR[]` / `LPWSTR` (program's buffer, CF_UNICODETEXT global, DT_MODIFYSTRING) | 0 | 19 | | GuestSlice<u16> read/write helpers, not structs |
| user32 combo.rs | `State`, `WORDS` | private | `ComboState` (the existing `State`) in `Box<_, ProcessHeap>` | 1 | 2 | | pointer in window extra slot 0 (GetWindowLongPtrW(h,0)) |
| user32 dialog.rs | `Info`, `WORDS` | private | `DialogInfo` in `Box<_, ProcessHeap>` | 1 | 2 | | pointer kept in DLGWINDOWEXTRA+24, 6 bytes |
| user32 edit.rs | state words (`e::WORDS`, `crates/controls/src/edit.rs`) | private | `controls::edit::State` in `Box<_, ProcessHeap>` | 0 | 2 | | its WORDS const is in a host-shared crate, so not in constants.json |
| user32 listbox.rs | `State`, `WORDS` | private | `ListBoxState` in `Box<_, ProcessHeap>` | 1 | 2 | | |
| user32 listbox.rs | item records, `ITEM` | private | `ListItem { text: Option<HeapBlock>, data: u64, selected: u32, height: i32 }` in `Vec<_, ProcessHeap>` | 1 | 10 | | insert is a raw memmove today (listbox.rs:711) |
| user32 edit.rs | `UndoBuf` | private | `Vec<u16, ProcessHeap>` | 0 | 1 | | |
| user32 edit.rs | `st.tabs` | private | `Vec<i32, ProcessHeap>` (cap MAX_TABS) | 0 | 2 | | edit.rs:2214 also reads the program's INT array |
| user32 clipboard, edit, keyboard, draw | `proc::buf` / `Units` scratch u16 | private | `Vec<u16, ProcessHeap>` | 0 | 5 | | keyboard.rs:374 and imm32 are host-filled (IMM GET_STRING) |
| user32 draw.rs | `pos` extents | private | `Vec<i32, ProcessHeap>` | 0 | 3 | | host fills it as GetTextExtentExPoint dx |
| user32 draw.rs | `lines` | private | `Vec<(u32, u32), ProcessHeap>` | 0 | 6 | | |
| user32 msgbox.rs | `Box` (already `#[repr(C)]`) | private | `MsgBoxInit`, read as `GuestPtr<MsgBoxInit>` | 0 | 4 | | passed as dialog init lParam |
| user32 geometry.rs | HDWP block, `DWP_MAGIC` | private | `DeferBlock { magic, entries: Vec<DeferEntry, ProcessHeap> }` | 1 | 8 | | handle is a heap address handed to the program; see Surprises |
| user32 geometry.rs | private::SETPOS args `lp + 8k` | private | `SetPosArgs` (6 u64, repr(C)) | 0 | 1 | | crosses threads but only user32 reads it |
| user32 hooks.rs | HOOK_FORWARD block `wp + 8i` | private | `HookForward` (6 u64, repr(C)) | 0 | 1 | | host only carries the address (crates/runtime/src/hooks.rs:193) |
| user32 props.rs | EnumProps list (atom, value) | shared | `PropEntry { atom: u64, value: u64 }` repr(C) | 0 | 2 | host `prop_op` (crates/runtime/src/focus.rs:632, prop::LIST) writes it | needs D entry |
| user32 focus.rs, geometry.rs, lib.rs | HWND snapshots (`listed`, relation) | shared | `[u64]` handle arrays (no struct) | 0 | 6 | host `relation_op` (crates/runtime/src/focus.rs:344/392) writes them | Vec<u64, ProcessHeap> filled via spare capacity |
| gdi32 dc.rs | ExtCreatePen brush | abi | `LOGBRUSH` (16) | 0 | 1 | | |
| gdi32 font.rs | GetGlyphOutlineW | abi | `MAT2` (16) | 0 | 1 | | |
| gdi32 text.rs | EnumFontFamiliesExW `lf + 23/28` | abi | `LOGFONTW` (92) | 0 | 1 | | also built as `[u8;92]` in CreateFontA (text.rs:62) and dialog.rs:741 |
| gdi32 text.rs | ENUM record (`t::ENUM_METRICS` 348) | abi | `ENUMLOGFONTEXW` (348) + `NEWTEXTMETRICEXW` (100) → `ENUMLOGFONTEXA`/`NEWTEXTMETRICEXA` | 0 | 2 | | host writes the W record (nt_types::window::gdi_text); A conversion uses ptr::copy with literal offsets 28/60/124/156/44/48/52/56/60 (missed form) |
| gdi32 text.rs | face name `face + 2i` | abi | `WCHAR[]` | 0 | 1 | | |
| imm32 lib.rs | `BLOCK_SIZE` | shared | `INPUTCONTEXT` (352, abi) + 4 minwine sub-blocks of 64 | 0 | 0 | host `write_block` (crates/runtime/src/imm.rs:215) and `input_context` (crates/nt-layer/src/imm.rs) write it; the program reads it after ImmLockIMC | duplicate of `nt_layer::imm::BLOCK_SIZE` (count: 1 shared const) |
| imm32 lib.rs | `LOGFONTW`, `LOGFONT_FIXED`, `FACE` | abi | `LOGFONTW` / `LOGFONTA` | 3 | 0 | | conversion through a local `[u8;92]`; duplicates nt-layer `LOGFONT_SIZE` |
| imm32 lib.rs | composition string scratch | private | `Vec<u16, ProcessHeap>` | 0 | 1 | | |
| uxtheme lib.rs | BeginBufferedAnimation | abi | `BP_ANIMATIONPARAMS` (dwDuration @12) | 0 | 1 | | |
| uxtheme lib.rs | BeginBufferedAnimation | abi | `BP_PAINTPARAMS` (prcExclude @8, pBlendFunction @16) | 0 | 1 | | `BITMAPINFOHEADER` built as `[u32;12]` (lib.rs:275, uncounted) |
| shcore argv.rs | CommandLineToArgvW block | abi | `LPWSTR[argc+1]` then strings, one LocalAlloc | 0 | 5 | | the program frees it with LocalFree: keep LocalBlock |
| shell32 drop.rs | `df::*` (crates/shell/src/drop.rs) | abi | `DROPFILES` | 0 | 1 | | offsets live in the shared `shell` crate, not nt_types |
| shell32 idl.rs | `ROOT_SIZE`, `DRIVE_SIZE`, `p + 2` | abi | `SHITEMID` (cb + type byte); minwine item bodies | 2 | 3 | | sizes/types match Windows' (run r1); bodies are minwine's but persist in program-held PIDLs |
| shell32 idl.rs | `FIND_DATA_UNITS`, `FIND_NAME_AT` | abi | `WIN32_FIND_DATAW` (592, cFileName @44) | 2 | 0 | | local `[u16; 296]` |
| shell32 idl.rs | vtable array | abi | `IShellItemVtbl` (8 slots) | 0 | 1 | | |
| shell32 idl.rs | `mod item` (VTBL/REFS/LIST/SIZE) | private | `ShellItem { vtbl, refs: AtomicU64, list: CoTaskBlock }` repr(C), vtbl first | 4 | 1 | | COM object: only offset 0 is ABI; keep CoTaskMem allocation |
| shell32 drop.rs, idl.rs, lib.rs | WCHAR stride on program buffers | abi | `WCHAR[]` | 0 | 7 | | |
| dwmapi | (none) | | | 0 | 0 | | values only |

Row sums: abi consts 1+1+3+2+2 = 9; private 1+1+1+1+1+4 = 9; shared 1.

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| user32/src/dialog.rs:529 | mnemonic | u16_slice_mut | `Vec<u16, ProcessHeap>` filled by default_gettext (or `GuestSlice::to_vec_in`) | scratch from `proc::buf`, read only |
| user32/src/edit.rs:215 | Text::units (controls::edit `Store`) | u16_slice_mut | unsafe view (hot) | the control's LOCAL text, program-visible via EM_GETHANDLE; controls::edit walks it on every key, paint and layout, so a copy per message is O(len) each time. SAFETY must say: LocalLock held, no message sent while the view lives |
| user32/src/edit.rs:266 | UndoBuf::units | u16_slice_mut | none: undo becomes `Vec<u16, ProcessHeap>`, a normal borrow | private memory |
| user32/src/edit.rs:494 | Shown::units | u16_slice_mut | none: mask becomes `Vec<u16, ProcessHeap>` | private scratch |
| user32/src/edit.rs:828 | exceeds_view | u16_slice_mut | none: `Vec<u16, ProcessHeap>` | private scratch |
| user32/src/edit.rs:1283 | paste | u16_slice_mut | `GuestSlice::to_vec_in` straight from the locked CF_UNICODETEXT global (drops the `proc::buf` + copy) | copy-in of clipboard data |
| user32/src/edit.rs:1362 | set_text_as | u16_slice_mut | `GuestSlice::to_vec_in` (copy-in) | program's WM_SETTEXT string; can alias the control's own text (EM_GETHANDLE), so a view is unsound |
| user32/src/edit.rs:1966 | edit_proc (EM_REPLACESEL) | u16_slice_mut | `GuestSlice::to_vec_in` (copy-in) | program string; merges with the copy at 1969 |
| user32/src/edit.rs:1969 | edit_proc (EM_REPLACESEL) | u16_slice_mut | none: the Vec from 1966 | private copy |

### Migration units
1. **RECT, POINT, MSG in nt_types::abi; user32 `Rc`, uxtheme `read_rect`, gdi32 `rect()` onto them.** Files: user32 rect.rs, accel.rs, dialog.rs, edit.rs, hooks.rs, lib.rs, scroll.rs, geometry.rs (rects); uxtheme lib.rs; gdi32 dc.rs; shell32 drop.rs. ~40 sites (RECT 16, MSG 23, POINT 1). Needs: `RECT`, `POINT`, `MSG`. Cases: m9_window, hooks, hooks_oracle, m9_keyboard, m9_focus, m9_dpi, ux_theme, ux_selfcheck, gdi_draw, gdi_draw_selfcheck, shell_argv_drop.
2. **user32 window structures.** lib.rs, state.rs, geometry.rs, focus.rs, mouse.rs, hooks.rs (local CWPSTRUCT/CWPRETSTRUCT/MOUSEHOOKSTRUCT/CBT_CREATEWND arrays), combo.rs:644, edit.rs:1295, menu.rs:390. ~29 counted sites + ~10 local-array forms. Needs: `CREATESTRUCTW`, `WNDCLASSEXW`, `WINDOWPOS`, `NCCALCSIZE_PARAMS`, `MINMAXINFO`, `WINDOWPLACEMENT`, `WINDOWINFO`, `FLASHWINFO`, `PAINTSTRUCT`, `TRACKMOUSEEVENT`, `CWPSTRUCT`, `CWPRETSTRUCT`, `MOUSEHOOKSTRUCT`, `CBT_CREATEWND`. Cases: m9_window, m9_dpi, hooks, hooks_oracle, m9_mouse_raw, m9_mouse_raw_nodisplay, m9_focus, cc_* (GetClassInfoEx). GetWindowInfo, FlashWindowEx, SetWindowPlacement run only in native probes (see Surprises).
3. **user32 control ABI structures.** scroll.rs, combo.rs, draw.rs, accel.rs, msgbox.rs, cursor.rs, dialog.rs (LOGFONTW, TEXTMETRICW locals). ~42 sites. Needs: `SCROLLINFO`, `SCROLLBARINFO`, `COMBOBOXINFO`, `DRAWITEMSTRUCT`, `DELETEITEMSTRUCT`, `COMPAREITEMSTRUCT`, `DRAWTEXTPARAMS`, `ACCEL` (packed), `MSGBOXPARAMSW`, `HELPINFO`, `GRPICONDIR`/`GRPICONDIRENTRY` (packed), `LOGFONTW`, `TEXTMETRICW`. Cases: m9_mouse_controls, m9_mouse_raw, m9_mouse_raw_nodisplay, m9_keyboard (accelerators), png_icons, png_icons_oracle, k32_user32, m9_focus.
4. **user32 list box and combo box state onto owners.** listbox.rs, combo.rs. 14 sites, consts ITEM + 2 WORDS. `ListBoxState`, `ListItem` Vec, `ComboState` Box. No abi struct needed beyond unit 3. Cases: m9_mouse_controls, m9_mouse_raw, m9_mouse_raw_nodisplay, m9_keyboard.
5. **user32 edit onto owners, and its slice callers.** edit.rs (+ `crates/controls/src/edit.rs` State words). 16 sites + 8 slice callers: EditState Box, undo/tabs/mask Vecs, `Text` as the one documented unsafe view, program strings via `to_vec_in`. Cases: m9_keyboard, m9_mouse_controls, m9_focus. EM_SETTABSTOPS, EM_REPLACESEL, EM_GETHANDLE have no case that runs under minwine.
6. **user32 dialog, msgbox, draw and scratch buffers.** dialog.rs (DialogInfo, mnemonic slice caller), msgbox.rs (MsgBoxInit), draw.rs (pos/lines/Units), clipboard.rs, keyboard.rs, `proc::buf` callers → `Vec<u16, ProcessHeap>`. ~25 sites. Cases: m9_focus, m9_keyboard, k32_user32, hooks_oracle (dialogs), m9_focus (clipboard).
7. **user32 private cross-thread blocks and HDWP.** geometry.rs (DeferBlock, SetPosArgs), hooks.rs (HookForward). 10 sites. HDWP validation through `handles::Table` (step 6) only if the handle value may change (see Surprises). Cases: hooks, hooks_oracle; DeferWindowPos only in native m9_dpi_probe.
8. **Shared layouts: PropEntry and HWND snapshots, with their D entry** (reader `crates/runtime/src/focus.rs` prop_op / relation_op). props.rs, focus.rs, geometry.rs, lib.rs. 8 sites. Cases: m9_window, m9_focus (DestroyWindow of children and owned windows); EnumProps only in native m9_focus_probe.
9. **user32 WCHAR buffers** (the 19 program-buffer sites + listbox INT array) onto `GuestSlice<u16>`/`GuestSlice<i32>` helpers. text.rs, proc.rs, clipboard.rs, combo.rs, draw.rs, listbox.rs, msgbox.rs. Cases: m9_focus, m9_keyboard, m9_mouse_controls, m9_uilang/m9_mui (LoadString).
10. **gdi32.** dc.rs, font.rs, text.rs. 6 sites + the ENUM A-conversion copies and two LOGFONTW locals. Needs `LOGBRUSH`, `MAT2`, `LOGFONTW`/`LOGFONTA`, `ENUMLOGFONTEXW`/`A`, `NEWTEXTMETRICEXW`/`A`, `TEXTMETRICW` (the host's writer in crates/gdi / runtime can share them). Cases: gdi_draw, gdi_draw_selfcheck, gdi_display, gdi_font_enum, gdi_glyph, gdi_glyph_selfcheck.
11. **imm32.** lib.rs. 1 site + 4 consts. Needs `INPUTCONTEXT` (shared with nt-layer `input_context`) and `LOGFONTW/A`; the D entry names the host writer for the sub-blocks. Cases: m9_keyboard (IME paths); ImmLockIMC and ImmGet/SetCompositionFontA have no case at all.
12. **shell32 and shcore.** argv.rs, drop.rs, idl.rs, lib.rs. 19 sites. Needs `DROPFILES` (moved from `shell::drop` offsets), `SHITEMID`, `WIN32_FIND_DATAW`, `IShellItemVtbl`; `ShellItem` private repr(C). Cases: shell_argv_drop, shell_accept, shell_selfcheck, m9_shell_idlist, m9_known_folders (m9_shell_idlist_probe is native only).
13. uxtheme's BP_* structs go with unit 1 (5 sites); dwmapi needs nothing. `u16_slice_mut` can go once units 5 and 6 land.

### Surprises and questions
- **Coverage gap.** Many layouts here are exercised only by native-only probes (`profiles = native-windows`): m9_focus_probe (GetWindowInfo, FlashWindowEx, EnumProps, DrawTextEx, wsprintf, ScrollWindowEx, EM_SETTABSTOPS, EM_REPLACESEL), m9_dpi_probe (DeferWindowPos, SetWindowPlacement), m9_shell_idlist_probe. No case at all calls MessageBoxIndirect, ImmLockIMC, ImmGet/SetCompositionFontA or EM_GETHANDLE. A field-offset slip in units 2, 5, 7, 8 and 11 would pass ci. Self-checking cases are needed first, or these units wait for one.
- **Heap block sizes are observable.** The combo (48 B), dialog (56 B), list box (84 B) and edit state blocks, list box item arrays, HDWP blocks and `proc::buf` scratch are process-heap blocks today. `Box<State>`/`Vec` changes their sizes and how often they are reallocated (heap walks, HeapSize). The list box comment at listbox.rs:717 even ties the last error to Windows' reallocation pattern. Decide whether these sizes must stay; if they must, keep `HeapBlock` sizes explicit.
- **The dialog info pointer is stored in 6 bytes** (DLGWINDOWEXTRA offset 24, `op::LONG` with size 6, dialog.rs:142), so it is truncated to 48 bits. That works for user-mode heap addresses, but it is a hidden assumption the Box migration must keep or document. Combo, list box and edit keep their pointer in extra slot 0, which a program can read or overwrite with SetWindowLongPtr. Windows behaves the same.
- **HDWP is a raw heap address that the program holds.** DeferWindowPos validates it by reading a magic through it, so a garbage handle faults instead of giving ERROR_INVALID_DWP_HANDLE. Moving it to `handles::Table` would change the handle values programs see. Is that acceptable, or does the address stay?
- **The edit text view is aliasing-sensitive.** `Text::units` hands out `&[u16]` over program-owned LOCAL memory. set_text_as and EM_REPLACESEL also build views over the program's string, which can be the same buffer (EM_GETHANDLE). The new unsafe view must state that no message is sent while it lives, and the program strings must be copied in.
- **Duplicates outside `nt_types::layout`:** imm32 `BLOCK_SIZE`/`LOGFONTW` duplicate `nt_layer::imm::{BLOCK_SIZE, LOGFONT_SIZE}` (crates/nt-layer/src/imm.rs:19-25). DROPFILES offsets live in `crates/shell/src/drop.rs`. The ENUM record layout lives in `nt_types::window::gdi_text`. User32's bridge `Record` (`nt_types::window::record`, 8 u64 slots, read by crates/runtime) is a shared layout already outside layout.rs and needs its own D entry when typed. RECT is copied three times (user32 rect.rs, uxtheme, gdi32 dc.rs).
- **Forms the grep missed** (roughly 30 more sites):
  - Windows structures built in local byte or word arrays: LOGFONTW `[u8;92]` (gdi32 text.rs:62, dialog.rs:741, imm32), TEXTMETRICW `[u8;60]` (dialog.rs:693), HELPINFO `[u8;40]`, MSG `[u8;48]` (IsDialogMessageA), BITMAPINFO `[u32;12]` (uxtheme), WNDCLASSEXW `[u8;80]` (menu.rs:390), KEY_NAME_INFORMATION `[u16;512]` (shell32 lib.rs:167), CWPSTRUCT/CWPRETSTRUCT/MOUSEHOOKSTRUCT/CBT_CREATEWND `[u64;N]`, and WINDOWPOS/NCCALCSIZE_PARAMS/MINMAXINFO in `Pos`.
  - Computed strides: accel `key_at` (+2), cursor `dir + 6 + 14*i`, HDWP `p + 24 + 48*n`, gdi32 `[0,4,8,12].map`.
  - `ptr::copy` with literal offsets in EnumFontFamiliesA.
- **constants.json misses 51 integer consts** (a source grep finds 1043 against codegraph's 1000). Most are `i32`/`u8` constants: hooks WH_*/HCBT_*, the COLOR_* sets, accel F* flags, `DWLP_MSGRESULT`/`DWLP_DLGPROC`/`DWLP_USER` (abi DLGWINDOWEXTRA offsets), menu `EXTRA_MENU`/`EXTRA_SELECTED` (menu window extra-byte offsets, reached through Get/SetWindowLongPtr, not guest memory), shell32 `T_ROOT`/`T_DRIVE`/`T_FOLDER`. They are not counted above, so that the totals match the input.
- **Packed layouts:** `ACCEL` (6 bytes) and `GRPICONDIRENTRY` (14 bytes) need `#[repr(C, packed(2))]`, or a byte view. `field!` on a packed struct must not take a reference, which fits GuestPtr's unaligned reads but is worth a test.
- **menu.rs has no guest-memory offsets.** MENUITEMINFO and menu templates are read by the host (nt_types::window::menu). Only TPMPARAMS' cbSize check (menu.rs:1008) touches one.


## B. Group B: comctl32, combase, ole32, oleaut32

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| comctl32 | 484 | 23 | 185 | 0 | 275 | 1 / 2 |
| combase | 57 | 13 | 44 | 0 | 28 | 0 / 2 |
| ole32 | 31 | 8 | 0 | 0 | 6 | 0 / 0 |
| oleaut32 | 0 | 9 | 0 | 0 | 12 | 0 / 0 |
| **total** | **572** | **53** | **229** | **0** | **321** | **1 / 4** |

The counts add up. Constants: 572 + 53 + 229 + 0 = 854, the `constants.json` total (comctl32 692, combase 114, ole32 39, oleaut32 9). Literal sites: 275 + 28 + 6 + 12 = 321, the `literal_sites.txt` line count. Slice callers: all 5 rows are `guest_common::ptr` functions (combase's `crate::ptr` re-exports it), so none is dropped.

Within the 321 literal sites:
- 9 are false positives of the pattern: the offset is a named constant and the `+ 1` belongs to the value (apt.rs:209, errorinfo.rs:77, marshal.rs:622 and 1122, stream.rs:92, safearray.rs:280, subclass.rs:225, 263 and 326). Each is counted under its layout's row.
- 21 are element strides of plain arrays or strings: UTF-16 text, HANDLE/int/LONG arrays. They get "(plain arrays)" rows, group value.

No constant in this group is shared. Two shared layouts are reached only through literals or crates: the `mwAC` compiled context (D313/D319) and the BSTR block (`com::bstr`, D321). Both are listed below.

### Layouts
**combase**
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| activate.rs, guid.rs | `KEYED` + `data[..]` byte indices | abi | `ACTCTX_SECTION_KEYED_DATA` (0x48 form, without AssemblyMetadata) | 1 | 0 | | not in `nt_types::layout`. guid.rs repeats `0x48` twice without the constant. Fields are read through `data[24..32]`, `[32..36]` and `[8..16]`, which the pattern misses. ntdll's `fill_keyed` (another group) writes the same struct. |
| activate.rs | `entry(i)` in CoCreateInstanceEx | abi | `MULTI_QI` | 0 | 5 | | not in layout |
| activate.rs, guid.rs | lpSectionGlobalData → `Blob` | shared | `manifest::blob` compiled context (D313, D319) | 0 | 0 | writer ntdll `RtlFindActivationContextSectionGuid` (`data + 24`), readers combase `from_context` and `progid_of_context` | already behind `crates/manifest`. Its slice use is under Slice callers. |
| base.rs | `ts` | private | `ThreadState { apt, init, errinfo, cancel, caller: u32, worker: u32, internal: u32 }` | 8 | 1 | | TLS-slot heap block, used only by its own thread. The apt.rs:209 site is a false positive. |
| base.rs | `vtable()` / `method()` | abi | COM vtable (IUnknown-derived, slot × 8) | 0 | 2 | | minwine builds these vtables and the program reads them. 16 more `method(x, <lit>)` slot literals sit in combase/ole32 calls and are not counted. |
| call.rs | `rec` | private | `CallRecord { next, method, stub, args: [u64; 8], result, done, caller: u32, state: AtomicU32, apt, objref: [u8; 68] }` | 11 | 2 | | crosses threads inside combase. `STATE` is polled with `load_u32`, so it needs an atomic field. Intrusive queue through `NEXT`. |
| errorinfo.rs | `eo::VT_CREATE`, `VT_INFO` | abi | `ICreateErrorInfo*` at +0, `IErrorInfo*` at +8 | 2 | 0 | | the program holds `o+0` and `o+8`, and the thunks compute `this - off`, so this head must stay `#[repr(C)]` and first |
| errorinfo.rs | `eo` rest | private | `ErrorObject { refs: AtomicU32, guid, source, description, helpfile: Bstr, context }` | 7 | 1 | | the :77 site is a false positive |
| errorinfo.rs:38 | `bstr_of` length word | abi | BSTR length prefix (p−4) in the `com::bstr` block | 0 | 1 | | the block is shared with oleaut32 (`SysFreeString` frees `p − HEADER`) through `crates/com` (D321). This literal duplicates oleaut32 bstr.rs:21. |
| marshal.rs | `px::{UNK,CF,STREAM,MARSHAL,SEC}` | abi | `IUnknown`/`IClassFactory`/`IStream`/`IMarshal`/`IClientSecurity` pointers | 5 | 0 | | `proxy_base` does `p - 8*k` and the thunks do `this - px::X`, so this head must stay `#[repr(C)]` in this order |
| marshal.rs | `px` rest | private | `ProxyManager { refs: AtomicU32, stub: u32, apt: u32, cached: AtomicU32, neutral: u32 }` | 6 | 1 | | `REFS` is changed with fetch_add and `CACHED` with load/store, so both need atomic fields |
| marshal.rs | `ftm::{UNK,MARSHAL}` | abi | inner `IUnknown*`, `IMarshal*` | 2 | 0 | | `outer_of` does `m - MARSHAL + OUTER` |
| marshal.rs | `ftm` rest | private | `FreeThreadedMarshaler { refs: AtomicU32, outer }` | 3 | 1 | | |
| marshal.rs | `DEFERRED` node | private | `DeferredRelease { next, obj }` (`Box<_, ProcessHeap>`) | 0 | 2 | | lock-free push list |
| marshal.rs | `custom_objref` / `unmarshal_bytes` `b[..]` | abi | `OBJREF` (MS-DCOM OBJREF_CUSTOM) | 0 | 0 | | Rust-array indices, which the pattern misses. Rest of `OBJREF` is already in `com::objref`. |
| propvariant.rs | `VALUE`, `POINTER2` | abi | `PROPVARIANT` (value at 8; `BLOB`/`CA*` pointer at 16) | 2 | 0 | | `com::propvariant::SIZE` lives in `crates/com` |
| propvariant.rs | `free_clip_data`, VersionedStream | abi | `CLIPDATA.pClipData`, `VERSIONEDSTREAM.pStream` | 0 | 2 | | |
| stream.rs | `store` | private | `HGlobalStore { hglobal, size, refs: AtomicU32, delete: bool }` | 5 | 0 | | |
| stream.rs | `st::VT` | abi | `IStream*` at +0 | 1 | 0 | | `GetHGlobalFromStream` reads the first qword of a pointer the program supplies |
| stream.rs | `st` rest | private | `HGlobalStream { refs: AtomicU32, store: *HGlobalStore, pos }` | 4 | 1 | | the :92 site is a false positive |
| stream.rs | `stat` | abi | `STATSTG` | 0 | 2 | | |
| call.rs | (plain arrays) | value | `HANDLE[]` stride | 0 | 2 | | |
| base, errorinfo, guid | (plain arrays) | value | UTF-16 stride | 0 | 5 | | |

**ole32**
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader | notes |
|---|---|---|---|---|---|---|---|
| dragdrop.rs | `QUERY_CONTINUE_DRAG` … `ENUM_FORMAT_ETC` | abi | vtable slots: `IDropSource` (3, 4), `IDropTarget` (3–6), `IDataObject` (5, 8) | 8 | 0 | | these become typed vtable structs or slot enums |
| dragdrop.rs | local `msg` | abi | `MSG` | 0 | 3 | | not in nt-types |
| lib.rs:104 | `method()` | abi | COM vtable slot | 0 | 1 | | |
| lib.rs | `ReleaseStgMedium` | abi | `STGMEDIUM` | 0 | 2 | | |

**oleaut32**
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader | notes |
|---|---|---|---|---|---|---|---|
| safearray.rs | `DIMS`…`BOUNDS` | abi | `SAFEARRAY` | 6 | 1 | | the :280 site is a false positive |
| safearray.rs | `bound()`, `descriptor` | abi | `SAFEARRAYBOUND` | 0 | 3 | | |
| safearray.rs | `PRE` | abi | oleaut32's hidden SAFEARRAY prefix (IID at −16 with FADF_HAVEIID, VARTYPE at −4) | 1 | 0 | | no SDK struct. It shows through `SafeArrayGetIID`/`GetVartype` and through programs that peek at `psa-4`. |
| variant.rs | `VALUE`, `SIZE` | abi | `VARIANT` (+ `BRECORD.pRecInfo` at 16) | 2 | 2 | | |
| variant.rs:20,24 | `call1(read_u64(read_u64(p)+8))` | abi | IUnknown vtable slots 1 and 2 | 0 | 2 | | |
| bstr.rs:21 | length word | abi | BSTR length prefix / `com::bstr` block | 0 | 1 | | shared block with combase (D321) |
| safearray.rs:141 | (plain arrays) | value | `LONG rgIndices[]` | 0 | 1 | | |
| bstr, variant | (plain arrays) | value | UTF-16 | 0 | 2 | | |

**comctl32: documented control structures (abi; none is in `nt_types::layout` or `abi`)**
| file | struct | group | Windows type | consts | literal sites | notes |
|---|---|---|---|---|---|---|
| ctl.rs:160, status.rs:322 | create params | abi | `CREATESTRUCTW` (hwndParent 24, lpszName 56) | 0 | 2 | shared with user32's group |
| ctl.rs | `read_rect`/`write_rect` | abi | `RECT` | 0 | 6 | |
| toolbar.rs:1421, tooltip.rs:751 | | abi | `POINT` | 0 | 2 | |
| toolbar.rs:1511,1516 | | abi | `SIZE` | 0 | 2 | |
| ctl.rs:629-631, tooltip.rs:474 | | abi | `MSG` | 0 | 4 | |
| ctl.rs, tooltip.rs:393, toolbar.rs:1184 | `notify` | abi | `NMHDR` | 0 | 5 | |
| ctl.rs | `notify_mouse` | abi | `NMMOUSE` | 0 | 5 | |
| ctl.rs | `custom_draw` | abi | `NMCUSTOMDRAW` | 0 | 5 | |
| status.rs, tab.rs | `draw_part`, `draw_owner` | abi | `DRAWITEMSTRUCT` | 0 | 13 | 6 + 7 |
| ctl.rs, tooltip.rs | `set_tool`, `add_tool`, `fill_info`, `TTM_*` | abi | `TTTOOLINFOW` (cbSize 72, V2 lParam) | 0 | 24 | ctl 5 + tooltip 19. Plus 5 `ptr::copy(… ti + 4/24 …)` lines the pattern misses. |
| tooltip.rs, toolbar.rs | `fetch_text`, `TTN_GETDISPINFO` | abi | `NMTTDISPINFOA` / `NMTTDISPINFOW` (the tails differ by 80 bytes) | 0 | 10 | tooltip 7 + toolbar 3. The `after = p + 32 + sz` offset is computed into a local. |
| tooltip.rs:690 | | abi | `TTHITTESTINFOW` | 0 | 1 | |
| tooltip.rs:856-858 | | abi | `TTGETTITLE` | 0 | 3 | |
| toolbar.rs | `read_tbbutton`, `TB_GETBUTTON` | abi | `TBBUTTON` | 0 | 10 | |
| toolbar.rs:489 | | abi | `TBADDBITMAP` | 0 | 1 | |
| toolbar.rs | `get_info`/`set_info` | abi | `TBBUTTONINFOW` | 0 | 17 | |
| toolbar.rs | | abi | `NMTBDISPINFOW` (6), `NMTBCUSTOMDRAW` (9), `NMTBHOTITEM` (3), `NMTOOLBARW` (5), `NMTBGETINFOTIPW` (4), `NMTOOLTIPSCREATED` (1) | 0 | 28 | |
| toolbar.rs | | abi | `TBINSERTMARK` (2), `TBMETRICS` (3) | 0 | 5 | `TBMETRICS` fields also come from an offset table `(…, 8/16/24)` |
| rebar.rs | `set_band`/`get_band` | abi | `REBARBANDINFOW` (size 128) | 0 | 35 | |
| rebar.rs | | abi | `NMREBAR` (6), `NMREBARCHEVRON` (4), `REBARINFO` (2), `RBHITTESTINFO` (2) | 0 | 14 | |
| tab.rs | `set_item`/`get_item` | abi | `TCITEMW` (+ app bytes at 32, TCM_SETITEMEXTRA) | 0 | 8 | plus 2 `ptr::copy(ti + 32 …)` lines the pattern misses |
| tab.rs | | abi | `NMTCKEYDOWN` (2), `TCHITTESTINFO` (3) | 0 | 5 | |
| taskdialog.rs | `C_*`, `CONFIG_SIZE` | abi | `TASKDIALOGCONFIG` (pshpack1, 160) | 22 | 0 | needs `#[repr(C, packed)]`. `TaskDialog` also fills it through `put(C_*, …)` into a `[u8; 160]`. |
| taskdialog.rs | `BUTTON_SIZE` | abi | `TASKDIALOG_BUTTON` (packed, 12) | 1 | 4 | |
| lib.rs | `DllGetVersion` | abi | `DLLVERSIONINFO2` | 0 | 6 | |
| lib.rs:281 | | abi | `INITCOMMONCONTROLSEX` | 0 | 1 | |
| lib.rs | page copy | abi | `PROPSHEETPAGEW` V1–V4 (dwFlags 4, pfnCallback 56, pcRefParent 64; strings 32/72/80) | 0 | 7 | the copy is handed to the program's PSPCB callback. String offsets also sit in the `page_strings` table, which the pattern misses. |
| imagelist.rs | `ImageList_GetImageInfo` | abi | `IMAGEINFO` | 0 | 4 | |
| icon.rs | | abi | `BITMAPINFOHEADER.biBitCount` (1), `GRPICONDIR`/`GRPICONDIRENTRY` (4), `ICONDIR`/`ICONDIRENTRY` (4) | 0 | 9 | resource and file formats |
| lib.rs:114 | `manifest_v6` `a + 8` | shared | `manifest::blob` header total size (D313, D314) | 0 | 1 | writer: host `crates/runtime/src/process.rs` (PEB.ActivationContextData). Readers: comctl32, ntdll actctx, kernelbase actctx. Should use the `manifest::blob` constant. |

**comctl32: minwine's per-control state (private; the block hangs off window extra slot 0, and no other DLL or host code reads it, which codegraph and grep confirm)**
| file | module or struct | group | proposed Rust struct | consts | literal sites | notes |
|---|---|---|---|---|---|---|
| ctl.rs | `S_PARENT`…`S_FIRST`, `get`/`set`, `Arr` | private | `ControlCommon { parent, font, ansi: Cell<bool>, hwnd }`, with `Arr` triplets becoming `Vec<T, ProcessHeap>` | 5 | 2 | `Arr::shift`'s slice is under Slice callers |
| tooltip.rs | `TOOLS`, `SLOTS`, `S_*` | private | `TooltipState` | 19 | 0 | |
| tooltip.rs | `T_*`, `TOOL` | private | `Tool { flags, ansi, hwnd, id, rect, hinst, text: ToolText, lparam }` | 8 | 0 | mirrors `TTTOOLINFOW` from uFlags on and is copied with `ptr::copy`. `T_ANSI` is a private bit inside the copied uFlags. |
| toolbar.rs | `BUTTONS`, `STRINGS`, `TOOLS`, `SLOTS`, `S_*` | private | `ToolbarState` | 31 | 0 | |
| toolbar.rs | `B_*`, `BUTTON` | private | `Button { bitmap, id, state: u8, style: u8, data, string, text, cx, rect }` | 10 | 0 | the first 32 bytes mirror `TBBUTTON`, and toolbar.rs:913 copies 8 of them straight into `NMTOOLBARW.tbButton` |
| rebar.rs | `BANDS`, `SLOTS`, `S_*` | private | `RebarState` | 12 | 0 | |
| rebar.rs | `D_*`, `BAND` | private | `Band` (23 fields) | 24 | 0 | |
| tab.rs | `ITEMS`, `SLOTS`, `S_*` | private | `TabState` | 19 | 0 | |
| tab.rs | `I_*` | private | `TabItem { text, image, state, rect, extra: [u8; 200] or Vec<u8> }` | 5 | 0 | item size is `32 + extra(b)`, set at run time |
| status.rs | `PARTS`, `SLOTS`, `S_*` | private | `StatusState { simple_part: Part, min_h, bk, placing, parts: Vec<Part> }` | 7 | 0 | the simple part is stored inside block slots S_FIRST+4..+9 (`b + 8*S_SIMPLE_PART`) |
| status.rs | `P_*`, `PART` | private | `Part { edge, kind, text: PartText, icon, tip }` | 6 | 0 | PART is 48 bytes to fill 6 slots, though only 32 are used. `P_TEXT` holds the program's data under SBT_OWNERDRAW. |
| subclass.rs | `H_*`, `HEADER_SIZE`, `ENTRY` | private | `SubclassHeader { magic, thread, entries: Vec<Entry>, frames, holes, dead, original, frame: *const Frame }`, `Entry { proc, id, data }`, `Frame { index, prev }` | 12 | 10 | entries 6, header 3 (false positives), frame 1. The header hangs off window prop `CC32SubclassInfo`. A program can see the pointer but not the layout. |
| taskdialog.rs | `S_*`, `STATE_WORDS`, button and radio lists | private | `TaskState`, `ButtonEntry { id, text, len }`, `Vec<u32>` radio ids | 17 | 16 | state 2, button list (stride 24) 8, radio ids 3, UTF-16 3. The pointer is in DWLP_USER, on the stack. |
| imagelist.rs | `WORDS`, `List::read/save` | private | `List` already exists: make it `Box<List, ProcessHeap>` behind the `LIVE` handle | 1 | 2 | HIMAGELIST is the block's address (magic MWIMLIST) |
| imagelist.rs | `D_*` (static `DRAG` array) | private | `DragState` under `SpinLock` | 9 | 0 | static atomics, not guest memory |
| lib.rs | page header | private | `PageBlock { magic, page: PROPSHEETPAGEW (≤V4) }` | 0 | 0 | the 8-byte header in front of the abi copy (lib.rs:451 is counted in the `PROPSHEETPAGEW` row) |
| ctl, lib, status, toolbar | (plain arrays) | value | UTF-16 (ctl 2, lib 1, toolbar 2), int[] (status 3) | 0 | 8 | |

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| combase/src/activate.rs:271 | `from_context` | `ptr::bytes(base_addr, len)` | keep: read-only `bytes`, short-lived | the `mwAC` blob ntdll names in lpSectionGlobalData. It is parsed and dropped inside the function. No context reference is held during the parse, which is how it already works. |
| combase/src/guid.rs:182 | `progid_of_context` | `ptr::bytes(addr, len)` | keep: read-only `bytes`, short-lived | same blob and same pattern |
| comctl32/src/ctl.rs:268 | `Arr::shift` | `ptr::bytes(self.at(from), s)` into `tmp` | copy-in (`read_bytes_into`). It goes away once items are `Vec<T>` (`remove` + `insert`). | a copy of minwine's own item |
| comctl32/src/lib.rs:114 | `manifest_v6` | `ptr::bytes(a, read_u32(a + 8))` | keep: read-only `bytes`, short-lived | PEB blob that lives for the process, read once (the result is cached in `VERSION`). Replace `a + 8` with the `manifest::blob` constant. |
| comctl32/src/status.rs:242 | `draw_part` | `ptr::u16_slice_mut(s, n)` | `GuestSlice::to_vec_in` for now. Nothing is needed once `Part` owns `Vec<u16, ProcessHeap>` text. | only read (`sb::runs(&[u16])`). The text is comctl32's own heap copy (owner-draw is excluded before this point). Not hot: once per part per paint. |

### Migration units
1. **oleaut32: SAFEARRAY, VARIANT, BSTR.** Files: safearray.rs, variant.rs, bstr.rs. About 9 consts and 12 sites. Needs first: `SAFEARRAY`, `SAFEARRAYBOUND`, `VARIANT`, a `com::bstr` header struct, and a SAFEARRAY prefix struct with its D note. Cases: m9_com, com_propvariant.
2. **ole32: drag-drop and STGMEDIUM.** Files: dragdrop.rs, lib.rs. 8 consts and 6 sites, plus 5 `method(x, lit)`. Needs first: `MSG`, `STGMEDIUM`, and typed vtables for `IDropSource`/`IDropTarget`/`IDataObject`. Cases: m9_com, m9_mouse_raw, m9_mouse_raw_nodisplay, m9_focus (`dd-*` that are not skipped).
3. **combase abi users.** Files: propvariant.rs, activate.rs (CoCreateInstanceEx, from_context), guid.rs, stream.rs `stat`, errorinfo.rs `bstr_of`. 3 consts and 10 sites. Needs first: `PROPVARIANT`, `CLIPDATA`, `VERSIONEDSTREAM`, `MULTI_QI`, `STATSTG`, and `ACTCTX_SECTION_KEYED_DATA` with an optional AssemblyMetadata tail, shared with ntdll's group. Cases: com_propvariant, m9_com, m9_com_probe, m9_wasapi (PropVariantClear).
4. **combase private state.** Files: base.rs `ts`, call.rs `rec`, marshal.rs deferred node. 19 consts and 5 sites. No abi needed. Cases: m9_com, m9_com_nowindow, m9_com_pump.
5. **combase COM objects.** Files: errorinfo.rs `eo`, stream.rs `st`/`store`, marshal.rs `px`/`ftm`. 35 consts and 4 sites. Each object gets a `#[repr(C)]` head with its vtable-pointer fields, followed by a private tail with atomic refcounts. Cases: m9_com, m9_com_probe, m9_com_pump.
6. **comctl32 common.** File: ctl.rs. 5 consts and 31 sites. Adds `ControlCommon` and a `Vec`-based item store next to `Arr`. Needs first: `RECT`, `POINT`, `MSG`, `NMHDR`, `NMMOUSE`, `NMCUSTOMDRAW`, `CREATESTRUCTW`, `TTTOOLINFOW`, coordinated with the user32 group. Cases: cc_tab, cc_toolbar, cc_tooltip, cc_status, cc_rebar.
7. **comctl32 subclass.** File: subclass.rs. 12 consts and 10 sites. No abi. Cases: cc_ordinals, cc_selfcheck (cc_ordinals_v6 subclass checks).
8. **comctl32 tooltip.** File: tooltip.rs. 27 consts and 34 sites. Needs first: `NMTTDISPINFOA/W`, `TTHITTESTINFOW`, `TTGETTITLE`. Cases: cc_tooltip, cc_toolbar, cc_tab.
9. **comctl32 status.** File: status.rs. 13 consts and 10 sites, and it removes the `u16_slice_mut` caller. Needs first: `DRAWITEMSTRUCT`. Case: cc_status.
10. **comctl32 tab.** File: tab.rs. 24 consts and 20 sites. Needs first: `TCITEMW` (header), `NMTCKEYDOWN`, `TCHITTESTINFO`. Case: cc_tab.
11. **comctl32 toolbar.** File: toolbar.rs. 41 consts and 70 sites. Needs first: `TBBUTTON`, `TBBUTTONINFOW`, `TBADDBITMAP`, `NMTOOLBARW`, `NMTBCUSTOMDRAW`, `NMTBDISPINFOW`, `NMTBHOTITEM`, `NMTBGETINFOTIPW`, `NMTOOLTIPSCREATED`, `TBINSERTMARK`, `TBMETRICS`, `SIZE`. Cases: cc_toolbar, cc_rebar.
12. **comctl32 rebar.** File: rebar.rs. 36 consts and 49 sites. Needs first: `REBARBANDINFOW`, `NMREBAR`, `NMREBARCHEVRON`, `REBARINFO`, `RBHITTESTINFO`. Case: cc_rebar. After this unit, `Arr` and the slot `get`/`set` go.
13. **comctl32 task dialog.** File: taskdialog.rs. 40 consts and 20 sites. Needs first: packed `TASKDIALOGCONFIG` and `TASKDIALOG_BUTTON`. The DLGTEMPLATE `Writer` stays as it is. Cases: cc_taskdialog, cc_ordinals, cc_selfcheck.
14. **comctl32 lib, imagelist, icon.** Files: lib.rs, imagelist.rs, icon.rs. 10 consts and 31 sites. Needs first: `DLLVERSIONINFO2`, `INITCOMMONCONTROLSEX`, `PROPSHEETPAGEW` (V1–V4 sizes), `IMAGEINFO`, `GRPICONDIR*`/`ICONDIR*`, `BITMAPINFOHEADER`. Cases: png_icons, png_icons_oracle, m9_focus, cc_ordinals, cc_selfcheck.

Once units 1–14 have landed, this group no longer calls `bytes_mut` or `u16_slice_mut`.

### Surprises and questions
- **Re-entrancy is the main risk in comctl32.** Each window proc reads its block, then calls `SendMessageW`: WM_NOTIFY, WM_DRAWITEM, NF_QUERY and TTN_* all go to the parent or owner. While that call runs, the program can send messages back to the control or destroy it, and WM_NCDESTROY then frees the block. A `&mut ToolbarState` held across one of these calls is UB, and so is any Rust reference that outlives the block. The block structs need `Cell` fields or access through a raw pointer, re-read after each send. The same applies to:
  - `TaskState`: its address is in DWLP_USER while the program's callback runs.
  - The subclass header: `H_FRAME` points to a stack frame while the chain recurses.
  - combase `CallRecord` and `ProxyManager`: they cross threads and use atomic fields.
- **COM objects need a fixed head.** The thunks use container-of (`this - off`, `p - 8*k`, `m - MARSHAL + OUTER`). Each object therefore needs a `#[repr(C)]` head that keeps today's vtable order. Only the tail can be reordered.
- **Several sites read the first qword of a foreign object.** `GetHGlobalFromStream` and `marshal_core` compare it with our vtables. That is the abi reading of a program pointer, not one of our structs.
- **Private structs that copy SDK layouts.**
  - `Tool` and `Button` copy `TTTOOLINFOW` and `TBBUTTON` byte for byte with `ptr::copy`, at tooltip.rs:199, 202, 258, 660, 676 and toolbar.rs:913. Moving them to Rust structs changes those copies into per-field moves. Watch V1-sized TOOLINFO, which has no lParam.
  - Tab items carry 8 to 200 bytes of program data that is copied raw. The data must stay bit-exact, including padding.
- **Fields that hold more than one kind of value.**
  - Status `P_TEXT` holds the program's owner-draw data, and SB_GETTEXT returns it verbatim.
  - Tooltip `T_TEXT` holds LPSTR_TEXTCALLBACK (`u64::MAX`), a resource id (≤0xFFFF with hinst), or an owned copy.
  - These become enums, and the exact bits must come back unchanged.
- **The status bar puts a struct inside its slots.** The simple part (`Part`, 48 bytes) is stored in block slots S_FIRST+4..+9, which is why `S_MINH` jumps to S_FIRST+10.
- **The ANSI and wide forms differ.** The tooltip writes `NMTTDISPINFOA` and `NMTTDISPINFOW` through one buffer, with the tail offset computed at run time. The tails differ by 80 bytes, so these are two abi structs, not one.
- **ACTCTX_SECTION_KEYED_DATA appears at two sizes.**
  - combase uses the 0x48 form: the `KEYED` constant in activate.rs, and the literal `0x48` twice in guid.rs. comctl32 uses the 112-byte form (`data[56..64]`).
  - ntdll's `fill_keyed` writes the same struct with its own literals.
  - The struct should be defined once in `nt_types::abi`, with an optional AssemblyMetadata tail.
- **Program-visible divergences that already exist, outside step 7:**
  - PEB.ActivationContextData and lpSectionGlobalData hold minwine's `mwAC` blob (D313, D319), not Windows' `ACTIVATION_CONTEXT_DATA`/'Actx' data.
  - comctl32 reads the blob's size at `a + 8` through a literal. That should become a `manifest::blob` constant. No new D entry is needed; D313 and D319 name the readers.
- **No duplicates of `nt_types::layout`.** comctl32 already uses `layout::teb::PEB` and `peb::ACTIVATION_CONTEXT_DATA`. None of the ~45 Windows structs found here exist in `layout` or `abi` yet. RECT, POINT, SIZE, MSG, NMHDR, CREATESTRUCTW and DRAWITEMSTRUCT will also be needed by user32's group, so define them once.
- **Forms the literal pattern misses** (not counted in the 321):
  - byte-array indices into local Windows structs: `data[24..32]`, `b[44..56]`, `tm[..4]`, `mi[..4]`
  - `ptr::addr_of(&mut mi) + 20` (MONITORINFO.rcWork) passed straight to `read_rect`
  - offset tables: `page_strings` and the TBMETRICS `fields`
  - 8 `ptr::copy(… + lit …)` lines
  - 16 `method(obj, <slot>)` vtable-slot literals in combase and ole32
  - the TaskDialog `put(C_*, …)` writes into a `[u8; 160]`
- **Gaps in test coverage.**
  - `CreatePropertySheetPageW`/`DestroyPropertySheetPage`, `DllGetVersion`, `InitCommonControlsEx`, `ImageList_GetImageInfo` and the drag-image functions are reached only through m9_focus's replay of m9_focus_probe. There, `cc-v6*` and `cc-init` are SKIP and `cc-il-imageinfo-rect` is EITHER.
  - `DoDragDrop` is SKIP in m9_com and is covered only by the mouse cases.
  - Units 2 and 14 need these cases checked first, or a small added case.
- **`PRE` (the SAFEARRAY prefix) has no SDK definition.** Its layout matches Windows' behaviour as D321 records it. Calling it abi rests on that behaviour, which the D note should say.


## C. Group C: kernelbase, kernel32, advapi32, shlwapi, bcrypt, guest-common

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| kernelbase | 262 | 8 | 19 | 0 | 363 (abi 185, private 33, shared 8, value 137 = 130 element strides + 7 false positives) | 5 / 9 |
| kernel32 | 28 | 0 | 0 | 0 | 6 (private 2, value 4 = 3 strides + 1 false positive) | 0 / 1 |
| advapi32 | 13 | 0 | 0 | 0 | 2 (value: strides) | 0 / 0 |
| shlwapi | 2 | 0 | 0 | 0 | 0 | 0 / 0 |
| bcrypt | 34 | 0 | 0 | 0 | 35 (abi 22, value 13 strides) | 24 / 21 |
| guest-common | 8 | 0 | 0 | 1 | 4 (abi 3, value 1 stride) | 0 / 0 |
| **total** | **347** | **8** | **19** | **1** | **410** (abi 210, private 35, shared 8, value 157) | **29 / 31** |

Counts add up: 347 + 8 + 19 + 1 = 375 = `constants.json`; 210 + 35 + 8 + 157 = 410 = `literal_sites.txt` lines. Slice callers: 64 rows in the tsv, 4 dropped as other functions named `bytes` (`ansi.rs:68` is `str::bytes`, `nls.rs:605` twice is a local closure `bytes` in `CompareStringA`, `string.rs:248` is `str::bytes`), leaving 60 = 29 mutable (26 `bytes_mut` + 3 `u16_slice_mut`) + 31 read-only `ptr::bytes`.

"Value" literal sites: 149 are element strides (`p + 2 * i` into a WCHAR string, `p + 8 * i` into a pointer/handle array, `p + 2` = the second character). They are no structure offsets; they become `GuestPtr<u16>::add(i)` or `GuestSlice` element reads. 8 are false positives of the grep (the `+ <literal>` is in the value, not the address): `version.rs:207,222` and `registry_a.rs:105` (`n + 1`), `create.rs:518` (`count + 1`, address uses `list::COUNT`), `pathcch.rs:83,122,161` and kernel32 `uilang.rs:152` (a pointer value `path + 2 * e` / `p + 2` stored through an out-pointer).

Value consts are error codes, flags, access masks, info-class numbers, limits and buffer sizes. Duplicates worth a cleanup (not layout): the `ERROR_*` set is redefined in `kernelbase/base.rs`, `registry.rs`, `mui.rs`, `security.rs`, `sync.rs`, `tls.rs`, `pipe.rs`, `copy.rs`, `kernel32/lib.rs`, `kernel32/resupdate.rs`, `kernel32/uilang.rs`, `advapi32/lib.rs`; registry access masks and info classes in `bcrypt/config.rs` and `bcrypt/lib.rs` duplicate `nt_types::registry`; `tls.rs SLOTS/EXPANSION` alias `layout::teb` counts (fine).

### Layouts
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| guest-common/src/locale.rs | `lconv()` | abi | `lconv` (UCRT `locale.h`, 152 B: 10 `char*`, 8 `char`, 8 `wchar_t*`) | 0 | 3 | | not in nt_types; written into the CRT per-thread block (`ptd + field::LCONV`) of ucrtbase and msvcrt, returned by `localeconv` |
| guest-common/src/pool.rs | `TP_IO_WIN32_CALLBACK` | shared | ntdll `TP_IO` reserved word at 168 | 1 | 0 | ntdll `pool.rs` (`obj::WIN32_CALLBACK`, const-asserted equal), D268 | stays; kernelbase `pool.rs:76,92` reads/writes it |
| kernelbase/src/string.rs | `GetCPInfo`, `GetCPInfoExW/A` | abi | `CPINFO` (1), `CPINFOEXW` (3), `CPINFOEXA` (3) | 0 | 7 | | not in layout; also `ptr::fill(info + 24, 520/260)` (CodePageName) missed by the grep |
| kernelbase/src/actctx.rs | `CreateActCtxW` | abi | `ACTCTXW` | 0 | 5 | | not in layout |
| kernelbase/src/actctx.rs | `CreateActCtxA` | abi | `ACTCTXA` (read as `[u64; 7]`) | 0 | 1 | | |
| kernelbase/src/actctx.rs | compiled context, `blob + 8` | shared | minwine compiled activation context (`crates/manifest` `blob.rs`, D313) | 0 | 2 | ntdll `actctx.rs`, comctl32 `lib.rs`; runtime `process.rs` writes `PEB.ActivationContextData` | +8 is the blob's total length: take it from `crates/manifest`'s header, not a literal |
| kernelbase/src/copy.rs | CopyFile2 progress messages, `C2_MESSAGE` | abi | `COPYFILE2_MESSAGE` (union: ChunkStarted, ChunkFinished, StreamStarted, StreamFinished; size 80) | 1 | 19 | | not in layout |
| kernelbase/src/fileops.rs | `CopyFile2` parameters | abi | `COPYFILE2_EXTENDED_PARAMETERS` | 0 | 1 | | |
| kernelbase/src/file.rs (+pipe.rs, volume.rs) | `INTERNAL`, `INTERNAL_HIGH`, `OFFSET`, `EVENT` | abi | `OVERLAPPED` | 4 | 4 (file 161, pipe 395, volume 335, 343) | | not in layout; the literal sites duplicate file.rs's own consts |
| kernelbase/src/file.rs | `CreateFile2` | abi | `CREATEFILE2_EXTENDED_PARAMETERS` | 0 | 1 | | no guest program calls CreateFile2 |
| kernelbase/src/file.rs | `GetFileInformationByHandle` | abi | `BY_HANDLE_FILE_INFORMATION` | 0 | 7 | | |
| kernelbase/src/file.rs, fileops.rs | `SetFileInformationByHandle`, `MoveFileWithProgressW` | abi | `FILE_RENAME_INFO` / `FILE_RENAME_INFORMATION` | 0 | 4 | | duplicates `layout::file_rename_information`; plus `ptr::copy(b + 20, …)` at file.rs:667, fileops.rs:250 |
| kernelbase (7 files) | `sa + 8`, `sa + 16` | abi | `SECURITY_ATTRIBUTES` | 0 | 9 (file 1, pipe 2, create 1, registry 2, thread 1, console 1, sync 1) | | not in layout; one helper `inherit(sa)` would serve all |
| kernelbase (6 files) | `x + 8` after a UNICODE_STRING | abi | `UNICODE_STRING` (`.Buffer`) | 0 | 6 (env, file, fileops 2, thread, security) | | `nt_types::abi::UnicodeString` exists; process-parameter strings use `layout::process_parameters::* + 8` |
| kernelbase/src/pool.rs:77 | `iosb + 8` | abi | `IO_STATUS_BLOCK` | 0 | 1 | | `nt_types::abi::IoStatusBlock` exists |
| kernelbase/src/time.rs | `read/write_systemtime` | abi | `SYSTEMTIME` (8 `u16` by index) | 0 | 2 | | |
| kernelbase/src/time.rs | bias | abi | `TIME_ZONE_INFORMATION` (`StandardBias` at 84) | 0 | 1 | | |
| kernelbase/src/time.rs | `GetDynamicTimeZoneInformation` | abi | `DYNAMIC_TIME_ZONE_INFORMATION` (`TimeZoneKeyName` at 172) | 0 | 1 | | plus `ptr::fill(dtz + 172, 260)` |
| kernelbase/src/version.rs | `GetVersionExW`, `VerifyVersionInfoW` | abi | `OSVERSIONINFOEXW` | 0 | 14 | | plus `ptr::fill(info + 20, 256)`; not in layout |
| kernelbase/src/version.rs | `GetVersionExA`, `VerifyVersionInfoA` | abi | `OSVERSIONINFOEXA` | 0 | 14 | | plus `ptr::fill(info + 20, 128)` |
| kernelbase/src/version.rs | `GetSystemInfo` | abi | `SYSTEM_INFO`; source `SYSTEM_PROCESSOR_INFORMATION` | 0 | 9 | | `pa + 2`, `pa + 4` and the size `12` duplicate `layout::system_processor_information`; `sbi::` already from layout |
| kernelbase/src/pipe.rs | `PeekNamedPipe` | abi | `FILE_PIPE_PEEK_BUFFER` | 0 | 2 | | `nt_types::file::pipe` has `PEEK_HEADER` only |
| kernelbase/src/pipe.rs | `WaitNamedPipeW` | abi | `FILE_PIPE_WAIT_FOR_BUFFER` | 0 | 2 | | `WAIT_HEADER` only; `TimeoutSpecified` (BOOLEAN) written as `u16` |
| kernelbase/src/registry_a.rs, registry.rs | `RegQueryMultipleValuesA/W` | abi | `VALENTA` / `VALENTW` (32 B) | 0 | 7 (registry_a 3, registry 1093, 1113–1115) | | 1113–1115 also read `KEY_VALUE_ENTRY` |
| kernelbase/src/registry.rs | multiple-value table | abi | `KEY_VALUE_ENTRY` (wdm, 24 B) | 0 | 1 | | built in a `Buf`; becomes `Vec<KeyValueEntry, ProcessHeap>` plus `Vec<UnicodeString>` |
| kernelbase/src/registry.rs | `info()` answers | abi | `KEY_BASIC_INFORMATION` (4), `KEY_VALUE_BASIC_INFORMATION` (2), `KEY_VALUE_PARTIAL_INFORMATION` (1), `KEY_NODE_INFORMATION` (3), `KEY_VALUE_FULL_INFORMATION` (6), `KEY_FULL_INFORMATION` (7) | 0 | 23 | | none in nt_types (`nt_types::registry` has class numbers only); variable-length tails (Name/Class) need `field!` + `GuestSlice` |
| kernelbase/src/registry.rs | `Merged::entries` | private | `MergedEntry { off: u32, units: u32, key: u64, index: u32 }` in `Vec<MergedEntry, ProcessHeap>` | 0 | 1 | | today a `Buf` with a 24-byte stride |
| kernelbase/src/create.rs | `mod list` | private (in program memory) | `#[repr(C)] AttributeList { flags: u32, capacity: u32, count: u32, _r0: u32, _r1: u64 }` + `AttributeEntry { attribute: u64, size: u64, value: u64 }` | 4 | 4 | | D278 "our opaque layout"; the program allocates it, so it stays a `GuestPtr` view, not a heap owner; sizes 24/24 are observable through `lpSize` |
| kernelbase/src/create.rs, process.rs | `STARTUPINFO_SIZE`, `STARTUPINFOEX_SIZE`, `GetStartupInfoW` | abi | `STARTUPINFOW` / `STARTUPINFOEXW` | 2 | 12 (create 3, process 9) | | not in layout; `GetStartupInfoW` also reads `RTL_USER_PROCESS_PARAMETERS` 0xA4/0xA8 bare (`WindowFlags`, `ShowWindowFlags`), which `layout::process_parameters` lacks |
| kernelbase/src/create.rs | `CreateProcessW` out | abi | `PROCESS_INFORMATION` | 0 | 3 | | |
| kernelbase/src/create.rs:438 | `addr_of(&mut oa) + 24` | abi | `OBJECT_ATTRIBUTES.Attributes` | 0 | 1 | | `nt_types::abi::ObjectAttributes` exists: a field assignment on the local |
| kernelbase/src/create.rs:297 | `r + cp::STD_HANDLES + 8 * i` | shared | `nt_types::layout::create_process` request | 0 | 1 | crates/runtime (host CreateProcess, D278, D674 item 7) | the rest of the request already uses `cp::` consts; candidate `#[repr(C)] CreateProcessRequest` in nt_types |
| kernelbase/src/thread.rs | context trampoline | private | `ContextStart { start: u64, parameter: u64, ctx: u64 }`, `Box<_, ProcessHeap>` | 0 | 3 | | passed to the new thread as its parameter; only `thread_with_context` reads it |
| kernelbase/src/thread.rs | `SetThreadIdealProcessorEx` | abi | `PROCESSOR_NUMBER` | 0 | 3 | | |
| kernelbase/src/console.rs | `SetConsoleWindowInfo`, `scroll` | abi | `SMALL_RECT` (read as two `u32` halves) | 0 | 3 | | `read_rect`/`write_rect` use an offset array `[0, 2, 4, 6]` the grep cannot see |
| kernelbase/src/console.rs:404 | `buffer_width` | abi | `CONSOLE_SCREEN_BUFFER_INFOEX` (host reply) | 0 | 1 | | duplicates `nt_types::console::screen_info::SIZE`; also `ptr::copy(info, addr_of(&mut b) + 4, …)` at 285 |
| kernelbase/src/console.rs | `read_console` control | abi | `CONSOLE_READCONSOLE_CONTROL` | 0 | 3 | | |
| kernelbase/src/console.rs | `rect_io`, `write_output` request blocks | shared | `#[repr(C)] RectRequest { rect: [i16; 4], flags: u32, cells: [u32; 0] }`, `OutputRequest { coord: u32, flags: u32 }` in `nt_types::console` | 0 | 4 | crates/nt-layer `console/output.rs` (`rect_arg`, `request`) | no D entry names these byte layouts (D651–D653 describe the ops); also `block + 4` at 882 (WRITE_INPUT header) |
| kernelbase/src/console.rs:749 | `hdr + 12` | shared | `nt_types::console::read_header` | 0 | 1 | crates/nt-layer `console/input.rs` | offset 12 has no name in `read_header` (FLAGS 0, INITIAL 4, WAKEUP_MASK 8, IO_STATUS 16) |
| kernelbase/src/fileops.rs | `GetFileAttributesExW` | abi | `WIN32_FILE_ATTRIBUTE_DATA` | 0 | 5 | | |
| kernelbase/src/find.rs | `fill` | abi | `WIN32_FIND_DATAW` | 0 | 8 | | plus `ptr::fill(data + 564, 28)` (cAlternateFileName) |
| kernelbase/src/find.rs | `STREAM_NAME_UNITS` | abi | `WIN32_FIND_STREAM_DATA` | 1 | 1 | | |
| kernelbase/src/find.rs | `MAGIC`, `STATE` | private | `FindState { magic: u64, dir: Handle, buffer: Vec<u8, ProcessHeap>, next: u64, valid: u64, class: u32 }`, `Box<_, ProcessHeap>` | 2 | 15 | | the handle is the box address; `valid()` reads `magic` from any program-supplied handle, so `magic` stays the first field, read through `GuestPtr` |
| kernelbase/src/find.rs | `STREAM_MAGIC`, `STREAM_STATE` | private | `StreamFind { magic: u64, next: u64, end: u64, entries: … }` | 2 | 4 | | same handle rule; entries follow the header in one block today |
| kernelbase/src/memory.rs | `PREFIX`, `MOVEABLE_MAGIC` | private | `#[repr(C)] MoveablePrefix { magic: u64, locks: u32, _pad: u32 }` in the process-heap block | 2 | 4 | | `HLOCAL` = block + 16 and `classify()` finds blocks by address (`RtlSizeHeap`): stays in-heap layout, not a `Box` |
| kernelbase/src/memory.rs | `GlobalMemoryStatus(Ex)` | abi | `MEMORYSTATUS` / `MEMORYSTATUSEX` | 0 | 2 | | 13 more offsets sit in `(off, value)` tuple tables at 486, 498 |
| kernelbase/src/memory.rs:516 | region walk | abi | `MEMORY_BASIC_INFORMATION` | 0 | 1 | | duplicates `layout::memory_basic_information` |
| kernelbase/src/pool.rs | `QueueUserWorkItem` closure | private | `WorkItem { f: u64, ctx: u64 }`, `Box<_, ProcessHeap>` | 0 | 2 | | ntdll passes it back unread |
| kernelbase/src/pool.rs | `mod reg` | private | `RegisteredWait { callback, context, flags, wait, handle, ms, running, free_after }`, `Box<_, ProcessHeap>` | 9 | 0 | | the box address is the wait handle and ntdll's callback context (ntdll does not read it); `reg::MS` has no codegraph user but `pool.rs:175` uses it |
| kernelbase/src/resource.rs:128 | string key | abi | `IMAGE_RESOURCE_DIR_STRING_U` | 0 | 1 | | not in nt_types (check `crates/pe`/`pe-core`) |
| kernel32/src/uilang.rs | `ui_thunk`, `lgl_thunk` | private | `EnumThunk { proc_: u64, lparam: u64 }` | 0 | 2 | | its address goes to kernelbase as `lParam` and back; kernelbase does not read it |
| bcrypt/src/config.rs | `cfg` | abi | `CRYPT_CONTEXT_CONFIG` / `CRYPT_CONTEXT_FUNCTION_CONFIG` | 0 | 1 | | |
| bcrypt/src/config.rs | `image` | abi | `CRYPT_IMAGE_REG` (2), `CRYPT_INTERFACE_REG` (3) | 0 | 5 | | |
| bcrypt/src/config.rs | `registration` | abi | `CRYPT_PROVIDER_REG` | 0 | 2 | | |
| bcrypt/src/kdf.rs, asym.rs | parameter lists | abi | `BCryptBufferDesc` (4), `BCryptBuffer` (3) | 0 | 7 | | |
| bcrypt/src/hash.rs:712 | multi-hash | abi | `BCRYPT_MULTI_HASH_OPERATION` | 0 | 1 | | |
| bcrypt/src/asym.rs | padding infos | abi | `BCRYPT_PSS_PADDING_INFO` (1), `BCRYPT_PQDSA_PADDING_INFO` (1), `BCRYPT_OAEP_PADDING_INFO` (3) | 0 | 5 | | |
| bcrypt/src/asym.rs:1099 | key's blob copy | abi | `BCRYPT_RSAKEY_BLOB` (`BitLength` at 4) | 0 | 1 | | also `key.rs:547` reads past the 12-byte `BCRYPT_KEY_DATA_BLOB_HEADER` by literal |
| all crates | element strides | value | `GuestPtr<u16>::add` / `GuestSlice<u16>` / `GuestSlice<u64>` | 0 | 149 (kernelbase 130, bcrypt 13, kernel32 3, advapi32 2, guest-common 1) | | not layouts; one wide-string reader would absorb most |
| several | grep false positives | value | none | 0 | 8 | | literal is in the value written, not the address |

Not in my inputs but same step: bcrypt's object layouts (`field::TAG/KIND/USED/BLOCK`, `layout::KEY/IV/RC4`, `csec::layout::Z`, from `crates/cng`) live in the program's `pbKeyObject`/`pbHashObject` buffer. They are minwine-private but in program memory, so they cannot become heap owners; plus `bcrypt/src/ptr.rs` `state<'a, T>() -> &'a mut T` is another unbounded-lifetime view over that memory.

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| bcrypt/src/asym.rs:51 | copy_in | bytes | `GuestSlice::to_vec_in` | already a copy into a `Vec` |
| bcrypt/src/asym.rs:90 | material | bytes | `GuestSlice::to_vec_in` | key material out of the object; `Vec` is in SecretHeap (D623) |
| bcrypt/src/asym.rs:1037 | get_property | bytes_mut | copy-out | answer built in a stack/SecretHeap buffer, then written; properties are small |
| bcrypt/src/asym.rs:1272 | secret_get_property | bytes_mut | copy-out | 8 bytes |
| bcrypt/src/asym.rs:1358 | BCryptDeriveKey | bytes | `GuestSlice::to_vec_in` | already `.to_vec()` of the secret Z |
| bcrypt/src/asym.rs:1362 | BCryptDeriveKey | bytes_mut | copy-out (fill 0) | a wipe; `ptr::fill` (or `GuestSlice::wipe`) needs no slice |
| bcrypt/src/config.rs:597 | query | bytes_mut | copy-out | answer with self-relative pointers built at its target address, then copied; config answers are small. The block is ours until `into_raw` |
| bcrypt/src/config.rs:604 | query | bytes_mut | copy-out | same, into the caller's probed buffer |
| bcrypt/src/config.rs:609 | query | bytes_mut | copy-out | plain `copy_from_slice` of a prefix |
| bcrypt/src/config.rs:778 | BCryptSetContextFunctionProperty | bytes | `GuestSlice::to_vec_in` | already `.to_vec()` |
| bcrypt/src/hash.rs:137 | block_parts | bytes | copy-in (`read_bytes_into` into SecretHeap `Vec`) | returns three slices with an unbounded lifetime out of the object; small (key, N, S) |
| bcrypt/src/hash.rs:230 | BCryptCreateHash | bytes | `GuestSlice::to_vec_in` | HMAC secret, small; copied into the object anyway |
| bcrypt/src/hash.rs:435 | BCryptDestroyHash | bytes_mut | copy-out (fill 0) | wipe |
| bcrypt/src/hash.rs:447 | oneshot | bytes | keep: read-only `bytes`, short-lived | hot: hashes program input in `ch::CHUNK` pieces; could become `read_bytes_into` a stack chunk at one extra copy |
| bcrypt/src/hash.rs:498 | BCryptHash | bytes | `GuestSlice::to_vec_in` | secret, small |
| bcrypt/src/hash.rs:522 | get_property | bytes_mut | copy-out | small answer |
| bcrypt/src/hash.rs:659 | BCryptCreateMultiHash | bytes | `GuestSlice::to_vec_in` | secret, small |
| bcrypt/src/kdf.rs:134 | destroy | bytes_mut | copy-out (fill 0) | wipe |
| bcrypt/src/kdf.rs:280 | BCryptKeyDerivation | bytes | `GuestSlice::to_vec_in` | the params are already copied into a scratch SecretBlock; make the scratch a SecretHeap `Vec` and slice it |
| bcrypt/src/kdf.rs:284 | BCryptKeyDerivation | bytes | `GuestSlice::to_vec_in` | same scratch (the key) |
| bcrypt/src/kdf.rs:285 | BCryptKeyDerivation | bytes_mut | copy-out | derive into a SecretHeap `Vec`, then copy to `pbDerivedKey` |
| bcrypt/src/kdf.rs:337 | BCryptDeriveKeyPBKDF2 | bytes | `GuestSlice::to_vec_in` | password in the scratch block |
| bcrypt/src/kdf.rs:338 | BCryptDeriveKeyPBKDF2 | bytes | `GuestSlice::to_vec_in` | salt in the scratch block |
| bcrypt/src/kdf.rs:339 | BCryptDeriveKeyPBKDF2 | bytes_mut | copy-out | output through a SecretHeap `Vec` |
| bcrypt/src/kdf.rs:365 | get_property | bytes_mut | copy-out | small |
| bcrypt/src/kdf.rs:413 | set_property | bytes | `GuestSlice::to_vec_in` | IKM from the object, small |
| bcrypt/src/kdf.rs:414 | set_property | bytes | `GuestSlice::to_vec_in` | salt from the program, small |
| bcrypt/src/key.rs:80 | of (Snapshot) | bytes | copy-in (`read_bytes_into`) | already `copy_from_slice` into the snapshot |
| bcrypt/src/key.rs:81 | of (Snapshot) | bytes | copy-in (`read_bytes_into`) | 16-byte IV |
| bcrypt/src/key.rs:260 | BCryptDestroyKey | bytes_mut | copy-out (fill 0) | wipe |
| bcrypt/src/key.rs:688 | crypt (XTS) | bytes_mut | unsafe view | hot: bulk cipher in place over the program's output (any size); a copy would double traffic and need a SecretHeap buffer as large as the data |
| bcrypt/src/key.rs:704 | crypt (unpad) | bytes_mut | unsafe view | hot: bulk block cipher in place |
| bcrypt/src/key.rs:721 | crypt | bytes_mut | unsafe view | hot: bulk block cipher in place |
| bcrypt/src/key.rs:769 | guest_bytes | bytes | `GuestSlice::to_vec_in` | nonce and AAD (small); returns an unbounded-lifetime slice today |
| bcrypt/src/key.rs:845 | auth_run | bytes_mut | unsafe view | hot: GCM/CCM in place over the output |
| bcrypt/src/key.rs:907 | chacha | bytes_mut | unsafe view | hot: ChaCha20-Poly1305 encryption in place |
| bcrypt/src/key.rs:928 | chacha | bytes_mut | copy-in (owned `Vec<u8, SecretHeap>`) | the buffer is minwine's SecretBlock: own it as a `Vec`, no guest view |
| bcrypt/src/key.rs:956 | rc4 | bytes_mut | copy-in + copy-out | already chunked by 1024: read the chunk, XOR, write it back |
| bcrypt/src/key.rs:1043 | get_property | bytes_mut | copy-out | small |
| bcrypt/src/key.rs:1047 | get_property | bytes | copy-in (`read_bytes_into`) | IV into a local |
| bcrypt/src/lib.rs:311 | BCryptGetProperty | bytes_mut | copy-out | small |
| bcrypt/src/lib.rs:363 | BCryptSetProperty | bytes | `GuestSlice::to_vec_in` | small |
| bcrypt/src/lib.rs:395 | BCryptEnumAlgorithms | bytes_mut | copy-out | builds into a fresh `HeapBlock` the program frees; build at the block's address in a `Vec`, then copy (or a slice from the owner while it is still ours) |
| bcrypt/src/lib.rs:445 | BCryptEnumProviders | bytes_mut | copy-out | same |
| bcrypt/src/router.rs:841 | pbkdf2 | bytes | `GuestSlice::to_vec_in` | already `.to_vec()` |
| kernel32/src/resupdate.rs:270 | UpdateResourceW | bytes | `GuestSlice::to_vec_in` (ProcessHeap) | `append` copies the data into the record anyway (D682 review fix builds it before the lock) |
| kernelbase/src/actctx.rs:21 | process_blob | bytes | keep: read-only `bytes`, process lifetime | `Blob<'static>` over `PEB.ActivationContextData`, immutable once published by CAS and never freed; parsed on every lookup, so a copy per call would cost |
| kernelbase/src/actctx.rs:85 | decoded | bytes_mut | copy-in (owned `Vec<u8, ProcessHeap>`) | scratch is minwine's own HeapBlock: no guest view needed |
| kernelbase/src/actctx.rs:131 | private | bytes | copy-in (owned `Vec`) | file read into our HeapBlock; `read_whole` can fill a `Vec<u8, ProcessHeap>` |
| kernelbase/src/actctx.rs:158 | text | bytes | copy-in (owned `Vec`) | slice of the decoded scratch (85) |
| kernelbase/src/actctx.rs:184 | load | bytes | copy-in (owned `Vec`) | file read, as 131 |
| kernelbase/src/actctx.rs:266 | create | bytes | copy-in (owned `Vec`) | file read, as 131 |
| kernelbase/src/actctx.rs:302 | create | bytes_mut | copy-out | compile into a `Vec`; the result is copied to `keep` or the handle block anyway |
| kernelbase/src/ansi.rs:36 | decode_as | bytes | keep: read-only `bytes`, short-lived | hot: every `*A` call's input string; consumed before return |
| kernelbase/src/file_version.rs:55 | version | bytes | copy-in (owned `Vec`) | file read into our HeapBlock |
| kernelbase/src/mui.rs:88 | GetFileMUIInfo | bytes | copy-in (owned `Vec`) | file read into our HeapBlock |
| kernelbase/src/mui.rs:241 | SHLoadIndirectString | u16_slice_mut | copy-in (owned `Vec<u16, ProcessHeap>`) | 4096-unit scratch we allocate |
| kernelbase/src/mui.rs:332 | RegLoadMUIStringW | u16_slice_mut | copy-in (owned `Vec<u16, ProcessHeap>`) | scratch we allocate |
| kernelbase/src/registry.rs:550 | create_path | u16_slice_mut | copy-in (`read_bytes_into` / `GuestSlice<u16>` reads) | forms `&mut [u16]` over the caller's sub-key (the program's `lpSubKey` via `create`), only to read it |
| kernelbase/src/string.rs:85 | MultiByteToWideChar | bytes | keep: read-only `bytes`, short-lived | hot: conversion input, consumed before return |

### Migration units
Each unit is one commit; abi structs go into `nt_types::abi` with size/offset asserts in the same commit or the one before. Strides get their own sweep (U13) so the struct commits stay reviewable.

1. **U1 guest-common helpers + `lconv`.** `guest-common/src/ptr.rs` (`GuestSlice<T> { ptr: GuestPtr<T>, len }` with `get(i)`, `iter()`, `to_vec_in(alloc)`, `copy_from(&[T])` (copy-out), `fill`/`wipe`, `unsafe fn as_mut_unchecked<'a>()`; free `read_bytes_into(src, &mut [u8])`, `write_bytes(dst, &[u8])`; a wide-string reader over `GuestPtr<u16>` with `wcslen`), `guest-common/src/locale.rs`. Sites: 3 abi + 1 stride. Structs: `Lconv` (UCRT; nt_types or a CRT abi module). Cases: crt_locale_time, msvcrt_locale_time (crt_locale_time_windows native); host tests on the helpers.
2. **U2 common argument structs in kernelbase.** file.rs, pipe.rs, create.rs, registry.rs, thread.rs, console.rs, sync.rs, volume.rs, pool.rs, env.rs, fileops.rs, security.rs. Sites: 24 (SECURITY_ATTRIBUTES 9, OVERLAPPED 4 + 4 consts, IO_STATUS_BLOCK 1, UNICODE_STRING 6, FILE_PIPE_PEEK_BUFFER 2, FILE_PIPE_WAIT_FOR_BUFFER 2). Structs first: `SecurityAttributes`, `Overlapped`, `FilePipePeekBuffer`, `FilePipeWaitForBuffer` (existing `UnicodeString`, `IoStatusBlock`). Cases: k32_basics, k32_more, m9_pipes, m9_overlapped_native, m9_iocp, m9_tpio, m9_registry, k32_threads, m9_console, m9_createprocess, m9_share, m9_launcher.
3. **U3 process creation.** create.rs, process.rs. Sites: 22 (STARTUPINFOW 12 + 2 consts, PROCESS_INFORMATION 3, OBJECT_ATTRIBUTES 1, create_process 1, attribute list 4 + 4 consts, 1 false positive). Structs first: `StartupInfoW`, `StartupInfoExW`, `ProcessInformation`; add `WINDOW_FLAGS` 0xA4 and `SHOW_WINDOW_FLAGS` 0xA8 to `layout::process_parameters` (or an `RtlUserProcessParameters` struct); kernelbase-local `#[repr(C)] AttributeList`/`AttributeEntry` with size asserts 24/24. Cases: m9_createprocess, m9_childpipe, m9_runtimedata, m9_crtproc, m9_crtshell, m9_stdinherit, m9_inherit_native, m9_console (pseudoconsole attribute), k32_more.
4. **U4 file information and CopyFile2.** file.rs, fileops.rs, copy.rs. Sites: 37 + 1 const (COPYFILE2_MESSAGE 19, BY_HANDLE_FILE_INFORMATION 7, WIN32_FILE_ATTRIBUTE_DATA 5, FILE_RENAME_INFO 4, CREATEFILE2_EXTENDED_PARAMETERS 1, COPYFILE2_EXTENDED_PARAMETERS 1) plus the two `ptr::copy(+20)`. Structs first: `Copyfile2Message` (repr(C) union), `Copyfile2ExtendedParameters`, `ByHandleFileInformation`, `Win32FileAttributeData`, `FileRenameInformation` (replacing `layout::file_rename_information`), `Createfile2ExtendedParameters`. Cases: m9_copyfile, k32_more, k32_basics, m9_share, m9_dirnotify. CreateFile2 has no case.
5. **U5 find handles.** find.rs. Sites: 28 + 5 consts (WIN32_FIND_DATAW 8, WIN32_FIND_STREAM_DATA 1, FindState 15, StreamFind 4). Structs first: `Win32FindDataW`, `Win32FindStreamData`; private `FindState`/`StreamFind` boxed in ProcessHeap with `magic` first. Cases: k32_more, m8b_selfcheck (FindFirstStreamW), crt_files21 (UCRT `_findfirst`), crt_files21_windows.
6. **U6 version and system information.** version.rs. Sites: 39 (OSVERSIONINFOEXW 14, OSVERSIONINFOEXA 14, SYSTEM_INFO 9, 2 false positives) plus two fills. Structs first: `OsVersionInfoExW`, `OsVersionInfoExA`, `SystemInfo`, `SystemProcessorInformation` (replacing the layout module). Cases: k32_more, k32_selfcheck, m9_actctx (manifest-dependent versions), m8b_k32.
7. **U7 code pages and time.** string.rs, time.rs. Sites: 11 (CPINFO 1, CPINFOEXW 3, CPINFOEXA 3, SYSTEMTIME 2, TIME_ZONE_INFORMATION 1, DYNAMIC_TIME_ZONE_INFORMATION 1) plus three fills. Structs first: `CpInfo`, `CpInfoExW`, `CpInfoExA`, `SystemTime`, `TimeZoneInformation`, `DynamicTimeZoneInformation`. Cases: k32_more, k32_selfcheck, k32_nls21, k32_nls_basics21.
8. **U8 registry.** registry.rs, registry_a.rs. Sites: 33 (KEY_*_INFORMATION 23, VALENT 7, KEY_VALUE_ENTRY 1, MergedEntry 1, 1 false positive). Structs first: `KeyBasicInformation`, `KeyNodeInformation`, `KeyFullInformation`, `KeyValueBasicInformation`, `KeyValuePartialInformation`, `KeyValueFullInformation`, `KeyValueEntry`, `ValentW`/`ValentA`. Cases: m9_registry, m9_uilang, m9_mui, m9_bcrypt_config (registry from the program side).
9. **U9 console.** console.rs. Sites: 12 (SMALL_RECT 3, CONSOLE_SCREEN_BUFFER_INFOEX 1, CONSOLE_READCONSOLE_CONTROL 3, request blocks 4 shared, read_header 1 shared) plus the `+4` copies at 285 and 882. First: a D entry naming crates/nt-layer `console/input.rs` and `console/output.rs` as readers of the request blocks, the blocks as `#[repr(C)]` in `nt_types::console` (used by both sides), the unnamed `read_header` word named; `SmallRect`, `ConsoleReadConsoleControl`. Cases: m9_console (runs m9_console_probe), m9_conio, m9_rtlconsole; host tests `crates/nt-layer/src/tests/m9_console_input.rs`, `m9_console_output.rs`.
10. **U10 memory, threads, pools, resources, activation contexts.** memory.rs, thread.rs, pool.rs, resource.rs, actctx.rs. Sites: 24 + 11 consts (MoveablePrefix 4 + 2 consts, MEMORYSTATUS(EX) 2 + 13 tuple offsets, MEMORY_BASIC_INFORMATION 1, ContextStart 3, PROCESSOR_NUMBER 3, WorkItem 2, RegisteredWait 9 consts, IMAGE_RESOURCE_DIR_STRING_U 1, ACTCTXW 5, ACTCTXA 1, compiled blob 2). Structs first: `MemoryStatus`, `MemoryStatusEx`, `MemoryBasicInformation` (replacing the layout module), `ProcessorNumber`, `ImageResourceDirStringU`, `ActCtxW`, `ActCtxA`; blob length from `crates/manifest`. Cases: k32_more (LocalLock, GlobalMemoryStatusEx, VirtualQuery), k32_pool, m9_tpio, m9_tpio_callbacks, k32_threads, m6_selfcheck, m9_actctx, k32_resources, m9_mui.
11. **U11 kernel32.** uilang.rs (EnumThunk 2, 1 false positive, 3 strides), resupdate.rs (1 stride, slice caller 270). Sites: 6 + 1 slice. Cases: m9_uilang, m9_resupdate, png_icons.
12. **U12 bcrypt ABI structs.** config.rs, kdf.rs, asym.rs, hash.rs. Sites: 22 (+ key.rs:547 copy). Structs first: `CryptContextConfig`, `CryptImageReg`, `CryptInterfaceReg`, `CryptProviderReg`, `BCryptBufferDesc`, `BCryptBuffer`, `BCryptMultiHashOperation`, `BCryptPssPaddingInfo`, `BCryptPqdsaPaddingInfo`, `BCryptOaepPaddingInfo`, `BCryptRsaKeyBlob`, `BCryptKeyDataBlobHeader`. Cases: m9_bcrypt_asym, m9_bcrypt_hash, m9_bcrypt_key, m9_bcrypt_object, m9_bcrypt_config, m9_bcrypt_router.
13. **U13 element-stride sweep**, in 3 or 4 commits by area, onto U1's wide-string reader and `GuestSlice`. Sites: 148 (kernelbase 130 + 3 pathcch false positives, bcrypt 13, advapi32 2). (a) string, nls, time, uilang, error, env: k32_nls21, k32_nls_basics21, k32_classification, k32_comparestringa, k32_collation21, k32_more. (b) file, fileops, find, volume, pathcch, module, file_version: k32_basics, k32_more, k32_file_version_subset, m9_delayload. (c) registry, registry_a, mui, resource, security, sync, tls, except, create, console, base, advapi32: m9_registry, k32_resources, k32_tlsthreads, k32_seh, m9_createprocess, m9_console. (d) bcrypt: the bcrypt cases.
14. **U14 kernelbase and kernel32 slice callers** (5 mutable, 10 read-only): owned `Vec<_, ProcessHeap>` for minwine's scratch and file buffers, copy-in for `create_path`, keep for `ansi.rs:36`, `string.rs:85`, `actctx.rs:21`. Cases: m9_actctx, m9_mui, m9_registry, k32_file_version_subset, k32_nls21, m9_resupdate.
15. **U15 bcrypt slice callers** (24 mutable, 21 read-only) and bcrypt `ptr::state`: SecretHeap `Vec` for secrets and answers, fills for wipes, the documented unsafe view for the five bulk cipher paths. Cases: the six m9_bcrypt cases; host tests in `crates/cng`.
16. **U16 (after every group's callers are gone):** remove `bytes_mut` and `u16_slice_mut` from `guest-common/src/ptr.rs`.

### Surprises and questions
- **`registry.rs:550` (`create_path`) forms `&mut [u16]` over the program's sub-key string** only to read it. That is unsound today (an exclusive reference over memory the program owns and may share) and needs no mutation. It is an early fix, not just migration.
- **bcrypt bulk paths need the unsafe view.** `key.rs` 688, 704, 721, 845 and 907 run ciphers in place over the program's output buffer of any size. Copy-in/out doubles memory traffic and needs a SecretHeap buffer as large as the data. And `bcrypt/src/ptr.rs::state` (`&'a mut T` over the key/hash object inside the program's `pbKeyObject`) is a fourth unbounded-lifetime function that the plan does not list and the tsv does not show. bcrypt's object layouts (`crates/cng` `field::`/`layout::`) live in program memory, so they cannot become heap owners. They stay `#[repr(C)]` views; needs a ruling.
- **Private layouts that cannot be `Box`es:** the PROC_THREAD_ATTRIBUTE_LIST (in program-allocated memory, sizes 24/24 observable through `lpSize`), the LocalAlloc moveable prefix (`HLOCAL` = block + 16, found by `RtlSizeHeap`), and the find/stream/registered-wait handles. For those handles the address is the handle and `valid()` reads `magic` from any program-supplied value, so a `Box` must keep `magic` first and the check must stay a `GuestPtr` read.
- **Duplicates of `nt_types::layout`:** `SYSTEM_PROCESSOR_INFORMATION` (`version.rs:168–169`, size `12` at 156), `MEMORY_BASIC_INFORMATION` (`memory.rs:516`), `FILE_RENAME_INFORMATION` (file.rs 649/652/666, fileops.rs 249), `UNICODE_STRING.Buffer` (6 sites), `screen_info::SIZE` (`console.rs:404`, 285), `ObjectAttributes.Attributes` (`create.rs:438`), `IoStatusBlock.Information` (`pool.rs:77`). OVERLAPPED literal offsets in pipe.rs/volume.rs/file.rs:161 duplicate file.rs's own consts.
- **Missing from layout:** `RTL_USER_PROCESS_PARAMETERS.WindowFlags` (0xA4) and `ShowWindowFlags` (0xA8), read bare in `process.rs:89–90`. Offset 12 of `nt_types::console::read_header` has no name (`console.rs:749` writes 0 there).
- **The shared console request blocks** (`rect_io`: SMALL_RECT + flags at 8 + cells at 12; `write_output`: coord + flags; `write_input`: flags + records at 4) have no D entry naming the reader. crates/nt-layer `console/output.rs` (`rect_arg`, `rect_bytes`, `request`) and `console/input.rs` parse them. They need a D entry under the D268 rule.
- **Forms the grep misses:** `ptr::fill`/`ptr::copy` with literal offsets (version.rs 65, 88; string.rs 233, 247; time.rs 266; find.rs 65; file.rs 667; fileops.rs 250; console.rs 285, 882; bcrypt key.rs 123, 547; registry.rs 1095); offset tables (`memory.rs:486,498` `(off, value)` tuples, 13 offsets; `console.rs read_rect/write_rect` `[0, 2, 4, 6]`); `addr_of(&mut local) + N` over host replies (console.rs 285, 404; create.rs 438). About 30 more sites than the 410.
- **Observable-behaviour risks:** `FILE_PIPE_WAIT_FOR_BUFFER.TimeoutSpecified` is a BOOLEAN written as `u16` (pipe.rs:471, harmless padding today; a typed `u8` write changes the bytes sent to the host, so check the host reader). `GetDynamicTimeZoneInformation` fills 260 bytes from 172 on purpose (key name + `DynamicDaylightTimeDisabled` + padding), and a struct write must zero the same bytes. `GlobalMemoryStatus` writes `dwLength` 56 itself. A whole-struct write of OSVERSIONINFOEX/STARTUPINFOW would overwrite `dwOSVersionInfoSize`/`cb`, which the code leaves alone today. Use field writes there.
- **`lconv`** is 152 bytes with the `_W_` fields for msvcrt too (`msvcrt/src/locale.rs:60` passes the same writer). That is right only if msvcrt's per-thread `LCONV` slot is 152 bytes; worth a const assert when `Lconv` lands.
- **Coverage gaps:** no guest program calls `CreateFile2` (file.rs:155) or `GlobalMemoryStatus` (non-Ex). The console paths are covered only through m9_console's compiled-in probe and nt-layer host tests.
- codegraph shows no users for some consts that are used (`pool.rs reg::MS` at 175, `base.rs` error consts reached as `err::X`), so "unused" in `constants.json` is not evidence of dead code.


## D. Group D: ntdll, vcruntime-eh, vcruntime140

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| ntdll | 138 | 37 | 80 | 25 | 216 | 2 / 16 |
| vcruntime-eh | 2 | 0 | 0 | 15 | 7 | 0 / 0 |
| vcruntime140 | 0 | 2 | 0 | 1 | 0 | 0 / 0 |
| **total** | **140** | **39** | **80** | **41** | **223** | **2 / 16** |

The counts add up. Constants: 140 + 39 + 80 + 41 = 300, the `constants.json` total. Literal sites: 216 + 7 = 223, the `literal_sites.txt` line count. Slice callers: 18, the `slice_callers.tsv` rows. All 18 are `guest_common::ptr` functions: ntdll's `crate::ptr` is `pub use guest_common::ptr::*`, so none was dropped.

How the 223 literal sites split: 109 are struct offsets (rows below), 50 index an array or string element (`p + 2 * i`, which is not a layout; it becomes `GuestSlice`/`BuffPtr::add`), and 14 are false positives. A false positive is a `+ 1` in the value being written, as in `store_u32(p + pl::THREADS, threads + 1)`, at pool.rs 249/308/348/686/1134/1360, critsec.rs 126/188, heap.rs 306, convert.rs 267, env.rs 216 and resource.rs 1267/1268/1274.

Value constants (not listed): NTSTATUS codes (actctx, convert, message, resource, uilang, strings), `RTL_QUERY_ACTIVATION_CONTEXT_FLAG_*`, `FIND_ACTCTX_SECTION_KEY_RETURN_*`, `MUI_*`, `WT_*`, SRW/run-once/critsec bit masks, `SLIST_HEADER` bit masks, `FUNCTION_TABLE_TYPE`, pool kinds and limits, heap cache tuning, `HEAP_INFORMATION_CLASS`, magic tags (`mwCX`, `MWTQ`, `MWTT`, the EH tag), and the APC frame actions (host syscall arguments).

### Layouts
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| ntdll/actctx.rs | `obj` | private | `ActCtxObject { magic, flags, refs, blob, len, owned }` in `Box<_, ProcessHeap>` | 7 | 0 | | The handle is the address; nobody outside ntdll reads it (grep `mwCX`). Keep SIZE 40. |
| ntdll/actctx.rs | `st` | abi | `ACTIVATION_CONTEXT_STACK` (phnt); not in layout | 5 | 0 | | Reached from `TEB.ActivationContextStackPointer` (layout::teb has the slot). |
| ntdll/actctx.rs | `fr` | abi | `RTL_ACTIVATION_CONTEXT_STACK_FRAME` (phnt); not in layout | 4 | 0 | | `COOKIE` is a u64 at 0x10, where Windows has `ULONG Flags`. See Surprises. |
| ntdll/actctx.rs | query buffers (401–534) | abi | `ACTIVATION_CONTEXT_BASIC_INFORMATION`, `_RUN_LEVEL_INFORMATION`, `_COMPATIBILITY_INFORMATION`, `_DETAILED_INFORMATION` (64 B), `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION` (104 B); none in layout | 0 | 24 | | The offsets match the SDK. The 64/104-byte `ptr::fill` sizes are bare literals too. |
| ntdll/actctx.rs | `fill_keyed` and the GUID lookup | abi | `ACTCTX_SECTION_KEYED_DATA` (winbase.h); not in layout | 0 | 12 | | The `cbSize >= 68/72` checks should become `offset_of!`. |
| ntdll/actctx.rs:93 | compiled-context header | shared | `manifest::blob` header (D313), total size at +8 | 0 | 1 | Host `crates/runtime/src/process.rs` writes it into `PEB.ActivationContextData`; ntdll and kernelbase `actctx.rs` read it. | Duplicates `manifest::blob`'s offset; use a `manifest::blob` const. |
| ntdll/strings.rs `Str`/`get`/`set`, actctx.rs:617 | counted string | abi | `UNICODE_STRING` / `ANSI_STRING`: **layout yes** (`unicode_string`), **abi.rs yes** | 0 | 4 | | Duplicates `abi::UnicodeString`/`AnsiString`. |
| ntdll/image.rs, resource.rs, vcruntime-eh/eh.rs:90-91 | PE headers | abi | `IMAGE_DOS_HEADER.e_lfanew`, `IMAGE_FILE_HEADER`, `IMAGE_OPTIONAL_HEADER32/64` (Magic, SizeOfImage, NumberOfRvaAndSizes, DataDirectory), `IMAGE_SECTION_HEADER`, `IMAGE_DATA_DIRECTORY`, `IMAGE_EXPORT_DIRECTORY` and its name/ordinal/function arrays; not in layout | 0 | 24 | | image 11, resource 11, eh 2. The locals `(108,112)`/`(92,96)`, `nt + 24` and `first + 40*i` are missed by the grep. They belong with pe-core rather than nt-types (shared with `crates/pe`). |
| ntdll/resource.rs | resource tree | abi | `IMAGE_RESOURCE_DIRECTORY`, `_DIRECTORY_ENTRY`, `_DATA_ENTRY`, `_DIR_STRING_U`; not in layout | 0 | 4 | | `dir + 16 + 8*i` entry walks are local computations (missed). |
| ntdll/resource.rs | `info + 8*depth`, `info + 8/16` | abi | `LDR_RESOURCE_INFO` (phnt); not in layout | 0 | 4 | | |
| ntdll/resource.rs | `LdrEnumResources` output | abi | `LDR_ENUM_RESOURCE_ENTRY` (phnt, 40 B); not in layout | 0 | 5 | | `out + 40*found` stride is missed. |
| ntdll/resource.rs | `RtlFindMessage` | abi | `MESSAGE_RESOURCE_DATA` / `MESSAGE_RESOURCE_BLOCK` (winnt.h); not in layout | 0 | 2 | | |
| ntdll/process.rs `init` | TLS bitmaps | abi | 2 × `RTL_BITMAP` in one 32-byte block: **layout yes** (`rtl_bitmap`, no user anywhere), abi.rs no | 0 | 4 | | Duplicates `layout::rtl_bitmap`. |
| ntdll/process.rs | `fill_version`/`read_version`, `OSVERSIONINFO*_SIZE` | abi | `RTL_OSVERSIONINFOW` / `RTL_OSVERSIONINFOEXW` (276 / 284 B); not in layout | 2 | 17 | | |
| ntdll/process.rs | `HARD_ERROR_MODE` | abi | `TEB.HardErrorMode` (0x16B0); **missing from layout::teb** | 1 | 0 | | Add it to `layout::teb`. |
| ntdll/delayload.rs | `MBI_PROTECT`, `Counted` | abi | `MEMORY_BASIC_INFORMATION.Protect`: **layout yes** (`memory_basic_information::PROTECT`); `Counted` duplicates `abi::UnicodeString`/`AnsiString` | 1 | 0 | | `mbi: [u64; 6]` with 48 is `memory_basic_information::SIZE`. |
| ntdll/functable.rs | `t` (0x00–0x54) | abi | `DYNAMIC_FUNCTION_TABLE` (phnt ntrtl.h); not in layout | 11 | 0 | | Reached by programs through `RtlGetFunctionTableListHead`. |
| ntdll/functable.rs | `t` tail (`MAXIMUM_ENTRY_COUNT`, `UNWIND_LO/HI`, `SIZE` 0x88) | private | `DynamicTable { head: DYNAMIC_FUNCTION_TABLE, maximum_entry_count, unwind_lo, unwind_hi }` (repr(C), the head first) | 4 | 0 | | The tail starts at 0x70. Check this against phnt's `TreeNodeMin`/`TreeNodeMax` (see Surprises). |
| ntdll/functable.rs | table walks | abi | `RUNTIME_FUNCTION` (12 B); already `rtl::unwind::RuntimeFunction` | 0 | 2 | | |
| ntdll/heap.rs | `CACHE_SIZE`, `cache_list`, `c + 8` | private | `HeapCache { heap: u64, held: u64, classes: [(u64 head, u64 count); 65] }` behind TEB+0x1900 (D393) | 1 | 6 | | Allocated from the process heap with `HEAP_ZERO_MEMORY`. Its size (1056) must not change. |
| ntdll/heap.rs:258,299 | heap block header | private (rtl::heap) | `rtl::heap` header: tag word at +8, link in the first user word at +16 | 0 | 2 | | Duplicates `rtl::heap::HEADER`. Expose accessors on `rtl::heap::Heap`. |
| ntdll/pool.rs | `pl` | private | `Pool` | 15 | 0 | | codegraph shows no users for `LOCK`, `CV`, `HEAD` and `SIZE`. The same holds for `obj::POOL`, `CANCEL_CALLBACK`, `WIN32_CALLBACK` and `SIZE`. |
| ntdll/pool.rs | `node` | private | `Node` (kept on the pool's free list, D324) | 6 | 0 | | |
| ntdll/pool.rs | `obj` | shared | `TpObject`, repr(C) | 25 | 0 | kernelbase `pool.rs:76,92` reads and writes `WIN32_CALLBACK` (168) through `guest_common::pool::TP_IO_WIN32_CALLBACK` (D268). | The only reader outside ntdll is that one field. Keep 168 and SIZE 184 asserted. |
| ntdll/pool.rs | `group` | private | `CleanupGroup` | 3 | 0 | | |
| ntdll/pool.rs | `inst` | private | `CallbackInstance` (on the worker's stack; the program gets it only as an opaque `PTP_CALLBACK_INSTANCE`) | 9 | 0 | | |
| ntdll/pool.rs `env`, tqueue.rs `ENV_SIZE`, tqueue.rs:202 | callback environment | abi | `TP_CALLBACK_ENVIRON_V3` (winnt.h, 72 B); not in layout | 5 | 1 | | tqueue duplicates `env::POOL` as `+ 8`. |
| ntdll/pool.rs | `waiter` | private | `Waiter { lock, wake, next, slots: [u64; 63] }` | 6 | 6 | | The `SLOTS + 8*i` sites become array indexing. |
| ntdll/pool.rs:705,716 | stack info | abi | `TP_POOL_STACK_INFORMATION`; not in layout | 0 | 2 | | |
| ntdll/tqueue.rs | `q` | private | `TimerQueue` | 8 | 0 | | The handle is the address. Windows dereferences it, and minwine faults the same way (run r3). |
| ntdll/tqueue.rs | `t` | private | `QueueTimer` | 13 | 0 | | |
| ntdll/sync.rs | `N_*` | private | `WaitNode { address, tid, next, prev, woken }` (on the waiter's stack) | 5 | 0 | | |
| ntdll/sync.rs:286–320 | recursive lock | private | `RecursiveLock { owner: AtomicU64, count: AtomicU64 }` | 0 | 5 | | Also embedded in the `rtl::heap` header (`lock_word`) and in statics (fls, resource). |
| ntdll/sync.rs | `B_*`, `b + 16/24` | private | `Barrier`, a repr(C) overlay on the caller's 32-byte `RTL_BARRIER`/`SYNCHRONIZATION_BARRIER` | 3 | 2 | | This is not heap-owned. It needs a size assert of ≤ 32 B. |
| ntdll/fls.rs | `d + 8*i` | private | `FlsArray([u64; FLS_SLOTS])`, a HeapBlock behind `TEB.FlsData` | 0 | 6 | | kernelbase `tls.rs:207` only passes the pointer back. |
| ntdll/thread.rs | `ATTRIBUTE_LIST_SIZE` | abi | `PS_ATTRIBUTE_LIST` with one `PS_ATTRIBUTE` (phnt); not in layout | 1 | 0 | | Built as `[u64; 5]` with `list[1]` (missed by grep). Host nt-layer reads it (NtCreateThreadEx). |
| ntdll/uilang.rs | `THREAD/USER/MERGED_BLOCK`, `p + 2 + 2*i` | abi | TEB `PreferredLanguages`/`UserPrefLanguages`/`MergedPrefLanguages` list block: undocumented (`u16 count` + LANGIDs; sizes 94/16/214 from r1) | 3 | 2 | | Reached from the TEB, and the block sizes are observable. Not in phnt. |
| ntdll/uilang.rs:186,208-209 | registry answers | abi | `KEY_VALUE_PARTIAL_INFORMATION`, `KEY_BASIC_INFORMATION`; not in layout | 0 | 3 | | Read as `[u32;64]`/`[u64;40]` with `info[1]`, `info[2]` (missed). |
| ntdll/xstate.rs | `ex`, `CONTEXT_EX_SIZE` | abi | `CONTEXT_EX` / `CONTEXT_CHUNK`; not in layout | 4 | 3 | | The size is 0x20, which counts `KernelCet`. |
| ntdll/slist.rs | header words | abi | `SLIST_HEADER` (x64 `HeaderX64`); not in layout | 0 | 3 | | The 3 masks are counted as values. |
| ntdll/time.rs | `p + 2*i` | abi | `TIME_FIELDS`; not in layout | 0 | 2 | | |
| ntdll/except.rs:489,503 | `frame + 0x30` | private | `HandlerFrame`, the frame of `minwine_execute_handler_for_*` (global_asm) | 0 | 2 | | The offset lives in the assembly too. Use one const in `global_asm!` as `const`. |
| ntdll/except.rs:691 | XMM halves | abi | `_JUMP_BUFFER`: **layout yes** (`jump_buffer`) | 0 | 1 | | |
| ntdll/except.rs:859,862 | pointers | abi | `KNONVOLATILE_CONTEXT_POINTERS`; not in layout | 0 | 2 | | |
| ntdll/except.rs:1066 | vectored entry | private | `VectoredEntry { encoded_handler, list }` (16 B; the handle `AddVectoredExceptionHandler` returns) | 0 | 1 | | `HeapBlock::new(16)` |
| ntdll/except.rs:1375,1382 | push/pop frame | abi | `TEB_ACTIVE_FRAME` (`Previous` at 8); layout has only `teb::ACTIVE_FRAME` | 0 | 2 | | Not covered by any case. |
| vcruntime-eh/eh.rs | `param` | shared | `ConsolidationParams`, the `ExceptionInformation[0..14]` indices of minwine's `STATUS_UNWIND_CONSOLIDATE` record | 15 | 0 | ntdll `RtlUnwindEx` calls slot 0 (Windows' rule); vcruntime140 and vcruntime140_1 read the rest (D168) | The record passes through program handlers during the unwind. |
| vcruntime-eh/eh.rs:52 | `record + INFORMATION + 8*i` | abi | `EXCEPTION_RECORD`: **layout yes** (`exception_record`) | 0 | 1 | | `(context, 0x4D0)` at eh.rs:100 duplicates `context::SIZE` (missed). |
| vcruntime-eh/eh.rs:370-414, vcruntime140/state.rs | `BLOCK`, `b + 8`, `b + 16` | shared | `ThreadExceptionBlock { current: u64, context: u64, chain: u64 }`, repr(C) | 1 | 4 | vcruntime140_1 reads it through `__current_exception()` (+16 chain head); programs read it through `__current_exception()` / `__current_exception_context()` (D168) | `b + 16` is missed (it is passed to `chain::push`). The catch slot `frame + 0x20` uses `crt::cxxeh::chain::field`. |
| vcruntime140/std.rs | `WHAT`, `DO_FREE` | abi | `__std_exception_data` (vcruntime_exception.h); not in layout | 2 | 0 | | |
| several | element indexing | — (not a layout) | `GuestSlice<u16/u32/u64>` / `BuffPtr::add` | 0 | 50 | | actctx 3, resource 11, heap 1, except 2, convert 9, uilang 4, strings 4, path 6, env 4, message 4, misc 2. |
| several | false positives | — | — | 0 | 14 | | Listed in the Summary. |
| (column sums) | | | | 160 | 223 | | 160 + the 140 value constants = 300. |

### Layouts: nt_types::layout
Ordered by guest sites, which are uses in `guest-dlls/*`. The import edges come from codegraph's `imports` refs (`nt_types::layout::<module>`). The counts are `alias::item` uses in the importing files, plus inline `nt_types::layout::m::` paths, which codegraph does not index (comctl32, bcrypt, vcruntime140_1, gateway). `rtl` is listed apart: it is compiled into ntdll and also into host nt-layer and loader. The counts are token counts, so they are approximate.

| module | Windows/phnt type, or minwine private | guest sites (crates) | host sites (crates) | abi.rs struct? | notes |
|---|---|---|---|---|---|
| `context` | `CONTEXT` (x64, winnt.h) + `ContextFlags`/EFLAGS values | 96 (ntdll 84, kernelbase 12) | rtl 24; sys 31 | no | `rtl::unwind::Context` is `[u8; 0x4D0]` with `set_u32_at(cx::X)`, so most of ntdll's 84 are offsets into a Rust byte array, not guest memory. First candidate. |
| `exception_record` | `EXCEPTION_RECORD` (x64) + `ExceptionFlags` | 72 (ntdll 34, vcruntime-eh 20, kernelbase 6, user32 5, vcruntime140 4, combase 3) | rtl 18; sys 7 | no | Widest guest spread. |
| `teb` | `TEB` (phnt ntpebteb.h), partial; `HEAP_CACHE` 0x1900 is minwine's own, past the end | 55 (ntdll 32, kernelbase 16, guest-common 4, vcruntime-eh 2, comctl32 1) | runtime 12, loader 10 | no | `HardErrorMode` 0x16B0 is missing. Needs a partial struct with padding, or `GuestPtr` field projections. |
| `critical_section` | `RTL_CRITICAL_SECTION` | 41 (ntdll 41) | 0 | no | Only critsec.rs and process.rs use it. A self-contained unit. |
| `create_process` | minwine private: the `MinwineCreateProcess` request block (D278, docs/abi.md); shared, its reader is the host | 36 (kernelbase 36) | nt-abi 88, runtime 74 | no | Most used overall (198). Make it a repr(C) struct in nt-types, used by both sides. |
| `kuser_shared_data` | `KUSER_SHARED_DATA` (phnt) + minwine QPC block at 0xF00 (private, shared with the host, D109) | 31 (ntdll 15, kernelbase 12, guest-common 3, bcrypt 1) | runtime 59, loader 23 | no | Read-only page; the host writes it. |
| `peb` | `PEB` (phnt) | 30 (ntdll 20, kernelbase 7, guest-common 2, comctl32 1) | loader 11, runtime 9 | no | `ActivationContextData` holds minwine's `mwAC` blob, not Windows' format (D313). |
| `disposition` | `EXCEPTION_DISPOSITION` + `__except` filter values | 28 (ntdll 13, vcruntime-eh 7, user32 4, kernelbase 2, combase 2) | rtl 9 | n/a | Values, not a layout. No struct needed. |
| `process_parameters` | `RTL_USER_PROCESS_PARAMETERS` (phnt) | 27 (kernelbase 19, ntdll 8) | loader 21, runtime 12 | no | Holds `UNICODE_STRING`s, so it can embed `abi::UnicodeString`. |
| `dispatcher_context` | `DISPATCHER_CONTEXT` (x64) | 20 (vcruntime-eh 8, ntdll 7, vcruntime140_1 3, vcruntime140 2) | rtl 9 | no; repr(C) `rtl::except::DispatcherContext` exists (size assert only) | Move it to abi.rs with offset asserts. |
| `system_basic_information` | `SYSTEM_BASIC_INFORMATION` (phnt) | 14 (kernelbase 14) | nt-layer 12 | no | |
| `jump_buffer` | `_JUMP_BUFFER` (x64, setjmp.h) | 12 (ntdll 12) | 0 | no | |
| `ldr_data_table_entry` | `LDR_DATA_TABLE_ENTRY` (phnt, 19045) + Flags/LoadReason values | 10 (ntdll 8, kernelbase 2) | loader 39, runtime 24 | no | The host writes it. |
| `file_directory_information` | `FILE_DIRECTORY_INFORMATION` family (ntifs.h; name offset per class) | 9 (kernelbase 9) | nt-layer 34 | no | Variable tail: one struct per class. |
| `file_stream_information` | `FILE_STREAM_INFORMATION` | 4 (kernelbase 4) | nt-layer 12 | no | |
| `inverted_function_table` (+`entry`) | `INVERTED_FUNCTION_TABLE` / `_ENTRY` (undocumented Windows 10 `KiUserInvertedFunctionTable`, D77) | 2 (ntdll 2) | rtl 10; runtime 21 | no | The host writes it under an epoch and ntdll/rtl read it, so it is shared across the guest/host boundary. |
| `peb_ldr_data` | `PEB_LDR_DATA` | 2 (ntdll 2) | loader 12, runtime 11 | no | |
| `xmm_save_area` | `XMM_SAVE_AREA32` | 2 (ntdll 2) | sys 12 | no | |
| `object_attributes` | `OBJECT_ATTRIBUTES` | 0 | runtime 22, nt-layer 20, nt-abi 15, gateway 4 | **yes** (`ObjectAttributes`) | The guests use the abi struct. |
| `process_basic_information` | `PROCESS_BASIC_INFORMATION` | 0 | nt-layer 22 | no | |
| `file_standard_information` | `FILE_STANDARD_INFORMATION` | 0 | nt-layer 17, runtime 2 | no | |
| `file_basic_information` | `FILE_BASIC_INFORMATION` | 0 | nt-layer 13 | no | |
| `object_basic_information` | `OBJECT_BASIC_INFORMATION` (phnt) | 0 | nt-layer 13 | no | |
| `io_status_block` | `IO_STATUS_BLOCK` | 0 | nt-layer 6, nt-abi 5 | **yes** (`IoStatusBlock`) | |
| `unicode_string` | `UNICODE_STRING` | 0 | nt-abi 7, loader 3 | **yes** (`UnicodeString`) | ntdll still has its own copies (`strings::Str`, `delayload::Counted`). |
| `file_all_information` | `FILE_ALL_INFORMATION` | 0 | nt-layer 10 | no | |
| `memory_basic_information` | `MEMORY_BASIC_INFORMATION` (x64) | 0 | runtime 10 | no | ntdll delayload duplicates it (`MBI_PROTECT` 36, `[u64;6]`). |
| `exception_frame` | minwine private (D76): the frame the runtime writes for `KiUserExceptionDispatcher`; its reader is ntdll's dispatcher assembly | 0 (ntdll reads 0x4F0/0x590 as literals in `global_asm!`) | sys 10 | no | Shared. Pass it to the assembly as `const` operands. |
| `kernel_user_times` | `KERNEL_USER_TIMES` | 0 | nt-layer 8 | no | |
| `file_fs_full_size_information` | `FILE_FS_FULL_SIZE_INFORMATION` | 0 | nt-layer 7 | no | |
| `file_rename_information` | `FILE_RENAME_INFORMATION` (x64) | 0 | nt-layer 6 | no | |
| `file_fs_size_information` | `FILE_FS_SIZE_INFORMATION` | 0 | nt-layer 6 | no | |
| `file_fs_attribute_information` | `FILE_FS_ATTRIBUTE_INFORMATION` | 0 | nt-layer 6 | no | |
| `machine_frame` | `MACHINE_FRAME` (unwind `UWOP_PUSH_MACHFRAME`) | 0 | sys 6 | no | |
| `file_network_open_information` | `FILE_NETWORK_OPEN_INFORMATION` | 0 | nt-layer 5 | no | |
| `object_handle_flag_information` | `OBJECT_HANDLE_FLAG_INFORMATION` | 0 | nt-layer 5 | no | |
| `system_processor_information` | `SYSTEM_PROCESSOR_INFORMATION` | 0 | nt-layer 5 | no | |
| `file_fs_device_information` | `FILE_FS_DEVICE_INFORMATION` | 0 | nt-layer 4 | no | |
| `file_fs_volume_information` | `FILE_FS_VOLUME_INFORMATION` | 0 | nt-layer 3 | no | |
| `rtl_bitmap` | `RTL_BITMAP` | 0 | 0 | no | **No user anywhere.** ntdll `process.rs` writes the PEB TLS bitmaps with literals instead (+8, +16, +24). |
| `ansi_string` | `ANSI_STRING` (re-export of `unicode_string`) | 0 | 0 | **yes** (`AnsiString`) | Only abi.rs's asserts use it. |
| `file_position_information` | `FILE_POSITION_INFORMATION` | 0 | 0 | no | Unused. |
| top-level consts | `GUEST_START/END`, `KUSER_SHARED_DATA`, `GATE_PAGE`, `PAGE_SIZE`, `ALLOCATION_GRANULARITY`, `OS_*` | — | — | n/a | Values, not layouts. |

Suggested order for the first abi.rs structs, by guest sites and by how many DLLs each unblocks:
1. `Context` (replaces `rtl::unwind::Context`'s byte array).
2. `ExceptionRecord`.
3. `DispatcherContext` (move rtl's).
4. A partial `Teb`/`Peb` (with `HardErrorMode`).
5. `RtlCriticalSection`.
6. The `CreateProcessRequest` block. It has the most sites overall; it is shared with the host, so it needs a D entry.
7. `KuserSharedData`, `RtlUserProcessParameters`.

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| ntdll/actctx.rs:94 | `blob_at` | `ptr::bytes` | `GuestSlice::to_vec_in` for `RtlCreateActivationContext`; unsafe view for the PEB blobs | Today it checks the program's data and then copies it, a TOCTOU window. Copying first and checking the copy closes it. The PEB default blobs are never freed, so a view is fine (documented). |
| ntdll/actctx.rs:133 | `blob_of` | `ptr::bytes` → `Blob<'static>` | unsafe view (hot: every section lookup and query) | `'static` is false for `RtlCreateActivationContext` objects: a `release` on another thread frees the blob. Hold a reference (`add_ref`) for the view's life, and document it. |
| ntdll/convert.rs:27 | `RtlMultiByteToUnicodeN` | `ptr::bytes` | copy-in (`read_bytes_into`, chunked through a stack buffer) | `src` and `dst` are both program buffers and may overlap. A live `&[u8]` while `write_u16` writes `dst` is UB. |
| ntdll/convert.rs:73 | `RtlConsoleMultiByteToUnicodeN` | `ptr::bytes` | copy-in (chunked) | Same overlap. |
| ntdll/convert.rs:107 | `utf8_units` | `ptr::bytes` | keep: read-only `bytes`, short-lived | Only counts; nothing is written. |
| ntdll/convert.rs:281 | `RtlUTF8ToUnicodeN` | `ptr::bytes` | copy-in (chunked) | Overlap with `dst`. |
| ntdll/convert.rs:316 | `RtlUTF8StringToUnicodeString` | `ptr::bytes` | copy-in (chunked) | It writes `d.buf` (the caller's buffer when `alloc == 0`) while `input` is alive. |
| ntdll/delayload.rs:181 | `LdrResolveDelayLoadsFromDll` | `ptr::bytes` | copy-in into `[u8; MAX_NAME + 1]` | Held across `LdrLoadDll`, which runs `DllMain` (program code). |
| ntdll/env.rs:32 | `block` | `ptr::bytes` | keep: read-only `bytes`, short-lived | The environment block can be up to 2 MiB, so copying is costly. It is used under the PEB lock (the process block) and never written while held. Bound `'a` to the call. |
| ntdll/env.rs:41 | `name_units` | `ptr::bytes` | copy-in (`read_bytes_into` straight into the `Scratch`/Vec) | `to_units` copies it right away anyway. The `lookup` use at env.rs:70 is read-only. |
| ntdll/env.rs:114 | `RtlQueryEnvironmentVariable` | `ptr::bytes` | keep: read-only `bytes`, short-lived | Dead before the value is written. If `name` and `value` overlap, copy-in is safer. |
| ntdll/env.rs:173 | `RtlSetEnvironmentVariable` | `ptr::bytes_mut` | owner view: `VirtualRegion::as_mut_bytes(&mut self)`; failing that, an unsafe view | The region was just allocated and is held only by `new`. Copy-out would double a block of up to 2 MiB. |
| ntdll/image.rs:216 | `RtlFindExportedRoutineByName` | `ptr::bytes` | keep: read-only `bytes`, short-lived | The program's name, compared only. |
| ntdll/image.rs:221 | `RtlFindExportedRoutineByName` | `ptr::bytes` | keep: read-only `bytes`, short-lived | Image export names, read-only. |
| ntdll/misc.rs:62 | `RtlCharToInteger` | `ptr::bytes` | keep: read-only `bytes`, short-lived | Parsed and then dropped before `value` is written. |
| ntdll/path.rs:36 | `Scratch::slice` | `ptr::u16_slice_mut` | replace `Scratch` with `Vec<u16, ProcessHeap>` (the `to_vec_in` owner) | minwine's own scratch, not guest data. The view disappears; it is used by path.rs and env.rs (to_units, expand). |
| ntdll/resource.rs:275 | `Tree::config` | `crate::ptr::bytes` → `Config<'static>` | keep: read-only `bytes`, short-lived, but tie the lifetime to the `Tree` | `'static` is false for a satellite view that `forget` unmaps. |
| ntdll/strings.rs:163 | `ansi_bytes` | `ptr::bytes` | keep: read-only `bytes`, short-lived | Its callers (167, 219) only compare. |

### Migration units
Each unit is one commit. The site counts include the layout-module uses that become field projections.

1. **ntdll strings and conversions.**
   - Files: strings.rs, convert.rs, env.rs, path.rs, misc.rs, message.rs, time.rs.
   - Sites: about 36 literal sites plus 6 `pp::` uses; slice callers convert ×5, env ×4, path ×1, misc, strings.
   - Needs first: `abi::UnicodeString`/`AnsiString` (exist), a new `TimeFields`, and `GuestSlice`.
   - Cases: `ntdll_rtl`, `ntdll_selfcheck`, `ntdll_m4`, `m9_rtlconsole`, `k32_more`, `m9_actctx` (code-page conversions), `ntdll_message_subset`, `ntdll_rtlmessage21`.
2. **PE headers.**
   - Files: ntdll image.rs (the headers part of resource.rs too), vcruntime-eh eh.rs `image_of`.
   - Sites: about 24 literal sites plus the missed `nt + 24`/`(108,112)` locals.
   - Needs first: `ImageDosHeader`, `ImageFileHeader`, `ImageOptionalHeader64/32`, `ImageSectionHeader`, `ImageDataDirectory`, `ImageExportDirectory` (in pe-core, shared with `crates/pe`).
   - Cases: `ntdll_m4`, `image_sections`, `k32_resources`, `cxxeh`, `vcrt_search`.
3. **Resource tree.**
   - Files: ntdll resource.rs.
   - Sites: 15 struct sites plus 11 strides; slice caller 275.
   - Needs first: `ImageResourceDirectory`/`Entry`/`DataEntry`/`DirStringU`, `LdrResourceInfo`, `LdrEnumResourceEntry`, `MessageResourceData`/`Block`.
   - Cases: `k32_resources`, `k32_resources_subset`, `ntdll_resources_subset`, `ntdll_message_subset`, `ntdll_rtlmessage21`, `m9_mui`, `m9_rtlmuipath`, `m9_resupdate`.
4. **Activation contexts.**
   - Files: ntdll actctx.rs.
   - Sites: 16 constants and 41 literal sites; slice callers 94 and 133.
   - Needs first: `ActivationContextStack`, `RtlActivationContextStackFrame`, the five `ACTIVATION_CONTEXT_*_INFORMATION` structs and `ActCtxSectionKeyedData`. `obj` becomes `Box<ActCtxObject, ProcessHeap>`, and the blob size comes from a `manifest::blob` const.
   - Cases: `m9_actctx`, `m9_com`, `k32_pool` (`TrySubmitThreadpoolCallback` with an activation context).
   - Planned in detail, with the thread-start code around it: `docs/plans/guest-rust-idioms-step7-actctx.md` (2026-12-03, after D683 to D687).
5. **Small ntdll ABI.**
   - Files: process.rs, xstate.rs, slist.rs, thread.rs, uilang.rs, delayload.rs (MBI and `Counted`).
   - Sites: about 40 literal sites and 12 constants; delayload slice caller.
   - Needs first: `RtlBitmap` (layout exists), `RtlOsVersionInfoExW`, `teb::HARD_ERROR_MODE` added to layout, `ContextEx`/`ContextChunk`, `SlistHeader`, `PsAttributeList`, `KeyValuePartialInformation`, `KeyBasicInformation`, `MemoryBasicInformation`, the uilang list block.
   - Cases: `teb_peb`, `ntdll_m4`, `k32_basics`, `k32_more`, `k32_context`, `k32_locks`, `m6_selfcheck`, `ntdll_sync`, `m9_uilang`, `m9_delayload`, `k32_delay`.
6. **Critical sections.**
   - Files: ntdll critsec.rs, process.rs:26.
   - Sites: 41 `cs::` uses.
   - Needs first: `RtlCriticalSection`.
   - Cases: `k32_locks`, `m9_locks`, `ntdll_sync`, `m9_fastsync_races`, `bench_cs` (guest-prog).
7. **Exceptions.**
   - Files: ntdll except.rs, xstate.rs (`cx::`), stubs.rs; rtl's `Context`/`DispatcherContext`.
   - Sites: 143 layout-module uses in except.rs plus 16 in xstate.rs, and 8 struct literal sites.
   - Needs first: `Context` (replacing the byte array), `ExceptionRecord`, `DispatcherContext`, `JumpBuffer`, `KnonvolatileContextPointers`, `TebActiveFrame`, `HandlerFrame` (shared with global_asm), `VectoredEntry`.
   - Cases: `k32_seh`, `k32_veh`, `k32_context`, `k32_jmp`, `m7_selfcheck`, `k32_failfast_raise`, `k32_failfast_record`, `m9_apc`, `m9_apc_ex`, `k32_cxx`. Nothing covers `RtlPushFrame`/`RtlPopFrame`.
8. **Dynamic function tables.**
   - Files: ntdll functable.rs.
   - Sites: 19 constants and 2 literal sites.
   - Needs first: `DynamicFunctionTable` (the abi head) plus the private repr(C) tail; `RuntimeFunction` (rtl, exists).
   - Cases: `k32_dyntable`.
9. **C++ EH.**
   - Files: vcruntime-eh eh.rs, vcruntime140 state.rs, std.rs and throw.rs, vcruntime140_1 lib.rs.
   - Sites: 37 layout uses, 7 literal sites and 18 constants.
   - Needs first: unit 7's `ExceptionRecord`/`DispatcherContext`; shared `ThreadExceptionBlock` and `ConsolidationParams` (with a D entry naming vcruntime140_1, the programs and ntdll `RtlUnwindEx`; D168 describes them); abi `StdExceptionData`.
   - Cases: `cxxeh`, `cxxeh_xdll`, `cxxeh_term_copy`, `cxxeh_term_dtor`, `cxxeh_term_noexcept`, `cxxeh_term_rethrow`, `cxxeh_term_unhandled`, `vcrt_search`, `vcruntime140_image`, `vcruntime140_mem`, `crt_seh_filter_dll`.
10. **Thread pool and timer queues.**
    - Files: ntdll pool.rs, tqueue.rs; kernelbase pool.rs; guest-common pool.rs.
    - Sites: 106 constants and 15 literal sites.
    - Needs first: `TpCallbackEnvironV3`, `TpPoolStackInformation`; shared `TpObject` repr(C) (D268, with `WIN32_CALLBACK` in guest-common); private `Pool`, `Node`, `CleanupGroup`, `CallbackInstance`, `Waiter`, `TimerQueue` and `QueueTimer` in `Box<_, ProcessHeap>`, with sizes kept.
    - Cases: `k32_pool`, `m9_pool_races`, `m9_tpio`, `m9_tpio_callbacks`, `m9_tpio_teardown`, `m9_timer`, `m9_timerqueue`, `m9_wait_races`, `m9_actctx`.
11. **Private synchronization and heap internals.**
    - Files: ntdll sync.rs, heap.rs, fls.rs.
    - Sites: 9 constants and 19 literal sites.
    - Needs first: `WaitNode`, `RecursiveLock` (also used by `rtl::heap`), the `Barrier` overlay, `HeapCache`, `FlsArray`, and `rtl::heap` accessors for the block tag and link.
    - Cases: `ntdll_sync`, `k32_locks`, `m9_locks`, `m9_fastsync_races`, `k32_tlsthreads`, `k32_selfcheck`, `k32_more` (`GetProcessHeaps`), `bench_heap`, `bench_heap_contention`.
12. **Last: remove `bytes_mut` and `u16_slice_mut`.**
    - Files: path.rs (`Scratch` becomes `Vec<u16, ProcessHeap>`), env.rs:173 (the `VirtualRegion` view).
    - Cases: `ntdll_rtl`, `k32_more`, `crt_closure_putenv_os`, `m9_createprocess`.

### Surprises and questions
- **`DYNAMIC_FUNCTION_TABLE` tail.** functable.rs puts minwine's `MAXIMUM_ENTRY_COUNT` at 0x70, "after TreeNode (0x58, 24 bytes)". As I recall, phnt's Windows 10+ struct has both `TreeNodeMin` and `TreeNodeMax` (24 B each, so 0x58 + 48 = 0x88). In that case minwine's tail overlaps `TreeNodeMax`, which a program walking `RtlGetFunctionTableListHead` could read. Check this against phnt before writing the abi struct.
- **Activation context frame.** `fr::COOKIE` stores a u64 cookie at 0x10, where `RTL_ACTIVATION_CONTEXT_STACK_FRAME` has `ULONG Flags`. A program walking the TEB activation stack sees the cookie as its flags. Also, `PEB.ActivationContextData` holds minwine's `mwAC` blob, not Windows' `ACTIVATION_CONTEXT_DATA` (D313, by design). It cannot become a Windows struct.
- **`CONTEXT_EX` size.** `xstate.rs` `CONTEXT_EX_SIZE` is 0x20 (with `KernelCet`), while older SDKs' `sizeof(CONTEXT_EX)` is 0x18. Keep the value; assert the struct against 0x20.
- **`RtlInitBarrier` overlay.** minwine's own fields (total, left, a u64 generation at 8) sit over phnt's `RTL_BARRIER` (`Barrier`, `LeftBarrier`, `WaitEvent[2]`, `TotalProcessors`, `Spins`), and it zeroes 16 and 24. This is harmless (the structure is opaque to programs), but it is not `RTL_BARRIER`.
- **Duplicates of `nt_types::layout`:**
  - `delayload::MBI_PROTECT` and `[u64;6]`/48 (`memory_basic_information`).
  - `strings::Str` and `delayload::Counted` (`unicode_string` / `abi::UnicodeString`).
  - `actctx.rs:617` `+8` (`unicode_string::BUFFER`).
  - process.rs TLS bitmaps (`rtl_bitmap`, which is otherwise unused).
  - eh.rs `0x4D0` (`context::SIZE`).
  - ntdll's `global_asm!` `0x4F0`/`0x590` (`exception_frame::RECORD`/`MACHINE_FRAME`).
- **Duplicates elsewhere:** tqueue's `ENV_SIZE`/`+8` (pool's `env`); heap.rs `block + 8` / `head + 16` (`rtl::heap`'s header); actctx `addr + 8` (`manifest::blob`); functable's 12-byte stride (`rtl::unwind::RuntimeFunction`).
- **Missing from layout:** `TEB.HardErrorMode` (0x16B0, hard-coded in process.rs) and `TEB_ACTIVE_FRAME`.
- **Forms the grep misses:**
  - Multi-line calls.
  - Offsets put into locals: `opt = nt + 24`, `(count_at, dirs_at)`, `first + 40*i`, `dir + 16 + 8*i`, `out + 40*found`, `cache_list`, `slot = frame + 0x20`, `b + 16` passed to `chain::push`, `addr_of(&mut mbi) + MBI_PROTECT`.
  - Stack arrays sent to the host or read back by index: `thread.rs` `list[1..3]` (`PS_ATTRIBUTE_LIST`); `uilang.rs` `info[1]`/`info[2]` (`KEY_VALUE_PARTIAL_INFORMATION`); `stubs.rs` `apc = [0u64; 4]` for `MinwineNextUserApc`, written by host `crates/runtime/src/apc.rs:145`. That last one is a shared layout with no constant at all.
  - `ptr::fill(buf, 64|104, 0)`, `ptr::copy(dc, original, dcx::TARGET_IP)`.
  - `rtl::unwind::Context::set_u32_at(cx::…)`: layout offsets on a Rust byte array.
- **Lifetimes that are not `'static`.** `Blob<'static>` (actctx `blob_of`) and `Config<'static>` (resource) claim `'static` over memory that `RtlReleaseActivationContext` or a satellite `forget` can free. The slice audit must fix these, not only remove `bytes_mut`.
- **Overlapping buffers in the Rtl conversions.** convert.rs holds `&[u8]` over the source while it writes the destination; a program may pass overlapping buffers. Copy-in fixes the UB. What Windows writes for overlapping in-place conversions is not observed; a case should pin it before the change.
- **Sizes a program can observe.** Moving private byte layouts to Rust structs must keep each heap block's size:
  - actctx `obj` 40, `st` 40, `fr` 24
  - pool `obj` 184, `pl` 88, `node` 40, `waiter` 528
  - tqueue 56 / 96
  - `HeapCache` 1056
  - vectored entry 16
  - vcruntime block 24

  Default `repr(Rust)` may reorder fields and change padding. Add a size assert per struct; §4 of the plan requires unchanged allocation sizes.
- **Shared layouts must have one definition in a shared crate.** These are pool `obj` (kernelbase), vcruntime's thread block and consolidation params (vcruntime140_1, programs, ntdll `RtlUnwindEx`), `create_process` (host) and `exception_frame` (host to ntdll assembly). None of them can become a DLL-private struct.


## E. Group E: ucrtbase, msvcrt, msvcp140

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| ucrtbase | 89 | 19 | 25 | 0 | 103 (26 abi, 0 private, 75 element stride, 2 false positive) | 11 (4 / 7) |
| msvcrt | 64 | 21 | 15 | 0 | 36 (3 abi, 10 private, 22 element stride, 1 false positive) | 9 (2 / 7) |
| msvcp140 | 12 | 92 | 0 | 0 | 13 (9 abi, 4 false positive) | 0 |
| **total** | **165** | **132** | **40** | **0** | **152** (38 abi, 10 private, 97 stride, 7 false positive) | **20 (6 / 14)** |

The constants add up to the 337 in `constants.json`: 165 + 132 + 40 + 0 = 337, and per crate 133 + 100 + 104 = 337. The literal sites add up to the 152 lines of `literal_sites.txt`: 103 + 36 + 13 = 152. The slice callers add up to the 20 rows of `slice_callers.tsv`. Every `bytes` row is `guest_common::ptr::bytes`, so none was dropped.

Value constants by kind: CreateFile, attribute and DUPLICATE_* numbers; the `_osfile` bits (FOPEN…FTEXT); the `_flag` and stream-flag bits; ctype bits; errno, signal and fast-fail codes; `MAX_*` limits; buffer sizes; msvcp140 enum values (`_Addr` 3/5, `_X_CTYPE`, `_M_ALL`, ios events, `_Mtx_recursive`).

Three groups need care:
- **Element stride (97 sites).** `s + 2 * i`, `table + 8 * k` and `src + 4 * i` index an array of `u16`, `u64` or `i32`. They are not struct layouts. They become `GuestPtr<T>::add(i)`.
- **False positives (7 sites).** The `+ 1` or `+ 8` is in the value being written, not in the address: `streambuf.rs:66, 79, 494`, msvcp140 `locale.rs:73`, ucrtbase `locale.rs:412, 478`, msvcrt `exit.rs:86` (`end + 8` is a pointer value).
- **Shared: none.** No minwine-private CRT layout is read by another DLL or by the host. The `lpReserved2` table travels through the host as opaque bytes (`runtime::children::Bootstrap::runtime_data`, D674 item 7) and only `crt::fdinherit` parses it.

### Layouts
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| msvcp140/src/layout.rs | `ios_base` | abi | `std::ios_base` (xiosbase) | 9 | 0 | | Not in nt_types (STL). Size 0x48 is implied, not stated. |
| msvcp140/src/layout.rs | `basic_ios` | abi | `std::basic_ios<char>` | 4 | 0 | | |
| msvcp140/src/layout.rs | `iosarray` | abi | `ios_base::_Iosarray` / `_Fnarray` | 3 | 0 | | |
| msvcp140/src/layout.rs | `streambuf` (fields) | abi | `std::basic_streambuf<char>` | 14 | 0 | | |
| msvcp140/src/layout.rs | `streambuf` (vtable slots `LOCK`…`IMBUE`) | abi | `basic_streambuf<char>` vftable | 13 | 1 (`layout.rs:154` `vfn`) | | Becomes a `#[repr(C)]` vtable struct, or a slot enum used with `GuestFn`. |
| msvcp140/src/layout.rs | `filebuf` | abi | `std::basic_filebuf<char>` | 7 | 0 | | `_Wrotesome` (0x71) and `_Closef` (0x7C) are not named. The struct must spell them as padding. |
| msvcp140/src/layout.rs | `stream` | abi | `basic_istream` / `basic_ostream` / `basic_iostream<char>` (vbptr, vtordisp, virtual base) | 7 | 1 (`layout.rs:159` vbtable entry 1) | | Rust has no virtual bases. Needs explicit structs: vbptr, then fields, then the vtordisp at `VBASE-4`, then `BasicIos`. |
| msvcp140/src/layout.rs | `fpos` | abi | `std::fpos<_Mbstatet>` | 4 | 0 | | `_Mbstatet` is the same as UCRT `mbstate_t` (below). |
| msvcp140/src/layout.rs | `locale` | abi | `std::locale` | 2 | 0 | | |
| msvcp140/src/layout.rs | `facet` | abi | `locale::facet`, `locale::_Locimp` | 9 | 1 (`locale.rs:231` `_Facetvec[id]`) | | Two structs share one module. `SIZE` is the facet's and `LOCIMP_SIZE` is `_Locimp`'s. |
| msvcp140/src/layout.rs | `exception` | abi | `std::exception` + `__std_exception_data`, `std::system_error` (`error_code`), `std::error_category` | 7 | 1 (`except.rs:208` `_DoFree`) | | `DATA` and `WHAT` are both 8. The layout is shared with vcruntime140's `__std_exception_copy` (abi either way). |
| msvcp140/src/except.rs, ios.rs | (literals) | abi | `std::error_code` / `std::error_condition` (`_Mycat` at 8); `_Smanip<streamsize>` | 0 | 4 (`except.rs:311, 321, 329`; `ios.rs:198`) | | |
| msvcp140/src/layout.rs | `string` | abi | `std::string` (`_String_val`: `_Bx`, `_Mysize`, `_Myres`) | 2 | 0 | | |
| msvcp140/src/layout.rs | `mtx` | abi | `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`) | 4 | 0 | | The `_Cs_storage` union (64 bytes at 8) is not named. Size 0x50. |
| msvcp140/src/locale.rs | `SLOT_*` | abi | `codecvt<char,char,_Mbstatet>` vftable | 5 | 0 | | |
| msvcp140/src/lock.rs | `CS_QWORDS` | abi | `RTL_CRITICAL_SECTION` size | 1 | 0 | | **Duplicates** `nt_types::layout::critical_section::SIZE`. `_Lockit {int}` is written at offset 0. |
| msvcp140/src/stdstream.rs | `FB` | abi | `basic_filebuf<char>` size / 8 | 1 | 0 | | Static `cout`, `cin` and other objects are built in place. |
| msvcp140/src/thread.rs | (literal `teb()+0x48`) | abi | `TEB.ClientId.UniqueThread` | 0 | 1 | | **Duplicates** `nt_types::layout::teb::CLIENT_ID_THREAD`. `_Thrd_join` also reads `THREAD_BASIC_INFORMATION` through `[u64;6]`. |
| msvcrt/src/stdio.rs | `field` | abi | `_iobuf` / `FILE` (msvcrt-era `stdio.h`) | 8 | 0 | | `_iob` is exported as DATA, and programs' `getc` and `putc` macros read `_ptr` and `_cnt`. `_tmpfname` (40) is not named. |
| msvcrt/src/stdio.rs | `STATE` | private | `HeapStream { lock: RtlCriticalSection, file: Iobuf }` in `Box<_, ProcessHeap>` | 1 | 0 | | `fclose` finds the block as `file - 48`. The program aliases the `FILE`, so access it only through `GuestPtr` (no `&mut`). |
| msvcrt/src/stdio.rs | `LIST` (heap array of `FILE*`) | private | `Vec<GuestPtr<Iobuf>, ProcessHeap>` | 0 | 5 (`stdio.rs:525, 546, 555, 556, 592`) | | |
| msvcrt/src/errno.rs | `field` | private | `Ptd` (msvcrt): errno, doserrno, strtok/wcstok, `Lconv`, `[u8;256]` query, `RandState`, `Tm`, lconv generation | 10 | 3 (`utility.rs:24, 30, 39`: `RAND + 4`, the "seeded" word) | | `_errno`, `localeconv`, `gmtime` and `setlocale` hand out interior pointers (abi `int`, `lconv`, `tm`). Keep the block size of 488 (it shows in heap walks). The `FALLBACK` static needs the same type. |
| msvcrt/src/lowio.rs | `ENTRY`/`HANDLE`/`FLAGS`/`LOOKAHEAD` | private | `Vec<FdEntry, ProcessHeap>`, `FdEntry { handle: u64, flags: u32, lookahead: u32 }` | 4 | 0 | | `__pioinfo` is not exported, so no `ioinfo` obligation. |
| msvcrt/src/lowio.rs | `stat` | abi | `struct _stat64` | 10 | 0 | | **Duplicates** `crt::fileinfo::stat` (identical apart from `INO`). msvcrt `unix_time` duplicates `crt::fileinfo::unix_time`. |
| msvcrt/src/lowio.rs | `BHFI_LEN` | abi | `BY_HANDLE_FILE_INFORMATION` | 1 | 0 | | Parsed from a Rust byte array by `word(o)` with literal offsets 0, 4, 12, 20, 32, 36 and 40, which grep misses. |
| msvcrt/src/files.rs | `FAD_LEN` | abi | `WIN32_FILE_ATTRIBUTE_DATA` | 1 | 0 | | The same `word(o)` pattern (offsets 0, 4, 12, 20, 28 and 32). |
| msvcrt/src/lock.rs | `CS_WORDS` | abi | `RTL_CRITICAL_SECTION` size | 1 | 0 | | Duplicates `critical_section::SIZE`. `[AtomicU64; 5]` CS arrays also appear in `stdio.rs` and `lowio.rs`. |
| msvcrt/src/utility.rs | (literals) | private | `ThreadStart { func, arg }` (the `_beginthreadex` block) | 0 | 2 (`utility.rs:211, 240`) | | |
| msvcrt/src/time.rs | (literals) | abi | `struct tm` | 0 | 2 (`time.rs:126, 131`) | | `crt::calendar::Tm` exists but is not `repr(C)`. |
| msvcrt/src/files.rs | (literal) | abi | `struct __utimbuf64` | 0 | 1 (`files.rs:323`) | | |
| ucrtbase/src/errno.rs | `field` | private | `Ptd` (ucrtbase): app/OS errno, doserrno, handler; rand; locale mode/state; fpecode; polynomial list; `Lconv`; `[u8;256]`; thread handle; `Tm`; asctime `[u8;32]`; wasctime `[u16;28]` | 21 | 0 | | Interior pointers go to the program (`_errno`, `__doserrno`, `__fpecode`, `localeconv`, `gmtime`, `asctime`). Access only through `GuestPtr` projections. Keep size 624. `free_block` walks `POLYNOMIAL_ALLOCATIONS`. |
| ucrtbase/src/thread.rs | `FUNC`/`ARG`/`HANDLE`/`BLOCK` | private | `ThreadStart { func, arg, handle }` in `Box<_, ProcessHeap>` | 4 | 0 | | `_beginthread` writes `HANDLE` after `CreateThread`, before `ResumeThread`. |
| ucrtbase/src/fsops.rs | `S32_*` | abi | `struct _stat64i32` | 3 | 0 | | Also `ptr::copy(buffer, at, 20)` and `copy(.., 24)`: literal lengths tied to the `_stat64` prefix. |
| ucrtbase/src/fsops.rs | `FIND_LEN`, `FIND_NAME` | abi | `WIN32_FIND_DATAW` | 2 | 0 | | Byte-array parse `word(data, 0/4/12/20/32)`. FILETIMEs sit at 4-aligned offsets. |
| ucrtbase/src/fsops.rs | `FD_*` | abi | `struct _finddata64i32_t` | 5 | 0 | | `FD_NAME_LEN` (i32) is not in the input. |
| ucrtbase/src/startup.rs | `FIND_DATA_SIZE`, `FIND_NAME` | abi | `WIN32_FIND_DATAW` | 2 | 0 | | **Duplicates** fsops within the crate (kernelbase `find.rs` and shell32 `idl.rs` have their own copies). |
| ucrtbase/src/files.rs | `BHFI_LEN` | abi | `BY_HANDLE_FILE_INFORMATION` | 1 | 0 | | Duplicates msvcrt. Byte-array `word()` offsets. |
| ucrtbase/src/files.rs | `FAD_LEN` | abi | `WIN32_FILE_ATTRIBUTE_DATA` | 1 | 0 | | Duplicates msvcrt. Uses `crt::fileinfo::stat` for the output. |
| ucrtbase/src/files.rs | (literal) | abi | `struct __utimbuf64` | 0 | 1 (`files.rs:305`) | | |
| ucrtbase/src/math/primitive_exports.rs | `CONTEXT_*` | abi | `CONTEXT` (x64) | 5 | 2 (`:170` `EXCEPTION_POINTERS.ContextRecord`; `:179` `Rax + 8n`) | | **Duplicates** `nt_types::layout::context::{MX_CSR, RAX, RIP, XMM0}` and `FLT_SAVE + xmm_save_area::MX_CSR`. `EXCEPTION_POINTERS` is not in layout. |
| ucrtbase/src/startup.rs | (literals) | abi | `_onexit_table_t { _first, _last, _end }` | 0 | 10 (`startup.rs:741–797`) | | The exe's own table (vcruntime static lib) and the `EXE_ATEXIT` `[AtomicU64;3]` statics. |
| ucrtbase/src/process.rs | (literals) | abi | `STARTUPINFOW` | 0 | 4 (`process.rs:279, 280, 282, 284`) | | Not in nt_types. Also `lowio::inherit` reads `[u64;13]` as `si[8] >> 16` and `si[9]` (missed by grep). kernelbase `create.rs` and `process.rs` repeat 60/64/66/72/80. |
| ucrtbase/src/locale.rs | (literals) | abi | `mbstate_t { _Wchar: u32, _Byte: u16, _State: u16 }` | 0 | 3 (`locale.rs:268, 274, 275`) | | `crt::secure::Pending::pack`/`unpack` models the content, not the struct. |
| ucrtbase/src/fp_control.rs | (literals) | abi | `fenv_t { _Fe_ctl, _Fe_stat }` | 0 | 2 (`fp_control.rs:101, 112`) | | `crt::math::private_environment` encodes it as `[u32;2]`. |
| ucrtbase/src/time.rs | (literals) | abi | `struct tm` | 0 | 2 (`time.rs:225, 230`) | | `crt::calendar::Tm`, which lacks `repr(C)`. |
| ucrtbase/src/conio.rs | (literals) | abi | `_cgets` / `_cgetws` legacy buffer header (`[0]` max, `[1]` count) | 0 | 2 (`conio.rs:886, 888`) | | |
| ucrtbase/src/*.rs | element stride | (not a layout) | `GuestPtr<u16/u64/i32>::add` | 0 | 75 | | startup 30, process 11, locale 7, files 5, string 5, polynomial_exports 4, printf 3, primitive_exports 2, conio 2, scanf 2, stdio 1, secure 1, fsops 1, convert 1 |
| msvcrt/src/*.rs | element stride | (not a layout) | `GuestPtr<u16/u64>::add` | 0 | 22 | | startup 13, files 5, stdio 3, string 1 |
| (all three) | false positives | (not a layout) | — | 0 | 7 | | listed in the Summary |

**Does `crates/crt` already model these layouts?**
- `crt::locale::Lconv` is `#[repr(C)]`, 152 bytes. It is checked by a unit test, not by const asserts. `guest_common::locale::lconv` still writes literal `at + 80` and `at + 88` instead of `offset_of!(Lconv, …)`.
- `crt::calendar::Tm` has nine `i32` fields but no `repr(C)`. Both CRTs go through `to_array`/`from_array` and `4 * i`.
- `crt::fileinfo::stat` holds `_stat64` offset constants. ucrtbase uses them; msvcrt copies them.
- `crt::fdinherit` is a complete codec for the `lpReserved2` table (`u32` count, `count` flag bytes, then unaligned `u64` handles). It cannot be a `repr(C)` struct; keep it as a codec over a copied-in buffer.
- `crt::secure::Pending` models `mbstate_t`'s packing.
- Nothing in `crt` models `FILE`/`_iobuf`, `_stat64i32`, `_finddata*`, `fenv_t`, `_onexit_table_t`, `__utimbuf64`, any STL class, or `ioinfo`. Neither CRT exports `__pioinfo`, and both descriptor tables are private.

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| msvcrt/src/locale.rs:27 | setlocale | `ptr::bytes` | keep: read-only `bytes`, short-lived | The locale name is matched and dropped. |
| msvcrt/src/lowio.rs:290 | write_raw | `ptr::bytes` | keep: read-only `bytes`, short-lived | Text-mode LF scan of the caller's buffer. On a hot path, but read-only. |
| msvcrt/src/lowio.rs:375 | read_raw | `ptr::bytes_mut` | copy-in (`read_bytes_into`) + copy-out in fixed windows (e.g. 4 KiB stack) | In-place CR LF → LF over the caller's buffer, with `w <= r`. Every text-mode `_read` and `fread` goes through it. If a window costs too much, use an unsafe view with a SAFETY note (buffer of `have` bytes that the caller owns for the call). |
| msvcrt/src/stdio.rs:407 | raw_len | `ptr::bytes` | keep: read-only `bytes`, short-lived | Counts LFs in our own stream buffer. |
| msvcrt/src/string.rs:11 | cstr | `ptr::bytes` | keep: read-only `bytes`, short-lived | The wrapper itself returns `&'a [u8]` with an unbounded lifetime. When `bytes` is bounded, `cstr` must tie the lifetime or become `unsafe`. |
| msvcrt/src/string.rs:26 | bounded | `ptr::bytes` | keep: read-only `bytes`, short-lived | Same unbounded-`'a` wrapper as `cstr`. |
| msvcrt/src/string.rs:66 | memchr | `ptr::bytes` | keep: read-only `bytes`, short-lived | |
| msvcrt/src/time.rs:97 | cstr | `ptr::bytes` | keep: read-only `bytes`, short-lived | Format and zone names. |
| msvcrt/src/time.rs:197 | strftime | `ptr::bytes_mut` | copy-out through a sink: make `crt::calendar::strftime`'s `Writer` generic over a byte sink that writes `GuestPtr<u8>` in chunks | `size` can be up to `i32::MAX`, so `to_vec_in` of `size` bytes is not acceptable. |
| ucrtbase/src/lowio.rs:102 | inherit | `ptr::bytes` | `GuestSlice::to_vec_in(ProcessHeap)` (once at attach, ≤ 64 KiB), then `crt::fdinherit::Table::parse` | The `lpReserved2` bytes. A one-time copy is cheap and needs no view. |
| ucrtbase/src/lowio.rs:257 | write_raw | `ptr::bytes` | keep: read-only `bytes`, short-lived | As msvcrt. |
| ucrtbase/src/lowio.rs:342 | read_raw | `ptr::bytes_mut` | copy-in + copy-out windows, as msvcrt:375 (or an unsafe view) | In-place text translation, hot. |
| ucrtbase/src/math.rs:631 | construct_nan | `ptr::bytes` | keep: read-only `bytes`, short-lived | The `nan("tag")` token. |
| ucrtbase/src/process.rs:249 | descriptor_table | `ptr::bytes_mut` | owned `Vec<u8, ProcessHeap>` passed as `&mut [u8]` to `fdinherit::encode` (no guest view) | The buffer is our own fresh `HeapBlock`, not program memory. Its address goes to `CreateProcessW` as `lpReserved2`. |
| ucrtbase/src/process.rs:363 | launch | `ptr::u16_slice_mut` | owned `Vec<u16, ProcessHeap>` of `CANDIDATE_UNITS` (no guest view) | Our own scratch buffer. `create` gets its address. |
| ucrtbase/src/ptr.rs:46 | cstr | `guest_common::ptr::bytes` | keep: read-only `bytes`, short-lived | Same unbounded-`'a` wrapper caveat as msvcrt `cstr`. |
| ucrtbase/src/string.rs:243 | bounded | `ptr::bytes` | keep: read-only `bytes`, short-lived | |
| ucrtbase/src/string.rs:352 | memchr | `ptr::bytes` | keep: read-only `bytes`, short-lived | |
| ucrtbase/src/time.rs:372 | ftime | `ptr::bytes_mut` | copy-out through a sink, as msvcrt:197 | |
| ucrtbase/src/utility.rs:189 | _assert | `ptr::bytes` | keep: read-only `bytes`, short-lived | |

### Migration units
1. **E0 `nt-types` abi structs (prerequisite, host only).**
   - Add `STARTUPINFOW`, `EXCEPTION_POINTERS`, `WIN32_FIND_DATAW`, `BY_HANDLE_FILE_INFORMATION`, `WIN32_FILE_ATTRIBUTE_DATA`, `SECURITY_ATTRIBUTES` and `THREAD_BASIC_INFORMATION`, each with const asserts.
   - `CONTEXT`, `RTL_CRITICAL_SECTION` and `TEB.ClientId` come from the existing `layout` modules.
   - Shared with kernelbase (`find.rs`, `create.rs`, `process.rs`) and shell32 (`idl.rs`).
   - Covered by host tests only.
2. **E1 `crt::abi` CRT public structs (prerequisite, host only).**
   - Add `Iobuf` (msvcrt `FILE`), `Stat64`, `Stat64i32`, `Finddata64i32`, `MbState`, `FEnv`, `OnexitTable` and `Utimbuf64`.
   - Make `Tm` `#[repr(C)]` and turn the `Lconv` test into const asserts.
   - Open question below: these belong in `crates/crt`, not `nt-types`.
   - Covered by `cargo test -p crt`.
3. **E2 ucrtbase file-info structs.**
   - Files: `files.rs`, `fsops.rs`, `startup.rs` (`matches`).
   - Sites: about 15 consts, about 25 byte-array `word(..)` offsets, 1 literal (`__utimbuf64`).
   - Needs E0 (find data, BHFI, FAD) and E1 (`_stat64`, `_stat64i32`, `_finddata64i32_t`, `__utimbuf64`).
   - Cases: `crt_files21`, `crt_files21_windows`, `crt_closure_argv` (wildcard expansion), `crt_corpus21`, `crt_corpus21_windows`.
4. **E3 msvcrt file-info structs.**
   - Files: `lowio.rs` (`stat`, `BHFI_LEN`, `unix_time`), `files.rs` (`FAD_LEN`, `__utimbuf64`).
   - Sites: 12 consts, about 20 `word()` offsets, 1 literal.
   - Drops the copy of `crt::fileinfo::stat`.
   - Needs E0 and E1.
   - Cases: `msvcrt_stdio`, `msvcrt_selfcheck`, `msvcrt_corpus19`, `msvcrt_corpus19_windows`.
5. **E4 ucrtbase `Ptd`.**
   - Files: `errno.rs`, plus the `field::` users in `invalid`, `process`, `lowio`, `locale`, `time`, `thread`, `fp_control`, `utility` and `polynomial_exports`.
   - Sites: 21 consts, about 40 uses.
   - `Box<Ptd, ProcessHeap>` zeroed and FLS-owned through `into_raw`/`from_raw`. Access only through `GuestPtr<Ptd>` projections.
   - Needs E1 (`Lconv`, `Tm`).
   - Cases: `crt_selfcheck`, `crt_task21`, `crt_locale_time`, `crt_locale_time_windows`, `crt_closure`, `math_os_state`, `math_private`, `m9_crtproc`, `crt_corpus19`, `crt_corpus21`.
6. **E5 msvcrt `Ptd` and `ThreadStart`.**
   - Files: `errno.rs`, `utility.rs` (`RandState` 3 literals, `ThreadStart` 2), `locale.rs`, `time.rs`.
   - Sites: 10 consts and 5 literals.
   - Cases: `msvcrt_state`, `msvcrt_threads`, `msvcrt_locale_time`, `msvcrt_selfcheck`.
7. **E6 msvcrt stdio and lowio private state.**
   - Files: `stdio.rs` (`Iobuf` accessors, `HeapStream`, the `LIST` Vec), `lowio.rs` (`Vec<FdEntry>`), `lock.rs`.
   - Sites: 8 abi + 5 private consts, 5 literals.
   - Needs E1 (`Iobuf`) and E0 (CS size).
   - Cases: `msvcrt_stdio`, `msvcrt_flush_detach`, `msvcrt_noflush_amsg`, `msvcrt_noflush_exit`, `msvcrt_varargs`, `msvcrt_selfcheck`.
8. **E7 ucrtbase small structures.**
   - Files and sites:
     - `thread.rs`: `ThreadStart`, 4 consts.
     - `startup.rs`: `_onexit_table_t`, 10 literals.
     - `process.rs` and `lowio::inherit`: `STARTUPINFOW`, 4 literals plus the `[u64;13]`; also `SECURITY_ATTRIBUTES` `[u64;3]`.
     - `locale.rs`: `mbstate_t`, 3.
     - `fp_control.rs`: `fenv_t`, 2.
     - `time.rs`: `tm`, 2.
     - `conio.rs`: `_cgets` header, 2.
     - `primitive_exports.rs`: `CONTEXT` and `EXCEPTION_POINTERS`, 5 consts and 2 literals.
   - Cases: `crt_closure`, `crt_closure_tables`, `crt_closure_exit` family, `m9_crtproc`, `m9_crtshell`, `m9_runtimedata`, `crt_strings`, `crt_m9_strings`, `math_environment`, `math_control`, `math_fpieee`, `math_fpieee_codes`, `m9_conio`, `crt_locale_time`.
9. **E8 msvcp140 STL classes.**
   - Files: `layout.rs`, `ios.rs`, `istream.rs`, `ostream.rs`, `streambuf.rs`, `stdstream.rs`, `fiopen.rs`, `locale.rs`, `except.rs`, `thread.rs`, `lock.rs`, `ptr.rs`.
   - Sites: 92 consts, about 157 `module::CONST` uses, 9 literals.
   - Needs E0 (CS, TEB) and E1 (`MbState` for `fpos` and `filebuf::_State`).
   - Each struct needs a const assert against `docs/abi.md`'s msvcp140 tables (D166, D169).
   - Cases: `msvcp140_abi`, `msvcp140_untested`, `k32_cxx`, `cxxeh`, `cxxeh_xdll`, `cxxeh_term_*`.
10. **E9 element-stride sites.**
    - One commit per crate: ucrtbase 75, msvcrt 22.
    - `GuestPtr<u16>`/`GuestPtr<u64>`/`GuestPtr<i32>::add` for strings, argv/environ tables and the polynomial tables.
    - Cases: `crt_closure_argv`, `crt_closure_putenv_os`, `crt_strings`, `crt_m9_strings`, `crt_printf21`, `crt_scanf21` (and their `_windows` twins), `m9_crtproc`, `math_private`, `math_dexp_dnorm`, `msvcrt_corpus19`, `msvcrt_varargs`.
11. **E10 slice callers (last, after every other group's).**
    - Six mutable callers: `read_raw` ×2 (windows), `strftime` ×2 (sink), and the two owned `Vec`s in `process.rs`.
    - Then the read-only `cstr`/`bounded` wrappers get a tied lifetime.
    - Cases: `msvcrt_stdio`, `crt_files21`, `crt_locale_time`, `msvcrt_locale_time`, `m9_crtproc`, `m9_crtshell`.

### Surprises and questions
- **Duplicates of `nt_types::layout`:**
  - ucrtbase `primitive_exports::CONTEXT_*` (5 consts) duplicate `context::{MX_CSR, RAX, RIP, XMM0}` and `FLT_SAVE + xmm_save_area::MX_CSR`.
  - msvcp140 `thread.rs` `teb()+0x48` duplicates `teb::CLIENT_ID_THREAD`.
  - msvcp140 `CS_QWORDS` and msvcrt `CS_WORDS` duplicate `critical_section::SIZE`, as do the literal `[AtomicU64; 5]` lock arrays (msvcrt `stdio.rs`/`lowio.rs`, ucrtbase `stdio::Stream.lock`, `exit::LOCK`).
- **Duplicates outside `nt_types`:**
  - msvcrt `lowio::stat` and `lowio::unix_time` copy `crt::fileinfo`.
  - `BHFI_LEN` and `FAD_LEN` appear in both CRTs.
  - `WIN32_FIND_DATAW` appears twice in ucrtbase (`fsops.rs`, `startup.rs`), and again in kernelbase and shell32.
  - `guest_common::locale::lconv` hard-codes `Lconv`'s 80 and 88.
- **`STARTUPINFOW` has no `nt_types` layout.** ucrtbase (`process.rs`, `lowio.rs`) and kernelbase (`create.rs`, `process.rs`) each spell 60/64/66/72/80/88/96. `lowio::inherit` reads it through `[u64;13]` index arithmetic (`si[8] >> 16`), a form `literal_sites.txt` misses.
- **Forms the grep missed:**
  - Byte-array parsing with `word(&data, N)` / `time(N)` in `files.rs` and `lowio.rs` of both CRTs and in `fsops.rs`: roughly 45 offsets into `WIN32_FIND_DATAW`, BHFI and FAD.
  - `[u64; N]` stand-ins for Windows structs: `[u64;13]` STARTUPINFOW, `[u64;3]` SECURITY_ATTRIBUTES (`process.rs:645`), `[u64;6]` THREAD_BASIC_INFORMATION (msvcp140 `_Thrd_join`), and `[u64;5]` exception objects (msvcp140 `bad_alloc`).
  - `ptr::copy(.., 20)` and `copy(.., 24)` in `_wstat64i32`.
- **Private but aliased by the program.**
  - The Ptd blocks (both CRTs), msvcrt `HeapStream`/`_iob`, and ucrtbase `Stream.public` hand interior pointers to the program, which writes through them (`errno`, `_cnt`/`_ptr` macros).
  - They can be ordinary Rust structs in `Box<_, ProcessHeap>`, but only `GuestPtr` field projections may touch them, never `&`/`&mut`. Otherwise Rust aliasing rules are broken by program writes.
  - The `FALLBACK` statics must share the type. Heap block sizes 624 and 488 should stay unchanged (heap walks, `HeapSize`). msvcrt's `rand` relies on the block being zeroed (`RAND + 4` "seeded" word).
- **msvcp140 layouts are inline in program code.**
  - `std::string`, `std::mutex` (`_Mtx_internal_imp_t`), streams with virtual bases and vtordisp, and the vtable slot order are compiled into every C++ program.
  - `layout.rs` has no size asserts today.
  - Gaps a `repr(C)` port must spell as padding or fields: `filebuf::_Wrotesome` and `_Closef`, `_iobuf::_tmpfname`, `_Mtx` storage, `iostream` size 0x80.
  - Virtual inheritance cannot be derived in Rust; it needs hand-laid structs plus const asserts.
- **Where do CRT and STL structs live?** The plan puts abi structs in `nt-types/abi.rs`. `FILE`, `tm`, `lconv`, `_stat64`, `mbstate_t` and the STL classes are not NT/Win32 types, and `crates/crt` already holds `Lconv` (`repr(C)`), `Tm` and `stat`. Proposal: `crt::abi` for CRT structs and `crt::abi::stl` (or msvcp140-local) for STL classes, keeping `nt-types` for Win32.
- **`ioinfo` / `__pioinfo`.** Neither minwine CRT exports `__pioinfo`, though Windows' msvcrt does (also `__badioinfo`). Both descriptor tables are therefore private now (ucrtbase already a static Rust array). If a program ever imports `__pioinfo`, msvcrt's table becomes abi (`ioinfo` is 0x40 bytes on x64 in msvcrt, not the current 16-byte entry).
- **`strftime` copy-out risk.** `size` is caller-controlled up to `i32::MAX`. Use a streaming sink, not a `Vec` of `size`. On error the only guest write is `buf[0] = 0`, and that must stay so.
- **`read_raw` in-place translation is hot.** Windowed copy-in/out changes the access pattern: a fault in the caller's buffer still faults in the guest, but possibly after partial writes, where today the first touch faults. That is probably unobservable, but say so in the D entry, or keep an unsafe view.


## F. Group F: mmdevapi, xaudio2_9, winmm, dinput-core, dinput, dinput8, xinput1_4

### Summary
| crate | value consts | abi consts | private consts | shared consts | literal-offset sites | slice callers (mut / read-only) |
|---|---|---|---|---|---|---|
| mmdevapi | 19 | 4 | 65 | 2 | 35 | 5 / 14 |
| xaudio2_9 | 21 | 10 | 51 | 0 | 10 | 1 / 9 |
| winmm | 38 | 15 | 0 | 0 | 9 | 1 / 6 |
| dinput-core | 20 | 7 | 9 | 0 | 4 | 0 / 1 |
| dinput | 1 | 0 | 0 | 0 | 0 | 0 / 0 |
| dinput8 | 1 | 0 | 0 | 0 | 0 | 0 / 0 |
| xinput1_4 | 7 | 0 | 0 | 0 | 0 | 0 / 0 |
| **total** | **107** | **36** | **125** | **2** | **58** | **7 / 30** |

Constants: 107 + 36 + 125 + 2 = 270 = `constants.json`. Literal sites: 58 = `literal_sites.txt` lines (by group: abi 21, private 22, shared 1, value 14; 4 of the private ones are false positives, see Surprises). Slice callers: 37 rows, all `guest_common::ptr::{bytes,bytes_mut}` (every crate's `ptr.rs` is `pub use guest_common::ptr::*`), none dropped.

"abi" consts here are offsets, sizes of SDK structs, and COM vtable slot indices (`AC_*` and so on = vtable offset / 8). None of group F's ABI layouts is in `nt_types::layout`. Some are already defined in host crates instead: `crates/winmm` (`WAVEHDR` `HDR_*`, `mme::HDR_FLAGS_OFFSET`), `crates/xaudio2/src/layout.rs` (`XAUDIO2_*`, `x3d::dsp`), `crates/wasapi` (`WAVEFORMATEX_SIZE`, `PROPERTIES_SIZE`), and `nt_types::window::{audio,dinput,xaudio2,xinput}` (operation records).

**No ring buffers live in guest memory here.** The stream rings are host-side. What the guest DLLs share with the host is: operation 114's ENDPOINTS page and NOTIFICATIONS block, which the host writes and the DLL reads (shared, D480/D481), and raw PCM byte buffers (the client's `BUFFER` and the WASAPI buffer that `PASS` fills), which have no layout.

### Layouts
| file | module or struct | group | Windows type, or proposed Rust struct | consts | literal sites | reader (shared only) | notes |
|---|---|---|---|---|---|---|---|
| mmdevapi/src/client.rs | `REFS..SIZE` (client object) | private | `ComBox<AudioClient>` | 20 | 2 (704, 270) | | `LOCK` is an SRWLOCK (stays a field at a stable address). `STATE` holds `wasapi::client::Client` encoded to 88 bytes: store the struct itself. `BUFFER` becomes `Vec<u8, ProcessHeap>`. `GUID`'s address goes to operation 114 OPEN/FORMAT as a GUID pointer: the host reads only those 16 bytes, not the object. 270 is a false positive (`cas_u32(o + REFS, n, n + 1)`). |
| mmdevapi/src/client.rs | `o + WAVE + n` | private | field `wave: wasapi::format::Wave` | 0 (WAVE is above) | 11 (135–140, 146–150) | | minwine's own 16-byte encoding of the format, not a WAVEFORMATEX |
| mmdevapi/src/client.rs | `set_client_properties` `p + 4/8/12` | abi | `AudioClientProperties` (cbSize, bIsOffload, eCategory, Options; 16 bytes, V1 12) | 0 | 3 (700, 701, 703) | | not in layout |
| mmdevapi/src/activate.rs | `REFS..SIZE` (operation) | private | `ComBox<ActivateOperation>` with a second interface (`IDENT` at 80) | 13 | 0 | | D512: the IUnknown pointer must differ from the operation's (`this - IDENT`) |
| mmdevapi/src/activate.rs | `ACTIVATE_COMPLETED` | abi | `IActivateAudioInterfaceCompletionHandlerVtbl.ActivateCompleted` (slot 3) | 1 | 0 | | |
| mmdevapi/src/activate.rs | `copy_params` `p + 8/16` | abi | `PROPVARIANT` (VT_BLOB: `blob.cbSize`, `blob.pBlobData`) | 0 | 2 (88, 89) | | not in layout |
| mmdevapi/src/activate.rs, dev.rs | `iid + 12` | abi | `GUID.Data4` (NULL-fault order, D507/D516) | 0 | 2 (activate 146, dev 121) | | `GuestPtr<GUID>` plus a field projection keeps the read order |
| mmdevapi/src/activate.rs | `store_u64`/`store_u32` `p + 7/3` | value | last byte of a `UINT64*`/`HRESULT*` out-param (D512 fault order) | 0 | 2 (338, 343) | | needs a `GuestPtr<u8>` cast; not a struct |
| mmdevapi/src/collection.rs | `REFS COUNT ENTRIES ENTRY` | private | `ComBox<DeviceCollection { entries: Vec<(Guid, Flow), ProcessHeap> }>` | 4 | 2 (42, 98) | | variable length; 20-byte entries with an unaligned u32 today |
| mmdevapi/src/dev.rs | `ENDPOINT..SIZE` | private | `ComBox<Device>` (IMMDevice vtable 0, IMMEndpoint vtable 8) | 6 | 0 | | |
| mmdevapi/src/enumerator.rs | `REFS FTM SIZE` | private | `ComBox<Enumerator>` | 3 | 0 | | process singleton (D507) |
| mmdevapi/src/factory.rs | `REFS SIZE` | private | `ComBox<ClassFactory>` | 2 | 0 | | |
| mmdevapi/src/service.rs | `SECOND..SIZE` | private | `ComBox<ClientService>` (vtable 0, IAudioClock2 vtable 8) | 5 | 1 (77) | | 77 is a false positive (`n + 1`). The client's `BUFFER_SERVICE`/`CLOCK_SERVICE` slots point here. |
| mmdevapi/src/sessobj.rs | `REFS KIND SESSIONH SIZE` | private | `ComBox<SessionObject>` | 4 | 0 | | |
| mmdevapi/src/sessobj.rs | `M_FLOW M_GUID M_FTM M_SIZE` (+REFS) | private | `ComBox<SessionManager>` | 4 | 0 | | shares `REFS` at 8 with SessionObject; `M_FLOW` overlaps `KIND` at 12 |
| mmdevapi/src/store.rs | `REFS FLOW GUID SIZE` | private | `ComBox<PropertyStore>` | 4 | 0 | | |
| mmdevapi/src/store.rs | `PROPVARIANT VALUE BLOB_DATA` | abi | `PROPVARIANT` (size 24, value at 8, `blob.pBlobData` 16) | 3 | 0 | | not in layout; same struct as activate.rs, and also `PROPERTYKEY` (20, `bytes(key, 20)`) |
| mmdevapi/src/table.rs | `PAGE RECORD`, `table::NAME` | shared | `#[repr(C)] EndpointsPage { header, [EndpointRecord; MAX_RECORDS] }` | 2 | 1 (105) | host `crates/runtime/src/audio.rs` (`endpoints`, `endpoint_record`) writes the page through operation 114 ENDPOINTS; parsed by `wasapi::table`. D480 item 9; layout in `nt_types::window::audio` | already const-asserted against `sel::*` |
| mmdevapi/src/notify.rs | NOTIFICATIONS block | shared | `[NotificationRecord; MAX_RECORDS]` | 0 | 0 | host `crates/runtime/src/audio.rs` (operation 114 NOTIFICATIONS); D481 | the `wasapi::table::NOTIFICATION` size |
| mmdevapi/src/base.rs | `vtable`, `method` | abi | COM vtable (`IUnknownVtbl` + the interface's) | 0 | 2 (21, 29) | | static `#[repr(C)]` vtable structs and `GuestFn` slots |
| mmdevapi/src/{client,sessobj}.rs | `levels + 4*i`, `out + 4*i` | value | `float[]` (GuestSlice<f32>) | 0 | 4 (client 1002, 1029; sessobj 457, 478) | | |
| mmdevapi/src/{enumerator,activate,sessobj}.rs | `p + 2*i` | value | WCHAR strings | 0 | 3 (enum 170, activate 67, sessobj 186) | | |
| xaudio2_9/src/engine.rs | `SIZE VT_XA..LOST` (36) | private | `ComBox<Engine>` (IXAudio2 0, IUnknown 8, IXAudio2Extension 16) | 36 | 2 (626, 768) | | Atomic fields (`RtlWaitOnAddress` on `READY`, `CMD_DONE`). `CMD_LOCK` and `CB_LOCK` are SRWLOCKs. `CBS` becomes `[AtomicU64; 32]`. The host holds its address as an opaque value (runtime xaudio2.rs line 9 doc: "never dereferences"); the thunk passes it back. 626 is a false positive (`fetch_add_u32(e + REFS, 1) + 1`). |
| xaudio2_9/src/engine.rs | `AC_* RC_*` | abi | `IAudioClientVtbl`, `IAudioRenderClientVtbl` slots | 10 | 0 | | duplicates winmm's |
| xaudio2_9/src/engine.rs | `MasterRequest` `req + 8..32` | private | `MasterRequest` (already `#[repr(C)]`) | 0 | 1 (461) | | read back by offsets; pass `&MasterRequest` or `GuestPtr<MasterRequest>.read()` |
| xaudio2_9/src/engine.rs | `mix.addr() + 2/4`; `float_format` | abi | `WAVEFORMATEX` (nChannels, nSamplesPerSec), `WAVEFORMATEXTENSIBLE` built in `[u8; 40]` | 0 | 1 (485) | | |
| xaudio2_9/src/voice.rs | `VT..SIZE` | private | `Box<Voice, ProcessHeap>` with the vtable first (no refcount: voices have no IUnknown) | 9 | 0 | | `kind_of` and `voice_id` read `p` and `p + ENGINE` from program-given pointers before validating them |
| xaudio2_9/src/effect.rs | `VT_XAPO..SIZE` | private | `ComBox<Effect>` (IXAPO 0, IXAPOParameters 8) | 6 | 1 (158) | | 158 is a false positive |
| xaudio2_9/src/com.rs | handler `+ 8` | private | `CompletionHandler { vtbl, event }` | 0 | 2 (220, 276) | | read by mmdevapi only through lpVtbl; deliberately leaked (16 bytes per following client) |
| xaudio2_9/src/base.rs | `vtable`, `method` | abi | COM vtables | 0 | 2 (15, 23) | | |
| xaudio2_9/src/{voice,engine,lib}.rs | `xaudio2::layout::{sends,send,chain,effect,details,perf}`, `x3d::dsp::MATRIX` | abi | `XAUDIO2_VOICE_SENDS`, `XAUDIO2_SEND_DESCRIPTOR`, `XAUDIO2_EFFECT_CHAIN`, `XAUDIO2_EFFECT_DESCRIPTOR`, `XAUDIO2_VOICE_DETAILS`, `XAUDIO2_PERFORMANCE_DATA`, `X3DAUDIO_DSP_SETTINGS`, `X3DAUDIO_HANDLE` (20) | 0 (in `crates/xaudio2`) | 0 | | not in nt_types::layout; second source of truth |
| xaudio2_9/src/engine.rs | `device + 2*i` | value | WCHAR device id | 0 | 1 (856) | | |
| winmm/src/wave.rs | `AC_* RC_* SV_* CV_*` | abi | `IAudioClientVtbl`, `IAudioRenderClientVtbl`, `ISimpleAudioVolumeVtbl`, `IChannelAudioVolumeVtbl` slots | 15 | 0 | | all slots checked against the SDK: correct |
| winmm/src/{time,wave}.rs | `mmt + 4`, `caps + 4` | abi | `MMTIME.u` (time.rs 34, wave.rs 830), `TIMECAPS.wPeriodMax` (time.rs 46) | 0 | 3 | | not in layout |
| winmm/src/wave.rs | `w::HDR_*`, `m::HDR_FLAGS_OFFSET` | abi | `WAVEHDR` / `MIDIHDR` (`dwFlags` 24, `reserved` 40 used as minwine's queue link) | 0 (in `crates/winmm`) | 0 | | not in layout |
| winmm/src/wave.rs | `read_format` `p + 16/18`, `dev_caps` | abi | `WAVEFORMATEX`/`PCMWAVEFORMAT` (cbSize at 16), `WAVEOUTCAPSA/W` | 0 | 0 (missed by the pattern) | | |
| winmm/src/com.rs | `vtable`, `method`, `make_handler` | abi | COM vtables; slot literals `method(e, 3/4/5)`… | 0 | 2 (59, 315) | | handler object `{vtbl}` is private |
| winmm/src/{wave,time,sound}.rs | `Stream`, `State`, `Periods` via `ptr::init`/`ptr::obj` | private | already Rust structs: move to `Box<T, ProcessHeap>` + `handles::Table` | 0 | 0 | | `ptr::obj` returns an unbounded `&'a mut T` (as `bytes_mut` does); mmdevapi/ptr.rs has a copy (session `Table`) |
| winmm/src/{mme,com,sound,wave}.rs | `p + 2*i` | value | WCHAR strings | 0 | 4 (mme 23, com 159, sound 262, wave 1020) | | |
| dinput-core/src/obj.rs | `VT_A REFS KIND STATE VERSION SIZE` | private | `ComBox<DiObject>` (W vtable 0, A vtable 8) | 6 | 0 | | compiled into dinput.dll and dinput8.dll separately; neither reads the other's |
| dinput-core/src/factory.rs | `REFS KIND SIZE` | private | `ComBox<ClassFactory>` | 3 | 0 | | |
| dinput-core/src/{device,di}.rs | `CAPS INSTANCE_W INSTANCE_A OBJECT_W RECORD RECORD_DX3` | abi | sizes of `DIDEVCAPS` (44), `DIDEVICEINSTANCEW/A` (1100/580), `DIDEVICEOBJECTINSTANCEW` (576; the A size 316 is a bare literal), `DIDEVICEOBJECTDATA` (24 on x64), `_DX3` (16) | 7 | 0 | | all checked: correct. The host (`crates/nt-layer/src/dinput`) writes them. |
| dinput-core/src/device.rs | `set_data_format` `format + 16/24`, `array + 24*i` | abi | `DIDATAFORMAT.dwNumObjs`/`rgodf`, `DIOBJECTDATAFORMAT` (24, `pguid` at 0) | 0 | 3 (324, 325, 328) | | only the fault replay; the host parses the format (`nt-layer/src/dinput/objects.rs`). Also `DIPROPHEADER` (16) as `header + 16` and `touch(header, 16)` |
| dinput-core/src/base.rs | `vtable` | abi | COM vtables | 0 | 1 (50) | | |
| xinput1_4/src/lib.rs | `[0u8; 16/20/32/2/8]` | abi | `XINPUT_STATE`, `XINPUT_CAPABILITIES`, `_EX`, `XINPUT_BATTERY_INFORMATION`, `XINPUT_KEYSTROKE` | 0 | 0 | | copied whole from a host-filled buffer; no offsets in the guest (`DIJOYSTATE*` likewise lives only in the host) |

### Slice callers
| file:line | function | call | replacement | why |
|---|---|---|---|---|
| dinput-core/src/base.rs:99 | read_guid | bytes | `GuestPtr<GUID>.read()` | 16 bytes |
| mmdevapi/src/base.rs:45 | read_guid | bytes | `GuestPtr<GUID>.read()` | 16 bytes |
| mmdevapi/src/activate.rs:177 | call | bytes_mut | gone: field of `ActivateOperation` | minwine's object |
| mmdevapi/src/client.rs:124 | locked | bytes | gone: `Client` stored as a field | minwine's object |
| mmdevapi/src/client.rs:126 | locked | bytes_mut | gone: as 124 | minwine's object |
| mmdevapi/src/client.rs:157 | read_format | bytes | copy-in (`read_bytes_into`, 18 bytes) | program's WAVEFORMATEX header |
| mmdevapi/src/client.rs:158 | read_format | bytes | copy-in (up to `MAX_SIZE`) | program's format |
| mmdevapi/src/client.rs:188 | endpoint_of | bytes | gone: `Table` records in `Vec<u8, ProcessHeap>` | minwine's copy |
| mmdevapi/src/client.rs:292 | release | bytes | gone: as 124 | minwine's object |
| mmdevapi/src/client.rs:331 | initialize | bytes | `GuestPtr<GUID>.read()` | program's session GUID |
| mmdevapi/src/client.rs:1130 | read_packet | bytes_mut | unsafe view | Hot: every capture packet, up to capacity × block align. The buffer is minwine's own, but the program holds its address after GetBuffer, so a safe `&mut` from a `Vec` owner is only sound while no packet is checked out. |
| mmdevapi/src/notify.rs:124 | worker | bytes | gone: `Table` Vec | minwine's copy |
| mmdevapi/src/notify.rs:149 | drain | bytes | `GuestSlice::to_vec_in` / owner slice | host-written page in minwine's block (shared) |
| mmdevapi/src/notify.rs:166 | channels_now | bytes | gone: `Table` Vec | minwine's copy |
| mmdevapi/src/sessobj.rs:271 | get_grouping_param | bytes_mut | copy-out `GuestPtr<GUID>.write()` | program's out GUID |
| mmdevapi/src/sessobj.rs:502 | manager | bytes_mut | gone: field of `SessionManager` | minwine's object |
| mmdevapi/src/store.rs:112 | get_value | bytes | `GuestPtr<PROPERTYKEY>.read()` | 20 bytes |
| mmdevapi/src/store.rs:132 | get_value | bytes | gone: `Table` Vec | minwine's copy |
| mmdevapi/src/table.rs:37 | read_page | bytes | owner slice of the page `Vec` | host-written page (shared) |
| mmdevapi/src/table.rs:89 | get | bytes | owner slice of `recs` `Vec` | minwine's copy |
| winmm/src/com.rs:329 | qi | bytes | `GuestPtr<GUID>.read()` | |
| winmm/src/sound.rs:285 | parsed | bytes | file: owner slice (`Vec`); `SND_MEMORY`: unsafe view | The program's whole RIFF image, possibly megabytes, whose chunks are walked (D520). A copy would double it. |
| winmm/src/sound.rs:297 | from_memory | bytes | copy-in 12 bytes | RIFF header |
| winmm/src/wave.rs:290 | dev_caps | bytes_mut | copy-out (`write_bytes`, n ≤ cbwoc) | WAVEOUTCAPS |
| winmm/src/wave.rs:300 | read_format | bytes | copy-in 16 | PCMWAVEFORMAT |
| winmm/src/wave.rs:304 | read_format | bytes | copy-in 2 (`cbSize`) | |
| winmm/src/wave.rs:307 | read_format | bytes | copy-in n − 18 | |
| xaudio2_9/src/com.rs:256 | h_qi | bytes | `GuestPtr<GUID>.read()` | |
| xaudio2_9/src/effect.rs:121 | create_fx | bytes | `GuestPtr<GUID>.read()` | CLSID |
| xaudio2_9/src/effect.rs:143 | qi | bytes | `GuestPtr<GUID>.read()` | |
| xaudio2_9/src/effect.rs:205 | format_supported | bytes | copy-in 18 | WAVEFORMATEX |
| xaudio2_9/src/effect.rs:209 | format_supported | bytes | copy-in 40 | WAVEFORMATEXTENSIBLE |
| xaudio2_9/src/engine.rs:609 | engine_qi | bytes | `GuestPtr<GUID>.read()` | |
| xaudio2_9/src/lib.rs:109 | X3DAudioInitialize | bytes_mut | copy-out 20 | X3DAUDIO_HANDLE; a NULL handle must still fault |
| xaudio2_9/src/lib.rs:119 | X3DAudioCalculate | bytes | copy-in 20 | X3DAUDIO_HANDLE |
| xaudio2_9/src/voice.rs:321 | create_source | bytes | copy-in 18 | WAVEFORMATEX |
| xaudio2_9/src/voice.rs:324 | create_source | bytes | copy-in n | format up to `MAX_SIZE` |

### Migration units
1. **nt-types: group F ABI structs** (`abi.rs`, const-asserted). Structs: `GUID`, `PROPVARIANT` (blob arm), `PROPERTYKEY`, `WAVEFORMATEX`, `WAVEFORMATEXTENSIBLE`, `AudioClientProperties`, `MMTIME`, `TIMECAPS`, `WAVEHDR`, `DIDATAFORMAT`, `DIOBJECTDATAFORMAT`, `DIPROPHEADER`, sizes for `DIDEVCAPS`/`DIDEVICEINSTANCEW/A`/`DIDEVICEOBJECTINSTANCEW/A`/`DIDEVICEOBJECTDATA(_DX3)`/`XINPUT_*`, and the vtable structs `IUnknownVtbl`, `IAudioClientVtbl`, `IAudioRenderClientVtbl`, `ISimpleAudioVolumeVtbl`, `IChannelAudioVolumeVtbl`, `IMMDeviceEnumeratorVtbl`, `IMMDeviceVtbl`, `IMMDeviceCollectionVtbl`, `IPropertyStoreVtbl`, `IActivateAudioInterface*Vtbl`. ~0 guest sites. Covered by const asserts and host tests.
2. **dinput-core, dinput, dinput8**: `obj.rs` to `ComBox<DiObject>` with W and A vtables, `factory.rs`, the `set_data_format` replay through `GuestPtr<DIDATAFORMAT>`, `read_guid`, `base::vtable`. ~9 consts, 4 literal sites, 1 slice, plus the missed `header + 16`/316/`touch` forms. Needs unit 1 (GUID, DIDATAFORMAT, DIOBJECTDATAFORMAT, DIPROPHEADER). Cases: `m9_dinput`, `m9_dinput_nopads`, `m9_dinput_scripted`.
3. **xinput1_4**: buffer sizes as `size_of::<XINPUT_*>()`. ~5 sites. Cases: `m9_xinput`, `m9_xinput_nopads`, `m9_xinput_scripted`.
4. **winmm**: `MMTIME`/`TIMECAPS` (3 sites); `WAVEHDR` through `GuestPtr<WAVEHDR>`; `read_format`/`dev_caps` copy-in and copy-out (5 slices); `sound.rs` (2 slices); typed vtables for `AC_*/RC_*/SV_*/CV_*` (15 consts) and `com.rs` (2 sites + 1 slice); `ptr::init`/`obj` to `Box` + handle table. Needs unit 1. Cases: `m9_winmm`, `m9_winmm_nodevice`, `m9_timer`, `m9_waveout`, `m9_playsound` (the last two have audio-tone settings).
5. **mmdevapi part 1** (small objects and shared pages): `base.rs` (vtable, method, read_guid), `table.rs`/`notify.rs` onto Vec owners, `store.rs` (PROPVARIANT, PROPERTYKEY), `collection.rs`, `dev.rs`, `enumerator.rs`, `factory.rs`. 24 consts, 7 literal sites, 8 slices. Needs unit 1. Cases: `m9_mmdevice`, `m9_wasapi_hotplug`, `m9_audio_service`.
6. **mmdevapi part 2**: `client.rs` + `service.rs`: `ComBox<AudioClient>` holding `Client`, `Wave`, the SRW lock, the kept-service slots and the buffer owner, plus the `read_packet` unsafe view. 25 consts, 19 literal sites, 8 slices. Needs units 1 and 5. Cases: `m9_wasapi`, `m9_wasapi_capture`, `m9_wasapi_fixed`, `m9_wasapi_session`; `m9_wasapi_physical` is manual.
7. **mmdevapi part 3**: `activate.rs` (operation with its separate IUnknown, PROPVARIANT, D507/D512 fault order) and `sessobj.rs`. 22 consts (non-value), 9 literal sites, 3 slices. Cases: `m9_wasapi_activate`, `m9_wasapi_session`.
8. **xaudio2_9 objects**: `voice.rs`, `effect.rs`, `com.rs` handler, `base.rs`, `lib.rs` X3DAudio. 15 consts, 5 literal sites, 9 slices. Cases: `m9_xaudio2`, `m9_xaudio2_freed`.
9. **xaudio2_9 engine**: `ComBox<Engine>` with atomics, wait-on-address and SRW lock fields; `MasterRequest`; the mix format through `GuestPtr<WAVEFORMATEX>`; typed `IAudioClient` vtables. 46 consts, 5 literal sites, 1 slice. Cases: `m9_xaudio2`, `m9_xaudio2_hotplug`, `m9_xaudio2_stress`, `m9_xaudio2_freed`.

Audio cases (`audio-tone`/`audio-record-ms` in case.txt: m9_wasapi*, m9_waveout*, m9_playsound, m9_xaudio2*, m9_audio_service) must not be run without the user's go-ahead. Units 2 and 3 can be verified with no sound.

### Surprises and questions
- **COM `this` is program-supplied.** Every private COM object (125 consts) is reached through a `this` the program passes. dinput `split`, mmdevapi `object()` and xaudio2 `kind_of`/`voice_id`/`effect::id_of` also read `*p` and `p + ENGINE` from arbitrary program pointers to identify them. If `ComBox<T>` hands out `&T` from `this`, a Rust reference is formed over memory the program chose. Access needs to stay `GuestPtr<ComBox<T>>` projection reads, or validate first (D14).
- **Interface pointers at fixed offsets inside objects are observable.** `dev` IMMEndpoint at +8, `service` IAudioClock2 at +8, `activate` IUnknown at +80 (D512 pointer inequality), engine IUnknown/Extension at +8/+16, effect IXAPOParameters at +8, dinput A at +8. `ComBox<T>` needs a `#[repr(C)]` header with several vtable pointers and a `container_of` step. Keep today's offsets, so the pointer differences the native runs compared stay as they are.
- **Pattern false positives:** 4 literal sites (mmdevapi service.rs:77, client.rs:270, xaudio2 effect.rs:158, engine.rs:626) match on `n + 1`/`) + 1`, not on an offset.
- **Pattern misses:** offsets inside `bytes`/`copy`/`touch` calls: winmm `read_format` `p + 16/18`; dinput `header + 16`, `touch(format, 32)`, `24 * count`, the bare 316 (`DIDEVICEOBJECTINSTANCEA`), `ptr::copy(out, found, 16)`; mmdevapi `ptr::copy(o + SESSION, session, 16)` and `bytes(key, 20)`. Also byte offsets into local copies of SDK structs: xaudio2 `float_format`, `format_supported` `req[16..18]`, `finish` (`XAUDIO2_VOICE_DETAILS`), winmm `friendly_name` (`PROPVARIANT` as `[u64; 3]`). Bare COM slot literals: `method(e, 3/4/5)` and so on in winmm and xaudio2 `com.rs`.
- **Second sources of truth outside `nt_types::layout`:** `crates/xaudio2/src/layout.rs`, `crates/winmm` `HDR_*`, `crates/wasapi` format/properties sizes, and the host's DIDATAFORMAT and XINPUT parsing in `nt-layer`. Question: should unit 1 move these into `nt_types::abi` (the host uses them too), or re-export them?
- **Duplicates:** `AC_*`/`RC_*` appear in both winmm and xaudio2_9. `COINIT_MULTITHREADED`/`CLSCTX_ALL`/`E_RENDER`/`E_CONSOLE` appear 3 times, `PIN_FROM_ADDRESS` 5 times, `DLL_PROCESS_ATTACH` 5 times, and `INSTANCE_W` twice in dinput-core.
- **Not extracted:** constants of type u16/i32 (winmm `VT_LPWSTR`, xaudio2 `THREAD_PRIORITY_HIGHEST`) are missing from constants.json. codegraph also shows no users for client.rs `ID`, which is used (`read_u64(o + ID)`).
- **The SDK layouts all check out:** DIDATAFORMAT (rgodf at 24, size 32), DIOBJECTDATAFORMAT (24), the DI struct sizes, AudioClientProperties, PROPVARIANT blob, MMTIME, TIMECAPS, WAVEFORMATEX, and every vtable slot index.
- **Observable-behaviour risks:**
  - Object sizes on the process heap change when the objects become `Box<T>`, which shows to a program walking the heap.
  - `PROPERTY_MAX` 600 is a buffer bound, not `sizeof(DIPROPGUIDANDPATH)` (552).
  - `xaudio2 com.rs` leaks 16 bytes per following client on purpose. An owner type must keep that leak (`into_raw`), or mmdevapi's completion thread may return into freed memory.
  - winmm uses `WAVEHDR.reserved` as its queue link; typing it must not change what a program sees there.

