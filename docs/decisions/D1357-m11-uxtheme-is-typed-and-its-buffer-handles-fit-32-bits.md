# D1357. M11: uxtheme is typed, and its buffer handles fit 32 bits

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1419
- **Superseded by:** —

**Decision.** uxtheme.dll is converted as gdiplus was (D1356): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved the conversion on 2026-12-27. Visual styles stay off, and what the DLL does is still what D437, D438 and D1139 say, but for the three repairs below.

**Types.**
- `HTheme`, `HAnimationBuffer`, `HDc`, `HBitmap`, `HBrush` and `HRgn` are different types, and `HResult` is what a function answers.
- A `Buffer` owns its device context and its bitmap and frees them when it is dropped. It was a row of eleven atomic numbers in a table.
- `Blend` is a blend function, and that there is none is `None`.
- `SavedDc` puts a device context's clip and origins back by itself.
- The answer of a window is of the program's width, as D1345 asks. uxtheme does not use it.

**The live buffers.** One lock holds the table of the 64 places. `buffer::take(handle)` takes a buffer out of it, so of two threads that end one buffer only one gets it. No call into gdi32 is made under the lock.

**What programs see.**
- A buffer's handle is a number that counts up and the buffer's place. The number was kept in 64 bits, but a 32-bit program gets 32 of them. From the 8,388,608th buffer on the handle that the program gave back was not the one in the table. The buffer was not shown and not freed, and after 64 of them there was no buffer any more. The number has 24 bits now, in both widths, and begins again at its end.
- A blend function with a constant alpha of 0 leaves the target as it is. It was taken for no blend function, and the buffer was copied.
- A target rectangle that is higher than 2,147,483,647 pixels gets no buffer. The subtraction overflowed, and the program could get a buffer one pixel high.

**What it rules out.** No handle is kept wider than what the program gets. No number stands for "none" where it is also a value.

**Races.** The type of the table, and a test with four threads that draw and two that end one buffer, 1,500 times each, found none, in the old DLL either.

**Checks.** Cases `m11_uxtheme_edges` and `m11_wow64_uxtheme_edges` have 50 checks; with the old DLL four fail in each width. `m11_wow64_ux_selfcheck` runs D437's checks in a 32-bit process. The limit of the number takes 16.8 million buffers, one to three minutes, and is not in the cases: `m11_uxtheme_edges.exe many` makes them by hand. A throwaway program made 60,000 random calls in each of four runs, and none of 240,000 lines of results, with the pixels' checksums, differs between the old and the new DLL. There is no run on Windows yet. That a transparent blend function draws nothing is what Learn says of `BLENDFUNCTION`.
