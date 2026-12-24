# D1093. What hooks and HeapWalk show, after a native run (amends D442, D1085)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1094, D1097, D1098, D1104
- **Superseded by:** —

**Decision.** The parts of D1085 that were inferred follow native run 51442191743
(`docs/m10-evidence/opengl/`, Windows Server 2025, build 26100) now. Its main rule
holds: a hook procedure sees text in the character set of the function that
installed it. Five details change, and HeapWalk's entries get Windows' form.

## Hooks

**[observed]** unless said otherwise:

1. **A CBT hook changes the position and size of a new window, nothing else.** The
   name, the class, the style, the extended style and the parameter that it writes
   to the CREATESTRUCT are dropped, for A and W hooks alike. Before, a W hook's name
   and every hook's style were used.
2. **WH_GETMESSAGE: what a hook leaves in the MSG is what the next one reads.** An
   A hook gets a character as an ANSI one, and the W hook after it gets that same
   value, not the Unicode one: 0x80, not 0x20AC. The conversion is not undone
   between two hooks.
3. **WH_CALLWNDPROCRET at WM_GETTEXT** shows the text in the character set of the
   window, not of the sender.
4. **At WM_GETTEXT sent by a W function** an A hook sees the size of the buffer
   doubled.
5. **Strings of control messages are converted too,** where D1085 said they reach
   a hook as sent. Seen for LB_ADDSTRING and EM_REPLACESEL. That the other string
   messages of edit controls, list boxes and combo boxes do the same is
   **inferred**. It is decided by the window's class and, for the boxes, by whether
   they have strings.

**Open:** in the run, a *global* WH_GETMESSAGE hook installed by a program for
itself was not called at all, neither in the installing thread nor in another one,
where D442 and Learn expect it. The run does not show whether the installation
failed. The program `m10_exports_probe` asks this now (group `global`). minwine
keeps D442's rule until that is known.

**A gap found, not closed:** an ANSI program's strings to list and combo boxes
(`SendMessageA` with LB_ADDSTRING and the like) reach the window procedure
unconverted. Only those of edit controls are converted.

## HeapWalk

Followed, because a program can see it **[observed]**:

- **Order:** a region, its blocks by address, its uncommitted range, then the next
  region; the large blocks last.
- **A region** has flag 1. Its data is what lies before the first block, and its
  first and last block and its two sizes are set. **An uncommitted range** has flag
  2. Both have region index 0.
- **The fields written differ by kind.** A free block's entry leaves the `Block`
  part of the union alone, and a busy one's leaves `hMem` alone and clears
  `dwReserved`.
- **A moveable block** (LocalAlloc, GlobalAlloc) is a busy block like any other: no
  `PROCESS_HEAP_ENTRY_MOVEABLE` and no handle, against Learn's page.
- **The end** is FALSE with 259, the entry left as it was.

Ours, not Windows': the sizes of regions and free blocks, the overhead of each
block (Windows has 8, 12, 16, 32 and more by rules of its own), and the region
index of blocks (Windows shows 1, 10 and 64 where minwine counts). They are
internals of Windows' heap that its own versions change.

**Different on purpose:** for a handle that is no heap, a NULL entry or an address
in no block, Windows' HeapWalk ends in an access violation. minwine gives FALSE
with 6 or 87. A walk that starts at an entry which the program filled in with flags
0 gives garbage on Windows, and is not followed.

## GetGlyphOutlineA

It uses the low byte of the character, as D1085's slice had it. That is
**observed** now.

## Tests

`m10_gl_exports` in its self-checking mode has every rule above; three of its
expectations were wrong and are corrected. The mode with a golden is unchanged.
minwine's output of `m10_exports_probe` has the same `hooks` and `cbt` lines as the
native run.
