# D449. M9 Task 28: the controls and DoDragDrop by mouse, from run r5 (amends D371, D373, D394, D395, D396, D399, D430, D447)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D450, D451, D725, D1488
- **Superseded by:** —

**Context.** Native probe run r5 (run 45802158677 from 3ea7ee5, Windows
Server 2025, filed in docs/m9-evidence/task28-mouse-probe-r5-windows) drove
the built-in controls and OLE's DoDragDrop with injected input: the new
families `buttons`, `edits`, `lists`, `combo`, `scrollbars` and `dragdrop`
of `tests/guest-progs/m9_mouse_probe.c`. Every family ran, with no
`sendinput-refused`. The controls were subclassed to trace what they
received, and their parent P traced its notifications (`t-<fam>-<case>`
lines, with `snap:` states taken mid-case), followed by each case's state
line. The earlier families match r4 but for the system's mouse moves
(D448's MOVES).

D371 and D394 to D396 built the controls' mouse handling before any input
existed, and D399 built DoDragDrop's loop over posted messages. A list of
suspected gaps was checked against r5, case by case. Each gap is decided
below as fixed (r5 shows it), refuted (r5 shows minwine was right) or not
reproduced/not observable (r5 does not show it; minwine is left as it
was). minwine has no SendInput (post-M9, D428), so under minwine these
families stay ABSENT. Each decision is checked by a replay instead
(below).

**Decision: buttons.**
- *Release off the button* (`t-bt-press-out-release`,
  `t-bt-press-a-release-b`): no BN_CLICKED, and no BM_SETSTATE(FALSE) when
  the face is already up. The capture goes (`B1.capchg:0`). minwine
  clicked on every release; it now clicks only when the button comes up
  inside the client.
- *Tracking:* while the press holds the capture, every WM_MOUSEMOVE with
  MK_LBUTTON sends BM_SETSTATE with whether the point is inside, unchanged
  or not (`B1.move:0x1,107,71 B1.bmstate:0` four times, then `bmstate:1`
  back on it). minwine did nothing on moves; it now does this.
- *The release order* is unchanged and was right: BM_SETSTATE(FALSE), an
  automatic button's BM_SETCHECK (a radio group's from the clicked one on,
  wrapping: `R2.bmcheck:1 R3.bmcheck:0 R1.bmcheck:0`), the capture, then
  BN_CLICKED.
- *BM_GETSTATE while the mouse holds it* has two more bits, 0x20 and 0x40:
  `snap:...,B1=0x6c` when pushed, `0x68` when off the button, back to 0x8
  after the release. They are undocumented, and their meaning is not
  separable in r5. minwine reports both while its own "the mouse holds
  it" bit is set.
- *Refuted:*
  - "WM_LBUTTONDBLCLK merged with the press, so no BN_DBLCLK". Without
    BS_NOTIFY a double click is another press: `t-bt-dbl` (push),
    `t-bt-dbl-check` (checked twice, unchecked again) and
    `t-bt-dbl-radio` (BS_AUTORADIOBUTTON) each tell BN_CLICKED twice and
    never BN_DBLCLK (5).
  - "A click's focus should restyle the default push button". Outside a
    dialog nothing restyles: `t-bt-click-def` and
    `t-bt-click-b2-then-def` show no BM_SETSTYLE, and `DBs=1` stays.
- *Not observable in r5:* BN_DBLCLK under BS_NOTIFY, BS_RADIOBUTTON,
  BS_OWNERDRAW and BS_USERBUTTON; a static's SS_NOTIFY clicks; the space
  bar's state bits.

