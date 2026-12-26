# D1104. Edit control text is converted both ways, and control messages with pointers are not posted (amends D329, D332, D394, D1093, D1098)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** D1314
- **Superseded by:** —

**Decision.** user32 converts the text of `EM_REPLACESEL`, `EM_GETLINE` and
`EM_SETPASSWORDCHAR` whenever the sender's character set is not the procedure's, by the
message's number. The messages of edit controls, scroll bars, combo boxes and list boxes
that carry pointers cannot be posted or sent without waiting.

Before, the three were converted only from an ANSI sender straight to the Edit procedure
(D394). A Unicode sender to an ANSI subclass made it read UTF-16 as bytes. A posted
`LB_ADDSTRING` reached the box after its string could be gone.

## Edit control text

- **By number.** The numbers are the system's below WM_USER, so a program's class around
  Edit works. This replaces the class check D1093 and D1098 kept for `EM_REPLACESEL`, in
  hooks too. A native run shows a hook's view of it alone (51442191743); the rest is
  **inferred**.
- **`EM_REPLACESEL`**: the string, through the process's code page. An lParam up to 0xFFFF
  is none.
- **`EM_GETLINE`**: the buffer's first WORD is its size in the caller's characters, and the
  answer is the number copied, with no terminator (Learn; native for the Unicode form,
  D394). An ANSI procedure is asked for as many bytes as the caller's characters can take,
  65535 at most. A line that does not fit is cut between characters; it used to answer 0 in
  a multi-byte code page. The cut and the larger request are **inferred**.
- **`EM_SETPASSWORDCHAR`**: a character like WM_CHAR's, through the system code page (D408),
  also when posted or shown to a hook. **Inferred.**

## Messages that cannot be posted

PostMessage, PostThreadMessage, SendNotifyMessage and SendMessageCallback answer 0 with
`ERROR_MESSAGE_SYNC_ONLY`, 1159, to this thread too. Learn documents that for messages
below WM_USER with pointers; native runs show it for WM_SETTEXT and WM_GETTEXT. Learn
documents a pointer for each of these:

| control | messages |
|---|---|
| edit | `EM_GETSEL`, `EM_GETRECT`, `EM_SETRECT`, `EM_SETRECTNP`, `EM_REPLACESEL`, `EM_GETLINE`, `EM_SETTABSTOPS` |
| scroll bar | `SBM_GETRANGE`, `SBM_SETSCROLLINFO`, `SBM_GETSCROLLINFO`, `SBM_GETSCROLLBARINFO` |
| combo box | `CB_GETEDITSEL`, `CB_ADDSTRING`, `CB_INSERTSTRING`, `CB_DIR`, `CB_GETLBTEXT`, `CB_FINDSTRING`, `CB_FINDSTRINGEXACT`, `CB_SELECTSTRING`, `CB_GETDROPPEDCONTROLRECT`, `CB_GETCOMBOBOXINFO` |
| list box | `LB_ADDSTRING`, `LB_INSERTSTRING`, `LB_GETTEXT`, `LB_SELECTSTRING`, `LB_DIR`, `LB_FINDSTRING`, `LB_FINDSTRINGEXACT`, `LB_ADDFILE`, `LB_GETSELITEMS`, `LB_SETTABSTOPS`, `LB_GETITEMRECT` |

That Windows refuses each one, by number alone (a NULL pointer and a box without strings
too), is **inferred**; Wine 11.23 answers alike for all 32.

## Left open

- `EM_GETPASSWORDCHAR` answers in UTF-16 to every caller. Wine converts the answer on some
  paths; what Windows does is not observed.
- WM_CHARTOITEM's and WM_MENUCHAR's character and WM_GETDLGCODE's MSG are not converted.
- WM_SIZING, WM_MOVING, WM_NEXTMENU, WM_MDICREATE and other WM_* messages with pointers
  are still posted.
- A waiting send of a control message with a pointer to another process's window still
  passes the pointer as it is (D538).

## What it rules out

Deciding by the window's class or by the procedure, and a conversion inside the control.

Cases `m10_edit_text` and `m10_edit_text_selfcheck`.
