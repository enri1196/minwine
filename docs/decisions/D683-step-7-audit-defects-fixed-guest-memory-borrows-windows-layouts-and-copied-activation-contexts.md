# D683. Step 7 audit defects fixed: guest memory borrows, Windows layouts and copied activation contexts

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D684
- **Superseded by:** —

**Decision.** The step 7 audit of typed guest memory
(`docs/plans/guest-rust-idioms-step7-audit.md` §4, under D682) found nine
defects in the code as it stood at 0bef79bc. Each is fixed here as one
logical change, ahead of the step 7 migration. Programs see no
difference, except where a structure Windows defines held minwine's own
data: those structures now have Windows' layout, and minwine's data moves
after it.

**The Windows facts these fixes rest on.** All layouts are phnt's
(winsiderss/phnt, master, read on 2026-12-03; D31). No VM value is used.
- **`RTL_USER_PROCESS_PARAMETERS`** (`ntrtl.h`): after `PVOID Environment`
  (0x80) come ten ULONGs: `StartingX` 0x88, `StartingY` 0x8C, `CountX`
  0x90, `CountY` 0x94, `CountCharsX` 0x98, `CountCharsY` 0x9C,
  `FillAttribute` 0xA0, `WindowFlags` 0xA4 and `ShowWindowFlags` 0xA8. Then
  4 bytes of padding, and `UNICODE_STRING WindowTitle` at 0xB0, the offset
  `layout::process_parameters` already had.
- **`TEB`** (`ntpebteb.h`): `TlsSlots[64]` (0x1480 to 0x1680), then
  `LIST_ENTRY TlsLinks`, `Vdm`, `ReservedForNtRpc` and
  `DbgSsReserved[2]`, then `ULONG HardErrorMode` at 0x16B0.
- **`DYNAMIC_FUNCTION_TABLE`** (`ntrtl.h`, under `_WIN64`): `ListEntry`,
  `FunctionTable`, `TimeStamp`, `MinimumAddress`, `MaximumAddress`,
  `BaseAddress`, `Callback`, `Context`, `OutOfProcessCallbackDll`,
  `FUNCTION_TABLE_TYPE Type` (0x50) and `ULONG EntryCount` (0x54). Then
  two `RTL_BALANCED_NODE`s, 24 bytes each: `TreeNodeMin` at 0x58 and
  `TreeNodeMax` at 0x70. The structure is 0x88 bytes. The audit was
  right: minwine's fields from 0x70 lay over `TreeNodeMax`.
- **`RTL_ACTIVATION_CONTEXT_STACK_FRAME`** (`ntsxs.h`): `Previous` 0x0,
  `ActivationContext` 0x8, `ULONG Flags` 0x10, so 0x18 bytes. The flags
  are `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_*`: release on
  deactivation 0x1, no deactivate 0x2, on free list 0x4, heap allocated
  0x8, not really activated 0x10.
- **The guest address range** (D26): every guest mapping, the process
  heap's blocks included, lies in `[GUEST_START, GUEST_END)`, and
  `GUEST_END` is 2^46.
- **The native evidence on cookies.** Probe run r3 of `m9_actctx_probe`
  shows `stack-cookie-1 0x10064a5a00000001` and `stack-cookie-2 ...02`
  (`docs/m9-evidence/task20-actctx-probe-r3-windows/`): a per-stack high
  half and a sequence from 1, which D315 implemented. No run printed a
  frame's `Flags`.

**1. kernelbase `create_path` reads the sub-key a unit at a time.** It
made a `&mut [u16]` over the program's string with `u16_slice_mut`, only
to read it, while `nt_create` read the same memory. It now reads each
unit with `read_u16`. Behaviour is unchanged.

**2. Conversions read their source through `read_u8`.**
- **The defect.** These functions held `ptr::bytes(src)`, a `&[u8]` over
  the program's source, while writing the destination. If the program's
  buffers overlap, that is undefined behaviour:
  - `RtlMultiByteToUnicodeN`'s UTF-8 path;
  - `RtlConsoleMultiByteToUnicodeN`;
  - `RtlUTF8ToUnicodeN` and `RtlUTF8StringToUnicodeString`, found while
    checking the rest of `convert.rs`;
  - kernelbase's `MultiByteToWideChar`, found among `to_utf16`'s callers.
- **The fix.** `rtl::utf8::to_utf16` takes an iterator of bytes. It
  decodes them one at a time with the Unicode Standard's maximal-subpart
  rule (§3.9, table 3-7). `console::multi_byte_to_unicode` takes a
  cloneable, exact-size iterator for its two passes. ntdll feeds both from
  `read_u8`, so no Rust reference to the source exists while the
  destination is written.
- **What stays.** A bad pointer still faults in the caller at the byte
  read (D14). `RtlOemToUnicodeN`, the `to_ansi` paths and the size
  functions already read unit by unit.
- **One difference.** The UTF-8 paths now stop reading when the output is
  full. `utf8_chunks` could read ahead past the last byte converted, so
  the old code could fault on a byte that the result did not need.
- **Host tests.** A new test checks the streaming decoder against
  `utf8_chunks` on every sequence of up to two bytes, and on every
  sequence of up to four bytes drawn from table 3-7's edge values, bare
  and between ASCII. Two more tests check that reading stops when the
  output is full, in `to_utf16` and in both of the console's paths.

