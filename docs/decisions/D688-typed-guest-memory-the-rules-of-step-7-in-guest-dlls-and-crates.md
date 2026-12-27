# D688. Typed guest memory: the rules of step 7, in guest-dlls and crates (amends D682)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D696, D716, D1319
- **Superseded by:** —

**Decision.** Step 7 of `docs/plans/guest-rust-idioms.md` (D682 item 6)
replaces every layout written by hand with typed access, under the rules
below. They settle the rulings of the step 7 audit
(`docs/plans/guest-rust-idioms-step7-audit.md`): part 1's §3 (rulings 1 to
8, over `guest-dlls/`) and part 2's §P2.3 (rulings 5 and 8 corrected, 9 to
12 added, over `crates/`). The audit's inventory is the scope:
- 3,136 constants and 1,386 literal-offset sites in `guest-dlls/`;
- 4,771 constants, 313 literal sites and 251 byte-buffer layouts in
  `crates/`.

This entry amends D682:
- **Item 6:** the rules below.
- **Item 7:** one more `check-lints` rule (rule 13).
- **Item 8:** rule 3 narrows "private blocks may change size" to blocks no
  program can observe.

**Who decided.** The user asked on 2026-12-03 for this entry, after part 2
of the audit. The one choice the audit left open is where the audio
formats live (rule 5). It is decided here: they go in `nt-types`, for the
reasons rule 5 gives.

## The rules

**1. No Rust reference over memory a program or another thread can
reach.**
- **Where it applies:**
  - COM objects, reached through `this`;
  - CRT state whose interior pointers programs hold;
  - bcrypt's objects in program buffers and behind handles, the router's
    wrapper and forwarder included;
  - state used across `SendMessageW`;
  - the TEB's activation stack;
  - any block a handle names.
- **What the struct is for:** such memory gets a `#[repr(C)]` type that
  `GuestPtr<T>` projects into. Code never forms `&T` or `&mut T` over it,
  and reads a field again after every call out of the DLL.
- **What owners do:** owners (`Box`, `ComBox`, `HeapBlock` in
  `ProcessHeap` or `SecretHeap`) allocate and free; they do not lend
  references over it.

**2. COM objects keep a fixed `#[repr(C)]` head.** The vtable pointers sit
at today's offsets, because programs compare interface pointers and the
code finds the object as `this - off`. Only the tail after the head is
free to change.

**3. Block sizes a program can observe stay as they are.**
- **Size asserts.** Each struct that replaces a block a program can see
  gets a size assert, whether the program sees it in a heap walk, through
  `HeapSize`, behind a handle or in its own buffer. Examples are the audit's
  part 1 §3 item 3 and part 2's bcrypt object sizes (`ObjectLength` and the
  routed overheads).
- **Unobservable blocks.** A block no program can observe may change size.
  Where that is a deliberate change, it goes in the D entry of its area.

**4. Handles that are heap addresses stay heap addresses.** They keep
their values and their validation, which reads a magic or tag first.
Examples: HDWP, the find handles, registered waits, moveable `HLOCAL`s,
activation contexts and bcrypt's router wrappers. They do not move to
`handles::Table`.

**5. Where structs live: one definition for each layout.**
- **NT, Win32 and SDK structures:** in `nt_types::abi`, including those
  several groups need: RECT, POINT, SIZE, MSG, LOGFONTW, GUID,
  WAVEFORMATEX and so on.
- **CRT and STL structures:** in `crt::abi`; STL classes stay local to
  msvcp140.
- **A layout minwine shares across a boundary:** guest and host, two
  DLLs, or two processes. It gets **one** `#[repr(C)]` definition that every
  side uses, in `nt_types` (by subsystem: `window`, `console`, `platform`,
  …) or in a crate all sides already depend on. Defining the same layout
  twice is not allowed. The duplicates part 2 lists are removed in the
  commit that types them:
  - the op-114 audio records;
  - the window call envelope;
  - the console input header;
  - the registry `KEY_*` classes;
  - dinput's `INSTANCE_W`, `OBJECT_W` and `CAPS`;
  - `WAVEFORMATEX(TENSIBLE)`;
  - the PE headers;
  - the IMM block's sizes.