**Decision: edits.**
- *Shift* (MK_SHIFT in the press's wParam) extends from the anchor
  (`ed-shift-click 3,13`). minwine ignored it; it now extends.
- *A double click* selects the word and its spaces (`ed-dbl-word 6,11`,
  minwine's default rule already). It sends no EM_SETSEL to itself, and it
  takes the capture until the release (`E1.ldbl ... E1.lup E1.capchg:0`).
- *A drag after a double click goes by words* (`ed-dbl-drag 6,17`): from
  the word's start to the end of the word under the pointer, or from the
  word's end back to a word's start. Pure logic in
  `controls::edit::word_drag`. The control's State keeps the word, the
  flag WORD_DRAG and the wheel's rest in three of its spare words.
- *The wheel* (`ed-multi-wheel-40x3`): a third of a notch scrolls a line.
  Three turns of -40 make three one-line steps, until the last line
  shows: six lines with four shown stop at first line 2, after two
  EN_VSCROLL (0x602). Each step that moves tells EN_VSCROLL first;
  Windows' documentation says the parent is told before the update. The
  wheel is not passed to the parent at the limit.
  - minwine scrolled `delta / 120 * 3` (nothing for -40), told nothing,
    and could scroll the last line to the top. It now keeps the rest in
    120ths of a line (`controls::scroll::wheel_lines`; a turn the other
    way drops it, minwine's choice) and stops when the last line shows.
  - The lines a notch come from SPI_GETWHEELSCROLLLINES (3 on the runner,
    r1). WHEEL_PAGESCROLL is a page, as documented.
- *A combo box's edit focused by a press* keeps the combo box's select-all:
  no capture, no selection by that press (`t-cb-dd-click-edit`: no
  `CE2.capchg`). The combo box marks its edit (flag IN_COMBO).
- *Already right:* a click places the caret and EN_SETFOCUS precedes the
  release (`ed-click 6,6`), and a drag selects (`ed-drag 2,9`).
- *Not observable in r5:* the auto-scroll timer while dragging outside.
  `ed-drag-out-right-hold` selects to the end (`2,30`), but the text fits
  and nothing scrolled (first visible 0). minwine keeps no timer for it.

**Decision: list boxes.**
- *LBN_SELCHANGE comes with the release*, once, after the capture goes
  (`t-ls-click`: `L1.lup L1.capchg:0 P.cmd:L1,1`; one at the end of
  `t-ls-drag`). minwine told it at the press and at each move. It now
  tells it at the release whenever the press was on an item, changed or
  not. That last part is minwine's choice, matching the keys' r3 rule
  (D412); r5's presses all changed the selection.
- *WM_LBTRACKPOINT* (0x131) goes to the owner at the press, after
  LBN_SETFOCUS, with the item and the press's point (`P.lbtrack:2,2621500`;
  a combo box's list sends it to its combo box: `C1.lbtrack:2,...`).
  minwine sent nothing. It now sends it, and ignores the answer (r5 shows
  DefWindowProc's 0 only).
- *A double click* takes the capture and lets it go, then tells LBN_DBLCLK.
  It changes nothing, and its release tells nothing (`t-ls-dbl`:
  `L1.ldbl L1.capchg:0 P.cmd:L1,2 ... L1.lup`). minwine told LBN_DBLCLK
  without the capture.
- *LBS_EXTENDEDSEL:*
  - MK_CONTROL toggles the item, which becomes the anchor and caret
    (`ls-ext-ctrl-click 1+3,3,3`).
  - MK_SHIFT selects from the anchor to the item, the anchor kept
    (`ls-ext-shift-click 1+2+3+4,4,1`).
  - A drag selects from the anchor to the item under the pointer
    (`ls-ext-drag 0+1+2+3,3,0`).
  - minwine selected the clicked item alone and ignored drags.
- *Auto-scroll:* a drag held above or below the list scrolls it an item at
  a time, the item past the view selected. `t-ls-drag-below-hold` reached
  the end, `a11` selected with top 6, within about 0.7 s of six steps.
  - minwine now steps once as the pointer leaves, then every 100 ms
    (`DRAG_SCROLL_MS`; the rate is minwine's, r5 bounds it at about
    110 ms).
  - `controls::listbox::drag_step` picks the item.
- *The wheel:* a third of a notch an item, with no notification
  (`ls-wheel-40x3`: top 3). Same rule as the edit's, from
  SPI_GETWHEELSCROLLLINES. minwine dropped turns under a notch.

**Decision: combo boxes.**
- *The face's press holds the combo box's capture* (`snap:cap=C1` with the
  button down). When the button comes up, the combo box lets the capture
  go and the dropped list takes it: `C1.lup C1.capchg:0`, then the list
  gets the moves and follows them (`dl-hover-escape`: `C1=1,3,3`).
  - minwine gave the list the capture at the press. Its face now draws
    pushed meanwhile: COMBOBOXINFO's PRESSED, which nothing set before.
- *Dragging from the face onto the list* hands the press to the list. The
  combo box lets the capture go, and the list gets a WM_LBUTTONDOWN at
  that point, then tracks: `C1.capchg:0 CL1.ldown:0x1,122,4
  C1.lbtrack:0,...` (`t-cb-dl-press-drag-release`). minwine did not.
- *A press on the dropped list* lets the list's capture go, then tracks as
  a list box press (`CL1.ldown CL1.capchg:0 C1.lbtrack`). Its release lets
  the capture go and tells the combo box LBN_SELCHANGE. The combo box then
  closes: **CBN_SELENDOK, CBN_CLOSEUP, CBN_SELCHANGE** (`P.cmd:C1,9
  P.cmd:C1,8 P.cmd:C1,1`).
  - A drop-down's edit gets its text and select-all after
    CBN_SELCHANGE (`CE2.emsetsel:0,2147483647` last).
  - minwine told CBN_SELCHANGE before CBN_CLOSEUP and set the edit at the
    list's LBN_SELCHANGE. This order is now the mouse's only: the keys
    keep D396's and r3's orders.
  - The list keeps its drop while it lets its own capture go (listbox
    flag RELEASING).
- *A drop-down's list follows its edit's text* at the drop, and again as
  the face's press ends: the exact item or none selected, its caret and
  first item there (`CL2.lbsetcur:-1 CL2.lbcaret:0 CL2.lbtop:0` for an
  empty text). A drop-down list shows its selected item or the first
  (`CL1.lbtop:0` with nothing selected; minwine sent nothing for -1).
- *The edit's focus* sends one EM_SETSEL(0, 0x7FFFFFFF), then
  CBN_SETFOCUS (`C2.cmd:CE2,256 CE2.emsetsel:0,2147483647 P.cmd:C2,3`).
  minwine sent EM_SETSEL(0, -1) after CBN_SETFOCUS, and only when the
  combo box itself was focused.
- *Refuted:*
  - "The dismissing outside click should not be eaten". It is eaten: the
    list holds the capture, and its press off the list cancels with
    CBN_SELENDCANCEL, the capture gone, CBN_CLOSEUP. P gets no press,
    only the release (`t-cb-dl-click-outside`). minwine did this already.
  - "A second click on the face should toggle". It reaches the list as a
    press off the list and cancels (`t-cb-dl-click-button-twice`).
    minwine did this already through the list's capture. The combo box's
    own arm, reached only once the list has lost the capture, now cancels
    too instead of accepting.
- *Already right:* Escape cancels and puts back the selection
  (`dl-hover-escape`: `C1=0,-1`); CBN_DROPDOWN at the press.
- *Not observable in r5:* a press on a dropped list's scroll bar or border
  (five items, no bar); the compositor's `popup_done` (WM_CLOSE to the
  list, minwine only); auto-scroll beyond the list; a list dropped
  upwards (r5's list is below).

**Decision: scroll bars.**
- *A press takes the capture before the first code.* On the thumb it tells
  SB_THUMBTRACK at the current position and takes the capture again,
  which tells the bar WM_CAPTURECHANGED with itself:
  `P.vscroll:5,0,S1 S1.capchg:S1` and `W.vscroll:5,0,0 W.capchg:W`.
  minwine told nothing at the thumb's press.
- *The thumb snaps back* to where the drag began when the pointer is far
  beside the bar (`t-sb-ctl-thumb-away`, `t-sb-win-thumb-away`: 150
  pixels to the right gives `vscroll:5,0`, then SB_THUMBPOSITION 0).
  - minwine kept tracking. Its distance is four thicknesses beyond either
    side (`controls::scroll::thumb_follows`). That number is minwine's:
    r5 only shows that 150 pixels beside a 17-pixel bar is beyond it.
  - Coming back resumes the tracking.
- *Repeat:* holding an arrow 700 ms gives six SB_LINEDOWN, the press's and
  five repeats (`sb-lines-ctl-arrow-hold 6`, `sb-lines-win-arrow-hold 6`).
  - minwine's 400 ms then 50 ms gave eight.
  - It keeps D395's first delay of 400 ms, which r5 does not separate,
    and now repeats every 65 ms, which gives r5's count.
- *A non-client double click on a window's bar* is WM_SYSCOMMAND with
  0xF070 plus the hit code, then the same tracking (`t-sb-win-arrow-dbl`:
  `W.ncldbl:0x7 W.syscmd:0xf070+7 W.vscroll:1`). The press's is 0xF080
  plus the hit code, on the vertical bar too (`W.syscmd:0xf080+7`, as r1's
  `C.syscmd:0xf080+7`). minwine's press was already right.
  DefWindowProc's WM_NCLBUTTONDBLCLK now sends 0xF070 | HTVSCROLL or
  HTHSCROLL. It did nothing before.
- *Already right:*
  - a scroll bar control's double click acts as a press
    (`t-sb-ctl-arrow-dbl`);
  - the end order: the capture gone, SB_THUMBPOSITION, SB_ENDSCROLL
    (`S1.capchg:0 P.vscroll:4,25 P.vscroll:8`);
  - the loop eats the release (no `lup` traced).
- *Not observable in r5:* the repeat leaving the bar sideways; WM_QUIT
  inside the loop; WM_NCLBUTTONDBLCLK on a class without CS_DBLCLKS. P is
  CS_DBLCLKS, so D429's rule stands.

**Decision: DoDragDrop** (ole32 `DoDragDrop`).
- *The keys start from the thread's key state.* The first
  QueryContinueDrag has MK_LBUTTON (`ds.qcd:0,0x1`). minwine started from
  0, so a source that drops when the button is up dropped at once. The
  keys then follow each mouse message's MK_* flags and the Shift, Ctrl
  and Alt key messages, as before.
- *Turns.* The loop asks nothing until the first mouse or key message.
  Then it takes a turn every 50 ms, and at once for a button or key
  message; moves only carry the point and keys.
  - The evidence for waiting: Task 26 run r1 waited 60 s without input,
    and r3's first call came after the probe's first posted move.
  - The evidence for the rate: `dd-counts-still-over-b qcd=20 gf=19
    over=17` over about 1 s with four moves, and `-drop-on-source qcd=10`
    over about 0.45 s.
  - minwine asked once per input, so nothing happened while the pointer
    rested.
- *Each turn:* QueryContinueDrag; then DragEnter, or DragOver every turn,
  with the allowed effects; then GiveFeedback with the target's answer.
  With no target, GiveFeedback comes only when the pointer comes off a
  target (or first): `dd-counts-drop-on-source gf=1` and `drop-on-b`'s
  `gf=18` with `over=16`. minwine gave feedback on every turn.
- *The drop.* Drop gets the allowed effects as its effect, not the last
  DragOver answer (`dt.drop:0x0,60,59,0x3`). DRAGDROP_S_DROP ends the drag
  DRAGDROP_S_DROP even with no target, with DROPEFFECT_NONE
  (`dd-drop-on-source hr=0x40100 effect=0x0`). minwine answered
  DRAGDROP_S_CANCEL. A target whose last answer was DROPEFFECT_NONE gets
  DragLeave, and the answer is DRAGDROP_S_DROP too. r5 has no such
  target, so this is minwine's choice.
- *Already right:*
  - EnumFormatEtc and QueryGetData at the start;
  - DragEnter with the keys, the point and the allowed effects;
  - Escape: DragLeave, DRAGDROP_S_CANCEL, effect 0
    (`dd-escape-over-b`), the key's release left to the caller
    (`P.kup:0x1b` after the end);
  - the capture on a hidden window, so B gets no WM_MOUSEMOVE during the
    drag.
- *Not reproduced:* the data object's extra QueryInterface at the start
  (`do.qi-other`, Windows' shell helpers asking for interfaces).
  GiveFeedback's answer only chooses the cursor (default cursors or the
  source's), which r5 does not show.

**Not reproduced or kept (runtime).** r5's WM_PARENTNOTIFY carries
WM_LBUTTONDOWN for a double click (`P.pnot:0x201` before `B1.ldbl`), and
for a child's non-client press (`P.pnot:0x201` before `W.ncldown`).
minwine already sends both so (D430), so nothing changed in the runtime.

**Decision: the replay** (`m9_mouse_raw.exe controls`, case
`m9_mouse_controls`). Under minwine r5's families are absent, so the
fixture gains a mode that sends the controls the messages the system would
deliver: SendMessage with MK_* in wParam and client points, the thread's
key state set for Shift and Ctrl, SetCapture as the controls take it, a
WM_LBUTTONUP posted before a scroll bar's press so its loop ends. It checks
r5's values in groups `buttons`, `edits`, `lists`, `combo`, `scrollbars`
and `dragdrop`:
- the logged notifications in order (`c<id>.<code>`, `t<item>` for
  WM_LBTRACKPOINT, `v<code>.<pos>`, `s<command>`, `kW`/`k0` for the scroll
  window's capture);
- the selections, BM_GETSTATE, the capture and the positions.

It is a mode of the existing fixture, as `--no-display` is, because it
shares the fixture's evidence and helpers. Its own case keeps its pass or
fail apart from the probe comparison. The case has the fixture's profiles;
no native run of the mode yet.

Run against the build before these fixes, it failed with 31 FAIL lines
over the six groups.

**Decision: the fixture moves to r5** (amends D447). `m9_mouse_raw`
embeds r5 instead of r4. r5 prints every family of r4, and r4's lines
differ in r5 only by the system's mouse moves, which D448's MOVES already
leaves out. Every rule of D447 and D448 stays. MOVES now also covers the
new families' `t-*` traces. They keep their `snap:` states, notifications,
capture changes and `bmstate`/`lbtrack`/`vscroll` items. One rule is new:
- *COUNTS:* `sb-lines-*` (auto-repeat's SB_LINEDOWN) and `dd-counts-*`
  (DoDragDrop's QueryContinueDrag, GiveFeedback and DragOver calls) follow
  timing, which the probe prints apart for this reason.
  - Each count must be within half and twice r5's, 0 staying 0, with the
    same names in the same order.
  - `sb-repeat-*` (`yes`) and every state line are compared exactly.

No other new value varies from run to run on the runner. Geometry, such
as client points and EM_POSFROMCHAR's points, comes from the same image
and fonts, so it gets no rule.

Under minwine the new families are ABSENT, so the rules change no minwine
verdict. The case's `windows-evidence` stays fixture run r2, which
compared against r4. A fixture run against r5 waits for the user's
approval.

**Amends:**
- **D371**: the Button class's mouse: release, tracking, the state bits.
- **D373 and D399**: the loop's start and turns, the starting keys,
  Drop's effect, GiveFeedback without a target, and DRAGDROP_S_DROP with
  no accepting target. The latter withdraws D373's "rules out a drop no
  target received" and D399's CANCEL.
- **D394**: Shift clicks, the double click's capture and word drag, the
  wheel's fractions, EN_VSCROLL and limit, and a combo box's edit.
- **D395**: the thumb's press, its snap-back, the repeat's 65 ms, and the
  non-client double click.
- **D396**:
  - the list box's release-time LBN_SELCHANGE, WM_LBTRACKPOINT,
    LBN_DBLCLK, extended selection, auto-scroll and wheel (D396's "Shift
    and Ctrl wait for Task 27" for the mouse);
  - the combo box's face press, drag onto the list, the mouse's close
    order, the list following a drop-down's text, and the edit's
    EM_SETSEL.
- **D430**: DefWindowProc's WM_NCLBUTTONDBLCLK on a scroll bar.
- **D447**: the embedded run r5 and COUNTS.

**Rules out:**
- clicking a button released off it;
- telling LBN_SELCHANGE during a drag;
- CBN_SELCHANGE before CBN_CLOSEUP for a mouse choice;
- a drag loop that waits for input while the pointer rests;
- comparing timing counts exactly;
- treating Wine's behaviour as evidence for any of these.
