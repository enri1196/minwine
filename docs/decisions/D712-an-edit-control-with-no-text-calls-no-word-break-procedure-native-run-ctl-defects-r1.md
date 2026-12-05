# D712. An edit control with no text calls no word-break procedure (native run ctl-defects r1)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D394 (the double click). When an Edit control's text
is empty, a double click does not call its EM_SETWORDBREAKPROC procedure.
The selection stays where the click put it, which is 0,0 for an empty
text. Before this, minwine called the procedure twice, WB_LEFT then
WB_RIGHT. Both calls passed `lpch` as 0x2, the address of an empty slice,
and `cch` 0.

**Evidence.** Probe run r1 of `m9_ctl_defects_probe`
(`docs/m9-evidence/ctl-defects-r1-windows/`): run 47535653112 of
`m9-inherit-windows`, built from 13e8d5cb, on Windows Server 2025
Datacenter 10.0.26100.33828. The probe sets a procedure that records each
call on an empty Edit, then sends Ctrl+Left, Ctrl+Right and a double
click (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP) at
character 0. The single-line and multi-line Edits print the same lines,
for user32's Edit and for the one comctl32 6.16's activation context
gives:

```
user32.wb-single.empty.ctrl-left.calls=0
user32.wb-single.empty.ctrl-right.calls=0
user32.wb-single.empty.dblclk.calls=0
user32.wb-single.empty.dblclk.sel=0,0
```

minwine also has one Edit for both (user32 `edit.rs`).

**What changes.** user32 `edit.rs` `word_of` calls the procedure only when
the text is not empty. Otherwise it takes the default rule's word, which
is 0,0 for an empty text, as the run's selection shows. The empty slice's
address is no longer passed anywhere. Ctrl+Left and Ctrl+Right already
called nothing on an empty text.

**Not covered.** What the procedure is called with when there is text,
which is a separate decision.
