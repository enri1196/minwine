# D713. Ctrl+Left, Ctrl+Right and the double click ask the word-break procedure as Windows does (native run ctl-defects r1)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D394 (the double click) and D412 (Ctrl+Left and
Ctrl+Right). This applies when an Edit control has an EM_SETWORDBREAKPROC
procedure and its text is not empty. An empty text calls the procedure
for none of these (D712).

Each call passes `lpch`, the text's first unit, and `cch`, the whole
text's length, for single-line and multi-line controls alike. With
position `ich`, the controls ask the procedure in this order:

- **The word at `ich`:** WB_LEFT at `ich` answers the start `l`. Then
  WB_RIGHT at `l + 1` answers the end `r`.
- **Ctrl+Left** asks for the word at the caret and moves the caret to `l`.
- **Ctrl+Right** first asks WB_ISDELIMITER at the caret. When the answer
  is FALSE, it asks for the word at the caret and moves the caret to `r`.
- **A double click** asks for the word at the clicked position and selects
  `l` to `r`.

Before this, minwine never called the procedure for Ctrl+Left or
Ctrl+Right; they used the default rule, which stops at line breaks. For a
double click it passed WB_RIGHT the clicked position instead of `l + 1`.

**Evidence.** Probe run r1 of `m9_ctl_defects_probe`
(`docs/m9-evidence/ctl-defects-r1-windows/`): run 47535653112 of
`m9-inherit-windows`, built from 13e8d5cb, on Windows Server 2025
Datacenter 10.0.26100.33828. user32's Edit and comctl32 6.16's printed
the same lines.

The probe uses two texts:
- single-line: "alpha beta gamma" (`cch` 16), caret 8;
- multi-line: "alpha beta\r\ngamma delta" (`cch` 23), caret 14.

Its procedure treats only spaces as delimiters:
- WB_LEFT steps back over spaces, then back over the other characters;
- WB_RIGHT steps forward over the other characters, then over the spaces;
- WB_ISDELIMITER answers whether `lpch[ich]` is a space.

Every call had `lpch:text+0`. The table gives each call as code(ich) →
what the probe's procedure returns for it.

| line | calls | selection |
|---|---|---|
| single, Ctrl+Left | WB_LEFT(8) → 6, WB_RIGHT(7) → 11 | 6,6 |
| single, Ctrl+Right | WB_ISDELIMITER(8) → 0, WB_LEFT(8) → 6, WB_RIGHT(7) → 11 | 11,11 |
| single, double click | WB_LEFT(8) → 6, WB_RIGHT(7) → 11 | 6,11 |
| multi, Ctrl+Left | WB_LEFT(14) → 6, WB_RIGHT(7) → 18 | 6,6 |
| multi, Ctrl+Right | WB_ISDELIMITER(14) → 0, WB_LEFT(14) → 6, WB_RIGHT(7) → 18 | 18,18 |
| multi, double click | WB_LEFT(14) → 6, WB_RIGHT(7) → 18 | 6,18 |

The rule above explains every line:
- WB_RIGHT gets 7 after both carets, 8 and 14. That is one past the start
  WB_LEFT answered (6). `ich - 1` would give 13 for the multi-line caret.
- Each selection is that start, that end, or both.
- In the multi-line control, the procedure's answer carries Ctrl+Left
  across the line break to 6. Under the default rule, minwine stopped at
  the line's start, 12.

**Not observed (minwine's choices).**
- *Ctrl+Right on a delimiter* (WB_ISDELIMITER TRUE). minwine moves the
  caret to WB_RIGHT at the caret.
- *A word that ends at or before the caret.* For example, the caret sits
  at a word's start and WB_LEFT answers the word before it. minwine moves
  the caret to WB_RIGHT at the caret, so the caret does not stay put.
- *A start at the text's end.* WB_RIGHT gets the text's length rather than
  one past it.
- Ctrl+Left's WB_RIGHT answer is not used.
- WB_LEFT and WB_RIGHT answers past the text's end are cut to it, as
  before.
- A drag after the double click still selects by the default rule's words
  (D449).

**What changes.** user32 `edit.rs`:
- the new `WordBreak` holds the procedure and the locked text, with no
  view of the text alive during a call (D688 rule 1);
- its `word`, `left` and `right` make the calls above;
- `word_of` (the double click) and `on_keydown` (through `word_move`) use
  it.

Without a procedure, nothing changes. minwine's one Edit serves both
user32 and comctl32 6.

Under minwine, the probe's `wb-*` lines now match the run's.
