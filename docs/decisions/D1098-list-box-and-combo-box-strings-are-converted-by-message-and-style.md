# D1098. List box and combo box strings are converted by message number and window style (amends D332, D1093)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** D1103, D1104
- **Superseded by:** —

**Decision.** user32 converts the strings of `LB_ADDSTRING`, `LB_INSERTSTRING`,
`LB_FINDSTRING`, `LB_FINDSTRINGEXACT`, `LB_SELECTSTRING`, `LB_DIR`, `LB_ADDFILE`,
`LB_GETTEXT` and `LB_GETTEXTLEN`, and of their `CB_*` forms, when the sender's
character set differs from the window procedure's. It does so in both directions, in
the process's ANSI code page, where `WM_SETTEXT` is converted. Hooks use the same rule.

Before, the bytes of `SendMessageA` reached the Unicode list box as UTF-16, and UTF-16
was written into ANSI buffers.

## The rules

- Whether a message has text depends on its number and the window's style, not on the
  class name, so a program's own class around the system's works. This replaces the class
  check D1093 inferred for hooks on boxes. `EM_REPLACESEL` keeps its own.
- An owner-drawn box without `LBS_HASSTRINGS` or `CBS_HASSTRINGS` keeps the caller's
  value (Learn).
- An lParam up to 0xFFFF is no string and passes unchanged.
- A text goes whole into the caller's buffer, which has no size (Learn: it must be large
  enough). The answer is its length in the caller's characters without the NUL.
- A length is exact in the caller's characters. Learn allows a larger one, never a
  smaller.
- Without memory, adding answers `LB_ERRSPACE` or `CB_ERRSPACE`; finding, selecting and
  reading answer `LB_ERR` or `CB_ERR`.

Windows is observed only for a hook's view of `LB_ADDSTRING` (run 51442191743). The class
rule, the small numbers and the exact lengths in a multi-byte code page are **inferred**.

## What it rules out

A second conversion inside the controls, and deciding by class name.

## Left open

- `GetClassInfoA` and `GetClassInfoW` are not implemented, and `GetClassInfoExA` gives
  the Unicode procedure itself, so an ANSI class made from it still passes its text
  unconverted, for every message.
- A Unicode sender to an ANSI subclass of an edit control: `EM_REPLACESEL`, `EM_GETLINE`
  and `EM_SETPASSWORDCHAR` are not converted (read in the code, not run).

Cases `m10_box_text` and `m10_box_text_selfcheck`.
