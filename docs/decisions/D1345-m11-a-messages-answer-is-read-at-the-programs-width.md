# D1345. M11: a message's answer is read at the program's width

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** An import that returns an `LRESULT` or an `INT_PTR`, such as `SendMessageW` and `DialogBoxIndirectParamW`, is declared to return `SPtr`, and the caller widens it with its sign. comdlg32's are now. The user asked for faults that the typing finds to be fixed.

**What was wrong.** comdlg32 declared the two as 64 bits wide in both widths. In a 32-bit program a list box's error, -1, then arrived as 4,294,967,295. When the user chose a file in the list of a dialog for one file, comdlg32 asks how many files are chosen; the answer for such a list is -1. It took that for a count, asked for a block of 16 GB and ended the program. For the same reason `ChooseFont` showed no name for a font, set by the program, that its list does not have. A 64-bit program was not affected.

**What it rules out.** A 64-bit return type for a value of the program's width. A 32-bit function has 32 bits of answer, and its caller must not read more (D1127). comctl32, ole32, riched20, uxtheme and imm32 still declare theirs as `u64`; each is changed when it is converted.

**Checks.** Cases `m11_dialog_events` and `m11_wow64_dialog_events` choose one file and then two in the lists of `GetOpenFileNameW`. Before the change the 32-bit one ended with an internal error at the first choice.
