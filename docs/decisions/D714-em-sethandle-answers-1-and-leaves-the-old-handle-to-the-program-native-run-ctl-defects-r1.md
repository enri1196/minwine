# D714. EM_SETHANDLE answers 1 and leaves the old handle to the program (native run ctl-defects r1)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D394 ("The text": EM_SETHANDLE "frees the old one").
A multi-line Edit's EM_SETHANDLE takes the program's HLOCAL as its text
and answers 1. It does not free the handle it held before, which stays
valid with its text for the program to free. That handle is either the
control's own buffer or a handle a program set earlier. The handle the
control holds is still freed with the window. Before this, minwine
answered 0 and freed the old handle, so the program's LocalFree of it was
a second free.

**Evidence.** Probe run r1 of `m9_ctl_defects_probe`
(`docs/m9-evidence/ctl-defects-r1-windows/`): run 47535653112 of
`m9-inherit-windows`, built from 13e8d5cb, on Windows Server 2025
Datacenter 10.0.26100.33828. user32's Edit and comctl32 6.16's printed
the same lines, all on `ES_MULTILINE` controls:

- **The control's own buffer** (`sh.own`, text "old text" set by
  SetWindowTextW, its handle from EM_GETHANDLE):
  `sethandle-result=1`, `old-localflags=0x0,err=0`,
  `old-localsize=64,err=0`, `old-text=kept` and
  `old-localfree=NULL,err=0`.
- **A program's handle set before** (`sh.program`, "first text" from
  LocalAlloc): `sethandle-result=1`, `old-localflags=0x0,err=0`,
  `old-localsize=84,err=0`, `old-text=kept` and
  `old-localfree=NULL,err=0`.
- **The handle held at DestroyWindow** (`sh.destroy`):
  `mine-localflags-after=0x8000,err=6` and
  `mine-localsize-after=0,err=6`, so it was freed with the window. minwine
  already did this.

In each case EM_GETHANDLE then gives the new handle, and the window's
text is the new one. minwine already did both.

**What changes.** user32 `edit.rs` `set_handle`:
- returns 1 after taking the handle;
- no longer frees the old one;
- `destroy` still frees the handle held then.

`user32_selfcheck` expects EM_SETHANDLE's 1. It then checks that the
control's own old buffer still has its text, and frees it itself,
expecting NULL with no error.

**Not observed (minwine's choices).** EM_SETHANDLE on a single-line
control, with a NULL handle, or with a handle that does not lock. Each of
these answers 0 and changes nothing, as before.

**Still different: the old handles' sizes.** This decision does not
change them. Under minwine the probe's `sh.*` lines now match the run's,
except `old-localsize`:
- *The control's own buffer:* Windows shows 64; minwine sizes its buffer
  for "old text" at 27.
- *The program's handle:* the probe allocated 52 bytes ("first text" and
  16 units of room). Windows shows 84 after the replacement, so Windows
  reallocated that handle while it held it. minwine leaves it at 52.

The run does not show when or by how much Windows grows a handle.
