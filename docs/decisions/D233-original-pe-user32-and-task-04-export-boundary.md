# D233. Original PE user32 and Task 04 export boundary

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** D329
- **Superseded by:** —

Recorded 2026-11-08 before implementation. user32.dll is a no_std guest DLL
at preferred base `0x3FF8_0800_0000`, relocatable under the existing build
contract. It uses guest-common's private gate and imports no SDL/native DLL.
Append private Local call 83, MinwineWindow, for validated window operations;
keep 81/82 unchanged. Only Task 04-owned Unicode class/window/message exports
needed for this slice are added. API status stays partial with named tests;
all other user32 targets and missing rows remain unchanged. ANSI, controls,
sent/modal messages, GDI, focus/clipboard and keyboard/text remain Tasks 23–27.