- **`nt_types::layout`:** each module is replaced by its `abi` struct as
  the struct lands, in §D's order: `context`, `exception_record`, `teb`,
  `critical_section`, `create_process`.
- **The audio formats, decided here.**
  - **What moves:** xaudio2, wasapi and winmm take a dependency on
    `nt-types`. The SDK audio structures move into `nt_types::abi`:
    `WAVEFORMATEX`, `WAVEFORMATEXTENSIBLE`, `WAVEHDR`, `MIDIHDR`, the
    `XAUDIO2_*`, XAPO and X3DAudio structures. The op-114 records join the
    sizes already in `nt_types::window::audio`.
  - **Why `nt-types`:** it is `no_std` and has no dependencies, so the
    audio crates stay dependency-free in effect. Every user of the audio
    crates (runtime, mmdevapi, winmm, xaudio2_9) already depends on it.
  - **Why not wasapi:** making wasapi the owner would make winmm and
    xaudio2 depend on a WASAPI crate for formats that are not WASAPI's.
- **Host-only formats** with no guest or program side stay in their crate.

**6. Packed SDK structures are packed.** A structure whose SDK header
declares it under `#pragma pack(1)` (or another pack) is
`#[repr(C, packed)]` (or `packed(N)`). This covers XAudio2, XAPO, X3DAudio,
`mmreg.h` and `mmsystem.h`, among others. Its fields are read and written
only by unaligned projection, never by reference. Its size and offset
asserts are written from today's constants, not computed from the new
struct, so a wrong pack fails the build. Without this, a plain
`#[repr(C)]` moves fields: `XAUDIO2_BUFFER.pContext` from 36 to 40,
`MIDIHDR` from 112 to 120, `WAVEFORMATEX` from 18 to 20.

**7. Slices.**
- **Removed:** `bytes_mut`, `u16_slice_mut` and bcrypt's `ptr::state`,
  once they have no caller.
- **Their replacements:** guest-common gets `GuestSlice<T>` (`to_vec_in`,
  `copy_from`, `fill`, `wipe`), `read_bytes_into`, `write_bytes` and a
  wide-string reader.
- **Documented `unsafe` views,** allowed only on these named hot paths:
  - bcrypt's five bulk cipher and AEAD paths;
  - ucrtbase `read_raw`'s in-place text translation;
  - mmdevapi `read_packet`;
  - the edit control's text in the program's LOCAL block;
  - the PEB's compiled activation contexts, which live for the process;
  - a held activation context's blob, while its reference is held.

  A new hot path is added to this list by the D entry of its area.
- **`strftime`** gets a streaming sink.

**8. Shared layouts each get a D entry that names its readers and
writers,** written before the commit that types the layout.
- **Already recorded:** D168, D268, D313/D319, D321, D480/D481. Each names
  its struct when that lands. D313/D319's readers include combase's
  `guid.rs` and `activate.rs`; its writers are the runtime and kernelbase.
- **Still to be written:**
  - the console request blocks: kernelbase writes them; nt-layer's
    `console.rs` and `console/{input,output,pseudo}.rs` read them;
  - the IMM block: nt-layer builds it, runtime `imm.rs` writes it, imm32
    allocates it, and imm32 and the program read it;
  - user32's property list and HWND arrays: runtime `focus.rs` writes them,
    user32 reads them;
  - the APC record;
  - `TP_IO_WIN32_CALLBACK`;
  - the op-114 audio records: runtime `audio.rs` writes them, wasapi reads
    them;
  - the window call envelope, the window result and the window record;
  - the fail-closed thunk stub's use of `RawCall`;
  - the KUSD `MINWINE_QPC` seqlock;
  - the user32 bridge records;
  - nt-layer's regions shared between processes;
  - the activation stack and frames (the area plan's entry,
    `docs/plans/guest-rust-idioms-step7-actctx.md` §4).

**9. Host crates use the same typed access.**
- **Guest memory:** `guest_mem::GuestPtr<T>` gains `field!` projection,
  and `GuestMemoryExt` gains `read_pod`/`write_pod` for `#[repr(C)]` plain
  types, mirroring guest-common.
