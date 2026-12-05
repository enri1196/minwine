# Step 7 audit: typed guest memory

Status: audit for step 7 of `docs/plans/guest-rust-idioms.md` (§2.3, D682
item 6). No code changes. Measured on master at d178eaa0 (2026-12-03).
Step 7's first migration unit lands under a D entry written first, which
settles the rulings in §3.

## 1. Method

Part 1 (§§1–6, A–F) covers `guest-dlls/`. Part 2 (§§P2.1–P2.4, G–J) covers the layouts defined or handled in `crates/`, which part 1 missed, and corrects rulings 5 and 8.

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

**Settled by D688** (2026-12-03), together with part 2's §P2.3.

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

**Step 1 done** (2026-12-04, `56796d1d` and `dd0c0851`), with part 2's
foundations; see the plan's step 7 for what each commit holds.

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

**Done (2026-12-04): units 0 to 12**, with part 2's §I unit 5 (in part)
and §H unit 3. One commit per unit unless named: 0 `3c705952` (§3 item
7's coverage: `user32_selfcheck`, new, and `k32_selfcheck`'s CreateFile2
and GlobalMemoryStatus); 1 `4b2be780`; 2 `6437c625`; 3 `9dcfc87c`
(`nt_types::abi::gdi` starts); 4 `bfed6b0f`; 5 `7ebf79a0` (the edit
text is rule 7's one view, `ptr::edit_text`); 6 `6eb94e10`; 7
`d1d8ddea`; 8 D694 `6efd2c38` and `93c20cc8` (the call envelope, result,
property entries and window lists on both sides); 9 `fdfb9219`; 10 D695
`e32e913b` and `1178156e`; 11 D696 `c6044ce7` (amends D688 rule 8: the
host writes the IMM block, the program reads it, imm32 only allocates)
and `992a4054`; 12 `7733b82e`. Between units 6 and 7, `33d9bece` made
`abi_struct!`'s `Plain` impl opt-in (`plain`) and moved the 91 private
guest structs onto it. user32 links no alloc, so its blocks stay
HeapBlocks of their sizes with typed views (list box, combo, edit,
dialog, HDWP); each state is reloaded after a send to the parent. What
is left:
- **The window bridge record** (`nt_types::window::record`, 8 slots, per
  operation arms) stays `[u64; 8]` on its `rec::` offsets; D694 names
  every writer and reader. Its user32 sites: lib.rs 75–130, 938–951,
  1031–1106; mouse.rs 178; hooks.rs 209.
- **Host sides still on byte offsets:** runtime `geometry.rs`'s
  WINDOWPOS, MINMAXINFO, NCCALCSIZE_PARAMS, WINDOWPLACEMENT and
  WNDCLASSEXW (part 2's §I unit 15(a)); crates/text's font enumeration
  record (D695, §G unit 21); nt-layer `accels.rs`'s ACCEL (§H unit 4);
  `display::NonClient::bytes_w` (§G unit 22); runtime imm TAKE's event
  record.
- **Rule 12 parsers left as they are:** dialog and message-box templates,
  user32 cursor.rs and comctl32 icon.rs icon directories.
- **Possible separate fixes noticed:** the edit control's word-break
  procedure gets 0x2 for an empty text (Windows would pass the buffer);
  EM_SETHANDLE frees the old buffer where Learn says the program does
  (unverified natively).
  **Settled (2026-12-05)** by native run ctl-defects r1: D712
  `cc059597` (no procedure call for an empty text), D713 `8149cf66`
  (Ctrl+Left, Ctrl+Right and the double click call the procedure as the
  run shows; three edge cases are minwine's choice), D714 `6e49b580`
  (EM_SETHANDLE answers 1 and leaves the old handle to the program);
  `5c283991` makes user32_selfcheck check the calls. Still different: the
  old buffer's LocalSize (Windows 64/84, minwine 27/52).
- `ptr::u16_slice_mut` keeps three callers (kernelbase `mui.rs` 241,
  332; ucrtbase `process.rs` 364), for §C U14 and §E E10.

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

**Done (2026-12-04): units 1 to 14.** One commit per unit unless named:
1 D693 `a2540e20` and `0fd84d3c` (the SAFEARRAY prefix, the BSTR header
and group B's form for COM methods: typed vtables in `nt_types::abi::ole`
read through `ptr::vtbl`); 2 `4affa8f4`; 3 `e6f8b9e1`; 4 `c25327ca`; 5
`d1d97ca5`; 6 `6b6d51ef` (`nt_types::abi::commctrl`, `ControlCommon` and
the typed `Items<T>` store: comctl32 links no alloc and its blocks are
program-reachable, so no `Vec`); 7 `cd554210`; 8 `162cd520` (comctl32
gains a `ptr.rs` for its items' `Pod` impls); 9 `c92034a3`; 10
`50b93e0d`; 11 `d7ba2e6c`; 12 `63cc5cad` (`Arr` and the slot get/set
retired); 13 `38a95b1e`; 14 `f1a24483` (the `mwAC` total length read in
one place, `ptr::activation_context_total`, by ntdll, kernelbase and
comctl32). The controls now find an item again by index after each send
instead of keeping its address: tooltip `add_tool`, `fetch_text`,
`del_tool`; toolbar `image_of`, `draw_button`, `press`; rebar
`set_band`, `delete`, `paint`. What is left:
- **Two program-visible defects found, not fixed** (each needs its own
  change): `NMTCKEYDOWN` is packed to 1 in commctrl.h (`flags` at 26)
  but tab.rs writes `flags` at 28, so those two lines stay untyped;
  RBN_DELETINGBAND's `NMREBAR.dwMask` carries `RBBIM_*` bits where the
  SDK names `RBNM_*`. Both read from the SDK header, not observed
  natively.
  **Settled (2026-12-05)** by native run ctl-defects r1
  (`docs/m9-evidence/ctl-defects-r1-windows`, probe `13e8d5cb`): D710
  `f6bbf6c4` (NMTCKEYDOWN typed, `flags` at 26 holding HIWORD(lParam);
  tab.rs has no untyped offset left), D711 `94de8cca` (RBN_DELETINGBAND's
  mask 0x7, RBN_DELETEDBAND's RBNM_ID, uBand 0 and wID, as comctl32 6.16
  fills them).
- **Paths no case runs, migrated as fields pinned by SDK literals:** the
  SAFEARRAY IID prefix (minwine's Task 21 choice, D693); `VT_RECORD`,
  `VT_CF`, `VT_VERSIONED_STREAM`; the IDropTarget slots; tooltip's A
  forms, TTN_GETDISPINFO, titles and V1 TOOLINFO; tab's TCM_SETITEMEXTRA
  inserts, images and A forms; most toolbar notifications and
  TB_GET/SETMETRICS, INSERTMARK, ADDBITMAP. cc_selfcheck gained checks for
  DllGetVersion, the property-sheet page copy and ImageList_GetImageInfo
  (SDK-derived lines labelled as not natively observed).
- **Left for other units:** comctl32 `icon.rs` and user32's
  `LookupIconIdFromDirectoryEx` parse GRPICONDIR/ICONDIR (rule 12's
  format pass); BITMAPINFO, BITMAP, ICONINFO, WNDCLASSEXW, TEXTMETRIC,
  NONCLIENTMETRICS, LOGFONT, MONITORINFO and MARGINS locals (group A's
  structs); taskdialog.rs and tab.rs keep 3 and 2 findings; combase's
  `vtable()` builder, GUID byte loops and `exception_record` reads.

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
| kernelbase/src/actctx.rs | `CreateActCtxW` | abi | `ACTCTXW` | 0 | 5 | | not in layout **Done** (D689, `ae208b64`): `nt_types::abi::ActCtxW`, read field by field. |
| kernelbase/src/actctx.rs | `CreateActCtxA` | abi | `ACTCTXA` (read as `[u64; 7]`) | 0 | 1 | **Done** (D689, `ae208b64`): one `ActCtxA` read. |
| kernelbase/src/actctx.rs | compiled context, `blob + 8` | shared | minwine compiled activation context (`crates/manifest` `blob.rs`, D313) | 0 | 2 | ntdll `actctx.rs`, comctl32 `lib.rs`; runtime `process.rs` writes `PEB.ActivationContextData` | +8 is the blob's total length: take it from `crates/manifest`'s header, not a literal **Done** (D689, `ae208b64`): read as the header's third `u32` (`blob_total`) in ntdll and kernelbase; no `manifest::blob` const yet, since `crates/manifest` was outside the area. |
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
| kernelbase/src/thread.rs | context trampoline | private | `ContextStart { start: u64, parameter: u64, ctx: u64 }`, `Box<_, ProcessHeap>` | 0 | 3 | | passed to the new thread as its parameter; only `thread_with_context` reads it **Obsolete**: D685 removed the trampoline. |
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
| kernelbase/src/actctx.rs:21 | process_blob | bytes | keep: read-only `bytes`, process lifetime | `Blob<'static>` over `PEB.ActivationContextData`, immutable once published by CAS and never freed; parsed on every lookup, so a copy per call would cost **Done** (D689, `ae208b64`): guest-common `ptr::peb_activation_context`, shared with ntdll. |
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
10. **U10 memory, threads, pools, resources, activation contexts.** memory.rs, thread.rs, pool.rs, resource.rs, actctx.rs. Sites: 24 + 11 consts (MoveablePrefix 4 + 2 consts, MEMORYSTATUS(EX) 2 + 13 tuple offsets, MEMORY_BASIC_INFORMATION 1, ContextStart 3, PROCESSOR_NUMBER 3, WorkItem 2, RegisteredWait 9 consts, IMAGE_RESOURCE_DIR_STRING_U 1, ACTCTXW 5, ACTCTXA 1, compiled blob 2). Structs first: `MemoryStatus`, `MemoryStatusEx`, `MemoryBasicInformation` (replacing the layout module), `ProcessorNumber`, `ImageResourceDirStringU`, `ActCtxW`, `ActCtxA`; blob length from `crates/manifest`. Cases: k32_more (LocalLock, GlobalMemoryStatusEx, VirtualQuery), k32_pool, m9_tpio, m9_tpio_callbacks, k32_threads, m6_selfcheck, m9_actctx, k32_resources, m9_mui. **Its activation-context and thread rows are done** with §D unit 4 (D689, 2026-12-04): `ACTCTXW`, `ACTCTXA`, the compiled blob's two reads and the `PS_ATTRIBUTE_LIST` of `CreateRemoteThreadEx`. The `ContextStart` row is obsolete: D685 removed the trampoline. The memory, `PROCESSOR_NUMBER`, pool and resource rows stay open.
11. **U11 kernel32.** uilang.rs (EnumThunk 2, 1 false positive, 3 strides), resupdate.rs (1 stride, slice caller 270). Sites: 6 + 1 slice. Cases: m9_uilang, m9_resupdate, png_icons.
12. **U12 bcrypt ABI structs.** config.rs, kdf.rs, asym.rs, hash.rs. Sites: 22 (+ key.rs:547 copy). Structs first: `CryptContextConfig`, `CryptImageReg`, `CryptInterfaceReg`, `CryptProviderReg`, `BCryptBufferDesc`, `BCryptBuffer`, `BCryptMultiHashOperation`, `BCryptPssPaddingInfo`, `BCryptPqdsaPaddingInfo`, `BCryptOaepPaddingInfo`, `BCryptRsaKeyBlob`, `BCryptKeyDataBlobHeader`. Cases: m9_bcrypt_asym, m9_bcrypt_hash, m9_bcrypt_key, m9_bcrypt_object, m9_bcrypt_config, m9_bcrypt_router.
13. **U13 element-stride sweep**, in 3 or 4 commits by area, onto U1's wide-string reader and `GuestSlice`. Sites: 148 (kernelbase 130 + 3 pathcch false positives, bcrypt 13, advapi32 2). (a) string, nls, time, uilang, error, env: k32_nls21, k32_nls_basics21, k32_classification, k32_comparestringa, k32_collation21, k32_more. (b) file, fileops, find, volume, pathcch, module, file_version: k32_basics, k32_more, k32_file_version_subset, m9_delayload. (c) registry, registry_a, mui, resource, security, sync, tls, except, create, console, base, advapi32: m9_registry, k32_resources, k32_tlsthreads, k32_seh, m9_createprocess, m9_console. (d) bcrypt: the bcrypt cases.
14. **U14 kernelbase and kernel32 slice callers** (5 mutable, 10 read-only): owned `Vec<_, ProcessHeap>` for minwine's scratch and file buffers, copy-in for `create_path`, keep for `ansi.rs:36`, `string.rs:85`, `actctx.rs:21`. Cases: m9_actctx, m9_mui, m9_registry, k32_file_version_subset, k32_nls21, m9_resupdate.
15. **U15 bcrypt slice callers** (24 mutable, 21 read-only) and bcrypt `ptr::state`: SecretHeap `Vec` for secrets and answers, fills for wipes, the documented unsafe view for the five bulk cipher paths. Cases: the six m9_bcrypt cases; host tests in `crates/cng`.
16. **U16 (after every group's callers are gone):** remove `bytes_mut` and `u16_slice_mut` from `guest-common/src/ptr.rs`.

**Done (2026-12-04): units 2 to 11**, with part 2's pairs. One commit per
unit unless named: 2 `1080d245` (with the pipe FSCTL buffers on nt-layer's
side); 3 `e9ff2d8a`; 4 `2daa82e4` (`layout::file_rename_information`
retired, nt-layer's reader moved); 5 `5effabb8`; 6 `a7113d88`
(`layout::system_processor_information` retired, nt-layer's writer
moved); 7 `44550250`; 8 `b5f24b85` (with part 2's §H unit 9's
information classes; `create_path` reads through a `GuestSlice`); 9 D692
`ecf34666` and `9bccd055` (with part 2's §H unit 2: `screen_info`,
`read_header`, `input_header` and the `InputRecord` newtype retired); 10
`0ce8a888` (`layout::memory_basic_information` retired, runtime
`local.rs` moved; the pool rows were done by §D unit 10); 11 `6fda0913`.
What is left:
- **The create_process request** stays on its `cp::` constants, one
  definition already; typing it is part 2's §H unit 11 and needs a rule 8
  D entry (writer kernelbase `create.rs`, reader nt-abi
  `decode_create_process`, outputs written back by runtime `dispatch.rs`).
- **`SYSTEM_BASIC_INFORMATION`** reads in kernelbase `memory.rs` and
  `version.rs` (with nt-layer `info.rs`'s writer, §H unit 8), and the TEB,
  PEB and process-parameter reads (`process.rs`, `thread.rs`,
  `console.rs`), wait for part 2's structs; `WIN32_FIND_DATAA` in
  `find.rs` `to_ansi` and `KEY_NAME_INFORMATION` (`name_of`) have no
  struct yet. nt-layer's other registry classes (NAME, CACHED, FLAGS,
  VIRTUALIZATION, HANDLE_TAGS) still write `u32le`s; `hivefile.rs` and
  `security.rs` are format parsing (rule 12).
- **Element strides** (U13) and the slice callers of U14 and U15 are the
  rest of these files' `computed-address` findings.
- **Paths no case runs, migrated as plain fields pinned by literal
  asserts:** `CreateFile2`, `GlobalMemoryStatus` (non-Ex),
  `RegQueryMultipleValuesA`, `SetFileInformationByHandle`'s DOS-path
  rebuild, registry `nt_create`, `CreateConsoleScreenBuffer` and
  `DeviceIoControl` with a non-NULL `SECURITY_ATTRIBUTES` or `OVERLAPPED`.
  The console paths are reached only through m9_console's compiled-in
  probe and nt-layer's host tests.

**Done (2026-12-04): bcrypt's units 12, 13(d) and 15**, with part 2's
§G units 11 to 16 (cng). One commit each: §G 12 `7378091b` (cng gains
the nt-types dependency; `ObjectHead`, `AlgorithmObject`); §C 12 with §G
11 `04eee82b` (the BCrypt SDK structs, one definition in cng); §G 13
`d9fb1d86` (`ObjectHeader` 48, `CustomHeader`); §G 14 `5dde02c3`
(`CipherKey`, `KdfKey`, `AsymKey` — the size D618 keeps in `extra`, not
a second definition — and `Secret`); §G 15 `5f8ba2d6` (`Wrapper`,
`Forwarder`, `FunctionTable`; the router's 48/32 headers named as r3's
values); §G 16 `774e618a` (answers, config blocks and key blob headers
as `Plain` structs over bytes, rule 12); §C 15 `a9f71019` (the five
documented unsafe views in `ptr::in_place`, copies everywhere else,
`ptr::state` retired); §C 13(d) `2c7332ad`. bcrypt has no
`computed-address` finding left. Two program-visible changes, both only
on failure paths: some copies can return NO_MEMORY under out-of-memory,
and a CCM decryption whose AAD pointer faults now faults before the
in-place decryption. `bytes_mut` and `u16_slice_mut` keep callers in
kernelbase, ucrtbase, msvcrt and the audio DLLs (U14, E10, §F).

**Done (2026-12-05): units 13 and 14.** U13 `3240d3aa` and `6ae1bd73`
(every kernelbase file is on the deny list), the other guest DLLs'
strides `155a7bf4` and the icon directories as parsers `2a77df19`; U14
`19bd3708` (kernelbase links `alloc`, actctx and mui on `Vec<_,
ProcessHeap>`). guest-common `heap.rs` `HeapBlock::from_bytes`'s stride
(`155a7bf4`) has only audio callers, so only the audio cases cover it.
`ptr::bytes_mut` and `u16_slice_mut` keep callers in the audio DLLs only.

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
| ntdll/actctx.rs | `obj` | private | `ActCtxObject { magic, flags, refs, blob, len, owned }` in `Box<_, ProcessHeap>` | 7 | 0 | | The handle is the address; nobody outside ntdll reads it (grep `mwCX`). Keep SIZE 40. **Done** (D689, `a56c13bf`): `Box<ActCtxObject, ProcessHeap>`, 40 bytes. |
| ntdll/actctx.rs | `st` | abi | `ACTIVATION_CONTEXT_STACK` (phnt); not in layout | 5 | 0 | | Reached from `TEB.ActivationContextStackPointer` (layout::teb has the slot). **Done** (D689, `9b9b93a5`): `nt_types::abi::ActivationContextStack`. |
| ntdll/actctx.rs | `fr` | abi | `RTL_ACTIVATION_CONTEXT_STACK_FRAME` (phnt); not in layout | 4 | 0 | | `COOKIE` is a u64 at 0x10, where Windows has `ULONG Flags`. See Surprises. **Done** (D689, `9b9b93a5`): `RtlActivationContextStackFrame` in minwine's `Frame`; the cookie moved to 0x18 in D683. |
| ntdll/actctx.rs | query buffers (401–534) | abi | `ACTIVATION_CONTEXT_BASIC_INFORMATION`, `_RUN_LEVEL_INFORMATION`, `_COMPATIBILITY_INFORMATION`, `_DETAILED_INFORMATION` (64 B), `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION` (104 B); none in layout | 0 | 24 | | The offsets match the SDK. The 64/104-byte `ptr::fill` sizes are bare literals too. **Done** (D689, `0d729108`): whole-struct writes, explicit padding. |
| ntdll/actctx.rs | `fill_keyed` and the GUID lookup | abi | `ACTCTX_SECTION_KEYED_DATA` (winbase.h); not in layout | 0 | 12 | | The `cbSize >= 68/72` checks should become `offset_of!`. **Done** (D689, `0d729108`): field by field up to `cbSize`, thresholds from `offset_of!`. |
| ntdll/actctx.rs:93 | compiled-context header | shared | `manifest::blob` header (D313), total size at +8 | 0 | 1 | Host `crates/runtime/src/process.rs` writes it into `PEB.ActivationContextData`; ntdll and kernelbase `actctx.rs` read it. | Duplicates `manifest::blob`'s offset; use a `manifest::blob` const. **Done** (D689, `a56c13bf`): as the kernelbase row: `blob_total`, no `manifest::blob` const yet. |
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
| ntdll/thread.rs | `ATTRIBUTE_LIST_SIZE` | abi | `PS_ATTRIBUTE_LIST` with one `PS_ATTRIBUTE` (phnt); not in layout | 1 | 0 | | Built as `[u64; 5]` with `list[1]` (missed by grep). Host nt-layer reads it (NtCreateThreadEx). **Done** (D689, `ae208b64`): `PsAttributeList<1>`; the host reads `PsAttribute`. |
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
| ntdll/actctx.rs:94 | `blob_at` | `ptr::bytes` | `GuestSlice::to_vec_in` for `RtlCreateActivationContext`; unsafe view for the PEB blobs | Today it checks the program's data and then copies it, a TOCTOU window. Copying first and checking the copy closes it. The PEB default blobs are never freed, so a view is fine (documented). **Done** (D689, `a56c13bf`): the copy is a `HeapCopy`, checked after copying; the PEB blobs through `ptr::peb_activation_context`. |
| ntdll/actctx.rs:133 | `blob_of` | `ptr::bytes` → `Blob<'static>` | unsafe view (hot: every section lookup and query) | `'static` is false for `RtlCreateActivationContext` objects: a `release` on another thread frees the blob. Hold a reference (`add_ref`) for the view's life, and document it. **Done** (D689, `a56c13bf`): `ActCtxRef::blob` through ntdll's `ptr::held_blob`, tied to the held reference. |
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
   - **Done** (2026-12-04, D689): `c558c29e` (the D entry), `eb3d425a`, `9b9b93a5`, `a56c13bf`, `0d729108`, `ae208b64`, and the clean-up commit after them. What is left is in the area plan's status note.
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

**Done (2026-12-04): units 1 to 12.** One commit per unit unless named:
1 `2ad98b94`; 2 `7235dc42` (with part 2's §G unit 1, the PE header view
in `pe_core::image`); 3 `50b10a25`; 4 D689 and `eb3d425a` to `bc2e17f3`
(its own plan); 5 `e5b0f652`; 6 `61372aa3`; 7 `62fa9c09`, `a0fd6007`,
`2177b1cf`; 8 `14d50490` (coverage) and `422311c6`; 9 D690 and
`957dee08`; 10 D691 and `b4cb559a`, `07539a8b`, `1212d2ba`; 11
`43aa4f47`; 12 `a198abf7` (ntdll's callers only: 38 `bytes_mut` and 13
`u16_slice_mut` calls remain in other groups, for §C U16). What is left:
- **TEB, PEB and KUSD reads** in ntdll (`process.rs`, `sync.rs`,
  `heap.rs`, `except.rs`, `env.rs`, `actctx.rs`, `thread.rs`,
  `critsec.rs`) wait for the `Teb`, `Peb`, `RtlUserProcessParameters` and
  `KuserSharedData` structs (part 2's §I unit 6 and 8); those files are
  not on `check-lints`' deny list yet.
- **Part 2's §I unit 9** keeps `KiUserExceptionDispatcher`'s 0x4F0/0x590
  and the machine frame's +0x18 (`exception_frame`, `machine_frame`), and
  the `context`, `exception_record` and `xmm_save_area` layout modules
  (sys, kernelbase, user32, combase use them; their flag values stay).
- **Duplicates for other units:** the registry `KEY_*` fixed parts
  (nt-layer's writer; kernelbase `registry.rs` and bcrypt `config.rs`,
  `lib.rs` readers: §C U8 with §H); `MEMORY_BASIC_INFORMATION` (runtime
  `local.rs`, kernelbase `memory.rs`); `OSVERSIONINFOEXW` (kernelbase
  `version.rs`, §C U6; these three were done by §C U8, U10 and U6);
  msvcrt's heap-stream `FILE` offset 48 (group E);
  `RUNTIME_FUNCTION` read as `[u32; 3]` until §G unit 3.
- **Paths no case runs, migrated as plain fields:** the cleanup group's
  cancel callback (`TpObject.cancel_callback`), and kernelbase's
  `RegisteredWait.free_after` (a wait unregistered from its own
  callback). A check would have pinned minwine's own, unobserved rule.
- **Checks added for coverage**, each labelled as SDK/phnt layout and not
  a native observation: `teb_peb` 32 (PEB TLS bitmaps, re-recorded under
  Wine 11.23), `ntdll_selfcheck` (critical-section fields, TEB active
  frames), `m7_selfcheck` (context pointers, dynamic function tables).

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

**Done (2026-12-04): units E2 to E9.** One commit per unit unless named:
E2 `ce0edebd` (`crt::fileinfo::stat` keeps only the `st_mode` bits); E3
`99f3f208`; E4 `e4b7a891`; E5 `15230494`; E6 `4d418eb7`; E7 `0d4f623b`;
E8 `aff3ae07` (agreed with docs/abi.md's msvcp140 tables everywhere);
E9 `54e34895` (ucrtbase) and `0b2b112b` (msvcrt). The Ptd blocks, the
heap streams and the stream objects stay zeroed raw heap blocks reached
only through `GuestPtr` projections, with their sizes (624, 488, 96)
asserted; the `FALLBACK` and `_iob` statics are atomic words sized from
the structs. msvcrt and msvcp140 have no `computed-address` finding left.
What is left:
- **ucrtbase `math/polynomial_exports.rs`:** the `_dpoly`, `_fdpoly` and
  `_ldpoly` coefficient tables (4 strides) are held back: no case or test
  calls them (rule 13). The migration is written; it needs a
  self-checking case first (`math_control` is the closest model).
- **ucrtbase `aligned.rs`:** the 32-byte header before an aligned block
  (9 sites), a private struct no unit listed.
- **ucrtbase `process.rs`** builds `PROCESS_INFORMATION` as a `[u64; 3]`
  (no finding).
- **E10** (the slice callers) waits until every other group's are gone.

**Done (2026-12-05): E9's rest and E10.** `6eff0d31` adds the
self-checking `math_polynomial` case, then `dc647a65` types the `_dpoly`
tables; `195c8736` adds `crt_text_read`, then `15fc5a35` moves `read_raw`'s
text translation onto 4 KiB windows copied in and out (counts and bytes
unchanged; each window now lands as one copy, not byte by byte);
`849d5c81` makes `strftime` stream into the program's buffer;
`b20ed12c` puts ucrtbase's spawn scratch on owned `Vec`s (ucrtbase links
`alloc`). No guest file of group E has a finding left.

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

**Done (2026-12-04): units 2 and 3**, with unit 1's input structs and
part 2's §H units 6 and 5. Unit 2 `5f0ce3df` (DirectInput: the dinput.h
structs in `nt_types::abi::dinput`, used by dinput-core, nt-layer and
runtime; `MAX_RECORDS` once in `nt_types::window::dinput`); unit 3
`048ff275` (XInput and raw input in `nt_types::abi::xinput` and
`abi::rawinput`, used by xinput1_4, nt-layer and runtime). dinput-core's
object (32 bytes, A interface at +8) and factory (16) keep their heads
and sizes. m9_dinput fails as it did before step 7. What is left: unit 1's
audio structs and units 4 to 9 (winmm, mmdevapi, xaudio2_9), whose cases
play sound and wait for the user's go-ahead.

**Done (2026-12-05): unit 1's audio structs and units 4 to 9**, with part
2's §J 6–11 and §I 14 and 16 (audio cases run only under the
`audio-loopback` profile's own PipeWire instance). Unit 4 (winmm)
`5cace643` (test), `f8c66b9c` (mmsystem.h structs in `nt_types::abi`),
`d170a581` (COM calls through typed vtables in `abi::audioclient`,
`abi::mmdeviceapi`, `abi::ole`), `a90584d8` (the RIFF/WAVE parser walks
an in-memory image through `Image`, rule 12), `2acbc4a1`, `73a892f0`
(owners; `ptr::init`/`obj` gone). Units 5 to 7 (mmdevapi) `271f17e4`
(m9_wasapi_fixed covers SetClientProperties and the format blob),
`052bbfab`, `ec4962e5`, `8a645597`; object sizes and interface offsets
asserted, D507/D512/D516 fault orders kept; `08608a1f` moves the session
table to an owner and bounds `read_packet`'s view to a closure. Units 8
and 9 (xaudio2_9) `160073ce`, `5aa4fd3b`, `774a13f2`; the objects keep
their `HeapBlock` owners and atomic word accesses, the completion handler
its deliberate leak. Nothing is left in group F.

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

---

# Part 2: hand-written layouts in `crates/` (2026-12-03)

Part 1 inventoried `guest-dlls/` only. It therefore missed layouts whose
offsets are defined in a crate under `crates/`, such as bcrypt's provider
router wrapper (80 bytes, its handle held by the program) and its 16-byte
forwarder: `crates/cng/src/router.rs` defines them as `pub mod wrapper`
and `pub mod forwarder`, and `guest-dlls/bcrypt/src/router.rs` writes and
reads them field by field. Part 2 audits every crate under `crates/` the
same way, so that no layout written by hand is left outside step 7.

## P2.1 Method

Same inputs as part 1 (§1, §6), with `crates/%` in place of
`guest-dlls/%`, at 554196cf. Four agents audited four groups, using the
codegraph tools, and wrote §§G–J. Part 1's classes apply, with two
additions:
- **Byte-buffer layouts.** A structure read or written by offset in a
  `[u8]`, such as `u32::from_le_bytes(b[8..12])`, `b[o..o + 4]
  .copy_from_slice(..)` or `put(out, off, v)`, or built by
  `extend_from_slice` in field order. Host crates reach guest memory this
  way: input arrives as bytes the gateway copied, and answers leave as a
  `Vec<u8>`. The literal grep cannot see these forms, so each group
  searched for them and counts them separately, one per structure.
- **format:** a file or wire format parsed from bytes that never lives in
  guest memory as a struct: PE files, fonts, registry hives, manifests,
  image formats. Each is listed with the parser that owns it.

**Checks.** Each section's counts add up to its inputs, and the sections
say so. Three findings that change rulings were spot-checked against the
code:
- `XAUDIO2_BUFFER.pContext` is at 36 (`crates/xaudio2/src/layout.rs`), so
  the layout is packed;
- runtime `imm.rs` `write_block` writes the `INPUTCONTEXT` that nt-layer
  builds;
- runtime `focus.rs` serves the property list that user32 reads.

## P2.2 Totals

| group | crates | consts | value | abi | private | shared | format | literal sites | byte-buffer layouts | units |
|---|---|---|---|---|---|---|---|---|---|---|
| G | cng, crt, rtl, manifest, com, controls, gdi, shell, text, keyboard, display, registry, heap-core, pe, pe-core, platform | 1,085 | 886 | 61 | 88 | 28 | 22 | 71 | 71 | 25 |
| H | nt-layer | 979 | 713 | 25 | 238 | 2 | 1 | 105 | 47 (+ 7 format parsers) | 13 |
| I | runtime, sys, loader, gateway, nt-abi, guest-mem, cli | 559 | 502 | 34 | 19 | 0 | 4 | 137 | 107 | 17 |
| J | xaudio2, wasapi, winmm, nt-types | 2,148 | 1,488 | 581 | 2 | 77 | 0 | 0 | 26 | 11 |
| **total** | | **4,771** | **3,589** | **701** | **347** | **107** | **27** | **313** | **251** | **66** |

- **The const columns** add up to 4,771, the inventory's total, and the
  literal column to 313, the grep's.
- **`nt_types::layout`'s 509 constants** are in group J's row, classed by
  module as §D describes them: 389 abi, 31 shared, 1 private, 88 value.
  Part 1 described those modules but did not count them.
- **The host's literal sites are mostly tests.** All 105 of nt-layer's and
  129 of group I's 137 are in host tests. Production host code uses
  byte-buffer layouts, so for groups H and I the byte-buffer column is the
  real measure.
- **Five layouts already have a `#[repr(C)]` struct in `nt_types`:**
  `RawCall`, `UnicodeString`, `AnsiString`, `ObjectAttributes` and
  `IoStatusBlock`. nt-abi decodes the last four from bytes with `layout`
  constants anyway (§I).

## P2.3 Changes to part 1's rulings, and new ones

**Settled by D688** (2026-12-03), which also decides where the audio
formats live (`nt-types`).

**Ruling 5, corrected: packed SDK structures.** Every SDK header behind
the audio layouts is `#pragma pack(1)`: XAudio2, XAPO, X3DAudio,
`mmreg.h` and `mmsystem.h`. A plain `#[repr(C)]` would move fields. For
example, `XAUDIO2_BUFFER.pContext` would go from 36 to 40, `MIDIHDR`
from 112 to 120 and `WAVEFORMATEX` from 18 to 20. These get
`#[repr(C, packed)]`, read and written only by unaligned projection, and
their asserts are written from today's constants, not derived from the new
struct (§J).

**Ruling 5, extended: one definition for both sides.** A layout that a
guest DLL writes and a host crate reads, or the reverse, gets one
`#[repr(C)]` definition both use, in `nt_types` or in a crate both depend
on. Today several are defined twice:
- the op-114 audio records: runtime `audio.rs` writes them and wasapi
  reads them, each at its own literals, and only the sizes are
  cross-checked;
- the window call envelope: nine guest `call_e` wrappers each declare it as
  `[u64; 12]`;
- the console input header: kernelbase sends it as a `[u64; 2]`;
- the registry `KEY_*` information classes: nt-layer writes them in field
  order, kernelbase reads them by 23 literals;
- dinput's `INSTANCE_W`, `OBJECT_W` and `CAPS`, in nt-layer and in
  dinput-core;
- `WAVEFORMATEX(TENSIBLE)`, parsed in five places (wasapi, winmm, xaudio2
  twice, xaudio2_9);
- PE headers, read by hand in `crt::cxxeh`, `rtl::delayload` and
  `pe-core`.

**The audio crates have no dependencies today.** Whether they take an
`nt-types` dependency or wasapi owns the audio formats is a decision for
the step 7 D entry, and §J units 6 and 7 wait on it.

**Ruling 8, corrected.**
- **The IMM block.** imm32 only allocates and frees the 608-byte block.
  nt-layer builds the `INPUTCONTEXT` (`Context::input_context`), runtime
  `imm.rs` `write_block` writes it and four sub-block headers, and the
  program and imm32 read it. The D entry names the host as writer. imm32's
  `BLOCK_SIZE = 608` and `LOGFONTW = 92` become shared constants.
- **The property list and HWND arrays.** runtime `focus.rs` writes them and
  user32 reads them (`props.rs` `enum_props`, `lib.rs` `listed`). That is
  the reverse of part 1's wording. The HWND arrays are plain `u64` strides
  and need no struct.
- **The APC record:** confirmed.
- **The activation-context blob (D313, D319):** add combase's `guid.rs` and
  `activate.rs` to the readers. The writers are the runtime and kernelbase.
- **New shared layouts that need a D entry naming their reader:**
  - the op-114 audio records (endpoint 560, notification 48, OPEN 24,
    STATUS 136, the ENDPOINTS page header);
  - the window call envelope, the window result and the window record;
  - the fail-closed thunk stub, whose machine code hard-codes `RawCall`'s
    offsets (`rsp+0x20/0x24/0x28`, 15 qwords): it gets `offset_of!` and
    asserts;
  - the KUSD `MINWINE_QPC` seqlock;
  - the user32 bridge records;
  - nt-layer's four regions shared between processes (console record,
    process family, share table, pipe lock files).

**Ruling 9 (new): host crates get the same typed access.**
`guest_mem::GuestPtr<T>` gains `field!` projection, and `GuestMemoryExt`
gains `read_pod`/`write_pod` for `#[repr(C)]` plain types. Byte buffers
gain a view trait (`as_bytes`, `read_from(&[u8]) -> Option<T>`) and
`Output::of<T>`. This mirrors guest-common's API, so host code stops
building structures with `put32` and `copy_from_slice`. Groups H and I
both propose it as their first unit (§H unit 1, §I unit 1). It is one
unit.

**Ruling 10 (new): ordered and partial writes stay field writes.**
- **Fixed-order stores.** Some fields are separate atomic stores in a fixed
  order, which another thread relies on:
  - the KUSD time fields (High2, Low, High1);
  - the `MINWINE_QPC` seqlock;
  - the inverted function table's epoch;
  - the bcrypt router's tag (written last, cleared first);
  - pool and activation-context tags.

  A struct gives them their offsets through `offset_of!`. They are never
  written as a whole struct.
- **Deliberately partial writes.** Some writes cover only part of a
  structure:
  - `WNDCLASSEXW` is written around `cbSize` and `lpszClassName`;
  - `DISPLAY_DEVICE` gets only `cb` bytes;
  - the DIB-prepare record gets only its flags on refusal;
  - `ACTCTX_SECTION_KEYED_DATA` is written up to `cbSize`.

  These keep their byte ranges, as `docs/plans/guest-rust-idioms-step7-actctx.md`
  §3.1 already sets out for the activation-context structs.

**Ruling 11 (new): regions shared between processes.** Each of nt-layer's
four regions checks only a magic and a version. Its struct keeps every
offset exactly, or the change bumps `VERSION`, and it asserts what is
embedded in it: for example, the console record's 64-byte robust mutex at
offset 64 (`sys::shm`).

**Ruling 12 (new): `format` layouts are parsers, not step 7 structs.**
They are parsed from untrusted bytes with bounds checks. They become parser
structs that own those checks (one per format), not `#[repr(C)]` views.
They are listed so that duplicates, such as the PE headers above or
`BITMAPINFOHEADER` in `crates/gdi` and nt-layer `cursors.rs`, are removed
in the same pass. They are not a prerequisite for the rest of step 7.

**§C gap.** `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` has no row in §C: its
offsets live only in `cng::aead::info`. §G lists it, under its bcrypt
unit.

## P2.4 Order of work, with part 1's §5

1. **Foundations,** before part 1's §5 step 1 is finished:
   - **host typed access:** ruling 9, §H unit 1 and §I unit 1, one unit;
   - **the shared definitions:** the `nt_types::abi` structs that both
     sides will use (ruling 5, extended);
   - **packed-struct support:** projection and asserts, for ruling 5's
     packed headers.
2. **Pairs that land together.** When a layout is written on one side and
   read on the other, both sides change in one commit:
   - §H unit 2 (console requests) with §C U9;
   - §H's registry unit with §C U8;
   - §I unit 5 (the window envelope) with the user32 units of §A;
   - §I unit 4 (the APC record) with ntdll (§D);
   - §G's bcrypt units, the router wrapper and forwarder included, with §C
     U12 and U15.
3. **Host-only units** (§I units 6 to 9, nt-layer's regions, §G's rtl
   heap and PE header view) can run in parallel with part 1's §5 steps 2
   and 3. They change no guest DLL, and host tests cover them.
4. **Audio last,** as in part 1: §J units 6 to 11 and §I's audio records,
   after the dependency decision above. Running the audio cases needs the
   user's go-ahead each time.
5. **Format parsers** (ruling 12): whenever convenient, and never mixed
   into a layout commit.

The group sections follow, as their audits wrote them. Their inputs
(`constants.json`, `literal_sites.txt`) are the §6 outputs filtered to the
group's crates.


## G. Group G: cng, crt, rtl, manifest, com, controls, gdi, shell, text, keyboard, display, registry, heap-core, pe, pe-core, platform

Who uses each crate (Cargo.toml): guest-only: cng (bcrypt), crt (the CRTs, vcruntime-eh, kernelbase, ntdll, guest-common), com (combase, ole32, oleaut32, dinput-core), heap-core (guest-common), shell (kernelbase, shell32, shcore; plus cli). Guest and host: rtl (ntdll, kernelbase, combase, advapi32, ucrtbase; nt-layer, loader, registry, manifest), manifest (ntdll, kernelbase, combase, comctl32; runtime, cli), controls (user32, comctl32, uxtheme, dwmapi; nt-layer, runtime), pe-core (kernel32, kernelbase; pe). Host-only: gdi, display, keyboard (nt-layer, runtime), text, platform (runtime), pe (nt-layer, loader, runtime, cli), registry (nt-layer, gateway, cli).

### Summary
| crate | value consts | abi consts | private consts | shared consts | format consts | literal-offset sites | byte-buffer layouts |
|---|---|---|---|---|---|---|---|
| cng | 217 | 21 | 59 | 0 | 2 | 0 | 24 |
| crt | 156 | 15 | 1 | 9 | 0 | 29 (abi 29) | 3 |
| rtl | 108 | 15 | 16 | 0 | 8 | 42 (abi 11, private 25, format 4, value 2) | 5 |
| manifest | 17 | 0 | 0 | 18 | 0 | 0 | 2 |
| com | 63 | 1 | 0 | 1 | 3 | 0 | 3 |
| controls | 101 | 2 | 1 | 0 | 0 | 0 | 2 |
| gdi | 62 | 0 | 0 | 0 | 0 | 0 | 8 |
| shell | 44 | 6 | 0 | 0 | 0 | 0 | 1 |
| text | 4 | 1 | 0 | 0 | 0 | 0 | 8 |
| keyboard | 16 | 0 | 0 | 0 | 0 | 0 | 0 |
| display | 25 | 0 | 0 | 0 | 0 | 0 | 4 |
| registry | 24 | 0 | 10 | 0 | 4 | 0 | 4 |
| heap-core | 2 | 0 | 1 | 0 | 0 | 0 | 0 |
| pe | 19 | 0 | 0 | 0 | 5 | 0 | 3 |
| pe-core | 6 | 0 | 0 | 0 | 0 | 0 | 2 |
| platform | 22 | 0 | 0 | 0 | 0 | 0 | 2 |
| **total** | **886** | **61** | **88** | **28** | **22** | **71** (abi 40, private 25, format 4, value 2) | **71** |

The counts add up. Constants: 886 + 61 + 88 + 28 + 22 = 1,085, the `constants.json` total. Literal sites: 40 + 25 + 4 + 2 = 71, the `literal_sites.txt` line count.

- **The value literal sites.** `delayload.rs:281` is an element stride (`int + 8 * i`). `except.rs:368` is a false positive: the `+ 1` is in the value, and the address uses `d::SCOPE_INDEX`.
- **The format literal sites.** `unwind.rs:603, 613, 643, 644` decode x64 epilog instruction bytes (`p + 1`, `p + 3`). They are not a structure.
- **What the byte-buffer layouts are.** They are structures read or written by offset in a `[u8]`: `from_le_bytes(b[o..o+4])`, `put(out, o, …)`, `rd(b, o)`, or a `Words` trait. The grep cannot see these. Each row below counts once per structure; the lists of Windows types in a row are counted individually.
- **What the value consts are.** Status/HRESULT/Win32 error codes, flags and styles, magic tag values, limits, register and slot indices, test addresses. Duplicates to clean up, none of them layouts:
  - `INTERNAL_ERROR` is defined 4 times in cng (`asym/{composite,ecc,fips186,rsa}.rs`) beside `cng::status`;
  - `REG_*` types are defined in `cng::config`, `cng::fips` and `registry::seed`;
  - `STATUS_FLOAT_*` appears in both `crt::math::except_support` and `crt::math::fpieee`;
  - `CONST`/`VOLATILE`/`UNALIGNED` appear in both `crt::cxxeh::mod` and `crt::cxxeh::throw`;
  - `S_OK`, `E_*` appear in both `com::hr` and `shell::hr`;
  - kdf buffer types appear in both `cng::kdf` and `cng::asym::secret`.

### Layouts
| file | module or struct | class | Windows type, or proposed Rust struct, and where it lives | consts | literal sites | readers and writers (shared) / parser (format) | notes |
|---|---|---|---|---|---|---|---|
| cng/src/router.rs | `wrapper` (80 B) | private (program holds the handle) | `#[repr(C)] Wrapper { tag: u32, kind: u32, iface: u32, version: u32, table: u64, handle: u64, module: u64, parent: u64, block: u64, alg: u64, children: u32, _pad: u32, forward: u64 }`, size assert 80, in cng | 13 | 0 | bcrypt `router.rs` only (30 sites: `new_wrapper`, `read_wrapper`, `free_wrapper`, `destroy`, `release`, `make`) | process-heap `SecretBlock`. The tag is written last and cleared first by CAS (`destroy`). `children` is updated by CAS loop (`update_u32`). Ruling 1: a `GuestPtr<Wrapper>` projection, never a reference. `CLOSED` is a bit of `children` (value) |
| cng/src/router.rs | `forwarder` (16 B) | private, in the program's buffer | `#[repr(C)] Forwarder { tag: u32, _pad: u32, wrapper: u64 }`, size assert 16, in cng | 3 | 0 | bcrypt `router.rs` (4 sites: `of`, `make`, `destroy`) | It lives in the header of the caller's object buffer, which the program holds as the handle. Nothing asserts `forwarder::SIZE <= buffers(iface).header` (literals 48/32) |
| cng/src/router.rs | `entry_offset`, `version` | abi | `BCRYPT_*_FUNCTION_TABLE` (`bcrypt_provider.h`): `BCRYPT_INTERFACE_VERSION` + pad, then one pointer per entry | 0 | 0 | read from the third-party provider's image (`Routed::entry` → `ptr::read_u64`) | not in nt_types. A `#[repr(C)] FunctionTable { version: u32, _pad: u32, entries: [u64; N] }` per interface, or keep `entry_offset` with an assert |
| cng/src/lib.rs | `object` | private | `#[repr(C)] AlgorithmObject { tag, alg, flags, mode, message_block, effective_key: u32, curve: u32, _pad: u32 }`, size assert 32 | 8 | 0 | bcrypt `lib.rs` (19 sites) | process-heap block, the algorithm handle. Each field is a whole word, so a racing SetProperty is seen whole (D576 item 4): keep atomics |
| cng/src/hash.rs | `HEADER`, `field` (48 B header of hash, multi-hash, KDF-key, cipher-key and asym-key objects) | private, in the program's buffer | `#[repr(C)] ObjectHeader { tag, kind, alg, flags, busy, used: u32, provider: u64, block: u64, count: u32, extra: u32 }`, size assert 48 | 12 | 0 | bcrypt `hash.rs` 61, `kdf.rs` 40, `asym.rs` 37, `key.rs` 25, `lib.rs` 1 (`BusyWord::lock(h + field::BUSY)`) | the caller's buffer (`Place::Caller`) or a heap block. `busy` is D581 item 8's lock word. Ruling 1 applies. The header size is observable through `ObjectLength − HASH_SLACK/KEY_SLACK` |
| cng/src/hash.rs | `custom` (CSHAKE/KMAC key, N, S) | private | `#[repr(C)] CustomHeader { key_len: u32, n_len: u32, s_len: u32, _r: u32 }` plus a tail | 4 | 0 | bcrypt `hash.rs` (8) | the program does not hold this process-heap block. It is built as bytes by `custom::header` and parsed by `custom::parts` (byte-buffer) |
| cng/src/cipher.rs | `layout`, `MAX_KEY` | private, in the program's buffer | `#[repr(C)] CipherKey { head: ObjectHeader, mode, segment, effective, unit: u32, iv: [u8; 16], key: [u8; 64], rc4: [u8; 258] }`, asserts `iv` 64, `key` 80, `rc4` 144 | 8 | 0 | bcrypt `key.rs` (21) | `rc4` is reached through bcrypt's `ptr::state` (unbounded `&mut`, group C) |
| cng/src/kdf.rs | `key` | private, in the program's buffer | `#[repr(C)] KdfKey { head, prk_len: u32, _r: [u8; 12], prk: [u8; 64] }`, const assert `USED <= 702 − KEY_SLACK` (already there) | 3 | 0 | bcrypt `kdf.rs` (8) | |
| cng/src/asym/mod.rs | `layout` | private | `#[repr(C)] AsymKey { head, state, bits, curve, flags: u32 }`, size 64 | 5 | 0 | bcrypt `asym.rs` (12) | always a process heap block, wiped whole |
| cng/src/asym/secret.rs | `layout` | private | `#[repr(C)] Secret { head, z: [u8; 512] }`, size 560 | 3 | 0 | bcrypt `asym.rs` (5) | |
| cng/src/aead.rs | `info` | abi | `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` (88 B) | 14 | 0 | bcrypt `key.rs::read_info` (10 `f::` reads) | not in nt_types, and the first audit's §C missed it (the offsets live in cng). Struct in cng, which bcrypt already uses |
| cng/src/kdf.rs | `BUFFER_SIZE` | abi | `BCryptBuffer` / `BCryptBufferDesc` (16 B each) | 1 | 0 | bcrypt `kdf.rs:198`, `asym.rs:1291` strides | §C lists the same struct's 7 literal sites in bcrypt: one struct in cng serves both |
| cng/src/hash.rs | `OPERATION_SIZE` | abi | `BCRYPT_MULTI_HASH_OPERATION` (24 B) | 1 | 0 | bcrypt `hash.rs:711` stride | §C's `hash.rs:712` literal is this struct's field |
| cng/src/key.rs | `KEY_DATA_HEADER`, `key_data_header` | abi | `BCRYPT_KEY_DATA_BLOB_HEADER` (12 B) | 1 | 0 | bcrypt `key.rs` (4) | byte-buffer. §C notes that `key.rs:547` reads past it by a literal |
| cng/src/asym/{rsa,dh,pq}.rs | `HEADER`, `PARAM_HEADER` | abi | `BCRYPT_RSAKEY_BLOB` (24), `BCRYPT_DH_KEY_BLOB` (8), `BCRYPT_DH_PARAMETER_HEADER` (12), `BCRYPT_PQDSA_KEY_BLOB`/`BCRYPT_MLKEM_KEY_BLOB` (12) | 4 | 0 | parsed and built as bytes in cng (`word(b, i)`, `extend_from_slice`) | blobs with variable tails: header parser structs over `&[u8]`, not `#[repr(C)]` views of guest memory |
| cng/src/asym/{dsa,ecc,composite,capi}.rs | blob builders and readers | abi (byte-buffer) | `BCRYPT_DSA_KEY_BLOB`(`_V2`), `BCRYPT_DSA_PARAMETER_HEADER`(`_V2`), `BCRYPT_ECCKEY_BLOB`, composite ML-DSA/ML-KEM blob, CAPI `BLOBHEADER`+`RSAPUBKEY`/`DHPUBKEY_VER3`/`DSSPUBKEY`(`_VER3`)+`DSSSEED` | 0 | 0 | cng only | header parser structs. The magics are values |
| cng/src/state.rs | `set_params` | abi (byte-buffer) | `BCRYPT_ECC_PARAMETER_HEADER` (28 B, words by index) | 0 | 0 | cng | |
| cng/src/prop.rs | `Answer::write` | abi (byte-buffer) | `BCRYPT_KEY_LENGTHS_STRUCT`, `BCRYPT_MULTI_OBJECT_LENGTH_STRUCT`, `BCRYPT_ECC_CURVE_NAMES` (+ pointer array at 16), `BCRYPT_OID_LIST` + `BCRYPT_OID` (16 B) | 0 | 0 | cng builds the bytes; bcrypt copies them to the program's buffer | self-relative pointers are built at `base`. `to_bytes` structs |
| cng/src/open.rs | enum answers | abi (byte-buffer) | `BCRYPT_ALGORITHM_IDENTIFIER` (16 B array), `BCRYPT_PROVIDER_NAME` | 0 | 0 | cng → bcrypt copy | |
| cng/src/config/block.rs | `Block`, `B` | abi (byte-buffer) | `CRYPT_CONTEXTS`/`_FUNCTIONS`/`_FUNCTION_PROVIDERS`/`CRYPT_PROVIDERS`, `CRYPT_CONTEXT(_FUNCTION)_CONFIG`, `CRYPT_PROVIDER_REFS`/`_REF`/`CRYPT_IMAGE_REF`, `CRYPT_PROVIDER_REG`/`CRYPT_IMAGE_REG`/`CRYPT_INTERFACE_REG` | 0 | 0 | cng builds the blocks with pointer fix-ups; bcrypt `config.rs` writes them | the `constant::*` second words are values. Keep the builder and give each record a `to_bytes` struct |
| cng/src/cipher.rs | `OPAQUE_MAGIC`, `OPAQUE_HEADER`, `put32`/`get32` | format | `BCRYPT_OPAQUE_KEY_BLOB` "KSSM" (Windows-internal, from r1/r2) | 2 | 0 | cng `opaque_parse`/`opaque_write` | parser struct |
| cng/src/config/mod.rs | registry values | format | `REG_MULTI_SZ`/`REG_DWORD` encodings | 0 | 0 | cng `get_list`/`put_list`/`decode_dword` | already typed (`Vec<W>`) |
| crt/src/cxxeh/chain.rs | `field`, `SIZE` | shared | `#[repr(C)] CatchRecord { next, target, state, record, previous, previous_context, status, object: u64 }`, size 64, in crt | 9 | 0 | vcruntime140 and vcruntime140_1, both through `vcruntime-eh/src/eh.rs` (17 sites: `push`, `pop`, the record fill at 366–372, status at 387, 408, 411) and crt `chain.rs` (10) | the records sit in the consolidation callback's stack frame. The head is the thread block +16, which vcruntime140_1 finds through `__current_exception()` (D168, `docs/abi.md`). I confirm ruling 8's D168 item; its D entry should name `CatchRecord` |
| crt/src/cxxeh/fh3.rs | FH3 tables | abi | `FuncInfo` (magic 0, maxState 4, pUnwindMap 8, nTryBlocks 12, …, EHFlags 36), `UnwindMapEntry`, `TryBlockMapEntry` (20), `HandlerType` (20), `IPtoStateMapEntry` (8) (MSVC `ehdata.h`) | 0 | 14 | read from the program's image through `Memory` | not in nt_types. `#[repr(C)]` structs in `crt::abi` (ruling 5). The Rust `FuncInfo`/`TryBlock` already exist as decoded values |
| crt/src/cxxeh/throw.rs | throw tables | abi | `ThrowInfo`, `CatchableTypeArray`, `CatchableType` (28), `PMD`, `TypeDescriptor` (name at 16) | 0 | 8 | program image | `crt::abi` |
| crt/src/cxxeh/mod.rs | `Image::new`, sections | abi | `IMAGE_DOS_HEADER.e_lfanew`, `IMAGE_NT_HEADERS64` (Signature, `FileHeader.NumberOfSections`/`SizeOfOptionalHeader`, `OptionalHeader.Magic`/`SizeOfImage`), `IMAGE_SECTION_HEADER` | 0 | 7 | program image | the same reads are hand-written in rtl `delayload.rs` and pe-core `resource_file.rs` too (see Surprises) |
| crt/src/fileinfo.rs | `stat` | abi | `struct _stat64` (56 B) | 9 | 0 | ucrtbase `files.rs` (22), `fsops.rs` (3); msvcrt `files.rs` (13), `lowio.rs` (14) | `crt::abi::Stat64`. §E's msvcrt duplicate goes away |
| crt/src/math/fpieee.rs | `RECORD_SIZE`, `OPERAND1/2`, `RESULT`, `VALUE_FLAGS`, `put32`/`put_value` | abi (byte-buffer) | `_FPIEEE_RECORD` (112 B) | 5 | 0 | crt builds a `[u8; 112]`; ucrtbase `_fpieee_flt` hands it to the program's handler | `crt::abi` with bitfield accessors |
| crt/src/calendar.rs | `TZI_LEN`, `tzi_i32`/`tzi_u16` | abi (byte-buffer) | `TIME_ZONE_INFORMATION` (172 B) | 1 | 0 | ucrtbase/msvcrt time | group C needs the same struct (kernelbase `time.rs` bias at 84): `nt_types::abi` |
| crt/src/fdinherit.rs | `encode`, `Table` | abi (byte-buffer) | the MSVC CRT `lpReserved2` file table: `u32` count, `u8` flags[n], `u64` handles[n], unaligned (64 entries = 580 B) | 0 | 0 | ucrtbase/msvcrt spawn writes it; the child's CRT reads it (the runtime passes it through) | packed and unaligned, so a parser struct, not `#[repr(C)]`. Its limits are values |
| crt/src/aligned.rs | `HEADER` | private | UCRT aligned-allocation header (32 B, D181) | 1 | 0 | ucrtbase `aligned.rs` (3) | only the size is modelled here. The fields are in ucrtbase (§E) |
| rtl/src/heap.rs | `H_*`, `FIRST_BLOCK`, `HEADER`, `SEGMENT_HEADER`, `LARGE_HEADER` | private (ntdll) | `#[repr(C)] HeapHeader { magic, flags, segments, bump, committed, segment_end, large, first_used: u64, lock: [u64; 2], free: [u64; 101], layout: u64 }`; `BlockHeader { size: u64, tag: u64 }` (16); `SegmentHeader { next, size, carved, _r }` (32); `LargeHeader { next, prev, reservation, _r }` (32) | 16 | 25 | ntdll `heap.rs` (and every caller of `RtlAllocateHeap`) | these sit in program-visible memory, and the heap handle is the header's address. Ruling 3: assert the block header at 16 and keep `FIRST_BLOCK`. The segment and large-header fields have no consts today: the literals `+8`/`+16` are their only definition |
| rtl/src/unwind.rs | `RuntimeFunction` (`SIZE`, `read`) | abi | `RUNTIME_FUNCTION` / `IMAGE_RUNTIME_FUNCTION_ENTRY` (12 B) | 1 | 2 | ntdll, the host via rtl | already a Rust struct read field by field: make it `#[repr(C)]`. Not in nt_types (the dynamic table in `layout::inverted_function_table` is a different struct) |
| rtl/src/unwind.rs | `Context` (`bytes: [u8; cx::SIZE]`), `u16_at`/`u64_at` | abi (byte-buffer) | `CONTEXT` | 0 | 0 | ntdll, kernelbase, the host | uses `nt_types::layout::context` and migrates with §D's context struct |
| rtl/src/unwind.rs | `virtual_unwind` head bytes, codes | abi (byte-buffer) | `UNWIND_INFO` (version/flags, prolog size, code count, frame register) + `UNWIND_CODE[]` | 0 | 0 | rtl | a small `#[repr(C)] UnwindInfoHeader` |
| rtl/src/unwind.rs:603–644 | epilog check | format | x64 instruction bytes | 0 | 4 | rtl `in_epilog` | not a struct. It stays bounded byte reads |
| rtl/src/except.rs:329 | scope table | abi | `SCOPE_TABLE_AMD64` entry (16 B: Begin, End, Handler, Target) | 0 | 1 | ntdll `__C_specific_handler` | `except.rs:368` (false positive) uses `layout::dispatcher_context`, which §D covers |
| rtl/src/delayload.rs | `Descriptor::read`, `descriptors` | abi | `IMAGE_DELAYLOAD_DESCRIPTOR` (32 B) and `IMAGE_DOS_HEADER`/`IMAGE_NT_HEADERS64` (`OptionalHeader.Magic` at 24, `NumberOfRvaAndSizes` 24+108, `DataDirectory` 24+112) | 1 | 8 | ntdll `__delayLoadHelper2`/`ResolveDelayLoadedAPI` | `Descriptor` is a Rust struct read by index `f(i)`. 1 more site is a stride |
| rtl/src/delayload.rs | `Info::to_bytes`, `INFO_SIZE` | abi (byte-buffer) | `DELAYLOAD_INFO` (72 B) | 1 | 0 | ntdll passes it to the program's failure hook | `#[repr(C)]` with a size assert |
| rtl/src/mui.rs | `INFO_SIZE`, `INFO_BUFFER`, `info` | abi | `FILEMUIINFO` (80 B fixed, buffer at 72) | 12 | 0 | rtl computes a `Write` list; kernelbase `mui.rs` applies it to the program's buffer | `#[repr(C)] FileMuiInfo`, nt_types::abi or rtl |
| rtl/src/mui.rs | `SIGNATURE`, `HEADER`, `PAIR_*`, `Config::parse` | format | `RT_MUI` resource configuration (0x88 header, offset/size pairs) | 8 | 0 | `Config` (checked parser over `&[u8]`); users ntdll `resource.rs` (25), kernelbase | already a checked parser. Its offsets could become a parser struct |
| manifest/src/blob.rs | `MAGIC`…`HEADER`, `S_*`, `*_SIZE`, `Blob`, `rd` | shared | minwine's compiled activation context (D313): header, 8 section tables, records (assembly 48, compat 32, setting 24, run level 8, keyed 20, COM 40) | 18 | 0 | **writers**: `manifest::compile`, run by runtime `actctx.rs` (process default context, written to `PEB.ActivationContextData`) and by kernelbase `actctx.rs` (`CreateActCtx`). **readers**: ntdll `actctx.rs`, combase `guid.rs` and `activate.rs`, comctl32 `lib.rs`, kernelbase `actctx.rs` (`a + 8`), runtime `actctx.rs` | already one definition behind a bounds-checked parser. Target: record structs with `from_bytes`/`to_bytes` used by both `Blob` and `compile` (today the writer's `e + 24` and the reader's `rd(b, e + 8 * k)` are separate literal sets). I confirm ruling 8's D313/D319 item; add the combase readers |
| com/src/bstr.rs | `HEADER` | shared | BSTR block: 16-aligned, padding and `u32` byte length before the string (the length prefix is abi) | 1 | 0 | combase `errorinfo.rs`, oleaut32 `bstr.rs`/`lib.rs`/`variant.rs`/`safearray.rs` (D321) | `#[repr(C)] BstrHead { _pad: u32, len: u32 }` in com. I confirm ruling 8's D321 item |
| com/src/propvariant.rs | `SIZE` | abi | `PROPVARIANT` (24 B) | 1 | 0 | combase `propvariant.rs`, ole32 | ruling 5 puts it in `nt_types::abi` |
| com/src/variant.rs | value decode/encode | abi (byte-buffer) | the 8-byte VARIANT/PROPVARIANT data union | 0 | 0 | oleaut32 `variant.rs` | moves with PROPVARIANT/VARIANT |
| com/src/objref.rs | `SIGNATURE`, `OBJREF_STANDARD`, `SIZE`, `encode`/`decode` | format | `OBJREF` + `STDOBJREF` + `DUALSTRINGARRAY` marshal data (68 B, stream bytes) | 3 | 0 | `objref::{encode,decode}`; combase `marshal.rs` (20) | parser struct |
| com/src/guid.rs | `parse` → bytes | abi (byte-buffer) | `GUID` | 0 | 0 | combase, ole32 | one GUID type (see Surprises) |
| controls/src/theme.rs | `ANIMATION_PARAMS_SIZE`, `PAINT_PARAMS_SIZE` | abi | `BP_ANIMATIONPARAMS` (16), `BP_PAINTPARAMS` (24) | 2 | 0 | uxtheme | structs in controls |
| controls/src/dialog.rs | `header`, items (`Words::word/dword` at literal offsets) | abi (byte-buffer) | `DLGTEMPLATE`/`DLGTEMPLATEEX`, `DLGITEMTEMPLATE`/`DLGITEMTEMPLATEEX` | 0 | 0 | user32 dialog creation, via `Words` over guest memory | variable-length (names, ordinals, font): a parser struct. About 15 `t.word(at + n)` sites that the grep misses |
| controls/src/edit.rs | `WORDS`, `to_words`/`from_words` | private | `State` kept as 40 words (37 used) by user32 | 1 | 0 | user32 `edit.rs` (`State::from_words`, store loop) | §A owns the storage. The packing by index is a hidden layout: `#[repr(C)] EditStateWords` or the struct itself in the block. user32 `listbox.rs` repeats the pattern |
| gdi/src/dib.rs, objects.rs (`get_dibits`) | `Info` read, header `put` | abi (byte-buffer) | `BITMAPINFOHEADER` (+V4/V5 masks, color table) | 0 | 0 | the host reads guest memory (`mem.read_u32`, `read_vec`) and writes the header back | `nt_types::abi`, read through `GuestPtr` |
| gdi/src/objects.rs | `object_bytes`, `bitmap_object`, `from_logpen` | abi (byte-buffer) | `LOGBRUSH`, `LOGPEN`, `EXTLOGPEN`, `BITMAP` (32), `DIBSECTION` (104) | 0 | 0 | host → GetObject's buffer | |
| gdi/src/objects/text.rs, gdi/src/rect.rs | `create_font`, `Rect::{from,to}_bytes` | abi (byte-buffer) | `LOGFONTW` (92), `RECT` | 0 | 0 | host | the same structures are encoded again in text and display |
| text/src/lib.rs, glyph.rs | `LogFont::{from_w,to_w}`, `TextMetric::{to_w,to_a}`, `logfont_w`, `metrics_w`, `Glyph` bytes, `outline_metrics`, GGO_NATIVE records | abi (byte-buffer) | `LOGFONTW`, `TEXTMETRICW`/`A`, `ENUMLOGFONTEXW` (348), `NEWTEXTMETRICEXW` (100), `GLYPHMETRICS` (20), `TTPOLYGONHEADER`/`TTPOLYCURVE`, `OUTLINETEXTMETRICW` (232, `OTM_SIZE`) | 1 | 0 | host (runtime) → gdi32 calls | `nt_types::abi`. The font tables are parsed by skrifa (format, struct-based) |
| display/src/metrics.rs, lib.rs | `logfont_w`, `bytes_w`/`bytes_a`, `Rect` bytes | abi (byte-buffer) | `LOGFONTW`, `NONCLIENTMETRICSW` (504/500), `NONCLIENTMETRICSA` (344/340), `RECT` | 0 | 0 | host → SystemParametersInfo | |
| shell/src/drop.rs | `P_FILES`…`HEADER` | abi | `DROPFILES` (20 B) | 6 | 0 | shell32 `drop.rs` (7 sites); the program writes it | ruling 5: stays in shell as `#[repr(C)]` |
| shell/src/known.rs | GUID from bytes | abi (byte-buffer) | `GUID` | 0 | 0 | shell32 | one GUID type |
| registry/src/store.rs | `SHARED_*`, `S_*`, `SLOT_*` | private (host, across processes) | `#[repr(C)] SharedHead { magic: u64, version: u32, _p: u32, boot: [u8; 16], …, store: AtomicU64, …, slots: [Slot; N] }`, `Slot { seq: AtomicU64, counter: AtomicU32, generation: AtomicU32, _r: [u8; 48] }` | 10 | 0 | every minwine host process through registry `store.rs` (nt-layer, gateway, cli) | not guest memory: a shared mapping of `registry/shared`, versioned |
| registry/src/format.rs | `LOG_HEADER`, `RECORD_HEADER`, `In`/`Out` | format | minwine registry journal and checkpoint (D304), CRC-32C | 2 | 0 | `format::{encode,decode}` | already a streaming parser |
| registry/src/regf.rs | `BASE`, `BIN` | format | Windows regf hive (base block, hbin, nk/vk/lf/lh/sk/db cells) | 2 | 0 | `regf::{read,write}` | about 65 `from_le_bytes` sites: bounds-checked parser |
| pe/src/{lib,exports,imports,reloc,tls,builder}.rs | `DIR_SIZE`, `DESCRIPTOR_SIZE`, `BLOCK_HEADER`, `SECTION_TABLE`, `u32_at` | format | PE directories (export 40, import descriptor 20, base relocation 8, TLS 40), the builder's section table | 5 | 0 | goblin for headers; hand `u32_at(rva + n)` for the directories | partly struct-based (goblin) |
| pe/src/lib.rs:624–659 | `image_information` bytes | abi (byte-buffer) | `SECTION_IMAGE_INFORMATION` | 0 | 0 | host → NtQuerySection | uses `nt_types::section::image_information` consts (outside layout.rs/abi.rs) |
| pe-core/src/resource_file.rs, resource_write.rs | `rd16`/`rd32`/`wr32`, `put_record` | format | PE resource tree, `.res` records, PE image rewrite | 0 | 0 | kernel32/kernelbase (UpdateResource, version/MUI reads); pe | bounds-checked readers: stay as they are |
| platform/src/video.rs, audio.rs | service reply words, GUID | format / abi | platform service replies (words), `GUID` | 0 | 0 | runtime | small |

### Migration units
1. **PE image header view** (pe-core, no_std, no dependencies). `ImageHeaders` over a reader: e_lfanew, `IMAGE_NT_HEADERS64` fields, `DataDirectory`, `IMAGE_SECTION_HEADER`.
   - **Files:** `crates/crt/src/cxxeh/mod.rs` (7), `crates/rtl/src/delayload.rs` (5), `pe-core/resource_file.rs` (the e_lfanew read).
   - **Sites:** 12 + 1. **Structs first:** the view.
   - **Covered by:** crt `cxxeh/tests.rs` (`image_headers_and_checked_rvas`), rtl delayload tests; cases `cxxeh`, `cxxeh_xdll`, `k32_delay`, `m9_delayload`, `vcruntime140_image`.
2. **rtl delay-load records.** `#[repr(C)] ImageDelayloadDescriptor`, and `DelayloadInfo` in place of `to_bytes`.
   - **Files:** `rtl/delayload.rs`. **Sites:** 3 + `to_bytes`.
   - **Covered by:** delayload host tests (`the_dll_hook_gets_r1s_info…`); `m9_delayload`, `k32_delay`.
3. **rtl unwind and scope.** `RuntimeFunction` becomes `#[repr(C)]`, plus `UnwindInfoHeader` and `ScopeTableEntry`.
   - **Files:** `rtl/unwind.rs`, `rtl/except.rs`. **Sites:** 3.
   - **Covered by:** `unwind/tests.rs`, `except/tests.rs`; `k32_seh`, `k32_context`, `k32_cxx`, `crt_seh_filter_dll`.
4. **rtl heap.** `HeapHeader`, `BlockHeader`, `SegmentHeader`, `LargeHeader`, with asserts (16/32/32, `H_SIZE`, `FIRST_BLOCK`).
   - **Files:** `rtl/heap.rs`; ntdll `heap.rs` is unchanged. **Sites:** 25 + 16 consts.
   - **Covered by:** heap.rs host tests (`allocate_free_reuse_and_size`, `segments_grow_and_large_blocks_have_their_own_memory`, `thread_caches_…`, `foreign_pointers_are_refused…`); `k32_basics`, `k32_rwx`; every case indirectly.
5. **crt MSVC EH tables.** The `crt::abi` structs `FuncInfo`, `UnwindMapEntry`, `TryBlockMapEntry`, `HandlerType`, `IpToStateMapEntry`, `ThrowInfo`, `CatchableTypeArray`, `CatchableType`, `TypeDescriptor`.
   - **Files:** `crt/cxxeh/fh3.rs` (14), `throw.rs` (8). **Sites:** 22.
   - **Covered by:** `cxxeh/tests.rs`; `cxxeh`, `cxxeh_term_*`, `cxxeh_xdll`, `k32_cxx`, `vcruntime140_mem`.
6. **crt `CatchRecord`** (shared). Needs a D entry naming vcruntime140 and vcruntime140_1.
   - **Files:** `crt/cxxeh/chain.rs`, `guest-dlls/vcruntime-eh/src/eh.rs`. **Sites:** 27 const uses.
   - **Covered by:** `cxxeh/tests.rs`; `cxxeh_xdll`, `cxxeh_term_rethrow`.
7. **crt `_stat64`.**
   - **Files:** `crt/fileinfo.rs`, ucrtbase `files.rs`/`fsops.rs`, msvcrt `files.rs`/`lowio.rs`. **Sites:** 52 const uses. **Struct:** `crt::abi::Stat64`.
   - **Covered by:** `crt_files21` (and `_windows`), `crt_corpus19`, `msvcrt_state`, `msvcrt_stdio`.
8. **crt `_FPIEEE_RECORD` and `TIME_ZONE_INFORMATION`.** `fdinherit` keeps its parser.
   - **Files:** `crt/math/fpieee.rs`, `crt/calendar.rs`, ucrtbase callers. **Structs:** `crt::abi::FpieeeRecord`, `nt_types::abi::TimeZoneInformation` (shared with §C's kernelbase `time.rs`).
   - **Covered by:** fpieee host tests (`record_layout`); `math_fpieee`, `math_fpieee_codes`, `crt_locale_time`, `msvcrt_locale_time`.
9. **rtl `FILEMUIINFO`.** `RT_MUI` stays a parser.
   - **Files:** `rtl/mui.rs`, kernelbase `mui.rs`. **Consts:** 12.
   - **Covered by:** mui host tests; `m9_mui`, `m9_rtlmuipath`.
10. **manifest blob records** (shared). `AssemblyRecord`, `CompatRecord`, `SettingRecord`, `RunLevelRecord`, `KeyedRecord`, `ComRecord`, as `from_bytes`/`to_bytes` used by `Blob` and `compile`. The D313 entry names them. No guest file changes.
    - **Covered by:** manifest `tests.rs`, runtime `actctx.rs` tests; `m9_actctx`, `cc_status`/`cc_taskdialog` (comctl32 v6 through the context).
11. **cng ABI structs.** `AuthenticatedCipherModeInfo`, `BCryptBuffer`/`BCryptBufferDesc`, `MultiHashOperation`, `KeyDataBlobHeader`. Do this together with §C units 12/15, which hold the bcrypt literal sites of the same structs.
    - **Files:** `cng/{aead,kdf,hash,key}.rs`; bcrypt `key.rs`, `kdf.rs`, `asym.rs`, `hash.rs`.
    - **Covered by:** `aead_tests`, `kdf_tests`, `hash_tests`; `m9_bcrypt_key`, `m9_bcrypt_hash`, `m9_bcrypt_asym`.
12. **cng object head and algorithm object.** `ObjectHead { tag, kind }` and `AlgorithmObject`; bcrypt `lib.rs` (19) and `tag_at`.
    - **Covered by:** `m9_bcrypt_object`, cng `tests.rs`.
13. **cng hash header.** `ObjectHeader` plus `CustomHeader`.
    - **Files:** bcrypt `hash.rs`, `kdf.rs`, `key.rs`, `asym.rs`, `lib.rs`. **Sites:** about 172. Can be split per bcrypt file.
    - **Covered by:** `m9_bcrypt_hash`, `m9_bcrypt_key`, `m9_bcrypt_asym`, `hash_tests`.
14. **cng key objects.** `CipherKey`, `KdfKey`, `AsymKey`, `Secret`; bcrypt `key.rs` (21), `kdf.rs` (8), `asym.rs` (17). This retires `ptr::state` for RC4 only together with §C's unsafe views.
    - **Covered by:** `m9_bcrypt_key`, `m9_bcrypt_asym`, `cipher_tests`, `asym_*_tests`.
15. **cng router.** `Wrapper` (assert 80), `Forwarder` (assert 16 ≤ header), and the provider `FunctionTable`.
    - **Files:** `cng/router.rs`, bcrypt `router.rs`. **Sites:** 34.
    - **Covered by:** `router_tests.rs`, `router_case_tests.rs`; `m9_bcrypt_router` (with `m9_bcrypt_testprov`), `m9_bcrypt_config`.
16. **cng byte-buffer answers.** Prop answers, algorithm identifiers, config blocks, key blobs and the ECC parameter header become `to_bytes`/parser structs. Host-only tests: cng `tests.rs`, `config_tests.rs`, `asym_*_tests` (r1–r4 vectors); `m9_bcrypt_config`.
17. **shell `DROPFILES`.**
    - **Files:** `shell/drop.rs`, shell32 `drop.rs`. **Sites:** 7.
    - **Covered by:** `shell_argv_drop`, `shell_selfcheck`.
18. **com.** `BstrHead` (D321), PROPVARIANT into `nt_types::abi`, the OBJREF parser struct.
    - **Files:** com, combase, oleaut32.
    - **Covered by:** `com_propvariant`, `m9_com`, `m9_com_pump`; `m9_com_probe` is native only.
19. **controls.** The theme param structs (uxtheme) and a dialog template parser struct. Edit words wait for §A.
    - **Covered by:** controls `tests.rs`, `ux_theme`. The dialog and edit paths are run only by native probes (`m9_focus_probe`): ruling 7 needs a self-checking case first.
20. **Host GDI and text ABI, part 1.** One `nt_types::abi` set: `Rect`, `LogFontW`.
    - **Files:** gdi `rect.rs`, `objects/text.rs`, display `lib.rs`, `metrics.rs`, text `lib.rs`, controls `theme.rs`.
    - **Covered by:** gdi `tests/evidence.rs`, text and display tests; `gdi_font_enum`, `gdi_display`.
21. **Host GDI and text ABI, part 2.** `TextMetricW`/`A`, `NewTextMetricExW`, `EnumLogFontExW`, `OutlineTextMetricW`, `GlyphMetrics`, `TtPolygonHeader`.
    - **Files:** text. **Covered by:** text tests; `gdi_glyph`, `gdi_glyph_selfcheck`, `gdi_font_enum`.
22. **Host GDI and text ABI, part 3.** `BitmapInfoHeader`, `Bitmap`, `DibSection`, `LogBrush`, `LogPen`, `ExtLogPen`, `NonClientMetricsW`/`A`.
    - **Files:** gdi, display.
    - **Covered by:** gdi `tests/evidence.rs`; `m9_gdi`, `gdi_draw`, `gdi_draw_selfcheck`; `m9_dpi_probe` is native only.
23. **pe `SECTION_IMAGE_INFORMATION` struct.** Covered by pe and loader tests.
24. **registry shared head.** A struct of atomics, with registry crate tests and `m9_registry`. The formats stay as parsers.
25. **One GUID byte codec** in com, manifest `schema.rs`, shell `known.rs` and platform `audio.rs` (ruling 5's `nt_types::abi::Guid`). Covered by the crates' tests.

**Done (2026-12-05): every §G unit.** One commit per unit unless named;
coverage tests went first where no case reached a path (rule 13). 1
`7235dc42` (with §D unit 2); 2 `fa2cb031`; 3 `5f747576` (`RuntimeFunction`,
`UnwindInfoHeader`, `ScopeTable` in `nt_types::abi`); 4 `701af7f7` (a
release ntdll.dll is byte-identical before and after); 5 `6e0400c6`
(crt's local `Decode`); 6 already typed by D690; 7 already done by §E E2
and E3; 8 `d5265116`; 9 `e41e596e`; 10 `a7524b19` (test), D708
`8de63cec`, `c412bfce`; 11–16 with bcrypt (§C's note); 17 already done by
`7733b82e`; 18 `01fc9b02` (test), `0f944d9c`, `02b5212a` (OBJREF, rule
12); 19 `3ef68925`, `4b7cdd32` (test), `91617178` (dialog templates, rule
12); 20–22 `e83541ae` (tests), `002d4b6f`, `5b262cf7`, `b16413a5`,
`b99332c5` (test), `b911aba5`; 23 with §H 8 (`90729788`); 24 `953fe035`
(no offset moved, `SHARED_VERSION` stays 1; D304, D306 and D311 already
name the page); 25 `69270b6c` (platform keeps its own four-line codec,
`fd9477c1`: `check-platform-deps` forbids it nt-types). crt, manifest,
com, controls, registry, shell, text and display now depend on nt-types
(rule 5: one definition), and `ba4f9dea` brings the fuzz lockfile along. The epilog
decoder and FH4's integers became parsers in `f8d51e15`, the strides in
crt, rtl and heap-core typed in `8c4c1d7d` after `8737def2`'s test.
What is left: platform `audio.rs`'s own `Guid` value type and codec
(platform may not depend on nt-types) and wasapi `id.rs`'s GUID parser
(audio); gdi keeps its font answers as `[u8; 128]`
buffers. Noticed, not changed: user32 `controls.rs` `select` passes a
`FreeBits` record to GDI_SELECT and never frees the bits it gets back,
which may leak a DIB section's bits. Checked (2026-12-05): no leak. GDI
returns bits only when a memory DC deselects an already deleted bitmap,
and every user32 caller passes a window or screen DC, which refuses a
bitmap.

### Surprises and questions
- **Same structure defined twice, guest and cng (`crates/`).** bcrypt's literal offsets that §C classed as abi belong to structs whose sizes are consts in cng:
  - `BCryptBuffer`: `kdf::BUFFER_SIZE`;
  - `BCRYPT_MULTI_HASH_OPERATION`: `hash::OPERATION_SIZE`;
  - `BCRYPT_KEY_DATA_BLOB_HEADER`: `key::KEY_DATA_HEADER`.

  `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` lives wholly in `cng::aead::info`, and §C has no row for it. One struct each, in cng.
- **No assert ties cng's object sizes together.**
  - `router::buffers()` hard-codes header 48 (hash) and 32 (key, secret). 48 is `hash::HEADER` written again.
  - The forwarder (16 B) must fit in the 32-byte header. Nothing asserts that.
  - The routed `ObjectLength` overheads 70/62 come from r3 and are observable. A struct migration must keep them.
- **One dispatch word at offset 0 for seven object kinds.** `tag_at(h)` reads the `u32` at 0 of any program-supplied handle. That word is the first field of the algorithm object, the hash/key/secret header, the wrapper and the forwarder. The word at +4 means `alg` in `cng::object` but `kind` in `hash::field` and `wrapper`.
  - **Proposal:** a shared `ObjectHead { tag: u32, word1: u32 }`. Every struct starts with it, so the tag check is typed once.
- **Hidden layouts in rtl's heap.** The segment header and the large-block header have no field consts. `seg + 8`, `seg + 16`, `base + 8`, `base + 16` and `block - LARGE_HEADER + 16` are their only definition. These blocks are program-visible (ruling 3), and a wrong offset corrupts every heap.
- **Four hand-written copies of the PE headers:**
  - `crt::cxxeh::Image` (`0x3C`, `nt + 0x18 + 0x38`, `nt + 6`, `nt + 0x14`);
  - `rtl::delayload` (`nt + 24 + 108`, `+ 112`);
  - `pe-core::resource_file` (`b[60..64]`);
  - `pe` (goblin plus `u32_at`).

  crt has no dependencies, so a shared view belongs in pe-core (no_std, no dependencies) rather than nt_types.
- **Host crates encode one structure several times:**
  - `RECT` in gdi `Rect::from_bytes`, display `Rect::to_bytes`, and `controls::theme::Rect` (§A already has three more);
  - `LOGFONTW` in text `LogFont::to_w`, display `Font::logfont_w`, and gdi `create_font` (face at 28);
  - the GUID byte codec in com, manifest, shell and platform.
- **Shared layouts confirmed from this side** (ruling 8):
  - the activation-context blob (D313/D319): add the combase `guid.rs`/`activate.rs` readers and runtime as a writer;
  - the BSTR block (D321);
  - the D168 catch records, now named as `crt::cxxeh::chain::CatchRecord`.

  The other ruling 8 items (console blocks, user32 property lists and HWND snapshots, imm32 `INPUTCONTEXT`, the APC record, `TP_IO_WIN32_CALLBACK`) have no definition in these crates.
- **A shared blob behind a parser.** The manifest blob is shared, but a bounds-checked parser reads it. A `#[repr(C)]` view of guest memory would lose that checking, and ntdll copies the data before checking it (D683). I recommend record structs with `from_bytes`/`to_bytes`, kept behind `Blob`. The writer (`compile.rs`, e.g. `e + 24` for `MaxVersionTested`) and the reader use separate literal sets today.
- **A packed table that cannot be `#[repr(C)]`.** `fdinherit`'s table is packed with unaligned `u64` handles (580 B for 64 entries). It needs a parser.
- **Hidden layouts in controls.**
  - **edit and list box state:** `controls::edit::State` packs 37 values into 40 words by index (`to_words`), and user32 `listbox.rs` repeats the pattern with its own `WORDS`.
  - **dialog templates:** `controls::dialog` reads DLGTEMPLATE(EX) through `Words::word(at + n)`, which the literal grep misses (about 15 sites).
- **Host GDI reads guest memory as bytes.** `gdi::dib` and `objects::get_dibits` read `BITMAPINFOHEADER` through `GuestMemory::read_vec` and slice it. The host has `GuestPtr<T>` but no field projection, so these need §2.3's host-side projection first.
- **Not guest memory, but the same problem.** `registry::store`'s shared segment is reached by offset in a mapping that every minwine host process shares. A layout change needs a `SHARED_VERSION` bump.
- **Checks still to do.**
  - `OTM_SIZE` 232 and `NONCLIENTMETRICSW` 504/500 are from native runs. I did not re-derive them against the SDK; the struct asserts will check them.
  - `cng::asym::layout` has `SIZE` = 64, but D618 says the asym object's size is kept in `EXTRA`. Is that the same 64, or a redundant second definition?

## H. Group H: nt-layer (crates/nt-layer)

### Summary
| crate | value consts | abi consts | private consts | shared consts | format consts | literal-offset sites | byte-buffer layouts |
|---|---|---|---|---|---|---|---|
| nt-layer | 713 | 25 | 238 | 2 | 1 | 105 (abi 74, shared 1, value 27 = 24 scratch-slot offsets + 3 strides, 3 false positives) | 47 (+ 7 format parsers) |
| **total** | **713** | **25** | **238** | **2** | **1** | **105** | **47 (+ 7)** |

Counts add up: 713 + 25 + 238 + 2 + 1 = 979 = `constants.json`; 74 + 1 + 27 + 3 = 105 = `literal_sites.txt` lines.

- **Where the layouts are.** nt-layer's production code has no `read_u32(addr + off)` at all: every one of the 105 literal sites is in a test (`src/tests/*`, `tests/*_prefix.rs`, `dinput/tests.rs`). Guest input reaches nt-layer as a byte slice the gateway copied in. Answers leave as a `Vec<u8>` in `Output::new(addr, bytes)`. Both are laid out by hand: `b[8..12].copy_from_slice(..)`, `put(&mut v, off, ..)`, `word(&b, 16)`/`quad(&b, 8)` (windows.rs), `u32_at(input, 4)` (console, dinput), or `v.extend(x.to_le_bytes())` in field order (registry, waits, ports, dinput). A grep of these forms, test modules left out, finds about 475 lines in 48 files. The table groups them into 47 byte-buffer layouts: 13 shared, 33 abi and the pipe lock file. Two more abi rows appear only in tests.
- **Private layouts here are cross-process.** The 238 private consts are offsets into four host-side shared regions that every minwine process maps: the console record (memfd), the process family (`MWFAMLY7`), the share-mode table (`MWSHARE1`) and each named pipe's `lock` file. Only nt-layer reads them, but in several processes at once. They are version-tagged, and they are guest-invisible.
- **Value consts.** These are Win32/NT error codes, message ids, flags, access masks, info-class numbers, capacities, test scratch addresses (`BUF`, `IOSB`, `OA`…), and the regions' `MAGIC`/`VERSION` values. Some error codes are repeated across files: `INVALID_PARAMETER` is 87 in accels, clipboard, focus, hooks, menus and windows, and `ACCESS_DENIED` is 5 in several files.
- **`nt_types::layout` uses.** files.rs, info.rs, process.rs, objects.rs and pipes.rs import `file_*`, `process_basic_information`, `kernel_user_times`, `system_*`, `object_*` and `io_status_block`. These are listed as abi rows below with "layout module exists". §D covers them.

### Layouts
| file | module or struct | class | Windows type, or proposed Rust struct, and where it lives | consts | literal sites | readers and writers (shared) / parser (format) | notes |
|---|---|---|---|---|---|---|---|
| console/input.rs `read`; `nt_types::console::read_header` | ReadConsole request | shared | `#[repr(C)] ReadRequest { flags: u32, initial: u32, wakeup_mask: u32, reserved: u32, io_status: u64 }` + `initial` units, in `nt_types::console` | 0 (5 in nt-types) | 0 | W: kernelbase console.rs `read_console` (`hdr`). R: nt-layer input.rs `read` | Offset 12 is checked by the host: nonzero is `INVALID_PARAMETER`. This is the word group C found unnamed: call it `reserved` |
| console/input.rs `read_input`; `input_header` | input-record read request | shared | `#[repr(C)] ReadInputRequest { flags: u32, reserved: u32, io_status: u64 }` (16) | 0 (3 in nt-types) | 0 | W: kernelbase `input_records` (`[u64::from(flags), iosb]`). R: input.rs `read_input` | host rejects nonzero `reserved` (offset 4) |
| console/input.rs `write_input` | WRITE_INPUT block | shared | `#[repr(C)] WriteInputHeader { flags: u32 }` + `[InputRecord]` | 0 | 0 | W: kernelbase `write_input` (`block + 4`). R: input.rs `write_input` | |
| console/output.rs `request` (READ_CHARS, READ_ATTRS) | read-output request | shared | `ReadCellsRequest { at: Coord, count: u32, flags: u32 }` (12; 8 without `flags`) | 0 | 0 | W: kernelbase `read_output`. R: output.rs `request` (`coord`, `u32_at(input, 4/8)`) | |
| console/output.rs `request` (WRITE_CHARS, WRITE_ATTRS) | write-output header | shared | `WriteCellsHeader { at: Coord, flags: u32 }` (8) / `{ at: Coord }` (4) + data | 0 | 0 | W: kernelbase `write_output` (`head`). R: output.rs `request` | |
| console/output.rs `request` (FILL) | fill request | shared | `FillRequest { at: Coord, count: u32, kind: u32, value: u32 }` (16) | 0 | 0 | W: kernelbase `fill_output`. R: output.rs `request` | |
| console/output.rs `rect_arg`, `rect_bytes`, `request` (READ_RECT, WRITE_RECT) | rect request and reply | shared | `RectRequest { region: SmallRect, flags: u32 }` (12) + `[CharInfo]`; reply `SmallRect` + cells | 0 | 0 | W: kernelbase `rect_io` (request). R: output.rs. The reply goes the other way | group C U9's `RectRequest` |
| console/output.rs `request` (SCROLL) | scroll request | shared | `ScrollRequest { source: SmallRect, has_clip: u32, clip: SmallRect, dest: Coord, fill: CharInfo, flags: u32 }` (32) | 0 | 0 | W: kernelbase `scroll` (`v`). R: output.rs `request` | 7 literal offsets today (`input[0..8]`, 8, `[12..20]`, `[20..24]`, 24, 26, 28) |
| console/output.rs `create_screen_buffer` | CREATE_SCREEN_BUFFER | shared | `CreateScreenBufferRequest { access: u32, attributes: u32, flags: u32 }` (12); reply `u64` handle | 0 | 0 | W: kernelbase `CreateConsoleScreenBuffer`. R: nt-layer | |
| console.rs `request` (SET_CP, SET_WINDOW_INFO, GENERATE, ALLOC, ATTACH, GET_TITLE, REGISTER_ROUTINE) | small request blocks | shared | `SetCpRequest { which: u32, cp: u32 }`, `WindowInfoRequest { absolute: u32, rect: SmallRect }` (12), `GenerateRequest { event: u32, group: u32 }`, `AllocRequest { flags_or_pid: u32, null_slots: u32 }` | 0 | 0 | W: kernelbase `set_cp`, `SetConsoleWindowInfo`, `GenerateConsoleCtrlEvent`, `alloc`, `AttachConsole`, `title_w/a`, `ctrl_routine`. R: console.rs (`u32_arg`, `two_u32`, `coord_arg`) | |
| console.rs `handles_reply` | ALLOC/ATTACH reply | shared | `AllocReply { result: u32, zero: u32, handles: [u64; 3] }` (32) | 0 | 1 (test m9_console_alloc:40) | W: nt-layer `handles_reply`. R: kernelbase `alloc`, `AttachConsole` | |
| console/pseudo.rs `request`, `hpcon_arg`, `size_arg` | pseudoconsole blocks | shared | `CreatePseudoRequest { size: Coord, flags: u32, input: u64, output: u64 }` (24); `ResizePseudoRequest { hpcon: [u32; 2], size: Coord }` (**12**); `ClosePseudoRequest { hpcon: u64 }` | 0 | 0 | W: kernelbase `CreatePseudoConsole`/`ResizePseudoConsole`/`ClosePseudoConsole` (`req`). R: pseudo.rs | Resize has the `u64` before the `COORD` and is checked `len == 12`. A plain `#[repr(C)]` struct would be 16 bytes |
| imm.rs `BLOCK_SIZE`, `SUB_BLOCK` | the locked IMC block (D417) | shared | `#[repr(C)] LockedImc { ic: InputContext, sub: [[u8; 64]; 4] }`, size assert 608, in `nt_types::window::imm` (both sides) | 2 | 0 | Alloc/free: imm32 `ImmLockIMC`, `free_locked` (own `BLOCK_SIZE = 608`). W: nt-layer `Context::input_context` through runtime imm.rs `write_block` (LOCK and every setter). R: **the program** | Corrects ruling 8: imm32 never reads the block, it only allocates and frees it. `hCompStr`…`hPrivate` (288 + 8i) hold raw addresses of the sub-blocks |
| imm.rs `Context::input_context`, `set_cand_form` | INPUTCONTEXT | abi | `INPUTCONTEXT` (immdev.h, x64 352) + `LOGFONTW` (92), `COMPOSITIONFORM` (28), `CANDIDATEFORM` (32) in `nt_types::abi`; none there today | 4 | 0 | | 11 literal `put` offsets (0, 8, 12, 16, 28, 32, 36, 128, 156 + 32i, 288 + 8i, 336). The forms are stored as opaque byte arrays; only `CANDIDATEFORM.dwIndex` (`f[..4]`) is read. An unset candidate form has `dwIndex = u32::MAX` |
| windows.rs `Class::read` | class registration | abi | `WNDCLASSEXW` (80) | 0 | 0 | | 12 `word/quad(&b, N)` reads; checks `cbSize == 80` |
| messages.rs `Message::bytes`, `Message::read` | message | abi | `MSG` (48; `lPrivate` at 44 left 0), `nt_types::abi` (ruling 5) | 0 | 0 | | 14 sites; the runtime writes it for GetMessage/PeekMessage and reads it for Dispatch/Translate |
| accels.rs `Accel::read`, `Accel::bytes` | accelerator entry | abi | `ACCEL` (6: `fVirt`, pad, `key`, `cmd`) | 0 | 0 | | 3 sites |
| power.rs `bytes` | power status | abi | `SYSTEM_POWER_STATUS` (12) | 0 | 0 | | 2 slices + index writes |
| gamepad.rs `Gamepad::bytes`, `Keystroke::bytes`, `get_state`, `set_state`, `capabilities` | XInput | abi | `XINPUT_GAMEPAD` (12), `XINPUT_STATE` (16), `XINPUT_KEYSTROKE` (8), `XINPUT_VIBRATION` (4), `XINPUT_CAPABILITIES` (20) + the `_EX` tail (vendor/product/version at 20..26) | 0 | 0 | | 18 sites |
| rawinput.rs `bytes`, `info` | raw input | abi | `RAWINPUTHEADER` (24) + `RAWMOUSE`/`RAWKEYBOARD`, `RID_DEVICE_INFO` (32), `RAWINPUTDEVICE` (16), `RAWINPUTDEVICELIST` (16) | 4 | 0 | | 14 sites |
| dinput.rs `set_format` | data format | abi | `DIDATAFORMAT` (32), `DIOBJECTDATAFORMAT` (24) | 2 | 2 (dinput/tests.rs `FORMAT_AT + 24`) | | `render` writes device state at the program's own `dwOfs` offsets: those are values |
| dinput.rs `Record::bytes` | buffered data | abi | `DIDEVICEOBJECTDATA` (24) / DirectX 3 form (16) | 2 | 0 | | |
| dinput.rs `caps` | capabilities | abi | `DIDEVCAPS` (44) / `DIDEVCAPS_DX3` (24) | 2 | 0 | | built as a `u32` word array |
| dinput/objects.rs `instance_bytes`, `object_bytes`, `guid` | instances | abi | `DIDEVICEINSTANCEW/A` (1100/580; DX3 1080/560), `DIDEVICEOBJECTINSTANCEW/A` (576/316; DX3 552/292), `GUID` | 8 | 0 | | Built by `extend` in field order. dinput-core repeats `INSTANCE_W` (di.rs and device.rs), `OBJECT_W` and `CAPS` |
| dinput/props.rs `target`, `set`, `set_controller`, `get_prop` | properties | abi | `DIPROPHEADER` (16) + `DIPROPDWORD`, `DIPROPRANGE`, `DIPROPPOINTER` | 1 | 2 (dinput/tests.rs `HEADER_AT + 16`) | | |
| tokens.rs `integrity_level` | integrity level | abi | `TOKEN_MANDATORY_LABEL` + `SID` (28) | 1 | 0 | | 3 literal slices (0, 8, 24) |
| objects.rs `query` | object information | abi | `OBJECT_NAME_INFORMATION`, `OBJECT_TYPE_INFORMATION` (`TYPE_INFO_SIZE` 0x68), `OBJECT_BASIC_INFORMATION` (layout module exists) | 1 | 3 (m9_process:348, m9_cng:191, m9_console:284: the name's `Buffer`) | | |
| process.rs `image_name`, threads.rs `query`, objects.rs `query` | self-relative string | abi | `UNICODE_STRING` + inline text (`nt_types::abi::UnicodeString` exists) | 0 | 0 | | Three hand copies (`v[0..2]`, `v[2..4]`, `v[8..16] = buffer + 16`). They differ on purpose: MaximumLength is len + 2 (objects, image name) and len (thread name). One helper, with the max length as a parameter |
| threads.rs `query`, `set` | thread information | abi | `THREAD_BASIC_INFORMATION` (`nt_types::sync::thread::basic_information` offsets), `THREAD_NAME_INFORMATION`; scalar set classes | 0 | 2 (m9_process:163,164) | | `sync::thread::basic_information` is an offset module outside `layout` that §D does not list |
| process.rs `query`, `query_thread` | child process information | abi | `PROCESS_BASIC_INFORMATION`, `KERNEL_USER_TIMES` (layout modules exist), `THREAD_BASIC_INFORMATION` | 0 | 0 | | |
| info.rs `query_process`, `query_system` | process and system information | abi | `PROCESS_BASIC_INFORMATION`, `SYSTEM_BASIC_INFORMATION`, `SYSTEM_PROCESSOR_INFORMATION` (layout modules exist) | 0 | 7 (tests.rs 680–682, 708–711) | | |
| waits.rs `query` | sync object information | abi | `EVENT_BASIC_INFORMATION`, `MUTANT_BASIC_INFORMATION`, `MUTANT_OWNER_INFORMATION` (`CLIENT_ID`), `SEMAPHORE_BASIC_INFORMATION` | 0 | 0 | | built by `extend` |
| ports.rs `query`, `reply` | completion information | abi | `IO_COMPLETION_BASIC_INFORMATION` (4), `FILE_IO_COMPLETION_INFORMATION` (32) | 0 | 1 (m9_ports:102, `FILE_COMPLETION_INFORMATION.Key`) | | `reply` lays the 32 bytes out in order instead of using `nt_types::sync::io_completion::entry`. Status is written as a zero-extended `u64` |
| sections.rs `query` | section information | abi | `SECTION_BASIC_INFORMATION`, `SECTION_IMAGE_INFORMATION` (`nt_types::section::{basic,image}_information` offsets) | 0 | 0 | | offset modules outside `layout` |
| files.rs `query_information`, `query_volume`, `dir_entry`, `streams`, `std_query`, `device_query`, `console_query`, `set_information`, `set_position_or_size` | file information classes | abi | the `FILE_*` and `FILE_FS_*` classes of §D's layout modules. With no module: `FILE_ID_INFORMATION` (24, offsets 0/8), `FILE_ATTRIBUTE_TAG_INFORMATION`, `FILE_NAME_INFORMATION` (`with_name` 0/4), `FILE_COMPLETION_INFORMATION` (0/8), and the scalar `FILE_MODE`/`DISPOSITION(_EX)`/`POSITION`/`END_OF_FILE` classes | 0 | 8 (m9_fsctl:68,116,125; tests.rs 331,332,597; m9_cng:157 and m9_console:276 `FILE_FS_DEVICE_INFORMATION`) | | about 70 sites; nearly all already use layout consts |
| pipes.rs `local_information`, `query_class`, `query_end`, `set_information`, `fs_control` | pipe information | abi | `FILE_PIPE_INFORMATION` (8), `FILE_PIPE_LOCAL_INFORMATION` (40), `FILE_PIPE_PEEK_BUFFER` (16 + data) | 0 | 9 (PEEK 8 in m9_named_pipes, m9_pipe_quota, m9_pipes; m9_pipes:111) | | `nt_types::file::pipe` has only `PEEK_HEADER` and `LOCAL_INFORMATION_SIZE`. kernelbase reads the peek buffer with literals (group C U2): one struct for both |
| named.rs `prepare_wait` | pipe wait | abi | `FILE_PIPE_WAIT_FOR_BUFFER` (`pipe::WAIT_HEADER` 14) | 0 | 0 | | The host reads Timeout at 0, NameLength at 8 and **one byte** at 12. kernelbase `WaitNamedPipeW` writing `u16` there is harmless, and a typed `u8` changes nothing the host sees (group C's question) |
| fsctl.rs `check`, `execute`, `allocated_ranges` | FSCTL buffers | abi | `FILE_ZERO_DATA_INFORMATION` (16), `FILE_ALLOCATED_RANGE_BUFFER` (16), `DUPLICATE_EXTENTS_DATA` (32) | 0 | 1 (m9_fsctl:79) | | `nt_types::file::fsctl` has sizes only |
| dirnotify.rs `emit`, `extended_record` | change records | abi | `FILE_NOTIFY_INFORMATION`, `FILE_NOTIFY_EXTENDED_INFORMATION` (`nt_types::file::notify` offsets) | 0 | 0 | | variable-length tail |
| pending.rs `write_iosb_ordered`, files.rs `IoOp` | I/O status | abi | `IO_STATUS_BLOCK` (`abi::IoStatusBlock` exists) | 0 | 21 (`IOSB + 8` across 12 test files) | | |
| tests only | object attributes and names | abi | `OBJECT_ATTRIBUTES` (6: `OA + 16/24` in the three `*_prefix.rs`), `UNICODE_STRING.Buffer` (6: tests.rs 136, 555; `*_prefix.rs`; m9_registry:99) | 0 | 12 | | abi structs exist; inherit.rs already uses `oa::` |
| tests only | client id | abi | `CLIENT_ID` (16; not in `nt_types::abi`) | 0 | 3 (m6:185, m9_process:98, inherit:605) | | |
| registry/info.rs `key`, `value`, `units` | key and value information | abi | `KEY_BASIC/NODE/FULL/NAME/CACHED/FLAGS/VIRTUALIZATION/HANDLE_TAGS/LAYER_INFORMATION`, `KEY_VALUE_BASIC/FULL/PARTIAL(_ALIGN64)_INFORMATION`; none in nt_types | 0 | 0 | | About 50 `u32le` in field order, plus a literal 44 (`KEY_FULL_INFORMATION.ClassOffset`). kernelbase `registry.rs info()` reads the same classes with 23 literals (group C U8): one set of structs for both |
| registry/calls.rs `dispatch` | multiple values; set classes | abi | `KEY_VALUE_ENTRY` (24; the host writes DataLength/DataOffset/Type), `KEY_WRITE_TIME_INFORMATION`, scalar set classes | 0 | 1 (m9_registry:324) | | group C reads `KEY_VALUE_ENTRY` too |
| registry/hivefile.rs `open_subkeys` | open subkeys | abi | `KEY_OPEN_SUBKEYS_INFORMATION` + `KEY_PID_ARRAY` (24) | 0 | 0 | | 6 sites |
| registry/security.rs `sid`, `acl`, `entries`, `parts`, `build` | security descriptor | abi | `SECURITY_DESCRIPTOR_RELATIVE` (20), `SID`, `ACL` (8), `ACCESS_ALLOWED_ACE` | 0 | 0 | | Parsed from the program and built for replies; the bytes also go into hives. Self-relative and variable, so a parser struct plus `#[repr(C)]` headers |
| console/output.rs `screen_info` | screen buffer info | abi | `CONSOLE_SCREEN_BUFFER_INFOEX` (`nt_types::console::screen_info`, 96) | 0 | 0 | | Has a `si::WINDOW + 4` literal (Right/Bottom). kernelbase reads `+ 4` too |
| console.rs `request` (GET/SET_CURSOR_INFO) | cursor info | abi | `CONSOLE_CURSOR_INFO` (8) | 0 | 2 (m9_console:488,494) | | kernelbase passes the program's pointer straight through |
| `nt_types::console::InputRecord` (used by console.rs, input.rs) | input record | abi | `INPUT_RECORD` (20) with `KEY_EVENT_RECORD`, `WINDOW_BUFFER_SIZE_RECORD` | 0 | 0 | | a `[u8; 20]` newtype with literal offsets in `key`, `window_size`, `as_key`, `with_char` |
| console.rs `mod at`, `RECORD_SIZE` | console record header and arrays | private (cross-process memfd "minwine-console", D651–D655) | `#[repr(C)] RecordHeader` of atomics: magic, version, size, `lock: [u8; 64]` at 64, the words at 128–232, `parser_buf`, `termios: [u8; 64]` at 320, then the `attached`/`starts`/`groups`/`events`/`seqs` arrays at 512, `title`, `original` and `queue` at 8192, then screens and cells. Offset asserts | 42 | 0 | every attached minwine process (fd passed by runtime children.rs/newconsole.rs) | `attach` checks magic, `VERSION` and size. A struct must keep every offset or bump `VERSION`. The 64 bytes at `LOCK` hold sys::shm's robust mutex: assert that it fits |
| console.rs `mod slot` | screen-buffer slot | private (same memfd) | `#[repr(C)] Slot` (256): flags, refs, mode, buffer, window, cursor, attributes, saved state, carry, VT state, top, `vt_buf` | 19 | 0 | | cells are `AtomicU32` words: stride, value |
| family.rs header and tables | process family | private (cross-process shm `MWFAMLY7`, D272/D273/D538) | `#[repr(C)]` header + `Member` (40), `Object` (512), `Waiter` (32), `Assoc` (16), `Packet` (32), `Name` (32 + 600), `Window` (32), `Text` (32 + 1024), `Inbox` (24), `Post` (88), the data map, `Image` (8 + 2048); atomics, offset asserts | 128 | 0 | nt-layer only; runtime uses `DATA_SLOT_SIZE` as a limit | `VERSION` 7 |
| share.rs | share-mode table | private (cross-process shm `MWSHARE1`, D292–D295) | header + `Proc` (16), `File` (32), `Record` (16), name slots (1024) | 30 | 0 | nt-layer only | |
| named.rs `settings`, `record`, `pid`, `flow` | pipe `lock` file | private (one file per pipe, read by every process, D284/D285) | `Settings` (32: magic, version, message, config, max_instances, pad, `default_timeout: i64`), `SlotRecord` (32: state, listen, disconnected, inbound, outbound, server_pid 20, client_pid 24), `Flow` (128: generation + 2 × `FlowDir` 48 of atomics); byte-range lock offsets `LOCK_SLOTS`/`LOCK_CREATE` | 18 | 0 | nt-layer only | `read_exact_at`/`write_all_at` of `[u8; 32]`/`[u8; 20]` buffers; the flow part is a `SharedMap` |
| locks.rs `HINT_LEN` | lock hint table | private (shm) | `[AtomicU32; BUCKETS]` | 1 | 0 | | already an array (stride) |
| named.rs `pull`, `first_record_length`, `write_step` | message-pipe socket records | format | `[tag u8][total u64][serial u32]` (`FIRST_HEAD` 13, unaligned) | 1 | 0 | named.rs; slice parsing | parser struct, bounds-checked (not `#[repr(C)]`) |
| accels.rs `parse_resource` | RT_ACCELERATOR | format | `ACCELTABLEENTRY` (8) | 0 | 0 | accels.rs | |
| menus.rs `Reader::u16/u32` | RT_MENU templates | format | `MENUITEMTEMPLATE`, `MENUEX_TEMPLATE_ITEM` | 0 | 0 | menus.rs cursor reader | already bounds-checked |
| cursors.rs `from_resource`, `decode_dib` | RT_CURSOR / RT_ICON / DIB | format | hotspot + `BITMAPINFOHEADER` + XOR/AND masks | 0 | 0 | cursors.rs | repeats `crates/gdi` `dib::Info::read`'s `BITMAPINFOHEADER` parser |
| cursors/png.rs | PNG | format | PNG chunks | 0 | 0 | png.rs | |
| console/vt.rs, console/screen.rs | terminal wire | format | VT/ECMA-48 sequences | 0 | 0 | vt.rs parser, screen.rs writer | no offsets |
| registry/hivefile.rs | hive files | format | regf | 0 | 0 | `registry::regf` (other crate) | listed for completeness |

Not listed (value): the 24 test scratch-slot offsets (`BUF + 0x9000`, `OUT + 8/16` as separate `LARGE_INTEGER` arguments, `INFO + 0x80`), the strides (`LIST + 8 * i`, `BUF + 4 * i`, `OUTB + 4 * i`), windows.rs `extra`/`put_extra` (cbWndExtra storage), fastsync.rs/locks.rs word arrays, and string slicing in vfs/path/wow64. The 3 false positives are m4:739, m6:817 and m9_async:483.

### Migration units
Each is one commit. Every abi/shared struct gets size and offset asserts in the same commit.

1. **H1: host byte views.** Files: `crates/guest-mem/src/lib.rs` (and `nt-abi` `Output`). Add a POD view trait for `#[repr(C)]` types (`as_bytes`, `read_from(&[u8]) -> Option<T>`), plus `Output::of<T>` and `GuestPtr<T>` field projection. Sites: 0. Needed first: nothing. Coverage: host tests in guest-mem.
2. **H2: console request blocks** (shared; together with group C U9 so both sides change at once).
   - Files: `nt-types/src/console.rs`; nt-layer `console.rs`, `console/input.rs`, `console/output.rs`, `console/pseudo.rs`; kernelbase `console.rs`.
   - Sites: about 65 host byte sites (output.rs `request` 25, helpers 4, `create_screen_buffer` 2; input.rs 13; pseudo.rs 8; console.rs `request` and `handles_reply` about 13), 1 test site, and kernelbase's 12 (group C).
   - Structs first: `Coord`, `SmallRect`, `CharInfo`, `InputRecord` as a `#[repr(C)]` union (replacing the byte newtype), `ConsoleCursorInfo`, `ScreenBufferInfoEx` (replacing `screen_info`), and the 14 request/reply structs above (`ResizePseudoRequest` at 12 bytes).
   - Coverage: m9_console (m9_console_probe), m9_conio, m9_rtlconsole, m9_stdinherit; host tests `src/tests/m9_console.rs`, `m9_console_input.rs` (+ `ctrl.rs`), `m9_console_output.rs`, `m9_console_alloc.rs`, `m9_console_case.rs`, `m9_rtlconsole_case.rs`.
   - First, a D entry naming kernelbase `console.rs` as writer and nt-layer `console/{input,output,pseudo}.rs` and `console.rs` as readers.
3. **H3: the IMM block.**
   - Files: nt-layer `imm.rs`; runtime `imm.rs` (`write_block`, `read_array`); imm32 `lib.rs` (`BLOCK_SIZE`, `LOGFONTW`, `LOGFONT_FIXED`).
   - Sites: 12 + 4 abi consts + 2 shared consts.
   - Structs first: `InputContext`, `LogFontW` (ruling 5 also wants it for gdi/user32), `CompositionForm`, `CandidateForm` in `nt_types::abi`; `LockedImc` (608) in `nt_types::window::imm`.
   - Coverage: m9_keyboard (`ImmLockIMC`); imm.rs host tests (`the_initial_input_context_is_r2s`, `setters_notify_and_mark_init`, `locks_share_one_block`). Amend ruling 8's D entry: the program is the reader.
4. **H4: window, message, accelerator and power structs.**
   - Files: `windows.rs`, `messages.rs`, `accels.rs`, `power.rs`.
   - Sites: about 31.
   - Structs: `WndClassExW`, `Msg`, `Accel`, `SystemPowerStatus` (`nt_types::abi`).
   - Coverage: m9_window, m9_msg, m9_keyboard (accelerators), k32_power; host tests in windows.rs, `messages/tests.rs`, accels.rs, power.rs; runtime `dispatch/tests/windows.rs`.
5. **H5: raw input and XInput.**
   - Files: `rawinput.rs`, `gamepad.rs`.
   - Sites: 32 + 4 consts.
   - Structs: `RawInputHeader`, `RawMouse`, `RawKeyboard`, `RidDeviceInfo`, `RawInputDevice`, `RawInputDeviceList`, `XInputGamepad`, `XInputState`, `XInputKeystroke`, `XInputVibration`, `XInputCapabilitiesEx`.
   - Coverage: m9_mouse_raw, m9_mouse_raw_nodisplay, m9_xinput, m9_xinput_scripted, m9_xinput_nopads; host tests `rawinput_tests.rs`, `gamepad/tests.rs`; runtime `dispatch/tests/gamepad.rs`, `rawinput_tests.rs`.
6. **H6: DirectInput.**
   - Files: `dinput.rs`, `dinput/objects.rs`, `dinput/props.rs`; dinput-core `di.rs` and `device.rs` take their sizes from the shared structs.
   - Sites: about 35 + 15 consts + 4 test sites.
   - Structs: `DiDataFormat`, `DiObjectDataFormat`, `DiDeviceObjectData` (+ DX3), `DiDevCaps` (+ DX3), `DiDeviceInstanceW/A`, `DiDeviceObjectInstanceW/A` (+ DX3 sizes), `DiPropHeader`, `DiPropDword`, `DiPropRange`, `DiPropPointer`, `Guid` (ruling 5). These live in `nt_types::abi`, which both nt-layer and dinput-core can use.
   - Coverage: m9_dinput, m9_dinput_scripted, m9_dinput_nopads; host tests `dinput/tests.rs`, `dinput/controller_tests.rs`; runtime `dispatch/tests/dinput.rs`, `dinput_tests.rs`.
7. **H7: file and pipe information.** This goes after §D's `file_*` modules become structs.
   - Files: `files.rs`, `pipes.rs`, `named.rs` (`prepare_wait`), `fsctl.rs`, `dirnotify.rs`, `pending.rs`.
   - Sites: about 120 byte sites + 18 test sites (`FILE_*` 8, PEEK 8, pipe info 1, range 1).
   - Structs: `FileIdInformation`, `FileAttributeTagInformation`, `FileNameInformation`, `FileCompletionInformation`, `FilePipeInformation`, `FilePipeLocalInformation`, `FilePipePeekBuffer` and `FilePipeWaitForBuffer` (shared with group C U2), `FileZeroDataInformation`, `FileAllocatedRangeBuffer`, `DuplicateExtentsData`, `FileNotifyInformation`, `FileNotifyExtendedInformation`.
   - Coverage: ntdll_io, ntdll_m4, k32_basics, k32_more, m9_pipes, m9_npipe_id, m9_childpipe, m9_dirnotify, m9_copyfile, m9_locks, m9_share; host tests `tests.rs`, `m4.rs`, `m9_io.rs`, `m9_async.rs`, `m9_pipes.rs`, `m9_named_pipes.rs`, `m9_pipe_quota.rs`, `m9_fsctl.rs`, `m9_dirnotify.rs`, `tests/{named,locks,share}_prefix.rs`.
8. **H8: process, thread, object and sync information.**
   - Files: `info.rs`, `process.rs`, `threads.rs`, `objects.rs`, `waits.rs`, `ports.rs`, `sections.rs`, `tokens.rs`.
   - Sites: about 75 + 2 consts + 13 test sites.
   - Structs: a self-relative `UnicodeString` writer over `abi::UnicodeString`; `ThreadBasicInformation` (replacing `sync::thread::basic_information`); `ProcessBasicInformation`, `KernelUserTimes`, `SystemBasicInformation`, `SystemProcessorInformation` (with §D); `EventBasicInformation`, `MutantBasicInformation`, `MutantOwnerInformation`, `SemaphoreBasicInformation`, `ClientId`; `IoCompletionBasicInformation`, `FileIoCompletionInformation` (replacing `io_completion::entry`); `SectionBasicInformation`, `SectionImageInformation` (replacing the `section` offset modules); `TokenMandatoryLabel`, `ObjectTypeInformation`.
   - Coverage: ntdll_sync, ntdll_section, ntdll_selfcheck, m6_selfcheck, teb_peb, k32_threads, m9_iocp, m9_iocp_pending, m9_createprocess, m9_launcher; host tests `m6.rs` (+ `m6/timers.rs`), `m9_process.rs`, `m9_ports.rs`, `sections.rs`, `inherit.rs`, `tests.rs`.
9. **H9: registry.** This goes together with group C U8, so kernelbase reads the same structs.
   - Files: `registry/info.rs`, `registry/calls.rs`, `registry/hivefile.rs`, `registry/security.rs`.
   - Sites: about 40 + 1 test site.
   - Structs: the `KEY_*` and `KEY_VALUE_*` information structs, `KeyValueEntry`, `KeyOpenSubkeysInformation`/`KeyPidArray`, plus `SecurityDescriptorRelative`, `Sid`, `Acl` and `AceHeader` as headers under a bounds-checked parser.
   - Coverage: m9_registry, m9_uilang, m9_mui, m9_resupdate; host tests `m9_registry.rs`, `registry/info.rs` (`key_classes_match_the_native_sizes`, `value_classes_match_the_native_bytes`), `registry/security.rs`, `m9_uilang_case.rs`, `m9_mui_case.rs`.
10. **H10: the console record and its slots** (private, cross-process).
    - Files: `console.rs`, `console/output.rs`, `console/input.rs`.
    - Sites: 61 consts; the `Record::get`/`set` call sites go through them.
    - Structs: `RecordHeader` and `Slot` of atomics, with offset asserts equal to today's `at::`/`slot::` values. `VERSION` stays unless an offset moves.
    - Coverage: m9_console, m9_conio, m9_crtproc, m9_createprocess, m9_stdinherit, m9_launcher; host tests `m9_console*.rs`, `m9_crtproc_case.rs`.
11. **H11: the family.**
    - Files: `family.rs`.
    - Sites: 128 consts.
    - Structs: header and the 11 table entry structs above.
    - Coverage: host tests `tests/family.rs` and the family.rs unit tests; runtime `children/tests.rs`, `tests/bootstrap.rs`; cases m9_createprocess, m9_window, m9_msg, m9_wait_races, m9_iocp, m9_second_instance, m9_cross_launch.
12. **H12: the share table, the pipe lock files and the lock hints.**
    - Files: `share.rs`, `named.rs`, `locks.rs`.
    - Sites: 49 consts (30 + 18 + 1).
    - Structs: `ShareHeader`, `ShareProc`, `ShareFile`, `ShareRecord`, `PipeSettings`, `SlotRecord`, `Flow`/`FlowDir`. The socket record head becomes a small parser struct (format).
    - Coverage: m9_share, m9_pipes, m9_npipe_id, m9_locks, m9_childpipe; host tests `m9_share.rs`, `m9_named_pipes.rs`, `m9_pipe_quota.rs`, `tests/{share,named,locks}_prefix.rs`.
13. **H13: test sweep.** The abi test sites the units above did not take: `IOSB + 8` 21, OA 6, US 6, CLIENT_ID 3. They move to `abi::IoStatusBlock`, `abi::ObjectAttributes`, `abi::UnicodeString` and `ClientId`. Sites: 36. Coverage: the same host tests.

The format parsers (accelerator, menu, cursor/DIB, PNG, VT, socket records) get no unit here. The separate recommendation for them is bounds-checked parsing; the cursor DIB parser should reuse `crates/gdi` `dib`.

**Done (2026-12-05): every §H unit.** 1 and 2 in part 1; 3 with §A unit
11 (D696); 4 `61f58c22`; 5 and 6 with §F units 2 and 3; 7 `5d071582`
(D302 already names the copy-range input's two sides); 8 `125745f5`
(SYSTEM_BASIC_INFORMATION) and `90729788`; 9 with §C unit 8; 10 D702
`eb5d8e56`, `e6e36bb7`; 11 D703 `dbac80a3`, `7408aff0`; 12 D704
`1591ac59`, `f4565ed9`, and the first-record header as a parser
`a2fd841d`; 13 `c419b572`, then the remaining test scratch as private
layouts in `64912a26`. For each cross-process region a printed offset
table before and after matched, so no `VERSION` changed (console 5,
family 7, share catalog 1, pipe lock files 1); the lock hint file has no
magic or version, and D704 records that it cannot change shape without
adding one first. Left as they are: word strides inside typed byte and
unit fields of the console record and the family arena, all on typed
helpers now.

### Surprises and questions
- **Ruling 8 is wrong about imm32.** The INPUTCONTEXT block is not read by nt-layer, and it is not read by imm32 either.
  - imm32 allocates the 608-byte block and frees it.
  - nt-layer (`Context::input_context`, through runtime `write_block`) writes it into guest memory on LOCK and after every setter.
  - The program reads it.
  - So the D entry should name the host as the writer and the program as the reader. imm32 repeats `BLOCK_SIZE = 608` and `LOGFONTW = 92`, so the size should be one shared const.
  - Question: `hCompStr`…`hPrivate` hold raw addresses into the block, not HIMCC handles. Whether a program's `ImmLockIMCC` on them behaves as on Windows is not checked here.
- **`ResizePseudoConsole`'s block is 12 bytes:** a `u64` HPCON, then a `COORD`, and the host checks `len == 12`. A natural `#[repr(C)]` struct is 16 bytes. Use `hpcon: [u32; 2]` or `packed(4)`, and assert size 12, or the call starts failing with `INVALID_PARAMETER`.
- **Reserved words are checked.** The host rejects a nonzero `read_header` offset 12 and `input_header` offset 4. kernelbase gets the second right by writing `flags` as a `u64`. A struct must have explicit `reserved: u32` fields that are zeroed.
- **`FILE_PIPE_WAIT_FOR_BUFFER.TimeoutSpecified`:** the host reads exactly one byte at 12. kernelbase's `u16` write can become a `u8` with no change on the host side, which answers group C's risk.
- **Duplicates:**
  - dinput-core repeats `INSTANCE_W` (twice: `di.rs:19`, `device.rs:27`), `OBJECT_W` and `CAPS` of nt-layer's dinput, and documents `MAX_RECORDS` in a comment.
  - ports.rs `reply` re-lays `nt_types::sync::io_completion::entry` by `extend` order.
  - The self-relative `UNICODE_STRING` is written three times.
  - cursors.rs re-parses `BITMAPINFOHEADER` beside `crates/gdi` `dib::Info::read`.
  - The registry `KEY_*` information classes are written here by `u32le` sequence and read in kernelbase by 23 literals, with no shared definition.
  - kernelbase reads `screen_info` + 4 by literal, and nt-layer writes `si::WINDOW + 4`.
- **Offset modules outside `nt_types::layout` that §D does not list:** `nt_types::sync::thread::basic_information`, `nt_types::section::{basic_information, image_information}`, `nt_types::file::{notify, notify::ext, pipe, fsctl}`, `nt_types::sync::io_completion::entry`, `nt_types::console::{screen_info, read_header, input_header}`. `nt_types::console::InputRecord` is a byte newtype with literal offsets. These need the same struct replacement as the `layout` modules.
- **Observable bytes a struct conversion must keep:**
  - the `MaximumLength` differences between the three self-relative strings;
  - ports' zero-extended `u64` status in `FILE_IO_COMPLETION_INFORMATION`, so an explicit zeroed pad is needed;
  - `CANDIDATEFORM.dwIndex = u32::MAX` for unset forms;
  - `MSG.lPrivate` left 0;
  - the 12-byte `ResizePseudo` block.
- **Cross-process regions:**
  - The console record, family, share table and pipe lock files are read by several minwine processes at once. Each checks only magic and version.
  - A struct conversion must reproduce every offset bit for bit, or bump `VERSION`. A parent and child from different builds then refuse each other rather than misread.
  - The console lock sits in 64 bytes at 64..128 for sys::shm's robust mutex. The struct should assert that sys's mutex fits.
- **Coverage gaps:**
  - ScrollConsoleScreenBuffer, SetConsoleWindowInfo and the pseudoconsole blocks are reached only through m9_console's compiled-in probe and the nt-layer host tests.
  - I found no minwine case calling `NtQueryOpenSubKeys` (`KEY_OPEN_SUBKEYS_INFORMATION`), only the registry hive probes. I did not verify whether they run under minwine.
  - The imm block is covered by m9_keyboard and imm.rs unit tests only.
- **Grep limits:**
  - `literal_sites.txt` sees none of nt-layer's production layouts, because they are byte buffers. The about 475 production byte-buffer lines are the real migration surface.
  - Of the 105 test sites, 24 are scratch-slot offsets and not layouts.
  - Codegraph lists no users for consts reached through module paths (`at::X`, `slot::X`), so "no users" is not evidence of dead code.

## I. Group I: runtime, sys, loader, gateway, nt-abi, guest-mem, cli

### Summary
| crate | value consts | abi consts | private consts | shared consts | format consts | literal-offset sites | byte-buffer layouts |
|---|---|---|---|---|---|---|---|
| runtime | 318 | 1 | 14 | 0 | 2 | 100 (abi 54, private 21, shared 17, value 8) | 79 |
| sys | 136 | 29 | 0 | 0 | 2 | 0 | 8 |
| loader | 12 | 0 | 5 | 0 | 0 | 0 | 8 |
| nt-abi | 15 | 4 | 0 | 0 | 0 | 21 (abi 14, private 6, value 1) | 12 |
| gateway | 21 | 0 | 0 | 0 | 0 | 14 (abi 5, private 6, value 3) | 0 |
| guest-mem | 0 | 0 | 0 | 0 | 0 | 2 (value 2) | 0 |
| cli | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| **total** | **502** | **34** | **19** | **0** | **4** | **137** (abi 73, private 33, shared 17, value 14) | **107** |

Counts add up: 502 + 34 + 19 + 0 + 4 = 559 = `constants.json` (runtime 335, sys 167, gateway 21, nt-abi 19, loader 17; guest-mem and cli define no integer const). 73 + 33 + 17 + 14 = 137 = `literal_sites.txt` lines.

**Where the layouts are.** Almost none of this group's layouts are named in its own constants: the offsets come from `nt_types::layout` (group J), `nt_types::window` / `nt_types::platform` / `nt_types::syscall` (group J), or are bare literals inside byte-buffer code. So the const columns understate the work; the "byte-buffer layouts" column (one per structure, A and W variants once, handled through `put16/32/64`, `b[a..b].copy_from_slice(&v.to_le_bytes())`, `from_le_bytes(b[a..b])` or `extend_from_slice` sequences, production code only) is the real measure. Only 8 of the 137 literal sites are in production code (`client.rs:130`, `keyboard.rs:222`, `menu.rs:368`, `geometry.rs:353, 1309, 1932, 2237`, `windows.rs:1745`); the rest are host tests.

**Value consts:** error codes, flags, message ids, limits, syscall numbers, `REG_*`-free values, io_uring tags, and about 115 test-fixture addresses (107 in test files, plus `BUF`/`IOSB`/`OA` in `gateway/src/lib.rs`'s test module, `NEST_*` in `sys/gate.rs`, `TEST_*` in `sys/mm.rs`). Fixture addresses name separate scratch slots, not struct fields, so they stay. Duplicates worth a cleanup (not layout): `BAD_POINTER = 998` / `INVALID_PARAMETER = 87` are redefined in 17 runtime files; `WS_*`/`SWP_*`/`SW_*` in `geometry.rs`, `focus.rs`, `menu.rs`, `scroll.rs` duplicate each other and `nt_layer::windows`; `DLL_PROCESS_*` in `lib.rs` and `modules.rs`; `MAX_COMMAND_LINE`/`MAX_RUNTIME_DATA` in `loader/process.rs` and `runtime/children.rs`.

**Literal sites.** abi 73: IOSB/UNICODE_STRING/OBJECT_ATTRIBUTES/CLIENT_ID (and PS_ATTRIBUTE, FILE_PIPE_INFORMATION, FILE_NOTIFY_INFORMATION) fields in nt-abi, gateway, io, dispatch and bootstrap tests (43), MSG/RAWINPUT*/RECT/DIDEVICEINSTANCE/XAudio2 structs in dispatch tests (27), `client.rs:130` IOSB, `menu.rs:368` MENUITEMINFO.fMask, `geometry.rs:1309` POINT.y. private 33: test scratch slots (`ARGS + 16`, `BUF + 0x9000`, `OA + 8` used as a spare slot). shared 17: window result (5), window record (1), APC record (2), audio records (5), ShowWindow plan / create-geometry records (3 production), KUSD `MINWINE_QPC` (1, `clock.rs` test). value 14: 8 element strides, 4 grep false positives (`requests.rs:24`, `transfer.rs:18`, `gateway/lib.rs:367`, `nt-abi/tests.rs:1047`: the literal is in the value, the address uses a const), 2 deliberate unaligned accesses (`guest-mem/tests/direct.rs`).

### Layouts
Readers and writers were traced with codegraph (`codegraph_explore`, callers) and, for the byte forms codegraph cannot see, grep. "consts" counts this group's `constants.json` entries only.

| file | module or struct | class | Windows type, or proposed Rust struct, and where it lives | consts | literal sites | readers and writers (shared) / parser (format) | notes |
|---|---|---|---|---|---|---|---|
| loader/src/process.rs | `process_parameters`, `strings` | abi | `RTL_USER_PROCESS_PARAMETERS` + 5 `UNICODE_STRING`s and their buffers after it; offsets `layout::process_parameters`, `unicode_string` → `nt_types::abi::RtlUserProcessParameters` + existing `abi::UnicodeString` | 0 | 0 | writer loader (placed by runtime `process.rs build`); readers kernelbase/ntdll, runtime `ctrl.rs ignores_ctrl_c` (ConsoleFlags), the child's CRT (RuntimeData) | 15 `put*` sites; `WindowFlags`/`ShowWindowFlags` still missing from `layout` (§C) |
| loader/src/process.rs | `peb` | abi | `PEB` (`layout::peb`, `ALLOC_SIZE`) → `abi::Peb` | 0 | 0 | also written by runtime `process.rs place_activation_contexts` (2 fields), `dispatch.rs set_peb` (`Ldr`); read by `ctrl.rs` | 8 sites |
| loader/src/process.rs | `teb` | abi | `TEB` (`layout::teb`) → `abi::Teb` | 0 | 0 | main and every thread (`runtime/process.rs build_thread`); `modules.rs add_thread` writes `ThreadLocalStoragePointer` | 8 sites |
| loader/src/process.rs | `kuser_shared_data` | abi | `KUSER_SHARED_DATA` static part (`layout::kuser_shared_data`) → `abi::KuserSharedData` | 0 | 0 | the live part is runtime `clock.rs` (next rows) | 14 sites incl. `NtSystemRoot` copy |
| runtime/src/clock.rs | `tick`, `static_fields`, `page_tick_ms` | abi | KUSD time fields as `KSYSTEM_TIME` (High1/Low/High2), `ProcessorFeatures`, QPC frequency → `abi::KSystemTime`; offsets via `offset_of!` | 0 | 0 | writer runtime (atomic `SharedPage::store_u32`); readers ntdll `time.rs`, programs | stays atomic: the struct gives offsets, not a `&mut` |
| runtime/src/clock.rs | `publish_tsc_map` (`MINWINE_QPC` at 0xF00) | shared | minwine block inside KUSD `{ sequence: u32, _: u32, scale: u64, offset: u64 }` → `#[repr(C)] MinwineQpc` in `nt_types::abi` | 0 | 1 (`clock.rs:474`, test) | writer runtime `clock.rs`; readers ntdll `time.rs` (seqlock), guest-common `fastsync.rs` | no D entry names the struct (D109 / D53 describe the mechanism) |
| loader/src/ldr.rs | `ldr_data` | abi | `PEB_LDR_DATA` (`layout::peb_ldr_data`) + `LIST_ENTRY` heads (`head + 8` literal) → `abi::PebLdrData`, `abi::ListEntry` | 0 | 0 | readers ntdll `Ldr*`, kernelbase module walks, programs walking `PEB.Ldr` | |
| loader/src/ldr.rs, runtime/src/modules.rs | `entry`, `link`, `unlink`; `write_lists`, `set_ldr_flags` | abi | `LDR_DATA_TABLE_ENTRY` (`layout::ldr_data_table_entry`); `FULL_DLL_NAME + 2/+8`, `BASE_DLL_NAME + 2/+8`, `links + 8` are `UNICODE_STRING`/`LIST_ENTRY` fields by literal (byte-buffer form, not in the grep) → `abi::LdrDataTableEntry` | 0 | 0 | writers loader bytes, runtime `write_lists` (16-byte Flink/Blink), `set_ldr_flags` (read-modify-write of `Flags`); same readers as above | 27 sites in ldr.rs |
| loader/src/ldr.rs | `SLOT_SIZE`, `NAME_OFFSET`, `MAX_FULL_NAME` | private | slot = entry + `FullDllName` buffer → `#[repr(C)] LdrSlot { entry: LdrDataTableEntry, name: [u16; N] }` in loader | 3 | 0 | | guest reaches it only through the entry's pointers |
| runtime/src/modules.rs | `LdrRegion::{HEADER, SIZE}`, `slot_addr` | private | `{ ldr: PebLdrData` padded to a page, `slots: [LdrSlot; MAX_MODULES] }` | 2 | 0 | | |
| runtime/src/modules.rs | `write_function_table` | shared | Windows-internal `INVERTED_FUNCTION_TABLE` shape with minwine's epoch (`layout::inverted_function_table`, `::entry`) → `#[repr(C)] InvertedFunctionTable { current_size, maximum_size, epoch, overflow, entries: [Entry; MAX_ENTRIES] }` in `nt_types::abi` | 0 | 0 | writer runtime (header, entries, epoch odd/even); readers `crates/rtl/src/unwind.rs` (used by ntdll), ntdll `except.rs` holds the storage as `[AtomicU32; SIZE/4]` (D77) | write order matters (epoch first and last): keep the four `vm.write`s, take offsets from the struct |
| runtime/src/modules.rs | `assign_tls`, `add_thread`, `setup_tls` | abi | `_tls_index` (u32 in the image), `TEB.ThreadLocalStoragePointer`, the pointer array (`array + 8 * index`, a stride) | 0 | 0 | readers: compiler TLS code in programs | `GuestPtr<u64>` / `GuestSlice<u64>`, no new struct |
| runtime/src/process.rs, dispatch.rs, ctrl.rs | `place_activation_contexts`, `set_peb`, `ignores_ctrl_c` | abi | PEB fields (`ActivationContextData`, `SystemDefaultActivationContextData`, `Ldr`), `ProcessParameters → ConsoleFlags` | 0 | 0 | readers ntdll `actctx.rs`, kernelbase; ctrl.rs reads guest-writable memory | projections once `abi::Peb` exists |
| loader/src/thunks.rs | `synthetic_header` | abi | `IMAGE_DOS_HEADER` + `IMAGE_NT_HEADERS64` (e_lfanew 0x3C, COFF +2/+16/+18, optional header +24…+108 by literal, ~17 offsets) → the `pe`/`pe-core` header structs | 0 | 0 | reader guest `RtlImageNtHeader`; goblin in the test | written into guest memory, so not a "format" row |
| loader/src/thunks.rs, runtime/src/modules.rs | `stub`, `thunk`; `THUNK_SIZE`, `STUB_SIZE`, `ThunkPool::{REGION, PER_REGION}` | shared + private | the stub builds `RawCall` at `rsp+0x20` in machine code (nr +0x20, argc +0x24, args +0x28, `rep stosq` 15 qwords, frame 0xB8) → displacements from `offset_of!(RawCall, …)` and `MAX_ARGS - 1` with a const assert; the region (stub, then 16-byte thunks) stays a private layout | 4 | 0 | writer: stub code in guest memory; reader runtime `dispatch` → `MinwineFailClosedThunk` | nothing ties the instruction bytes to `RawCall` today |
| runtime/src/dispatch.rs | `dispatch` (`raw[4..8]`) | shared | `RawCall` (`nt_types::syscall`, already `#[repr(C)]` with `to_bytes`/`from_bytes`) | 0 | 0 | writers ntdll stubs, guest-common `ptr::gate_call`, every DLL's `call_e`, C guest progs (`m9_platform_video.c` `Raw`), the fail-closed stub; readers runtime, gateway, nt-abi | `argc` read by literal duplicates `from_bytes`; use `offset_of!(RawCall, argc)` |
| runtime/src/apc.rs | `next_user_apc` | shared | `[u64; 4]` `{ routine, context, argument1, argument2 }` → `#[repr(C)] UserApcRecord` in `nt_types::abi` | 0 | 2 (`dispatch/tests/apc.rs:119, 483`) | writer runtime `apc.rs`; reader ntdll `stubs.rs run_user_apcs` (`[u64; 4]`, positional); decoder nt-abi `local.rs` `out_ptr(a[0], 8)` | confirms ruling 8 (D249) |
| runtime/src/dispatch.rs, nt-abi/src/local.rs | CreateProcess outputs; `decode_create_process` | shared | `layout::create_process` request block → `#[repr(C)] CreateProcessRequest` in `nt_types` (§C's candidate) | 0 | 0 | writer kernelbase `create.rs`; readers nt-abi (`u32_at`/`u64_at` over `cp::`, 20 sites), runtime writes `PROCESS_HANDLE`…`THREAD_ID` back | one struct serves §C's row too |
| runtime/src/client.rs | `Client` scratch page | private | `HANDLE_OUT` 0, `IOSB` 0x10, `INFO` 0x20, `OA` 0x40, `NAME` 0x80 (`us[0..2]`, `[2..4]`, `[8..16]` literals), `NAME_BUF` 0x100, `DATA` 0x1000 → `#[repr(C)] Scratch { handle, iosb: IoStatusBlock, info: FileStandardInformation, oa: ObjectAttributes, name: UnicodeString, name_buf, data }` | 10 | 1 (`client.rs:130`, IOSB.Information) | runtime only (its own calls through the gateway) | the fields inside are abi structs that exist in `nt_types::abi` |
| runtime/src/local.rs | `query` | abi | `MEMORY_BASIC_INFORMATION` (`layout::memory_basic_information`) → `abi::MemoryBasicInformation` | 0 | 8 private (`local/tests.rs` ARGS slots) | reader kernelbase `VirtualQuery` | |
| runtime/src/timers.rs, nt-abi/src/local.rs | `query_timer`; `TIMER_BASIC_INFORMATION` | abi | `TIMER_BASIC_INFORMATION` (RemainingTime i64, TimerState u8, 16) → `abi::TimerBasicInformation` | 1 | 0 | | |
| nt-abi/src/local.rs | `decode_set_timer_ex`; `TIMER_SET_COALESCABLE` | abi | `TIMER_SET_COALESCABLE_TIMER_INFO` (48: due 0, routine 8, context 16, WakeContext 24, period 32, delay 36, previous 40) + `COUNTED_REASON_CONTEXT` header (version, flags) | 1 | 0 | | |
| nt-abi/src/local.rs | `thread_attributes`; `PS_ATTRIBUTE_SIZE` | abi | `PS_ATTRIBUTE_LIST` { TotalLength; `PS_ATTRIBUTE` [Attribute, Size, Value, ReturnLength] } | 1 | 2 (`dispatch/tests.rs:445–446`, runtime) | | |
| runtime/src/spawn.rs, nt-abi/src/lib.rs | `start_thread_with`; `NtOpenThread`/`NtOpenProcess` | abi | `CLIENT_ID` (`p`, `p.checked_add(8)`; written as bytes) → `abi::ClientId` | 0 | 2 (`nt-abi/tests.rs:1126–1127`) | | the `checked_add(8)` form escapes the grep |
| nt-abi/src/lib.rs | `read_unicode_string`, `read_ansi_string` | abi | `UNICODE_STRING`/`ANSI_STRING` (`hdr[0..2]`, `hdr[2..4]` literals + `layout::unicode_string::BUFFER`) | 0 | 8 (nt-abi tests) + 9 in runtime/gateway tests | `nt_types::abi::UnicodeString`/`AnsiString` exist and are not used here |
| nt-abi/src/lib.rs | `read_object_attributes` | abi | `OBJECT_ATTRIBUTES` (`layout::object_attributes`) | 0 | 4 runtime tests | `abi::ObjectAttributes` exists, unused |
| nt-abi/src/lib.rs | `Output::io_status` | abi | `IO_STATUS_BLOCK` (`layout::io_status_block`) | 0 | 4 nt-abi + 10 runtime/gateway tests | `abi::IoStatusBlock` exists, unused |
| nt-abi/src/registry.rs | `read_security_descriptor` | abi | `SECURITY_DESCRIPTOR` (40) / `SECURITY_DESCRIPTOR_RELATIVE` (20), `SID` and `ACL` headers, all by literal; also rebuilds a self-relative SD | 0 | 0 | | not in nt_types |
| nt-abi/src/registry.rs | QueryMultipleValues; `VALUE_ENTRY_SIZE` | abi | `KEY_VALUE_ENTRY` (24) | 1 | 0 | | same struct §C wants for kernelbase |
| nt-abi/src/window.rs, runtime/src/windows.rs | `decode`; `window_request` | shared | window call: args `[u64; 12]` (`ARG_BYTES` 96) and result `{ value: u64, error: u32, _: u32 }` (`RESULT_BYTES` 16) → `#[repr(C)] WindowCall`, `WindowResult` in `nt_types::window` | 0 | 5 (`out + 8` in 5 dispatch tests) | writers/readers: `call_e` in user32, gdi32, imm32, shcore, kernelbase `power.rs`, xinput1_4, dinput-core, mmdevapi, xaudio2_9 (each declares `[u64; 12]`, `[u64; 2]`) | 9 guest copies of one envelope |
| runtime/src/windows.rs, focus.rs, hooks.rs, paint.rs | `write_record`, focus steps, hook `step_record`/FORWARD, BEGIN/END_PAINT | shared | `nt_types::window::record` (64 = `[u64; 8]`: KIND, HWND, MESSAGE, WPARAM, LPARAM, PROC, FLAGS, EXTRA) → `#[repr(C)] Record` | 0 | 1 (`windows.rs` test 724) | writers runtime (paint.rs fills `rec[8..16]`, `[16..24]`, `[40..48]`, `[56..64]` by literal); reader user32 (`Record = [u64; 8]`, `rec::X / 8`) | |
| runtime/src/windows.rs | `next`, MSG copies | abi | `MSG` (48, `nt_layer::messages` `bytes()`/`Message::read`) → `abi::Msg` (ruling 5) | 0 | 7 dispatch tests | program | owner is nt-layer |
| runtime/src/windows.rs | `copy_in`; `COPY_SIZE` | abi | `COPYDATASTRUCT` (`cds[0..8]`, `[8..12]`, `[16..24]`) + data | 1 | 0 | program's WM_COPYDATA handler | |
| runtime/src/geometry.rs, mouse.rs, menu.rs, paint.rs, shape.rs, scroll.rs, text.rs | `read_rect_at`/`write_rect_at`, `map_points`, `write_point`, clip | abi | `RECT` (through `gdi::rect::Rect::{to_bytes, from_bytes}`), `POINT` → `abi::Rect`, `abi::Point` (ruling 5) | 0 | 1 (`geometry.rs:1309`) + 1 test | | gdi's `Rect` keeps its own byte codec |
| runtime/src/geometry.rs | `dpi_call` | abi | `NONCLIENTMETRICSW/A` (504/344, `nt_layer` `bytes_w/bytes_a`), `LOGFONTW/A`, `ICONMETRICSW/A` (108/76, built by `extend`) | 0 | 0 | | |
| runtime/src/geometry.rs | `monitor_info`, `display_device`, `devmode`, `change_display` | abi | `MONITORINFO(EX)W/A`, `DISPLAY_DEVICEW/A`, `DEVMODEW/A` (written by `extend` sequences; read back at computed `off + 4`, `off + 8`, `at + 16`) | 0 | 0 | | 4 structs, A and W |
| runtime/src/geometry.rs, focus.rs | `read_windowpos`/`write_windowpos`, `pos_minmax`/`read_minmax`, NCCALCSIZE, `placement`, `create_geometry` step 3 | abi | `WINDOWPOS` (40), `MINMAXINFO` (`[i32; 10]`), `NCCALCSIZE_PARAMS`, `WINDOWPLACEMENT` (44), `CREATESTRUCTW` (cy 32 … style 48) | 0 | 0 | program window procedures | |
| runtime/src/geometry.rs | `monitors_call` | shared | entry `{ hmonitor: u64, rect: RECT }` (24) → `#[repr(C)] MonitorEntry` in `nt_types::window` | 0 | 0 | reader user32 `geometry.rs EnumDisplayMonitors` (`[u64; 3 * 16]`) | |
| runtime/src/geometry.rs | `mm_unset`, `show_plan` (`out + 48`), `create_geometry` (`at`, `at + 8`) | shared | ShowWindow plan record (slot 6 = MINMAXINFO*), create-geometry `[rect*, minmax*]` → `#[repr(C)]` records in `nt_types::window` | 0 | 3 (`geometry.rs:353, 1932, 2237`) | user32 geometry/show code | |
| runtime/src/menu.rs | `read_item_info`, `write_item_info`, GET_ITEM, `read_menu_info`, `bar_info` | abi | `MENUITEMINFOW` (80/72), `MENUINFO` (40), `MENUBARINFO` (48) | 0 | 1 (`menu.rs:368`) | program | |
| runtime/src/focus.rs | `class_op` INFO | abi | `WNDCLASSEXW` (writes 4..64 and 72..80, keeps cbSize and lpszClassName) | 0 | 0 | | |
| runtime/src/focus.rs, keyboard.rs, clipboard.rs | `relation_op`, HKL list, EMPTY | shared | plain `[u64]` lists (HWND, HKL, freed handles): strides, no struct → `GuestSlice<u64>` | 0 | 0 (strides counted as value) | reader user32 `lib.rs listed` (destroy, EnumChildWindows), keyboard/clipboard code | ruling 8 has the direction reversed (below) |
| runtime/src/focus.rs | `prop_op` LIST | shared | `{ atom: u64, value: u64 }` → `#[repr(C)] PropEntry` in `nt_types::window::prop` | 0 | 0 | reader user32 `props.rs enum_props` (`16 * i`, `+ 8`) | |
| runtime/src/paint.rs | BEGIN_PAINT | abi | `PAINTSTRUCT` (72: hdc 0, rcPaint 12) | 0 | 0 | | |
| runtime/src/paint.rs, gdi_dc.rs | `write_free`, `write_free_bits`; GDI_DIB_PREPARE; GDI_STRETCH_DIBITS | shared | free record `{ base: u64, len: u64 }`, DIB prepare `{ size: u64, flags: u64 }` (flags alone at `+8` on refusal), StretchDIBits block `[u64; 13]` → structs in `nt_types::window` | 0 | 0 | gdi32 `lib.rs free_bits` (`[u64; 2]`), CreateDIBSection, StretchDIBits | |
| runtime/src/gdi_dc.rs | `read_points`, XFORM, palette, gamma, ICM | abi | `POINT` arrays, `XFORM` (6 f32), `LOGPALETTE` header (`palNumEntries` at 2) + entries, `RGBQUAD` arrays, gamma ramp (3 × 256 u16) | 0 | 0 | | |
| runtime/src/text.rs | CREATE_FONT, METRICS, glyph, ExtTextOut, `enum_fonts` | abi + shared | `LOGFONTW` (92, parsed in gdi), `TEXTMETRICW/A`, `GLYPHMETRICS`, `RECT`, dx array; `ENUM_RECORD` = LOGFONTW + metrics (shared) | 0 | 0 | ENUM_RECORD reader gdi32 `text.rs` (`t::ENUM_RECORD`) | |
| runtime/src/audio.rs | `endpoint_record`, `notification_record`, `open_record`, `status_record` | shared | ENDPOINT (560), NOTIFICATION (48), OPEN (24), STATUS (136); sizes in `nt_types::window::audio`, every offset a literal (`put32(b, 16, …)` … `put64(b, 128, …)`) → one `#[repr(C)]` per record in `nt_types::window::audio` | 0 | 5 (`audio_tests.rs`) | writer runtime; reader `crates/wasapi` `table.rs`/`stream.rs` (own literal offsets) used by mmdevapi (asserts sizes only) | host and guest define the offsets twice |
| runtime/src/audio.rs, dinput.rs | `guid_from`, `endpoint`; CREATE/STATUS | abi | `GUID` (16) → `abi::Guid` | 0 | 0 | | `platform::audio::Guid` has its own codec |
| runtime/src/rawinput.rs | register, registered, devices, device info, data, buffer | abi | `RAWINPUTDEVICE` (16), `RAWINPUTDEVICELIST` (16), `RID_DEVICE_INFO`, `RAWINPUTHEADER`/`RAWINPUT` (nt-layer `record.bytes()`), 8-byte alignment in GetRawInputBuffer | 0 | 11 (`dispatch/tests/windows.rs`) | program | |
| runtime/src/hooks.rs | `kbd`, `msll` | abi | `KBDLLHOOKSTRUCT`, `MSLLHOOKSTRUCT` (32 each) | 0 | 0 | low-level hook procedures | |
| runtime/src/cursor.rs | GET_INFO, `icon_indirect`, CARET_INVERT | abi + shared | `ICONINFO` (32), `POINT`; caret record `[hwnd, x, y, w, h]` (shared) | 0 | 0 | caret: user32 | |
| runtime/src/imm.rs | comp/cand forms, font, status, `area` | abi | `COMPOSITIONFORM` (28), `CANDIDATEFORM` (32), `LOGFONT`, `POINT`; stored as raw `[u8; N]` and parsed by literal in `area` (`d(&b, 16)` …) | 0 | 0 | imm32, program | |
| runtime/src/imm.rs | `write_block` | shared | `INPUTCONTEXT` (bytes from `nt_layer` `input_context`) + 4 sub-block headers (`dwSize`) in imm32's locked block | 0 | 0 | writer runtime `imm.rs` (nt-layer builds the bytes); readers imm32 `ImmLockIMC` callers, programs | ruling 8 correction (below) |
| runtime/src/imm.rs | TAKE | shared | event record `[0, hwnd, msg, wparam, lparam]` | 0 | 0 | imm32 | |
| runtime/src/shape.rs, mouse.rs, scroll.rs, clipboard.rs | layered attrs, TRACK_QUERY, scroll INFO, GET | shared | `{ key: u32, alpha: u32, flags: u32 }`, `[flags, hwnd, hover]`, `[i32; 7]`, clipboard step `[kind, a, b]` → small `#[repr(C)]` records in `nt_types::window` | 0 | 0 | user32 (`scroll.rs state` reads `[i32; 7]`) | |
| runtime/src/shape.rs | `message_filter` | abi | `CHANGEFILTERSTRUCT` (cbSize 0, ExtStatus 4) | 0 | 0 | | |
| runtime/src/keyboard.rs | key state, accelerators, KLID | abi | `BYTE[256]`, `ACCEL` (6, `nt_layer` `Accel::read/bytes`) | 0 | 0 | | |
| runtime/src/xaudio2.rs | `read_sends`, `master_create`, `source_create`, `submit`, `state`, filters, `perf`, `pass` | shared + abi | shared: send list `{ voice_id: u64, flags: u64 }` (16), master answer `{ vid: u32, quantum: u32 }`; abi: `WAVEFORMATEX(TENSIBLE)` (`sys::faudio::SourceFormat`), `XAUDIO2_BUFFER`/`VOICE_STATE`/`FILTER_PARAMETERS`/`PERFORMANCE_DATA`/`VOICE_DETAILS` (through `crates/xaudio2` `layout`) | 0 | 4 abi tests (`perf + 40/44`, reverb `p + 4/53`) | shared ones: xaudio2_9 | xaudio2's `layout` belongs to group G/H |
| runtime/src/xaudio2/fx.rs | `read_chain`, `x3d_init`, `x3d_calc`, parameters | shared + abi | shared: chain entry `{ effect_id, initial_state, output_channels }` (24); abi: `X3DAUDIO_HANDLE` (20, `h[4..8]`), `X3DAUDIO_DSP_SETTINGS` (`x3d::dsp`), reverb/EQ/echo/meter parameters | 0 | 1 (`handle + 0x44`) | chain: xaudio2_9 | |
| runtime/src/power.rs | `power_op` | abi | `SYSTEM_POWER_STATUS` (`nt_layer` `bytes()`) | 0 | 0 | | |
| runtime/src/platform.rs, nt-abi/src/platform.rs | `platform_request`; `decode` | shared | request header (32: version, op, length, timeout, generation, id) and completion header (64: version 0, status 4 never written, length 8, generation 16, sequence 24, request id 32, owner tid 40, guest tid 44, pumps 48, worker tid 56); `nt_types::platform` has sizes only → `#[repr(C)] PlatformRequest`, `PlatformCompletion` there | 0 | 0 | C guest progs `m9_platform_video.c` (`Request`, completion struct); guest-common `platform.rs` passes opaque bytes and has no caller | no Rust guest encoder exists |
| nt-abi/src/platform.rs, runtime/src/callbacks.rs | `decode_callback`; `callback_request` | shared | callback frame `{ version, count, float_mask, reserved: u32; args: [u64; 16] }` → `#[repr(C)] CallbackFrame` | 0 | 0 | writer C prog `m9_callback_abi.c` (`Frame`) | |
| runtime/src/geometry.rs | `native_place` | format | platform service `Place` payload (7 × i32), host to host | 0 | 0 | parser runtime; writer `crates/platform` | |
| runtime/src/launch.rs | `has_pe_signature` | format | PE `e_lfanew` | 0 | 0 | ad hoc; `crates/pe` has the parser | |
| runtime/src/identity.rs | `block`, `version_strings`, `icon_png`, `png` | format | `VS_VERSIONINFO` blocks, `GRPICONDIR` entries, PNG chunks (written) | 0 | 0 | ad hoc, slice-based | |
| runtime/src/children.rs | `send`, `receive`, `ack`, `decode_record` | format | child hand-off socket protocol (hello 32, header 32, ack 16, then a `Writer`/`Reader` stream) | 2 | 0 | parser children.rs (cursor `Reader`, partly struct-free) | |
| sys/src/signals.rs | `build_frame`; `FLT_SAVE_USED` | abi + shared | `CONTEXT`, `EXCEPTION_RECORD`, `MACHINE_FRAME` (`er::INFORMATION + 8/+16` literals) inside minwine's `layout::exception_frame` (D76) → `abi::Context`, `ExceptionRecord`, `MachineFrame`, `#[repr(C)] ExceptionFrame` in `nt_types::abi` | 1 | 0 | writer host signal handler (frame on the guest stack); reader ntdll `KiUserExceptionDispatcher` (`except.rs`) | 28 sites; ruling 5's first two structs |
| sys/src/signals.rs | `SIGINFO_*`, `UC_GREGS`, `UC_FPSTATE`, `reg::*`, `FP_SW_MAGIC`, `XSAVE_XSTATE_BV` | abi (Linux/CPU) | `siginfo_t`, `ucontext_t.uc_mcontext` gregs, `_fpx_sw_bytes` at 464, XSAVE header at 512 → `libc` types or a local `#[repr(C)]` with asserts | 27 | 0 | host kernel | not a guest layout |
| sys/src/fp.rs | `supports_daz`, x87 CW | abi (CPU) | FXSAVE area (MXCSR_MASK at 28, FCW at 0) → `abi::XmmSaveArea32` (`layout::xmm_save_area`) | 0 | 0 | | |
| sys/src/faudio.rs, faudio/ffi.rs | `SourceFormat::from_bytes`, `pcm`; `F3DAUDIO_HANDLE_BYTESIZE` | abi | `WAVEFORMATEX` (cbSize at 16), `X3DAUDIO_HANDLE` size → `abi::WaveFormatEx` (ruling 5) | 1 | 0 | runtime xaudio2 | |
| sys/src/terminal.rs | `choose`, `parse`; `RECORD_SIZE` | format | status record `MWST` (16) | 1 | 0 | parser `terminal::parse`; cli tests read it again (`cli/tests/common u32_at`) | |
| sys/src/tty.rs | `to_bytes`, `from_bytes`; `TERMIOS_SIZE` | format | `termios` serialized for the child | 1 | 0 | tty.rs | |
| sys/src/fs.rs, notify.rs | `list_dir`, `parse_events` | format (Linux) | `linux_dirent64` (`d_reclen` at 16), `inotify_event` (16-byte head) | 0 | 0 | ad hoc | `libc` has both |

guest-mem: no layout of its own; `GuestMemoryExt::{read,write}_u*` are the mechanism every row uses, and its `GuestPtr<T>` has no field projection or `Pod` read yet. cli: none outside its tests.

### Migration units
Each is one commit, in this order. "Sites" counts offset uses (const or literal) on both sides.

1. **guest-mem typed access.** `GuestMemoryExt::{read_pod, write_pod}` for `#[repr(C)]` plain types and `GuestPtr<T>` field projection (`field!`/`offset_of!`), mirroring guest-common's. Files: `crates/guest-mem/src/lib.rs`. Sites 0. Structs: none. Covers: guest-mem tests (`tests/direct.rs`), all host tests below.
2. **nt-abi on `nt_types::abi`.** `read_unicode_string`, `read_ansi_string`, `read_object_attributes`, `Output::io_status`, CLIENT_ID reads; runtime `client.rs` scratch as a struct; `spawn.rs` CLIENT_ID. Files: `nt-abi/src/lib.rs`, `registry.rs` (names), `runtime/src/client.rs`, `spawn.rs`. Sites ≈ 40. Structs: existing `UnicodeString`, `AnsiString`, `ObjectAttributes`, `IoStatusBlock`; new `ClientId`. Covers: nt-abi `tests.rs` (`object_attributes_and_unicode…`, `malicious_*`), gateway tests, runtime `io/tests.rs`, `client.rs` tests; conformance `ntdll_io`, `ntdll_m4`, `m9_registry`.
3. **RawCall everywhere.** `dispatch.rs` argc via the struct; fail-closed stub displacements from `offset_of!` with const asserts. Files: `runtime/src/dispatch.rs`, `loader/src/thunks.rs`. Sites ≈ 6. Structs: `RawCall` (exists). Covers: `nt_types` `raw_call_roundtrip`, loader `thunks_jump_to_the_stub`, runtime modules tests; conformance `m7_selfcheck` (fail-closed imports), every case through the gate.
4. **APC record.** `UserApcRecord` used by runtime `apc.rs`, ntdll `stubs.rs`, nt-abi `local.rs`. Sites 8. Covers: runtime `dispatch/tests/apc.rs`, nt-abi `MinwineNextUserApc` test; conformance `m9_apc`, `m9_apc_caught`, `m9_apc_ex`, `m9_apc_unhandled`, `m9_apc_unhandled_remaining`.
5. **Window bridge envelope.** `WindowCall`, `WindowResult`, `Record` in `nt_types::window`; nt-abi `window.rs`, runtime `windows.rs` (`window_request`, `write_record`), `focus.rs`, `hooks.rs`, `paint.rs` record fills, and the nine guest `call_e` wrappers. Sites ≈ 45. Covers: runtime `dispatch/tests/windows.rs`, `gamepad.rs`, `dinput.rs`, `audio.rs`, `xaudio2.rs`; conformance `m9_window`, `m9_msg`, `m9_focus`, `hooks`, `m9_wnd_state`.
6. **Process start structures.** `Peb`, `Teb`, `RtlUserProcessParameters`, `KuserSharedData` (static part) in `nt_types::abi` (§D's order puts `teb` third); loader `process.rs`, runtime `process.rs`, `dispatch.rs set_peb`, `ctrl.rs`, `modules.rs add_thread/setup_tls`. Sites ≈ 50. Covers: loader `process/tests.rs` (`process_parameters_layout`, `process_parameters_carry_the_runtime_data`), runtime `process/tests.rs`; conformance `teb_peb`, `ntdll_m4`, `k32_tlsthreads`, `m9_runtimedata`, `m9_actctx`, `m9_console`.
7. **Loader data.** `PebLdrData`, `LdrDataTableEntry`, `ListEntry`, private `LdrSlot`/`LdrRegion`; loader `ldr.rs`, runtime `modules.rs write_lists/set_ldr_flags`. Sites ≈ 35. Covers: loader `ldr.rs` tests, runtime `modules/tests.rs` (`the_ldr_lists_follow_load_and_initialization_order`); conformance `ntdll_m4`, `k32_dllmain`, `k32_delay`, `m9_delayload`.
8. **KUSD clock and `MinwineQpc`.** `KSystemTime`, `MinwineQpc`; runtime `clock.rs`, ntdll `time.rs`, guest-common `fastsync.rs`. Sites ≈ 35. Covers: `clock.rs` tests; conformance `k32_qpc`, `ntdll_sync`, `m9_fastsync_races`.
9. **Exception frame.** `Context`, `ExceptionRecord`, `MachineFrame`, `ExceptionFrame`, `XmmSaveArea32`; `sys/signals.rs build_frame`, `fp.rs`, ntdll `except.rs` (group D side). Sites ≈ 35. Covers: `sys/signals/tests.rs`; conformance `null_deref`, `k32_seh`, `k32_veh`, `k32_context`, `k32_threadfault`, `math_except1`, `k32_failfast_*`. The Linux `ucontext_t`/`siginfo_t` offsets move to `libc` types in a separate host-only commit.
10. **Inverted function table.** `InvertedFunctionTable`; runtime `modules.rs`, `crates/rtl/src/unwind.rs`, ntdll `except.rs`. Sites ≈ 25. Covers: runtime `the_inverted_function_table_follows_loads_and_unloads`, rtl unwind tests; conformance `k32_seh`, `cxxeh_xdll`, `k32_dyntable`, `crt_seh_filter_dll`.
11. **CreateProcess request** (with §C's kernelbase unit). nt-abi `decode_create_process`, runtime `dispatch.rs` outputs, kernelbase `create.rs`. Sites ≈ 30. Covers: nt-abi `the_request_block_is_copied_in`, `malicious_request_blocks`; runtime `tests/bootstrap.rs`; conformance `m9_createprocess`, `m9_runtimedata`, `m9_crtproc`, `m9_cross_launch`.
12. **Remaining NT structures in nt-abi and runtime.** `PS_ATTRIBUTE_LIST`, `TIMER_SET_COALESCABLE_TIMER_INFO`, `COUNTED_REASON_CONTEXT`, `TIMER_BASIC_INFORMATION`, `KEY_VALUE_ENTRY`, `SECURITY_DESCRIPTOR(_RELATIVE)`/SID/ACL headers, `MEMORY_BASIC_INFORMATION`. Files: nt-abi `local.rs`, `registry.rs`; runtime `local.rs`, `timers.rs`. Sites ≈ 45. Covers: nt-abi tests, runtime `local/tests.rs`, `dispatch/tests/apc/timers.rs`; conformance `m9_timer`, `m9_registry`, `k32_threads`, `k32_rwx`.
13. **Private bridges with C guest programs.** `PlatformRequest`, `PlatformCompletion`, `CallbackFrame` in `nt_types::platform`; nt-abi `platform.rs`, runtime `platform.rs`, `callbacks.rs`. Sites ≈ 25. Covers: nt-abi platform tests; conformance `m9_callback_abi`, `m9_platform_video` (needs Wayland).
14. **Audio records.** ENDPOINT, NOTIFICATION, OPEN, STATUS structs in `nt_types::window::audio`, used by runtime `audio.rs` and `crates/wasapi` `table.rs`/`stream.rs`. Sites ≈ 55. Covers: runtime `audio_tests.rs`, wasapi `records_parse_at_the_abi_offsets`; conformance `m9_audio_service`, `m9_wasapi*`, `m9_mmdevice` (audio: the user's go-ahead first, ruling 7).
15. **user32/gdi32 Win32 structures** (needs ruling 5's `RECT`, `POINT`, `MSG`, `LOGFONT` first), in four commits: (a) geometry: WINDOWPOS, MINMAXINFO, NCCALCSIZE_PARAMS, WINDOWPLACEMENT, CREATESTRUCTW, MONITORINFOEX, DISPLAY_DEVICE, DEVMODE, NONCLIENTMETRICS, ICONMETRICS, COPYDATASTRUCT, WNDCLASSEXW (≈ 90 sites; `m9_dpi`, `m9_wnd_state`, `m9_window`, `m9_focus`); (b) menus: MENUITEMINFOW, MENUINFO, MENUBARINFO (≈ 35; dispatch menu tests, `m9_focus`; GetMenuItemInfo's 72-byte form has no case); (c) paint and text: PAINTSTRUCT, XFORM, LOGPALETTE, TEXTMETRIC, GLYPHMETRICS (≈ 30; `m9_gdi`, `gdi_draw`, `gdi_font_enum`, `gdi_glyph`); (d) input: RAWINPUT*, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, ICONINFO, CHANGEFILTERSTRUCT, ACCEL, COMPOSITIONFORM, CANDIDATEFORM (≈ 60; `m9_mouse_raw`, `hooks`, `m9_keyboard`, `m9_mouse_controls`, `m9_shape`; the IMM forms have no case, ruling 7).
16. **user32/gdi32/xaudio2_9 bridge records** (shared, small): monitor entry, plan and create-geometry records, prop entry, scroll state, clipboard/caret/track/layered/IMM-event records, free and DIB-prepare records, StretchDIBits block, ENUM_RECORD, INPUTCONTEXT sub-block headers, xaudio2 send/chain/master records. Sites ≈ 70, each record with its guest reader in the same commit. Covers: dispatch tests, `m9_focus`, `m9_dpi`, `m9_gdi`, `gdi_font_enum`, `m9_xaudio2` (audio go-ahead).
17. **Formats** (bounds-checked parser structs, not `#[repr(C)]`): synthetic PE header and `has_pe_signature` onto `crates/pe`; identity's version/icon/PNG; children's protocol; terminal record; termios; dirent64/inotify onto `libc`. Covers: loader `synthetic_header_is_a_pe_with_no_exports`, runtime `identity`/`children` tests, `sys` terminal/notify/fs tests, `cli/tests/status_fd.rs`; conformance `png_icons`, `m9_createprocess`.

**Done (2026-12-05): every §I unit but 14 (audio).** 1 in part 1; 2
`e5d841aa`; 3 D700 `93ed716b`, `b80404b6`; 4 D705 `87dee454`, `7515a26a`;
5 `0cfb1f7b` (one 64-byte struct per arm; D694 left the choice to this
commit); 6 `b203987e`; 7 `07521d3f`; 8 D697 `8ef8ed7d`, `1779969f`; 9
D698 `a57a46d9`, `90a63d0b`, and the Linux signal frame through `libc`'s
types `4fd2825d`; 10 D699 `b731bbc1`, `3f8fd994`; 11 D701 `a9808d38`,
`68491b96`; 12 `e94a0e1c`; 13 D707 `dab0cec2`, `5726ab45` (the C side
asserts the same offsets); 15 `7576c0d8`, `af71e79f` (test), `5e54b2db`,
`b01eaea2` (test), `6a719284`, `0c4a9858`, `2fcfd0f2` (test), `6594accc`,
`e0d474b7` (test), `9afc96cf`; 16 D706 `40a664cb`, `b60d1c76` (test),
`663284cd`, `e96d764e` (test), `4ba5c3fb`; 17 `8e4e9ae3` (test),
`ac05e2ec`, `b9a0e9a7` (test), `3b0b1d27`, `fd523263`, `66dc6db0`,
`28e7323b`, `c51cab61` (tests), `0165dee1`. runtime's test scratch is
typed in `2d8674b1`. Rule 13 stopped one branch: nt-abi
`read_security_descriptor`'s absolute form, which no case or test
reaches, keeps its literal slicing. `f41c1563` fixed a pre-existing
defect on its own: sys `tty.rs` copied `termios` with its padding into
bytes. What is left: unit 14 and the xaudio2 records of unit 16 (audio).

**Done (2026-12-05): units 14 and 16's xaudio2 records.** 14 is §J 7
(D709 `5d0c1239`, `2f48db7f` test, `76db9eaf`); 16's send, chain and
master records are D715 `d26064a6`, `8168c9c9` (test), `35131a86`.
Nothing is left in group I.

### Surprises and questions
- **Ruling 8 corrections.** (1) user32's property list and HWND arrays are *written* by `crates/runtime/src/focus.rs` (`prop_op` LIST, `relation_op`) and *read* by user32 (`props.rs enum_props`, `lib.rs listed`), not the other way round. The HWND arrays are plain `[u64]` strides and need no struct; the property list needs `PropEntry`. (2) imm32's INPUTCONTEXT is not read by nt-layer: nt-layer builds the bytes (`input_context`), `runtime/src/imm.rs write_block` writes them and four sub-block `dwSize` headers into imm32's locked block, and imm32 and the program read them. (3) The APC record is confirmed: runtime `apc.rs` writes, ntdll `stubs.rs run_user_apcs` reads `[u64; 4]`, nt-abi checks 8-byte alignment.
- **Defined twice, host and guest.** The audio records: runtime `audio.rs` writes every field at a literal offset, `crates/wasapi` reads them at its own literals; mmdevapi's const asserts compare sizes only, so a moved field passes ci until an audio case runs (and those need the user's go-ahead). The nine guest `call_e` wrappers each declare the window envelope as `[u64; 12]` / `[u64; 2]` with no shared type. The fail-closed stub hard-codes RawCall's offsets in instruction bytes.
- **Structs that exist but are not used.** `nt_types::abi` already has `UnicodeString`, `AnsiString`, `ObjectAttributes`, `IoStatusBlock`; nt-abi decodes all four from bytes (`hdr[0..2]`, `hdr[2..4]` literals plus `layout::*` consts), and `runtime/client.rs` builds a UNICODE_STRING with `us[0..2]`, `us[2..4]`, `us[8..16]`. So `layout::unicode_string`/`object_attributes`/`io_status_block` duplicate `abi` (group J should drop them when unit 2 lands).
- **A bridge with no Rust guest side.** The platform request/completion and callback frames (`nt_types::platform`) are decoded and encoded by the host at literal offsets, but the only guest code that builds them is C in `tests/guest-progs/m9_platform_video.c` and `m9_callback_abi.c`; `guest-common/src/platform.rs::request` has no caller and `MinwineCallback` has none in `guest-dlls/`. The completion's `status` field (offset 4) is never written. Is the bridge meant to keep a Rust client?
- **Atomic and ordered writes.** KUSD time fields (High2, Low, High1), `MINWINE_QPC` (seqlock) and the inverted function table's epoch rely on the order of separate stores. A struct must only supply offsets there (`offset_of!` with atomic stores); a whole-struct `write_pod` would break readers on other threads.
- **Partial writes that look like a struct but are not.** `class_op` writes WNDCLASSEXW in two pieces to keep `cbSize` and `lpszClassName`; `display_device` writes only `cb` bytes of a DISPLAY_DEVICE (run r3, device-small-cb); `GDI_DIB_PREPARE` writes only `flags` at `+8` on refusal. A typed rewrite must keep these exact byte ranges.
- **Coverage gaps (ruling 7).** No case reaches `NtSetTimerEx`'s `COUNTED_REASON_CONTEXT`, the absolute-form security descriptor, `MENUITEMINFO` with cbSize 72, the IMM forms and font, or the synthesized-module PE header beyond the loader unit test; DEVMODE's read path (`ChangeDisplaySettings`) is covered only by `m9_dpi`'s native probe.
- **Not in this group.** dinput and XInput structures are parsed inside `crates/nt-layer` (`dinput/props.rs`, gamepad `get_state`) and GDI's `BITMAPINFO`/`set_dibits` inside `crates/gdi`, all taking `&dyn GuestMemory` from runtime; MSG, ACCEL, NONCLIENTMETRICS, SYSTEM_POWER_STATUS, RAWINPUT and INPUTCONTEXT bytes come from nt-layer. Their offsets belong to those groups' audits; runtime only copies the bytes.

## J. Group J: xaudio2, wasapi, winmm, nt-types

### Summary
| crate | value consts | abi consts | private consts | shared consts | format consts | literal-offset sites | byte-buffer layouts |
|---|---|---|---|---|---|---|---|
| nt-types (without layout.rs) | 1,118 | 73 | 0 | 40 | 0 | 0 | 2 (console `InputRecord`, `RawCall::to_bytes/from_bytes`) |
| nt-types `layout.rs` (§D's; counted here only so the totals close) | 88 | 389 | 1 | 31 | 0 | 0 | 0 |
| wasapi | 119 | 5 | 1 | 6 | 0 | 0 | 8 |
| winmm | 101 | 14 | 0 | 0 | 0 | 0 | 3 |
| xaudio2 | 62 | 100 | 0 | 0 | 0 | 0 | 13 |
| **total** | **1,488** | **581** | **2** | **77** | **0** | **0** | **26** |

**How the counts close:**
- **Constants:** 1,488 + 581 + 2 + 77 + 0 = 2,148, the `constants.json` total.
- **Literal-offset sites:** 0, the `literal_sites.txt` line count. The file holds one empty line, and a re-run of the §6 grep over these four crates also finds nothing. These crates never call `read_*(addr + N)`. Every layout they hold is a byte-buffer form (`u32_at(b, 8)`, `b[16..18].copy_from_slice(..)`, `put(o, ..)`), and the last column counts those.
- **layout.rs split** (by module, as §D treats them):
  - shared 31: `create_process` offsets 23, `exception_frame` 4, `kuser_shared_data::MINWINE_QPC*` 4;
  - private 1: `teb::HEAP_CACHE`;
  - value 88: the top-level consts, `disposition`, and the flag/count values inside modules (`CONTEXT_*`, `EXCEPTION_*`, LDR flags, `CREATE_*`/`STARTF_*`, `*_VALUE`, slot counts).

**Value consts:**
- **nt-types:** bridge and console op numbers, access masks, info classes, STATUS and flag values.
- **Audio crates:** HRESULTs, `AUDCLNT_*`/`XAUDIO2_*`/`SND_*`/`WHDR_*` flags, limits, and `MMSYSERR` codes.

**What the abi consts are:**
- in the audio crates, SDK offsets and sizes, plus xaudio2's callback vtable slot indices (`slots.rs`, as §F counted slots);
- in nt-types, the console, section, sync and file information structures.

**Already structs?**
- **Audio crates:** none of the layouts is `#[repr(C)]`; there is no `repr(C)` in any of the three crates. xaudio2 has plain Rust value structs decoded from bytes: `Buffer`, `Send`, `List`, `Perf`, `MeterLevels`, `voice::Filter`. wasapi has `Opened`, `Status`, `Header`, `Endpoint`, `Note` and `Client`. winmm has `Format` and `sound::Wave`. Every one is read or written through hand offsets.
- **nt-types:** only `RawCall` is `#[repr(C)]`. `abi.rs` holds `UnicodeString`, `AnsiString`, `ObjectAttributes`, `IoStatusBlock` and `BuffPtr`, and none of the offset modules below has an `abi.rs` struct.

### Layouts
| file | module or struct | class | Windows type, or proposed Rust struct, and where it lives | consts | literal sites | readers and writers (shared) / parser (format) | notes |
|---|---|---|---|---|---|---|---|
| nt-types/src/console.rs | `read_header` | shared | `#[repr(C)] ReadConsoleHeader { flags: u32, initial: u32, wakeup_mask: u32, reserved: u32, io_status: u64 }` (24) in `nt_types::console` | 5 | 0 | **W** kernelbase `console.rs:744-754` (via `rh::`); **R** nt-layer `console/input.rs:728-744` | Confirms ruling 8. Offset 12 has no name: nt-layer checks `u32_at(input, 12) != 0` by literal. |
| nt-types/src/console.rs | `input_header` | shared | `#[repr(C)] ReadInputHeader { flags: u32, reserved: u32, io_status: u64 }` (16) in `nt_types::console` | 3 | 0 | **W** kernelbase `console.rs:792-794`, as `[u64; 2]` with a literal `16`; **R** nt-layer `console/input.rs:803-810` | The guest side never names the module: one layout, spelled twice. |
| nt-types/src/console.rs | `screen_info`, `SCREEN_INFO_SIZE`, `SCREEN_INFO_BASIC_SIZE` | abi | `CONSOLE_SCREEN_BUFFER_INFOEX` (96), `CONSOLE_SCREEN_BUFFER_INFO` (22); in neither layout.rs nor abi.rs | 11 | 0 | host nt-layer `console.rs`, `console/output.rs` (writes); kernelbase `console.rs` (reads, copies) | Offsets match the SDK. kernelbase's `buffer_width` repeats them (§C). |
| nt-types/src/console.rs | `INPUT_RECORD_SIZE`, `InputRecord([u8; 20])` | abi | `INPUT_RECORD` (KEY_EVENT / WINDOW_BUFFER_SIZE arms) as `#[repr(C)]` in `nt_types::console` | 1 | 0 | nt-layer `console/input.rs`, `vt.rs`; kernelbase (size only) | Byte wrapper at `console.rs:380-428` with literal offsets 4, 8, 10, 12, 14, 16. |
| nt-types/src/fastsync.rs | arena (`ENTRIES`, `SLOTS`, `SLOT_STRIDE`, `SLOT_WORD`, `SLOT_MAX`, `ALERTS`, `ALERT_STRIDE`, `SIZE`) | shared | `#[repr(C)] Arena { entries: [AtomicU64; 16384], slots: [Slot; 4096], alerts: [Alert; 4096] }` with `#[repr(C, align(64))] Slot { word: AtomicU64, max: AtomicU32 }` and `Alert { word: AtomicU64 }`, in `nt_types::fastsync`, size-asserted against `SIZE` | 8 | 0 | **guest:** guest-common `fastsync.rs`, ntdll `sync.rs`, kernelbase `sync.rs`. **host:** nt-layer `fastsync.rs` (+ `model.rs`), runtime `process.rs`/`threads.rs`/`dispatch.rs` map it at `BASE`. D421, D423. | Reached through `entry_addr`/`word_addr`/`max_addr`/`alert_addr`, not literals. Hot and atomic-only. |
| nt-types/src/file.rs | `notify` (offsets) | abi | `FILE_NOTIFY_INFORMATION` | 4 | 0 | **W** nt-layer `dirnotify.rs`; **R** kernelbase `notify.rs` | Not in layout.rs. |
| nt-types/src/file.rs | `notify::ext` | abi | `FILE_NOTIFY_EXTENDED_INFORMATION` (84 + name) | 14 | 0 | **W** nt-layer `dirnotify.rs:531` | Checks out against the SDK. |
| nt-types/src/file.rs | `pipe::{WAIT_HEADER, PEEK_HEADER, LOCAL_INFORMATION_SIZE}` | abi | `FILE_PIPE_WAIT_FOR_BUFFER` (14), `FILE_PIPE_PEEK_BUFFER` (16), `FILE_PIPE_LOCAL_INFORMATION` (40) | 3 | 0 | nt-layer `pipes.rs`, `named.rs`; kernelbase `pipe.rs` | Sizes only; the fields are literals on both sides (§C). |
| nt-types/src/file.rs | `fsctl::RANGE_SIZE` | abi | `FILE_ZERO_DATA_INFORMATION` / `FILE_ALLOCATED_RANGE_BUFFER` | 1 | 0 | nt-layer `fsctl.rs:90-112` | |
| nt-types/src/file.rs | `fsctl::COPY_RANGE_INPUT` | shared | `#[repr(C)] CopyRangeInput { source: u64, source_offset: u64, dest_offset: u64, length: u64 }` in `nt_types::file` (D302) | 1 | 0 | **W** kernelbase `copy.rs`; **R** nt-layer `fsctl.rs:127` | |
| nt-types/src/section.rs | `basic_information` | abi | `SECTION_BASIC_INFORMATION` (24) | 4 | 0 | nt-layer `sections.rs` | |
| nt-types/src/section.rs | `image_information` | abi | `SECTION_IMAGE_INFORMATION` (0x40) | 16 | 0 | **W** crates/pe `lib.rs:623` (a byte array); returned by nt-layer `sections.rs` | Checks out against phnt. |
| nt-types/src/sync.rs | `thread::basic_information` | abi | `THREAD_BASIC_INFORMATION` (48) | 7 | 0 | **W** nt-layer `threads.rs`, `process.rs`; **R** ntdll `except.rs:1157-1169`, as `[u64; 6]` | |
| nt-types/src/sync.rs | `io_completion::entry` | abi | `FILE_IO_COMPLETION_INFORMATION` (32) | 5 | 0 | **W** nt-layer `ports.rs:226`; **R** kernelbase `iocp.rs` | Users name only `SIZE`; the field order is implicit. |
| nt-types/src/sync.rs | size consts | abi | `CLIENT_ID`, `EVENT_`/`SEMAPHORE_`/`IO_COMPLETION_`/`MUTANT_BASIC_INFORMATION`, `MUTANT_OWNER_INFORMATION`, `FILE_COMPLETION_INFORMATION` | 7 | 0 | nt-layer `waits.rs`, `ports.rs`, `files.rs`; ntdll `thread.rs`; kernelbase `iocp.rs` | Become `size_of`. |
| nt-types/src/platform.rs | `HEADER_SIZE`, `COMPLETION_SIZE`, `CALLBACK_HEADER` | shared | In `nt_types::platform`: `#[repr(C)] PlatformRequest { version: u32, operation: u32, payload: u32, timeout_ms: u32, generation: u64, request_id: u64 }` (32), `PlatformCompletion` (64), `CallbackHeader { version, count, float_mask, reserved: u32 }` (16) | 3 | 0 | **R** nt-abi `platform.rs:38-90` (`word(&b, 4)` and so on, ~21 sites); **W** runtime `platform.rs:44-54` (9 sites); guest-common `platform.rs` passes the caller's bytes (no guest builder today) | D230-D232. Offsets are literals on both sides. |
| nt-types/src/syscall.rs | `RawCall::SIZE` | shared | already `#[repr(C)] RawCall`: add offset asserts | 1 | 0 | **W** ntdll stubs (guest stack); **R** runtime `dispatch.rs:809-822` (`from_bytes`) | `to_bytes`/`from_bytes` repeat the offsets by literal. Keep the copy-then-decode (plan §4.3). |
| nt-types/src/window.rs | `record` | shared | `#[repr(C)] MsgRecord { kind, hwnd, message, wparam, lparam, proc_, flags, extra: u64 }` (64) in `nt_types::window` | 9 | 0 | user32 `lib.rs`, `hooks.rs`, `mouse.rs`; runtime `windows.rs`, `focus.rs`, `hooks.rs`, `geometry.rs` | Mostly read as `[u64; 8]` by index (`record(&t, rec)[0]`); only ~5 sites name the offsets. |
| nt-types/src/window.rs | `ARG_BYTES`, `RESULT_BYTES` | shared | `#[repr(C)] BridgeArgs([u64; 12])`, `BridgeResult([u64; 2])` | 2 | 0 | **W** user32 `lib.rs:43-45`; **R** nt-abi `window.rs:15-17` | D233. |
| nt-types/src/window.rs | `audio::{ENDPOINTS_HEADER, ENDPOINT_SIZE, ENDPOINT_NAME, NOTIFICATION_SIZE, OPEN_SIZE, STATUS_SIZE}` | shared | In `nt_types::window::audio`, used by both runtime and wasapi: `#[repr(C)] EndpointsHeader { generation: u64, total: u32, written: u32 }`, `EndpointRecord` (560: guid, direction, absent, default, name_len, `DeviceFormat` at 32, `name: [u16; 256]` at 48), `NotificationRecord` (48), `OpenRecord` (24), `StatusRecord` (136) | 6 | 0 | **W** runtime `audio.rs:240-340, 444-476` (43 literal puts); **R** wasapi `table.rs` and `stream.rs` (31 literal reads), called by mmdevapi `table.rs`, `notify.rs`, `client.rs`, `store.rs` | D475, D480, D481. The sizes are defined twice and asserted equal (mmdevapi `table.rs:15-19`, `client.rs:40-41`); the offsets live in `docs/abi.md`, runtime and wasapi, and nothing checks them. |
| nt-types/src/window.rs | `gdi_text::{ENUM_RECORD, ENUM_METRICS}` | shared | `#[repr(C)] EnumFontRecord { font: EnumLogFontExW, metrics: NewTextMetricExW }` (348 + 100) | 2 | 0 | **W** runtime `text.rs:333`; **R** gdi32 `text.rs:253-307`, which hands `rec` and `rec + 348` to the program's callback | Needs `LOGFONTW` in `nt_types::abi` (ruling 5). |
| wasapi/src/stream.rs | `OPEN_SIZE`, `STATUS_SIZE`; `opened`, `status` | shared | the window.rs `audio` structs above | 2 | 0 (15 byte-buffer reads) | see the window.rs `audio` row | wasapi has no dependencies today. |
| wasapi/src/table.rs | `HEADER`, `ENDPOINT`, `NAME`, `NOTIFICATION`; `header`, `endpoint`, `device_format`, `note` | shared | the window.rs `audio` structs above | 4 | 0 (16 reads) | see the window.rs `audio` row | |
| wasapi/src/format.rs | `WAVEFORMATEX_SIZE`, `EXTENSIBLE_SIZE`; `parse`, `bytes` | abi | `WAVEFORMATEX` / `WAVEFORMATEXTENSIBLE` as `#[repr(C, packed)]` in `nt_types::abi` (ruling 5) | 2 | 0 (21) | mmdevapi `client.rs` (`read_format`, `give_format`), `store.rs` | One of five copies; see Surprises. |
| wasapi/src/client.rs | `PROPERTIES_SIZE_V1`, `PROPERTIES_SIZE` | abi | `AudioClientProperties` (16; V1 12) in wasapi | 2 | 0 | mmdevapi `client.rs:700-703` (`p + 4/8/12`) | |
| wasapi/src/activate.rs | `ACTIVATION_PARAMS_SIZE` | abi | `AUDIOCLIENT_ACTIVATION_PARAMS` (12) in wasapi | 1 | 0 | mmdevapi `activate.rs` (`copy_params`) | |
| wasapi/src/client.rs | `STATE_SIZE`, `Client::encode/decode` | private | `#[repr(C)] ClientState` (88) in wasapi, kept in mmdevapi's client object | 1 | 0 (26) | mmdevapi `client.rs:122-129` (`locked`) only | The object is program-reachable: per ruling 1, `GuestPtr`, no `&mut`. |
| wasapi/src/props.rs | `Key = [u8; 20]` | abi | `PROPERTYKEY` (`#[repr(C)] { fmtid: GUID, pid: u32 }`) | 0 | 0 | mmdevapi `store.rs`; winmm `com.rs` | Built with literal 16..20. |
| winmm/src/wave.rs, mme.rs | `HDR_DATA`/`LENGTH`/`FLAGS`/`LOOPS`/`RESERVED`, `HDR_FLAGS_OFFSET`, `WAVEHDR_SIZE` | abi | `WAVEHDR` (48) in crates/winmm | 7 | 0 | guest winmm `wave.rs` (7 sites), `sound.rs` (5), `mme.rs` (1), over the program's header | `dwFlags` at 24 is defined twice (`wave::HDR_FLAGS`, `mme::HDR_FLAGS_OFFSET`). `reserved` is minwine's queue link. |
| winmm/src/mme.rs | `MIDIHDR_SIZE` | abi | `MIDIHDR` (112 packed; natural alignment gives 120) | 1 | 0 | guest winmm `midi.rs` | Size only. |
| winmm/src/time.rs, wave.rs | `TIMECAPS_SIZE`, `MMTIME_SIZE` ×2 | abi | `TIMECAPS` (8), `MMTIME` (12) | 3 | 0 | guest winmm `time.rs`, `wave.rs` (writes `mmt + 4`, `caps + 4`) | `MMTIME_SIZE` is defined twice. |
| winmm/src/wave.rs | `WAVEOUTCAPSW_SIZE`, `WAVEOUTCAPSA_SIZE`, `PNAME`; `caps` | abi | `WAVEOUTCAPSW` (84) / `WAVEOUTCAPSA` (52), packed | 3 | 0 (part of 29) | guest winmm `wave.rs` (`dev_caps` copy-out) | Checks out. |
| winmm/src/wave.rs | `Format::bytes`, `check_format` | abi | `WAVEFORMATEX(TENSIBLE)` (the wasapi `format.rs` row's struct) | 0 | 0 (part of 29) | guest winmm `wave.rs` (`read_format`); `bytes` goes to mmdevapi `IAudioClient::Initialize` | |
| winmm/src/sound.rs | RIFF/WAVE | format | parser struct (exists: `Wave`, bounds-checked `id`/`le32`) | 0 | 0 | `sound::parse`, `parse_memory`, `walk`; the fmt chunk goes through `wave::check_format` | D520. A `SND_MEMORY` image is the program's memory. |
| xaudio2/src/layout.rs | `buffer` | abi | `XAUDIO2_BUFFER` (44, pack 1: `pContext` at 36) in crates/xaudio2 | 10 | 0 | **R** runtime `xaudio2.rs:1025-1033` (submit) | `Buffer` exists as a value struct, not `repr(C)`; `Buffer::write` only in tests. |
| xaudio2/src/layout.rs | `buffer_wma` | abi | `XAUDIO2_BUFFER_WMA` (12) | 1 | 0 | runtime submit | |
| xaudio2/src/layout.rs | `send`, `sends` | abi | `XAUDIO2_SEND_DESCRIPTOR` (12, `pOutputVoice` at 4), `XAUDIO2_VOICE_SENDS` (12) | 6 | 0 | **R** guest xaudio2_9 `voice.rs:192-208` | `Send::read`/`List::read` are used only by tests. |
| xaudio2/src/layout.rs | `effect`, `chain` | abi | `XAUDIO2_EFFECT_DESCRIPTOR` (16), `XAUDIO2_EFFECT_CHAIN` (12) | 7 | 0 | **R** guest `voice.rs:241-268` | |
| xaudio2/src/layout.rs | `details` | abi | `XAUDIO2_VOICE_DETAILS` (16) | 5 | 0 | **W** runtime `xaudio2.rs:1000`; **R** guest `voice.rs:277-287` (local copy) and the program | |
| xaudio2/src/layout.rs | `state` | abi | `XAUDIO2_VOICE_STATE` (20, `SamplesPlayed` at 12) | 4 | 0 | **W** runtime `xaudio2.rs:1066-1067` | With `NOSAMPLESPLAYED` only 12 bytes are written: a struct write must keep the partial write. |
| xaudio2/src/layout.rs | `filter` | abi | `XAUDIO2_FILTER_PARAMETERS` (12) | 4 | 0 | **R/W** runtime `xaudio2.rs:1191-1273` | |
| xaudio2/src/layout.rs | `perf` | abi | `XAUDIO2_PERFORMANCE_DATA` (64) | 15 | 0 | **W** runtime `xaudio2.rs:1347-1361`; **W** guest `engine.rs:897-898` (`LATENCY`, `GLITCHES`) | Two writers of one struct. |
| xaudio2/src/effect.rs | `registration` | abi | `XAPO_REGISTRATION_PROPERTIES` (1068) | 11 | 0 | **W** guest xaudio2_9 `effect.rs:190` | |
| xaudio2/src/effect.rs | `meter` | abi | `XAUDIO2FX_VOLUMEMETER_LEVELS` (20, packed) | 4 | 0 | **R** runtime `fx.rs:158-164` | `MeterLevels` value struct. |
| xaudio2/src/effect.rs | `clamp_reverb`, `DISABLE_LATE_FIELD`, `param_size` | abi | `XAUDIO2FX_REVERB_PARAMETERS` 2.9 (57) / 2.8 (52), packed | 1 | 0 | **R/W** runtime `fx.rs:205-206` | Fields are walked by index tables (bytes from 8, then floats); nothing names them. |
| xaudio2/src/effect.rs | `echo_initial` | abi | `FXECHO_INITDATA` (4), `FXECHO_PARAMETERS` (12) | 0 | 0 | runtime `fx.rs:91` | |
| xaudio2/src/format.rs, effect.rs | `WAVEFORMATEX_SIZE`, `EXTENSIBLE_SIZE`, `ADPCM_SIZE`; `source`, `adpcm`, `format_answer` | abi | `WAVEFORMATEX(TENSIBLE)` (the wasapi `format.rs` row's struct); `ADPCMWAVEFORMAT` (50 + coefficients) stays in xaudio2 | 3 | 0 | guest xaudio2_9 `voice.rs:320-323`, `effect.rs:205-214`; runtime `xaudio2.rs:764-769` | |
| xaudio2/src/x3d.rs | `HANDLE_SIZE`, `VECTOR_SIZE`, `CONE_SIZE`, `curve`, `listener`, `emitter`, `dsp` | abi | `X3DAUDIO_HANDLE` ([u8; 20]: interior is F3DAudio's/minwine's), `_VECTOR`, `_CONE`, `_DISTANCE_CURVE(_POINT)`, `_LISTENER` (56), `_EMITTER` (128), `_DSP_SETTINGS` (56), all packed | 19 | 0 | **R** runtime `fx.rs:424-501` (`le_u32`/`le_u64` over copies); **W** `fx.rs:394, 414, 504`; guest `lib.rs:104-123` (handle copy, `MATRIX` touch) | The handle's interior is written and read only by the host. |
| xaudio2/src/slots.rs | `callback::*` | abi | `IXAudio2VoiceCallback` / `IXAudio2EngineCallback` slot indices | 10 | 0 | guest xaudio2_9 `thunk.rs`, `engine.rs`; runtime `xaudio2.rs` | Computed from name tables; fine as is. |

### Migration units
The units are ordered by risk: host-tested foundations first, audio last. Units 1-4 are shared or abi layouts in nt-types, and the shared ones need ruling 8's D entry first. Units 5-11 are audio.

**Audio cases:**
- **Need the user's go-ahead** (`audio-tone`/`audio-record-ms`): `m9_xaudio2`, `m9_xaudio2_hotplug`, `m9_wasapi`, `m9_wasapi_activate`, `m9_wasapi_fixed`, `m9_wasapi_session`, `m9_waveout`, `m9_playsound`, `m9_audio_service`.
- **Manual:** `*_physical`.
- **No tone setting:** `m9_mmdevice`, `m9_winmm`, `m9_winmm_nodevice`, `m9_timer`, `m9_wasapi_capture` (inject), `m9_wasapi_hotplug`, `m9_xaudio2_freed`, `m9_xaudio2_stress`.

1. **nt-types NT information structs.**
   - **Files:** nt-types `sync.rs`, `section.rs`, `file.rs` (`ThreadBasicInformation`, `FileIoCompletionInformation`, `SectionBasicInformation`, `SectionImageInformation`, `FileNotifyInformation`, `FileNotifyExtendedInformation`, pipe headers, sizes as `size_of`). Host: nt-layer `threads.rs`, `process.rs`, `ports.rs`, `sections.rs`, `dirnotify.rs`, `pipes.rs`, `named.rs`, `files.rs`, `waits.rs`, crates/pe `lib.rs`. Guest: ntdll `except.rs`, `thread.rs`; kernelbase `iocp.rs`, `notify.rs`, `pipe.rs`.
   - **Sites:** ~120 (named-const uses, tests included).
   - **Needs first:** none.
   - **Coverage:** crates/pe tests; nt-layer `tests/m9_dirnotify.rs`, `m9_ports.rs`; cases `image_sections`, `ntdll_section`, `ntdll_section_selfcheck`, `m9_dirnotify`, `m9_iocp`, `m9_iocp_pending`, `m9_pipes`, `m9_npipe_id`, `ntdll_sync`.
   - **Split:** sync/section and file/pipe can be two commits.
2. **Console blocks.**
   - **Files:** nt-types `console.rs` (`ReadConsoleHeader`, `ReadInputHeader`, `ConsoleScreenBufferInfoEx`, a typed `InputRecord`); nt-layer `console.rs`, `console/input.rs`, `console/output.rs`, `console/vt.rs`; kernelbase `console.rs`.
   - **Sites:** ~17 header + ~70 screen-info (tests included) + the `InputRecord` byte wrapper.
   - **Coverage:** nt-layer `tests/m9_console_input.rs`, `m9_console_output.rs`, `m9_console.rs`; cases `m9_console`, `m9_rtlconsole`.
   - **D entry:** the one ruling 8 asks for.
3. **Gateway and platform wire.**
   - **Files:** `RawCall` offset asserts, with `from_bytes` as a struct read of the copy (nt-types `syscall.rs`, runtime `dispatch.rs`); `PlatformRequest`, `PlatformCompletion`, `CallbackHeader` (nt-types `platform.rs`, nt-abi `platform.rs`, runtime `platform.rs`); `CopyRangeInput` (kernelbase `copy.rs`, nt-layer `fsctl.rs`).
   - **Sites:** ~35.
   - **Coverage:** nt-types `raw_call_roundtrip`; nt-abi platform tests; every gate call; cases `m9_platform_video`, `m9_copyfile`.
   - **D entry:** naming D230-D232 and D302.
4. **user32/gdi32 bridge blocks.**
   - **Files:** `MsgRecord`, `BridgeArgs`/`BridgeResult`, `EnumFontRecord` (needs `LOGFONTW`/`TEXTMETRICW` in `nt_types::abi` from §3 item 5); user32 `lib.rs`, `hooks.rs`, `mouse.rs`; runtime `windows.rs`, `focus.rs`, `hooks.rs`, `geometry.rs`, `text.rs`; nt-abi `window.rs`; gdi32 `text.rs`.
   - **Sites:** ~15 named, plus the `[u64; 8]` index reads.
   - **Coverage:** runtime `dispatch/tests/windows.rs`; cases `gdi_font_enum`, the user32 cases.
   - **D entry:** D233's record.
5. **fastsync arena.**
   - **Files:** `Arena`/`Slot`/`Alert` in nt-types `fastsync.rs`, with the address helpers as projections; guest-common `fastsync.rs`; ntdll `sync.rs`; kernelbase `sync.rs`; nt-layer `fastsync.rs`, `model.rs`; runtime `process.rs`, `threads.rs`, `dispatch.rs`.
   - **Sites:** ~160 (helper and const uses).
   - **Coverage:** nt-layer `fastsync/tests.rs`, `model.rs`; cases `m9_fastsync_races`, `ntdll_sync`, `m9_cancel_sync`.
   - **Hot path:** check the release benchmarks too.
6. **WAVEFORMATEX, one definition.**
   - **Decision first:** wasapi, winmm and xaudio2 have no dependencies today. The choice is between an `nt-types` dependency (ruling 5) and making wasapi the owner.
   - **Files:** `#[repr(C, packed)] WaveFormatEx`, `WaveFormatExtensible`; replace wasapi `format.rs` (`parse`, `bytes`), winmm `wave.rs` (`check_format`, `Format::bytes`), xaudio2 `format.rs` (`source`), `effect.rs` (`format_answer`), and guest xaudio2_9 `engine.rs` (`float_format`).
   - **Sites:** ~95 byte offsets.
   - **Coverage:** wasapi, winmm and xaudio2 host tests; `m9_winmm`, `m9_winmm_nodevice`, `m9_mmdevice` (no tone); `m9_wasapi`, `m9_waveout`, `m9_xaudio2` (go-ahead).
7. **Operation-114 records.**
   - **Files:** `EndpointsHeader`, `EndpointRecord`, `NotificationRecord`, `OpenRecord`, `StatusRecord` in `nt_types::window::audio`; runtime `audio.rs` writers; wasapi `table.rs`, `stream.rs` parsers; mmdevapi asserts become `size_of`.
   - **Sites:** 43 writes + 31 reads.
   - **Needs first:** unit 6's dependency decision.
   - **Coverage:** runtime `audio_tests.rs`; wasapi `records_parse_at_the_abi_offsets`, `stream_records_parse_at_the_abi_offsets`; `m9_mmdevice`, `m9_wasapi_hotplug` (no tone); `m9_audio_service`, `m9_wasapi` (go-ahead).
8. **wasapi small ABI and client state.**
   - **Files:** `AudioClientProperties`, `AudioClientActivationParams`, `PropertyKey`, `ClientState` (replacing `encode`/`decode`) in wasapi; mmdevapi `client.rs`, `activate.rs`, `store.rs`; winmm `com.rs`.
   - **Sites:** ~35.
   - **Coverage:** wasapi `client_tests.rs`, `activate_tests.rs`; `m9_mmdevice` (no tone); `m9_wasapi`, `m9_wasapi_activate`, `m9_wasapi_session` (go-ahead).
   - **Overlap:** this pairs with §F unit 6.
9. **winmm structs.**
   - **Files:** `WaveHdr`, `MidiHdr` (packed, 112), `MmTime`, `TimeCaps`, `WaveOutCapsW`/`A` (packed) in crates/winmm; the duplicate `HDR_FLAGS`/`HDR_FLAGS_OFFSET` and `MMTIME_SIZE` merged. Guest winmm `wave.rs`, `sound.rs`, `mme.rs`, `midi.rs`, `time.rs`.
   - **Sites:** 13 named + ~15 byte offsets.
   - **Coverage:** winmm `wave_tests.rs` (`capabilities_records`), `mme_tests.rs`, `tests.rs`; `m9_winmm`, `m9_winmm_nodevice`, `m9_timer` (no tone); `m9_waveout`, `m9_playsound` (go-ahead).
   - **Overlap:** this pairs with §F unit 4.
10. **xaudio2 voice structs.**
    - **Files:** packed `Xaudio2Buffer`, `BufferWma`, `SendDescriptor`, `VoiceSends`, `EffectDescriptor`, `EffectChain`, `VoiceDetails`, `VoiceState`, `FilterParameters`, `PerformanceData` in crates/xaudio2, replacing `layout.rs`'s modules and helpers. Host: runtime `xaudio2.rs` (10 uses). Guest: xaudio2_9 `voice.rs` (11), `engine.rs` (2).
    - **Sites:** 36 byte offsets in the crate + 23 users.
    - **Coverage:** xaudio2 `packed_layouts_round_trip`, `performance_data_layout`; runtime `dispatch/tests/xaudio2.rs`; `m9_xaudio2_freed`, `m9_xaudio2_stress` (no tone); `m9_xaudio2` (go-ahead).
11. **xaudio2 effects and X3DAudio.**
    - **Files:** packed `XapoRegistrationProperties`, `VolumeMeterLevels`, `ReverbParameters`/`ReverbParameters28`, `EchoParameters`/`EchoInitData`; X3DAudio `DistanceCurve`, `Cone`, `Listener`, `Emitter`, `DspSettings`, with the handle kept as `[u8; 20]`. Host: runtime `xaudio2/fx.rs` (~38 uses). Guest: xaudio2_9 `effect.rs`, `lib.rs`.
    - **Sites:** ~70.
    - **Coverage:** xaudio2 tests, runtime `dispatch/tests/xaudio2.rs`; `m9_xaudio2` (go-ahead).
    - **Split:** the effects and X3D can be two commits.

**Done (2026-12-05): units 6 to 11** (1 to 4 in part 2's earlier
batches, as §H and §I units; unit 5, the fastsync arena, was not, though
this note first said so: it went in last, D720 `5095b7a0`, `2ccc9202`
(test), `3474ca90`, `b603091e`, with every offset printed identical before
and after, ntdll's `.text` byte-identical, kernelbase's code the same
instruction for instruction, and the sync benchmarks within noise). 6 `e753bef1` (test), `dec6ac50`: `WaveFormatEx` and
`WaveFormatExtensible` once, packed, in `nt_types::abi::mmreg`; wasapi,
winmm and xaudio2 depend on nt-types (the question above), and the ADPCM
form stays in xaudio2. sys `faudio/platform.rs` `float_format` builds a
sixth copy for FAudio, not touched. 7 D709 `5d0c1239`, `2f48db7f` (test),
`76db9eaf`. 8 `e90c54d9` (test), `76cda6e1` (`AudioClientProperties`,
`AudioClientActivationParams`, `PropertyKey` in `nt_types::abi`;
`wasapi::client::ClientState`). 9 `5cace643` (test), `f8c66b9c`. 10 and 11
`8168c9c9` (tests), `9b39eb5c`, `a51fe0ad`, `4fc027d9`: the xaudio2.h,
XAPO/effect and X3DAudio structures in `nt_types::abi::{xaudio2,
x3daudio}` (rule 5 puts SDK structures there, not in crates/xaudio2 as
unit 10's text said), `layout.rs` deleted, the X3DAudio handle still
`[u8; 20]`. XAUDIO2_BUFFER's `pContext` at 36 is pinned only by
m9_xaudio2's callbacks and the layout asserts. Nothing is left in group J.

### Surprises and questions
- **Packing (main risk).**
  - **Which headers:** every SDK header behind the audio crates' ABI layouts is `#pragma pack(1)`: `xaudio2.h`, `xaudio2fx.h`, `xapo.h`, `x3daudio.h`, `mmreg.h` (WAVEFORMATEX) and `mmsystem.h` (WAVEHDR, MIDIHDR, WAVEOUTCAPS).
  - **The gap in ruling 5:** it says these stay in their crates "as `#[repr(C)]` with asserts". Plain `repr(C)` would silently move fields:
    - XAUDIO2_BUFFER.pContext 36→40;
    - SEND_DESCRIPTOR.pOutputVoice 4→8;
    - VOICE_SENDS/EFFECT_CHAIN pointer 4→8;
    - VOICE_STATE.SamplesPlayed 12→16;
    - VOLUMEMETER_LEVELS 20→24;
    - DISTANCE_CURVE 12→16;
    - MIDIHDR 112→120;
    - WAVEFORMATEX 18→20.
  - **What they must be:** `#[repr(C, packed)]`. Fields then cannot be borrowed, so `GuestPtr` projections need `read_unaligned`/`write_unaligned`.
  - **Asserts:** each size and offset assert must be written from today's constants, not derived from the new struct.
- **Operation-114 records** (the second risk).
  - **Defined three times:** `docs/abi.md`, `nt_types::window::audio` (sizes), and wasapi (sizes and offsets).
  - **Offsets twice:** runtime `audio.rs` writes them by literal, and wasapi reads them by literal.
  - **Checks:** only the sizes are cross-checked, in mmdevapi. A field moved on one side passes ci unless `audio_tests.rs` and wasapi's tests happen to cover that field.
  - **Fields only the host writes:** the STATUS record has fields wasapi ignores (56, 64-79, 80, 96-127), and the OPEN record has `min` at 12 and `max` at 16.
- **WAVEFORMATEX(TENSIBLE) has five copies:**
  - wasapi `format.rs` (parse and build);
  - winmm `wave.rs` (parse and build);
  - xaudio2 `format.rs` (parse, plus the ADPCM form);
  - xaudio2 `effect.rs` `format_answer` (parse and build);
  - guest xaudio2_9 `engine.rs` `float_format` (build).

  `WAVEFORMATEX_SIZE`/`EXTENSIBLE_SIZE` are themselves in both wasapi and xaudio2. Ruling 5 wants one `nt_types::abi` struct, but the three audio crates are "no_std, no dependency". **Question:** add `nt-types` as a dependency, or make wasapi the owner?
- **Duplicates in the audio crates (value level):**
  - `wasapi::hr` and `xaudio2::hr` (`S_OK`, `E_NOTIMPL`, `E_NOINTERFACE`, `E_POINTER`, `E_FAIL`, `E_OUTOFMEMORY`, `E_INVALIDARG`, `E_NOTFOUND`/`E_NOT_FOUND`);
  - the `guid::of` helper and `Guid = [u8; 16]`, in both;
  - winmm `mme::HDR_FLAGS_OFFSET` = `wave::HDR_FLAGS`, and `mme::HDR_PREPARED` = `wave::WHDR_PREPARED`;
  - winmm `CALLBACK_TYPEMASK`/`CALLBACK_WINDOW` in both `mme.rs` and `wave.rs`;
  - winmm `MMTIME_SIZE` and `TIME_MS` in both `time.rs` and `wave.rs`.

  The `AC_*`/`RC_*` IAudioClient slots that ruling 5 wants merged have no home in my crates. wasapi (which already owns the GUIDs) is the natural one.
- **The crate structs are not the single source.**
  - xaudio2 `Send::read`, `List::read` and `Buffer::write` are used only by tests: guest `voice.rs` reads sends and chains straight from program memory with `layout::*` offsets.
  - `XAUDIO2_PERFORMANCE_DATA` has two writers: the host writes the whole struct, then the guest overwrites `LATENCY` and `GLITCHES`.
- **Host/guest pairs spelled twice in nt-types.**
  - **`input_header`:** kernelbase sends `[flags, iosb]` as `[u64; 2]` with a literal size 16, and nt-layer reads it through `ih::`.
  - **`read_header`:** its reserved word at 12 is checked by literal.
  - **`window::record`:** read and written mostly as `[u64; 8]` by index, so a struct changes more sites than the named offsets suggest.
- **layout.rs duplicates elsewhere.** No constant module in `crates/` or `guest-dlls/` repeats a `nt_types::layout` module wholesale; I checked every integer const by name and value against every layout module. The value-level repeats are:
  - `PAGE_SIZE`/`ALLOCATION_GRANULARITY`: `crates/pe/src/lib.rs:47,49`;
  - `create_process`'s `STARTF_USESTDHANDLES`: kernelbase `process.rs:77`, ucrtbase `process.rs:63`;
  - `DETACHED_PROCESS` and `CREATE_UNICODE_ENVIRONMENT`: ucrtbase `process.rs:59-60`;
  - `MAX_RUNTIME_DATA`: runtime `children.rs:45`, loader `process.rs:245`;
  - `CREATE_SUSPENDED` 0x4: kernelbase `thread.rs:21`, ucrtbase `thread.rs:18`, winmm `timer.rs:32`, `worker.rs:30`. This is not `nt_types::sync::thread::CREATE_SUSPENDED` (0x01, the NT flag);
  - `memory_basic_information::PROTECT`: ntdll `delayload.rs:34` `MBI_PROTECT` (§D);
  - `context::RIP`/`XMM0`: ucrtbase `math/primitive_exports.rs:156,158` (§E).

  Outside layout.rs, the one nt-types duplicate is `window::audio` against wasapi.
- **SDK checks.** All of these check out:
  - every audio size and offset: XAUDIO2 structs, XAPO 1068, reverb 57/52, meter 20, X3DAudio (listener 56, emitter 128, DSP 56, curve 12), WAVEOUTCAPS 84/52, MIDIHDR 112 (packed), WAVEHDR 48, MMTIME 12, TIMECAPS 8, AudioClientProperties 16/12, AUDIOCLIENT_ACTIVATION_PARAMS 12;
  - nt-types' console (CSBI_EX 96), section, thread, IO-completion, notify and pipe layouts, against the SDK and phnt.
- **Observable behaviour.**
  - **GetVoiceState** with `XAUDIO2_VOICE_NOSAMPLESPLAYED` writes only the first 12 bytes; a typed write must keep that.
  - **`X3DAUDIO_HANDLE`'s interior** (mask, channel count, ..., in F3DAudio's order) is minwine's private layout inside the program's 20 bytes. Keep it a byte array the host fills.
  - **The wasapi `ClientState`** sits in a COM object the program holds, so it must stay a `GuestPtr` field (ruling 1).
- **Ruling 8, from my side.** The console request blocks are confirmed as shared, with nt-layer `console/input.rs` the reader. Add the platform wire (D230-D232), the user32 bridge args and record (D233), the op-114 records (D475/D480/D481), the fastsync arena (D421/D423), `CopyRangeInput` (D302) and `EnumFontRecord` (I did not look up its D entry) to its list of shared layouts that need a named struct.