**3. `layout::process_parameters` has the `STARTUPINFO` fields.** The
constants run from `STARTING_X` to `SHOW_WINDOW_FLAGS`, at 0x88 to 0xA8.
`GetStartupInfoW` reads `WINDOW_FLAGS` and `SHOW_WINDOW_FLAGS`, where it
had the literals 0xA4 and 0xA8. A search of the guest DLLs and crates found
no other literal use of these offsets. Behaviour is unchanged.

**4. No `'static` borrow outlives memory that can be freed.**
- **When the memory is freed.**
  - **A context from `RtlCreateActivationContext`.** Its copy is freed by
    the last `RtlReleaseActivationContext`, on any thread.
  - **The PEB's compiled contexts.** The host writes them, and so does
    `CreateActCtx` with `SET_PROCESS_DEFAULT`. They are never freed, nor
    are the `STATIC` objects over them.
  - **An `RT_MUI` configuration.** It lives in a module's image until
    that module is unloaded, or in a flat view that `file_is_ln` maps and
    unmaps itself. A satellite view in `SATELLITES` is unmapped by
    `forget` on any thread, but no configuration is ever read from one.
- **Activation contexts.** ntdll's `blob_of` is replaced by `Held`. It
  takes a reference on the object (`add_ref`, which skips `STATIC`
  objects), lends the `Blob` for that reference's life, and drops the
  reference afterwards. This covers the query, settings and section
  lookups. `search` passes its answer through a closure while the
  reference is held. `process_blob` keeps `Blob<'static>`, because the
  process default is never freed, and its comment says why.
- **Resources.** `Tree::config` returns `Config<'_>`, tied to the tree.
  `file_is_ln` drops the tree before it unmaps the view.
- **What is not fixed.**
  - A `Tree` holds addresses. It does not own the image or the view it
    reads, so a module unloaded by another thread during a resource call
    is still not prevented. Windows has the same hazard. A full fix would
    pin the module for the call (`LdrAddRefDll`).
  - In the activation-context lookups, the context of a thread's active
    frame can be released by another thread before `Held` takes its
    reference. That race is the program's: frames hold no reference
    (D315, run r1).

**5. `RtlCreateActivationContext` copies, then checks.** `copy_blob`
copies the header, checks the same header fields as `Blob::new` (magic,
version, section count, a total of at least the header size), and copies
the total size the header gives. It then runs `Blob::new` on the copy
alone and keeps the length the copy checked to. The program can no longer
change the data between the check and the copy.
- **Data that is no compiled context** is still
  `STATUS_SXS_INVALID_ACTCTXDATA_FORMAT`, before anything is allocated.
- **One difference.** A header with a valid magic and an absurd total
  size now fails with `STATUS_NO_MEMORY` when the copy cannot be
  allocated. Before, it was checked in place.

**6. The dialog's info pointer fits by construction.** The six private
bytes at offset 24 of DLGWINDOWEXTRA keep the info block's address (D397),
and the bytes a program reads with `GetWindowLongPtr` keep Windows'
layout. A heap block is a guest address, and every guest address is below
2^46 (D26). user32 asserts at compile time that `GUEST_END` is at most
2^48, so the build fails if the guest range ever outgrows the six bytes.

**7. `DYNAMIC_FUNCTION_TABLE` keeps Windows' 0x88 bytes.**
- **The layout.** `TreeNodeMin` (0x58) and `TreeNodeMax` (0x70) are named
  and stay zero, since minwine keeps no tree of tables. minwine's own
  fields, the growable table's maximum and the unwind span, move to 0x88,
  0x90 and 0x98. A table is 0xA0 bytes, so a program or debugger walking
  `RtlGetFunctionTableListHead` sees Windows' structure whole.
- **What does not change.** The handle `RtlAddGrowableFunctionTable`
  returns is still the table's address.

**8. The activation frame keeps Windows' header.** The frame is Windows'
0x18 bytes, with `ULONG Flags` at 0x10, and minwine's cookie follows at
0x18, so a frame is 0x20 bytes.
- **`Flags` is 0.** None of the five flag meanings applies to minwine's
  frames, which `pop` frees. No native run shows the flags Windows writes
  in a frame that `ActivateActCtx` pushes, so 0 is minwine's choice, not
  an observation.
- **The cookies programs see are unchanged:** the per-stack high half and
  the sequence of r3.

**9. `layout::teb::HARD_ERROR_MODE` (0x16B0).** ntdll's
`RtlGetThreadErrorMode` and `RtlSetThreadErrorMode` use it in place of a
`const` of their own. Behaviour is unchanged.

**Heap blocks that changed size.** These blocks are minwine's own:
- the activation frame, from 24 to 32 bytes;
- the dynamic function table, from 0x88 to 0xA0 bytes.

Windows' own blocks for the two differ anyway (Windows wraps a
heap-allocated frame in its own header). No case observes either size. The
audit's size list (§D) should take the new values when the step 7 structs
land.

**Left for later.**
- **The frame's `Flags`.** A probe line in `m9_actctx_probe` that prints a
  pushed frame's `Flags` would settle the value; it needs a native run.
- **Resource calls during an unload.** Pinning the module for a resource
  call (item 4) is not done.

**Rules out:**
- a Rust reference (`ptr::bytes`, `u16_slice_mut`) over a program's
  buffer while the same call writes program memory that may overlap it;
- a `'static` borrow of a context or a configuration that can be freed;
- checking a program's data in place and then copying it;
- minwine's own fields inside a structure Windows defines and a program
  can reach.