- **Byte buffers:** they gain a view trait (`as_bytes`,
  `read_from(&[u8]) -> Option<T>`) and nt-abi's `Output::of<T>`.
- **The result:** host code stops building structures with `put32`,
  `copy_from_slice` and `extend_from_slice` in field order. Parts 1 and 2
  call this one foundation unit (§H unit 1 with §I unit 1).

**10. Writes keep the bytes and the order they have today.**
- **Ordered stores stay field stores.** A struct supplies the offsets
  (`offset_of!`) of fields that are separate stores in an order another
  thread relies on, and they are never written as a whole struct:
  - the KUSD time fields;
  - the `MINWINE_QPC` seqlock;
  - the inverted function table's epoch;
  - every tag or magic written last and cleared first (bcrypt objects and
    router wrappers, pool objects, activation contexts).
- **Partial writes keep their byte ranges.** Writes bounded by the
  caller's size or by today's behaviour stay field by field: `cbSize`-bounded
  structures (`ACTCTX_SECTION_KEYED_DATA`, `WNDCLASSEXW`, `DISPLAY_DEVICE`),
  and records written only in part on some paths.
- **Whole-struct writes have no implicit padding.** A struct written whole
  into memory a program can read gets named, zeroed `_pad` fields and an
  assert that its size is the sum of its fields. `write_unaligned` copies
  padding, and a program can see it.

**11. Regions shared between processes keep their layout or bump their
version.** nt-layer's console record, process family, share table and pipe
lock files check only a magic and a version. Typing them keeps every
offset exactly, or changes `VERSION` in the same commit. Each struct
asserts what is embedded in it, such as the console record's 64-byte
robust mutex at offset 64.

**12. File and wire formats are parsed, not projected.** A `format` layout
(PE files, fonts, registry hives, manifests, image formats) becomes a
parser struct that owns its bounds checks, not a `#[repr(C)]` view.
Duplicate parsers of one format are merged in the same pass, for example
`BITMAPINFOHEADER` in `crates/gdi` and nt-layer `cursors.rs`. They are
never mixed into a layout commit and are not a prerequisite for the rest
of step 7.

**13. Coverage and checks.**
- **Coverage first.** A unit whose layouts no minwine case covers gets a
  self-checking case before it migrates (part 1's §3 item 7). A wrong
  offset there would otherwise pass ci.
- **Audio cases** need the user's go-ahead every time they run.
- **A new `check-lints` rule.** It flags a bare `read_*`, `write_*`,
  `load_*`, `store_*` or atomic call on a computed address (`x + N`,
  `x + CONST`) in `guest-dlls/` and in the host crates' guest-memory and
  byte-buffer code. Like D682 item 7's rules it starts as a warning. It
  becomes an error file by file as each area's unit removes its last
  violation, and the set of files where it is an error is listed in the
  check.

## How the work proceeds

- **Order.** It follows the audit: part 1's §5, with part 2's §P2.4
  folded in.
  - The foundations come first: guest-common's slice helpers, the host's
    typed access (rule 9), the shared `nt_types::abi` structs and packed
    support.
  - A layout written on one side and read on the other changes on both
    sides in one commit.
  - Host-only units can run in parallel with the guest units.
  - Audio comes last.
- **Area plans.** An area with enough layouts gets a plan of its own,
  such as `docs/plans/guest-rust-idioms-step7-actctx.md`. Each area's D
  entry cites this one and adds only what is specific to that area.
- **No behaviour change.** Every unit must leave what programs see
  unchanged:
  - **Checks:** the affected conformance cases, the host tests, clippy
    `-D warnings` on both targets, `check-guest-unsafe`, `check-lints`,
    `check-guest-binaries` and the guest build. Where a probe prints the
    area's structures, its output under minwine must stay byte-for-byte
    the same.
  - **Release CI:** `cargo xtask ci --release --without-math-reference`
    closes each batch, with the math reference when CRT math changed.
  - **If a unit cannot keep behaviour the same,** it stops. The behaviour
    change goes in its own commit, under its own D entry, with native
    evidence.
