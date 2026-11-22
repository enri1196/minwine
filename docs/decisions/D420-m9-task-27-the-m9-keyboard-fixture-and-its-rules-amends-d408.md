# D420. M9 Task 27: the m9_keyboard fixture and its rules (amends D408)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Task 27's fixture is `tests/guest-progs/m9_keyboard.c`, case
`tests/conformance/m9_keyboard`; the validation matrix names it
`m9_keyboard` (D405). Like `m9_focus` (D402), it is self-checking. It
runs `m9_keyboard_probe.exe` beside it and compares each line with native
run r4's (run 45070397530), which is embedded unedited. r4 is the newest
run, and the only one whose probe source matches today's, with every
family.

When it was written, the probe under minwine stopped at the first family
that drives keys through SendInput (post-M9, D405). Its `translate` family
also failed on message-only windows, which minwine lacks.

**Decision: two changes to the probe** (its lines on Windows do not change):
- A family that drives real keys (`sendinput`, `menubar`, `controls`,
  `toggles`) runs only where user32 exports SendInput. Elsewhere the probe
  prints `family-absent <family> sendinput` and goes on.
- Where CreateWindowEx refuses HWND_MESSAGE, the probe makes a hidden
  top-level window instead. Posted and sent messages reach it the same way.
  The fallback prints nothing.

- A key goes out through SendInput only while one of the probe's own
  windows is the foreground window. Otherwise the probe prints
  `sendinput-refused not-foreground` once and sends nothing. Twice the
  probe's standalone run after the fixture's lost the runner about 25
  seconds in (runs 45073109557 and 45074650162). The likely cause: Windows
  refused the second process the foreground after the first one's injected
  input, so Alt+F4 and Enter reached the desktop.

The fixture's native run shows that Windows prints r4's lines with these
changes.

**What the triage fixed** (bugs against the decisions, found by comparing
the probe under minwine with r4):
- *The generated tables.* MapVirtualKeyEx(VSC_TO_VK) of scan codes 0x63
  and 0x65 to 0x6D answered 0; r2 gives 0x2F and VK_F14 to VK_F22.
  `cargo xtask keyboard-tables` read that column only from the plain lines,
  and r2 prints it for these codes only on their e0 lines.
- *TranslateMessage(NULL).* It returned FALSE with error 998, where
  Windows faults (r2 `tm-null-exception`). user32's read of the MSG was
  optimized away because its value was unused.
- *Character conversion* (D408). WM_IME_CHAR was not converted between
  ANSI and Unicode (r2 `cp-*-sendw-imechar-to-a-3042`: `?`).
- *An ANSI character's second byte.* It was moved up a byte instead of
  converted (r2 `cp-*-senda-to-w-82a0`: 0x201A00A0).

**Amends D408:** an ANSI character message's WPARAM converts each of its
two low bytes through code page 1252, the second into the high word:
- 0x82A0 gives 0x201A00A0, and 0xA082 gives 0x00A0201A (r2, r4);
- r1's 0x1E9 giving 0x100E9 (D332) is the same rule.

The reverse turns a high word back into its byte, so an ANSI message
posted and read as ANSI keeps its WPARAM (r2 `cp-*-defa-imechar-82a0`).
Bits above the second byte are dropped; no run shows them.

**Decision: what every value leaves out.** Values end with their trace
(`dp-*`, `ta-*`), so each value is compared as a trace. These items are
the runner's and Windows' text services', not the program's or minwine's:
- the system thread timers (`thr.0x113`);
- registered thread messages (`thr.0xc...`, the text services'
  0xC04E and 0xC05D);
- IMN_PRIVATE (`imenotify:0xf`) and WM_IME_REQUEST (`imereq:`) (D417).

WM_CONTEXTMENU's wParam is a window handle, which the probe prints as a
value: it differs between native runs (r3 0x3022C, r4 0x60066), so it is
compared as a handle.

**Decision: the rules by line.**
- *SKIP: the differences the decisions keep.*
  - GetThreadLocale (post-M9, as in D402).
  - German's table: `kl-load-de` and the lists after it (D407's
    `layout-table-missing`).
  - DefWindowProc's last error for WM_SYSCHAR without Alt (D415). The
    error 0 Windows leaves after Alt on a window with a menu bar
    (`dp-menu-alt-tap-*`) is also kept: why Windows sets it is not known.
  - The default IME window, ImmSetCompositionStringW's composition, and
    the candidate list's 144 bytes (D410, D417): `imm-default-wnd*`,
    `imm-getcontext-imewnd`, `imm-setcompstr`, `imm-compstr-trace`, `imm-open-set-0-trace`,
    `imm-candlistcount`.
  - Best fit, which no minwine code page has (D48): U+0101 to `a`
    (`cp-*-postw-to-a-0101`).
  - The ja-JP and zh-CN children's code pages: minwine has no double-byte
    code page (D314, D408). Their GetACP answers 1252 (`cp-ja-acp*`,
    `cp-zh-acp*`).
- *KEYMAP: the session's layout.* A thread takes the layout of the
  compositor's keymap at the first report (D407, D413). r4's runner was
  US. When `kl-activate-it`'s previous layout differs from r4's, that line
  and `kl-activate-it-trace` depend on the session and are not compared.
  The fixture prints the session's layout by name (`keymap us`), since
  m9-check refuses absolute values in output.
- *ABSENT: families not run.* A family the probe reports as
  `family-absent <family> sendinput` is not compared. Its lines are r4's
  between `begin <family>` and the next `begin`. The only `missing` line
  allowed is user32's SendInput.
- *Repeated keys.* Lines are matched by key and occurrence: the n-th
  `tu-us` line with r4's n-th.

**Native runs.** Three runs of the fixture came before a passing one:
- 45073109557: one value differed, WM_CONTEXTMENU's handle.
- 45074650162: the fixture passed, and the runner was lost.
- 45075579530: the guard refused the controls family's late key-ups.

Run 45076483898 (from 18a2f86) passed every family and is the case's
`windows-evidence` (`docs/m9-evidence/task27-keyboard-r1-windows`). Its
fixture printed the layout as an HKL (`keymap 0x4090409`), the only line
today's source prints differently. The probe's own standalone run in that
job (`task27-keyboard-probe-r5-windows`) was refused the foreground: it
printed `sendinput-refused` and stopped at `menubar`, as the guard
intends.

**Profiles.** `nested-wayland` and `native-windows` are release profiles.
`physical-desktop` runs it too: no key is sent, and typing into the
probe's windows during the run would show as a failure. The hands-on
checks with real keys, layouts and the IME are separate (D405's physical
runs).

**Rules out:** goldens; comparing a family that could not run; treating a
difference no decision keeps as noise.
