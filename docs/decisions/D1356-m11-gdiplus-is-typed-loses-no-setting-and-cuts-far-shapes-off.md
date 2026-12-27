# D1356. M11: gdiplus is typed, loses no setting and cuts far shapes off

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1418
- **Superseded by:** —

**Decision.** gdiplus.dll is converted as riched20 was (D1355): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved the conversion on 2026-12-27. What the DLL does is still what D744, D746 and D1148 say, but for the two repairs below.

**Types.**
- `Gp<Pen>` is the program's pointer to a pen, and `Gp<Graphics>`, `Gp<Image>`, `Gp<Brush>`, `Gp<Font>` and `Gp<Format>` the others. It gives nothing of the object away until `get()` has looked at the block's tag. A NULL pointer or another kind of object is `InvalidParameter`, as before.
- `Status` is GDI+'s status, and what an export does is a `Result<(), Status>`. The numbers were constants.
- `Argb`, `Unit` and `PixelFormat` are types. They were `u32`.
- `MemoryDc` and `NewFile` give their DC and their file handle back by themselves, also when a call fails.
- The blocks for the host are filled in one file, `bridge.rs`.

**Settings.** Each setter read the whole object, changed one field and wrote the whole object back. When two threads changed two different settings of one graphics, one of the changes could be lost. Now each setting is one word that is stored by itself. Learn leaves the use of one object by two threads to the program, so that no setting is lost is minwine's own promise. The world transform is six numbers, and two threads that both change it still need a lock of their own. There is no lock and no `ObjectBusy`, as D744 says.

**Far shapes.** The host gave zeno (D744) every polygon as it was. zeno walks each row and column that an edge crosses, so one line to a coordinate near 2^31 kept the program busy for more than a minute, and its 32-bit arithmetic overflows for an edge of 32768 pixels or more, which then came out in the wrong place. A polygon that goes more than 4096 pixels past the pixels it can draw is now cut off there first, in `f64`. A shape that stays nearer is drawn as before, to the bit.

**What it rules out.** No setter writes a field that it was not asked to change. No polygon is given to zeno with an edge that leaves the drawn area by more than 4096 pixels. For a drawn area whose width and height are together more than 16384 pixels, zeno's arithmetic can still overflow. That is as before, and open.

**Checks.** Cases `m11_gdiplus_edges` and `m11_wow64_gdiplus_edges` have 56 checks. With the old DLL a quarter of 40,000 drawings had the wrong setting in 64 bits, and up to a sixth in 32 bits; with the new one none has. The check for a string format passed with the old DLL too, so there the repair rests on reading the code. With the old host three checks for far shapes fail. A throwaway program made 60,000 random calls per run: of 240,092 lines of results, with the pixels' checksums, none differs between the old and the new DLL, and with coordinates of ordinary size none of 180,069 differs between the old and the new host. There is no run on Windows yet.
