# D1103. Class information is given in the caller's character set and for the instance asked (amends D332, D344, D366)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** user32 has `GetClassInfoA` and `GetClassInfoW`. They and the Ex forms give
a class's procedure and menu name in the caller's character set, and `hInstance` as the
caller gave it.

Before, a program calling `GetClassInfoA` or `GetClassInfoW` was ended, and
`GetClassInfoExA` gave a Unicode class's own procedure: an ANSI class made from "Edit"
passed ANSI text to a Unicode procedure.

## The rules

| rule | source |
|---|---|
| The value is the class's atom and the last error stays; a class unknown or of another instance is 0 with 1411. lpszClassName is the caller's pointer. | native, run r3 of `m9_focus_probe` |
| `cbSize` is neither checked nor changed: 0 works too. | native, the same run (0); other values from Wine's tests |
| A procedure of the other character set is a handle for CallWindowProc, the one GetClassLongPtr gives (D332). | Learn (WNDCLASS: "You must use the CallWindowProc function"); native for GetClassLongPtr |
| With a NULL instance only application global and system classes are found, not the program's own. | Learn describes NULL for the system's classes; Wine's tests |
| `hInstance` is the instance given, also for a global or system class, and NULL for user32's own handle. | native for NULL; the rest from Wine's tests |
| The menu's name is the class's copy, as ANSI for the A form. | native for the copy (run r1, cl-get-menuname); ANSI from Wine's tests |
| The Ex forms without a structure are 0 with 998. The short forms then write to the caller's address: an access violation. | Wine's tests |

"Wine's tests" are upstream's tests of user32 classes, which are also run on Windows; no
native run of ours has these rules yet, so count them as **inferred**.

- **Menu names.** Every registration, and SetClassLongPtr, copies a string into one
  process-heap block: UTF-16, then ANSI. The class keeps the first address, and the A
  functions step to the second. A window of an ANSI class now finds its menu by name:
  CreateWindowEx read the ANSI string as UTF-16. The block is not freed when the class
  goes, as a program may hold the pointer; Windows may well free it.
- **Registering a handle.** A class registered with a procedure handle gets the procedure
  behind it with that one's character set, as SetWindowLongPtr does (D332). **Inferred.**
- **CreateWindowEx** still takes a NULL instance as any (D366).

## A known difference

Windows' own controls have a real ANSI procedure. minwine's have a Unicode one alone, so
`GetClassInfoA` of "Edit" gives a handle: `IsWindowUnicode` is TRUE for a window of an
ANSI class that keeps it as its procedure. The text is converted either way.

## What it rules out

Calling lpfnWndProc directly, as Learn does, and an ANSI twin of each control procedure.

Cases `m10_class_info` and `m10_class_info_selfcheck`.
