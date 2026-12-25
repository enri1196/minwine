# D1226. A process registers up to 4096 window classes

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The class table holds 4096 classes instead of 64. A class atom is `0xC000`,
two bits that count the uses of its slot (modulo 4) and twelve bits of slot. A
slot is used again without end; before, it was given up after 256 uses.

BioShock showed the old limit. An Unreal Engine 2 program registers a class for
each kind of window it has a C++ class for, some 60 with the system's and the
common controls' beside them. The last one, the class of the game's own window,
got `ERROR_NOT_ENOUGH_MEMORY`. The game does not look at the result, made no
window, played its opening films unseen for 46 seconds and quit.

Windows documents no number for a process's classes. Its limits are the 16384
string atoms of an atom table and the desktop heap. 4096 stays below both and
is still found by an index.

An atom of a class that was unregistered is refused until its slot has been
used three more times. After that it may name another class, as an atom used
again does on Windows.

The window trace (`MINWINE_TRACE_WINDOWS`, D824) has a line for every
`CreateWindowEx`: the class, the parent, the styles, and the window or the
error. A window that could not be made left no line before.
