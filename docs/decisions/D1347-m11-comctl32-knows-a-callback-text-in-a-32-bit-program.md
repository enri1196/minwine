# D1347. M11: comctl32 knows a callback text in a 32-bit program

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** comctl32 compares a program's text with `LPSTR_TEXTCALLBACK` at the program's width. The value is -1 as an address: `0xFFFFFFFF` in a 32-bit program. The user asked for faults that the typing finds to be fixed.

**What was wrong.** The value was written as a 64-bit -1. A 32-bit program's address widens without its sign (D1127), so its marker arrived as `0x00000000FFFFFFFF`, which is not the same number. The tab control, toolbar, tooltip and header then took it for the address of a string and read there, which ended the program. A toolbar button whose `iString` is -1, which has no text, ended it the same way. The list view, the tree view and ComboBoxEx compared 32 bits and were right, and so was a 64-bit program.

**Also changed.** A toolbar that was sent no `TB_BUTTONSTRUCTSIZE` takes its buttons to be as large as the program's own `TBBUTTON`. It took 32 bytes, which is the 64-bit size; a 32-bit one has 20. Learn asks a program to send the message, so what Windows does without it is not known here.

**Checks.** Cases `m11_control_texts` and `m11_wow64_control_texts`. Before the change the 32-bit one ended with an access violation at its first tool. The 64-bit DLL's code is the same byte for byte.
