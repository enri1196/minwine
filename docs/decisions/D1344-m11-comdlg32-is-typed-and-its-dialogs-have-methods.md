# D1344. M11: comdlg32 is typed, and its dialogs have methods

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** comdlg32.dll is converted as shell32 was (D1343): its exports, its own functions and its imports take typed pointers and handles, its COM objects are types with methods, and what it makes or opens itself has an owner that frees it. Its dialogs and their controls are types with methods too. The user approved it on 2026-12-26.

**A dialog and its state.** A dialog's state is a type with the trait `Modal`, and `modal::run` is the one way to show it. The window procedure is made for that type, so the address that user32 keeps for a window is always a state of the type that gets the window's messages. A method of a dialog has a `Running<State>`: the state, in its `RefCell`, and the window. A borrow is still taken only for a step that calls neither user32 nor the program.

**A window's controls.** `Dialog::item`, `list` and `combo` give a `Control`, a `ListBox` and a `ComboBox`, each with the methods of its kind. A list's answer of -1 is `None`.

**A message's parameters.** `WParam` and `LParam` in guest-common are types of their own: a number, a window or an address is put into one by name and read by name. The first widens without a sign and the second with it, as D1127 says.

**The COM objects.** A program's pointer has the type of its interface. `DialogRef` is a file dialog by its address: `DialogRef::of` takes the three interfaces that a dialog has, and each step looks the object up, so a stale pointer finds nothing. The item, the item array and the enumerator have one interface each and share `Object`, `ObjectRef` and `Held`, a counted reference that is released when dropped. A `Sink` holds a reference to each interface of an event sink and releases them when it drops, outside the borrow of the dialog's state.

**The method tables.** `method_table!` lists an interface's methods with their C parameters and makes the function for each. A method that is missing, or whose parameters differ from the listed ones, does not compile. The three methods of `IUnknown` are in every table.

**What a program can see.** Two answers changed, both after a mistake of the program. `Clone` on an enumerator whose array the program released once too often answers `E_UNEXPECTED`, as its other methods do, and no longer gives an enumerator that lists nothing. A getter given an address that cannot be written still faults, but the dialog can be used after that fault; it answered `E_UNEXPECTED` from then on.

**In other crates.** guest-common gains `message.rs`, the shell's event and item interfaces in `com/shell.rs`, `Hwnd::NULL` and `Hwnd::is_null`, and `start_of` and `start_of_mut`, which move there from shell32. Fourteen imports that nothing in comdlg32 used are gone.

**What stays a number.** The dialog template's fields and the property values, a hook's own parameter, and the parameters that no function reads.

**Checks.** The conformance cases that show comdlg32's dialogs need the display profile, whose compositor this machine lacks. Seven programs of the repository were run under a headless sway with the old and the new DLL instead: all exit 0 with the same lines. A throwaway program called the exports and each COM method in both widths, before, while and after a dialog shows, with valid, wrong, stale and unreadable pointers, and pressed the dialogs' controls. Its lines, some 65,000 in all with each DLL, include every control's text, state and size after each step. They are the same with the old and the new DLL but for the two answers above and the first address touched in an unreadable GUID. Seventeen mistakes that the types are for, such as passing an item for an item array or asking a button for its selected string, do not compile. The code of every other DLL is the same byte for byte.

**Found on the way.** In a 32-bit program, choosing a file in the list of a dialog for one file ends the program, with the old DLL and with this one: D1345.
