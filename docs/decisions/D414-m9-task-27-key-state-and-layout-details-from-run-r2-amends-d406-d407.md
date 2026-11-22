# D414. M9 Task 27: key-state and layout details from run r2 (amends D406, D407)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D419
- **Superseded by:** —

**Decision.** Comparing minwine's answers with run r2 of `m9_keyboard_probe`
(`docs/m9-evidence/task27-keyboard-probe-r2-windows`, run 45009912990,
Windows Server 2025 build 26100), line by line, showed one rule of D406 that
r2 contradicts and details D406 and D407 left open. minwine follows r2:

- *AttachThreadInput's key state* (amends D406). The merged input state
  takes the attaching thread's (`idAttach`'s) key array, not the kept
  state's: the main thread had set Shift down with SetKeyboardState, yet the
  attached thread read Shift up (`ks-other-attached 0`), and the main thread
  then saw the attached thread's own SetKeyboardState (`ks-own-ctrl-after-
  other-set -128`). r2 cannot tell this from a cleared array; the attaching
  thread's is the smaller change. A detach still leaves both states the
  array as it was (D406).
- *A new input state's array* has the toggle bits of 0xF0, 0xF3, 0xF6 and
  0xFB set (`ks-initial`), as Windows starts it. SetKeyboardState replaces
  them like any other byte (`ks-after-set`).
- *UnloadKeyboardLayout* sets the last error to 0 when it succeeds
  (`kl-unload-de 1 0`, `kl-unload-null 1 0`) and leaves it when it fails
  (`kl-unload-de-again 0 12345`), as D407 says.
- *The dead-key state* is one per thread, armed under the layout of the
  call that armed it; ToUnicodeEx with another HKL than the thread's own
  arms, reads and consumes it like TranslateMessage (the `dead-*` lines ask
  with the US-International HKL while the thread's layout is US). A dead key
  armed under one layout is not pending for another; activating a layout
  clears it.
- *A thread's first layout* is the one the process last activated or
  matched (`kl-other-thread`: a thread created after the main thread
  activated Italian has Italian). It is fixed at the thread's first need,
  so later activations in other threads do not change it; the first
  keymap reported gives the matched layout to every thread that has not
  chosen one.
- *ActivateKeyboardLayout's notifications* go to the calling thread's
  focus window, else its active window. DefWindowProc's
  WM_INPUTLANGCHANGEREQUEST activates the layout and sends the window
  itself only WM_IME_NOTIFY(IMN_OPENSTATUSWINDOW) and WM_INPUTLANGCHANGE
  (`dp-ilcreq`), not IMN_CLOSESTATUSWINDOW.
- *A hand-built VK_PACKET* posts WM_CHAR 0 only when the lParam's scan-code
  byte is 0 (`tm-vkpacket-wphigh`, `tm-vkpacket-surrogate`); with a scan
  code it posts nothing (`tm-vkpacket-lphigh`).
- *`restriction layout-table-missing`* (D407's row) is logged for a
  LoadKeyboardLayout string of eight hex digits other than `00000000`:
  minwine cannot tell a KLID Windows has (`00000407`) from one it lacks
  (`0000ffff`), and both get the default layout.

**Context.** The lines compared are r2's `ks-*`, `kl-*`, `tm-*`,
`dead-*`, `tu-*`, `mvk-*`, `vkscan-*`, `kn-*` and `toascii-*` against a
run of the same probe under minwine on the developer's COSMIC session,
whose keymap is `us(alt-intl),it` (so its first layout is
US-International, D413, where the runner's was US). The probe's
translate family creates its window with `HWND_MESSAGE`, which minwine does
not have; its `tm-*` lines are checked by replaying them through the
`keyboard` crate instead.

**Amends D406** (the attach rule; the initial array) and **D407** (the
dead-key state across HKLs, a thread's first layout, the notifications,
VK_PACKET, the restriction's trigger).
