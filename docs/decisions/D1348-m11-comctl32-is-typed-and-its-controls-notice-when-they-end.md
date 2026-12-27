# D1348. M11: comctl32 is typed, and its controls notice when they end

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** comctl32.dll is converted as comdlg32 was (D1344): its exports, its window and dialog procedures, its controls' blocks and its own functions take typed pointers, handles, messages and answers. The user approved it on 2026-12-26.

**A control is a type.** `Ctl<TreeView>` is a window of the tree view's class and its block, and what the control does is its methods. A class says its name, its style and what it answers with the trait `Control`; `ctl.rs` has one window procedure for all of them. A field of a block is a `Slot<T>`, so the header of a list view is a `Slot<Hwnd>` where it was a `u64`. A block and its items have the size they had, and are still reached through `GuestPtr` (D440, D688).

**A control that ended says so.** A control tells its parent what happens, and the parent may destroy it before it answers. Every method that asks the program therefore returns `Alive<T>`, which is `Result<T, Gone>`. `?` ends the work, and the compiler warns where the answer is left unread. Before, each place had to remember to look whether the block was still there. An item is looked for again after a question, because the parent may also have taken it out.

**Guards.** What is selected in a device context, its saved state, a window's context and an own GDI object are values that undo themselves. A method that ends early leaves none of them behind.

**Shared state.** The image lists and the property sheet pages that are alive are in tables that own them, behind their lock (D1335, D1340). A subclass chain hangs on its window, so it cannot be inside a lock; its changes hold a guard, on a line that shows.

**Faults this ended.**
- A tree view whose parent destroyed it in `TVN_DELETEITEM` read through a NULL block, which ended the program, in both widths.
- The status bar freed the text and the tip of its simple part at WM_DESTROY but still held them until WM_NCDESTROY, so a message in between would have read freed memory.
- The list view, tab control, toolbar and tooltip used an item's index after they had asked the program about it, and could read past the items if the program had removed some.
- A task dialog's callback answers an `HRESULT`, of 32 bits. A 64-bit program's was compared at 64 bits, so an S_FALSE with anything in the upper half of the register would have closed the dialog.

**What it rules out.** A control's method does not keep a block's field or an item's place across a question to the program. It reads them again.

**Checks.** Cases `m11_control_destroyed` and `m11_wow64_control_destroyed`: the parent destroys a tree view and a list view, or takes their items out, in each notification in turn. The old DLL ends with an access violation in both widths. A throwaway program sent every class random messages, let the parent destroy the control or remove its items, and printed the answers, the notifications and the pixels; another did the same for the task dialog. The old and the new DLL print the same in both widths, up to the crash above. The code of every other DLL is the same byte for byte.
