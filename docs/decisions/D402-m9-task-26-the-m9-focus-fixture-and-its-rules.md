# D402. M9 Task 26: the m9_focus fixture and its rules

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D411
- **Superseded by:** —

**Context.** Task 26's fixture (`tests/guest-progs/m9_focus.c`, case
`tests/conformance/m9_focus`) is self-checking, as `m9_dpi` is. It runs
`m9_focus_probe.exe` beside it and compares each line with native run
r3's (run 44389690549), embedded unedited.

When it was written, 159 of r3's lines differed. Each was triaged against
the decisions. Some are gaps or bugs, which were fixed (D401):
- the four desktop functions D365 scoped;
- AllowSetForegroundWindow's check;
- WS_CLIPSIBLINGS at creation;
- CloseClipboard's error.

The rest follow the rules below. Every rule names its reason, and the
rules are in the fixture's header.

**Decision: what every trace leaves out.** These are the shell's, the
desktop window manager's or the theme's, not the program's or minwine's:
- WM_GETICON and the shell's registered message 0xC0C3;
- the theme's undocumented menu messages 0x90 to 0x94;
- WM_DWMNCRENDERINGCHANGED, and what follows it in r3's trace;
- the IME notifications other than IMN_CLOSESTATUSWINDOW and
  IMN_OPENSTATUSWINDOW (D394);
- the QueryInterface calls of the shell's drag helper (D399);
- an unnamed partner's ",x" or ",top".

Another process's thread in WM_ACTIVATEAPP ("thread" in r3) is 0 here
(D367).

**Decision: the rules by line.**
- *SKIP: the differences the decisions keep.*
  - Font metrics (D385, D397), OEM best fit (D387).
  - WindowFromPoint where r3's runner covered the probe, and the owner
    chain's WM_WINDOWPOSCHANGING (D379).
  - The comctl32 version a run-time context gets, and its classes (D372,
    D398); the console's drop target (D399).
  - Global atoms (post-M9, D378); D380's icon and cursor details; a
    child's selection (D368); the list box's creation WM_SIZE (D396).
  - TranslateMessage's WM_CHAR (Task 27), MDI (no task), GetThreadLocale
    (post-M9).
  - The clipboard's sequence at the start (`cb-seq-start`), which is the
    desktop's: nonzero when another client holds a selection, as on a
    Windows runner whose clipboard is not empty.
- *ATOM* (string class atoms are equal), *HANDLEV* (handles compared as
  set or not), *CFMT* (registered clipboard formats are equal).
- *FG:* the `fg=` field of a state line, since r3's foreground window was
  its console.
- *FGNC* and *NOACT:* WM_NCACTIVATE's wParam and the activation's
  WM_WINDOWPOSCHANGED(0x1803), or the activation messages, where they
  follow r3's process not being the foreground.
- *NOZ:* D401's unexplained SWP_NOZORDER bit.
- *EITHER:* either comctl32 image layout.
- *PREFIX:* the modal dialog's trace up to its hide.
- *PERWIN:* the `thr-` traces, which hold two threads' windows, compare
  each window's messages in their order but not how the threads
  interleave. The first native run of the fixture (run 44930927996)
  ordered `thr-setforeground-a-trace` differently from r3.

**Decision: noise.** On a live desktop the compositor can take the focus
while a trace runs. Another client, or the user's locked screen, does it:
during this task's runs the screen was locked, and some runs had about ten
such lines.
- *What counts as noise.* A trace whose only difference is activation
  messages, or one showing the process losing or regaining the native
  focus (WM_ACTIVATEAPP with thread 0) where r3 did not. Also a state line
  showing the process without an active window, and any later difference
  in the same family. And a trace in which minwine's window is still
  minimized (the minimized flag in WM_NCACTIVATE or WM_ACTIVATE) where
  r3's was restored: Wayland has no request to restore a minimized
  window, and the compositor refuses the activation in a locked or idle
  session (`own-destroy-owner-trace`, three times in this task's runs). A result printed just before a noise trace is
  noise too.
- *How it is reported.* "NOISE" lines, not failures.
- *The budget.* More than 20 fail the run, saying the desktop kept the
  focus. A locked or busy session cannot pass by hiding everything.
- *What it misses.* Compositor behaviour the lock causes outside traces is
  not caught, such as a restore the compositor never answers. Such runs
  fail: under the locked screen, one run in three passed.
- *Where it is checked.* The fixture is meant for a nested compositor,
  where nothing takes the focus, and for an unlocked physical desktop.
  `m9-check --profile nested-wayland --start-compositor` could not start
  cosmic-comp on the development host ("Failed to acquire session"), as
  `m9-check` notes its nested operation is unverified there.

**Decision: the other parts.**
- *Identity.* The fixture prints the app id minwine derives for it (D375,
  D400): `observe identity derived-app-id=minwine.m9_focus`.
- *Hands-on modes* for the physical desktop:
  - `m9_focus.exe interactive <seconds>`: two windows with an edit and a
    button each. It prints activation, focus, capture, popup results and
    the foreground as they change. A right click opens a popup menu. Each
    half shows its own cursor. The button calls SetForegroundWindow on
    the other window after three seconds, for the foreground lock.
  - `m9_focus.exe guided <seconds>`: the steps that need no keyboard or
    mouse messages, which minwine does not deliver yet (Tasks 27 and 28).
    It sets the cursor to a hand, then an I-beam, and opens a popup menu
    by itself for the user to dismiss. It then calls SetForegroundWindow
    while the user is in another application.
  - `m9_focus.exe clipboard <seconds>`: a window that offers text at its
    first activation, for `wl-paste`, and prints what `wl-copy` puts on
    the selection once it has the focus again.
- *Imports.* The fixture links `minwine_user32`, whose test list gained
  the menu, clipboard, focus and cursor functions it calls.

**Native runs.** Both ran in workflow m9-inherit-windows, with programs
`m9_focus m9_focus_probe`.
- *Run 44930927996* (r1, from d0b2e61) failed `thr-setforeground-a-trace`
  on the threads' interleaving, which PERWIN answers.
- *Run 44931355348* (r2, from 2bc9ae9) passed: exit 0, no noise, on
  Windows Server 2025 build 26100. It is filed unchanged as
  `docs/m9-evidence/task26-focus-r2-windows`, and the case names it as
  its `windows-evidence`. `m9-check --profile native-windows m9_focus`
  replays it.
- *The probe's own runs* in the same workflow differed from r3 wherever
  the foreground decides: SetForegroundWindow refused,
  AllowSetForegroundWindow ERROR_ACCESS_DENIED, a message box not
  foreground. That process was not allowed the foreground, while r3's
  and the fixture's child were. The fixture is judged on its own run,
  whose conditions match r3's.
