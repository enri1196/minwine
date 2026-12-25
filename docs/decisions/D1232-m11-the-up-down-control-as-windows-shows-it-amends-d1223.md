# D1232. M11: the up-down control as Windows shows it (amends D1223)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Three rules of the up-down control change after run 51756426351 (Windows Server
2025, `m11_updown` and its x86 twin, which printed the same;
`docs/m11-evidence/wow64-games/`):

- **A buddy's width is not given back.** UDS_ALIGNLEFT and UDS_ALIGNRIGHT make
  the buddy narrower each time it is named, and a buddy that is replaced stays
  narrow. D1223 gave the width back. Observed: `room given back -32` after the
  buddy had been named twice. That these are two narrowings by 16 is inferred.
- **Under UDS_SETBUDDYINT, a buddy gets the position as its text when it is
  named.** Observed: the text `x` had become `0` before any position was set
  (`its text before a position 48`, the character code). Inferred: a caption
  that is already a number stays, and a list box's selection is left alone.
- **A key's release sends no SB_ENDSCROLL.** Observed: `ends of a key 0`. The end
  of a press with the mouse still sends it, with NM_RELEASEDCAPTURE, as Learn
  says.

The run also failed lines that do not say what Windows does instead. minwine
keeps D1223's behaviour there, and `m11_updown` prints the values now, so that
the next run can settle them:

- the exact places of the control and its buddy;
- UDM_GETPOS32 for a text that is no number;
- the hexadecimal text;
- whether SB_ENDSCROLL, NM_RELEASEDCAPTURE or the capture was missing at the end
  of a press;
- the repeat of a held arrow and its acceleration. The program held the arrow by
  messages alone; it now also tries with the cursor over the arrow and with the
  button in the key state;
- a key sent to the control itself.

The program was at fault in the lines on wrapping: it added UDS_WRAP to a control
that existed. It now creates the control with the style, and only prints what a
later change does.
