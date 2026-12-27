# D1355. M11: riched20 is typed, and writes no line past its buffer

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** riched20.dll is converted as imm32 was (D1354): its window procedure, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved the conversion on 2026-12-27. The RichEdit is still the Edit control with RichEdit's messages over it (D1144). msftedit.dll, which only registers a class with riched20's procedure, is not converted.

**Types.**
- A `Control` is a RichEdit's window with its state, and what can be done with it are its methods: `c.put(&text, Put::Whole)`, `c.select(range)`, `c.tell_selection()`.
- The program can destroy the window whenever the control tells it something. The window procedure takes the control anew with `Control::of(window)` after it told the parent, and there is none when the window is gone.
- The Edit control's positions and RichEdit's are two types, `usize` and `i32`, and `Text` converts between them. They were both `usize`.
- `Form` says whether a message's strings are ANSI or UTF-16. It was a `bool`.
- The answers of the Edit control and of the parent are of the program's width, as D1345 asks.

**What programs see.**
- `EM_GETLINE` read the buffer's size, which is in the buffer's first word, after the line had taken its place. The line's first character then counted as the size. A line that filled its buffer got its CR one character past the end, which could change other memory of the program or end it. A long line that began with a tab got no CR.
- `EM_POSFROMCHAR` with a position behind the text took the position for the address of a `POINTL` and wrote there, which ended the program. A number below 64 KB is no address: it is a position, and the answer is that of the text's last character, as for the position at the end.
- `EM_LINEINDEX` gave a 32-bit program the text's length for a line that is not there. It gives -1, as it does in 64 bits.

**The log.** Each thing that is not built has a flag of its own. Two shared one before, so that the first could hide the line of the other. The line about formatting a part of the text could be missing for that reason.

**What it rules out.** No position is passed without its type saying whose it is. No size is read from a buffer after something was written to it.

**Races.** A control belongs to one thread, and no other state is shared but the address of the Edit class's procedure and the log's flags, which are atomic. None was found.

**Checks.** Cases `m11_richedit_edges` and `m11_wow64_richedit_edges` have 41 checks. With the old DLL the 64-bit program ends in the group for lines and in the group for positions; the 32-bit one does so too, and fails the check for a line that is not there. With the new one all pass. A throwaway program sent every message of the DLL with many arguments, to three classes, with one line and with several: of 391,207 lines of results none differs in 64 bits, and in 32 bits only the 540 of `EM_LINEINDEX` for a line that is not there. There is no run on Windows yet. The answer of `EM_POSFROMCHAR` behind the text is inferred.
