# D719. Typed guest memory for SetParent's position answer: its writer and reader

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The position that window-bridge operation 93 (`SET_PARENT`,
D344, D366) writes for user32 is a `POINT`, and both sides use
`nt_types::abi::Point` for it (D688 rules 5 and 8). No byte changes: it
keeps the 8 bytes `docs/abi.md` gives ("two i32: the window's x and y in
its new parent's client"), which both sides wrote and read by hand until
now.

**The bytes** (little-endian): `x` (`i32`) at 0 and `y` (`i32`) at 4, the
window's top-left corner in its new parent's client area. `Point` is
`windef.h`'s `POINT`, already in `nt_types::abi` with these offsets; no new
struct is added.

**Writer.** `crates/runtime/src/windows.rs` `set_parent`: after a
successful move to a real parent, or of a child to the desktop, one
guarded write of all 8 bytes when `out` is not NULL. Nothing is written
on an error, nor when a top-level window is set to the desktop again (the
call answers the desktop window at once).

**Reader.** `guest-dlls/user32/src/state.rs` `SetParent`: a zeroed
`Point` on its stack, whose address is the call's third argument. When the
new parent is a real window and the window has `WS_CHILD`, it passes `x`
and `y` to SetWindowPos with `SWP_NOSIZE | SWP_NOZORDER` (native run r3
`own-setparent-child-trace`). No program sees the local.

**One process, no version.** The point travels through the DLL's stack
in the program's process; D688 rule 11 does not apply.

**Context.** D688 rule 8 asks for an entry naming the readers and writers
of each layout the guest and the host share before it is typed. D706
named the window bridge's small records but not this one, spelled
`[u32; 2]` in user32 and by byte offsets in the runtime, which the
byte-offset rule (D716) flagged.

**Rules out.** A second spelling of the answer (byte offsets in the
runtime, an array in user32), and a change of its bytes without changing
both sides, `docs/abi.md` and a new entry.
