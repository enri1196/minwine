# D1315. M11: user32 corrections after the review of MDI and the directory lists

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

An independent review of package P12 changed five of D1314's rules. The rest of D1314 stands. Decided by the reviewing agent on the coordinator's request, and flagged for review in the pull request. No native run was made: what is marked inferred is open.

- *Posted directory lists.* Nothing in a message says that its path is user32's own. D1314 used bit 31 of wParam, which a program sets by itself when it passes sign-extended flags, and its string was then freed. user32 keeps a list of the paths DlgDirList posted, and LB_DIR frees the ones it finds there; the host lets the message through because of a fifth word of the POST operation (`docs/abi.md`). Every bit of wParam past the DDL_* flags is ignored.
- *MDI children* are the windows made with WS_EX_MDICHILD. Another child of an MDICLIENT is not activated, counted, given an identifier or put in the window menu (inferred from Learn's page of the extended styles). TileWindows, CascadeWindows and ArrangeIconicWindows still take any child, as Learn says of them.
- *MDI and window procedures.* A window procedure may end the child, the client or the frame, or activate another child, at every message that MDI sends. The client's state is read again after each, and an activation that lost its child or its place goes no further. WM_NCACTIVATE and WM_MDIACTIVATE to the losing child come first, so that a child that ends the frame there ends the whole operation.
- *UpdateLayeredWindow* refuses a source rectangle that is not all in the source bitmap with `ERROR_INVALID_PARAMETER`, as Learn says of AlphaBlend (inferred for this function).
- *Locks.* user32 holds no lock of its own while it reads or writes a program's memory or calls a program: a fault there unwinds through user32 and would leave it locked. The window station's security descriptor is therefore copied first.

**Ruled out:** marks of user32's own in a message's parameters, and an address of a window's data kept over a call that may reach a window procedure.
