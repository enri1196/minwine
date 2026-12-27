# D1343. M11: shell32 is typed, and its COM objects have methods

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** shell32.dll is converted as bcrypt was (D1341): its exports, its own functions and its imports take typed pointers and handles. Each of its four COM objects is a type with methods, and what shell32 makes or opens itself has an owner that frees it. The user approved it on 2026-12-26.

**ID lists.** `Pidl` is the address of an ID list, a program's or shell32's; it owns nothing. `IdList` is a list that shell32 made, freed when it drops, and `into_raw` hands it to the program. So a string cannot be passed as a list, and a list cannot be given out twice.

**The COM objects.** A program's pointer has the type of its interface: `GuestPtr<IShellFolder>`, `GuestPtr<IShellLinkA>`. shell32's own type for the object (`ShellItem`, `Folder`, `Enumerator`, `ShellLink`) has the methods. The first three have one interface, at the start of the object, so their methods take `self` as `this`. A link has four, so its methods take the interface's pointer, and `ShellLink::of` is the one place that turns one into the object. It takes only the four interfaces that a link has. What `IShellLinkW` and `IShellLinkA` do alike is written once, for either interface.

**The method tables.** `Vtable<V>` is made at its first use, as before, and holds a table of the type `V` only.

**The owners.** `LinkRef` is a counted reference to a link, `OwnedEntry` a property with its value, `Search` a search for files, `Owned` a file, a process or a thread, and `RegKey` a registry key. They replace the releases that each way out had to remember.

**An owner is made after the test.** `opened.then_some(Owned(h))` makes the owner before it looks at `opened`, and drops it when that is false. The drop closes an invalid handle and changes the last error. An owner whose drop calls out is made with `then(|| …)`. The first version here had this mistake; the comparison below found it.

**The object blocks.** The item, the folder, the enumerator and the link hold typed fields without gaps. A block keeps its size (D688 rule 3), its first word is still the method table, and nothing else in it is a program's to read. In 32-bit programs a link's four interfaces are now 4 bytes apart and not 8, which a program sees only as the difference between two pointers it was given.

**In other crates.** `Atomic<GuestPtr<T>>` in guest-common gains a `compare_exchange`. comdlg32 imports `ILCreateFromPathW` as returning an address of the program's width. It was declared to return 64 bits, of which a 32-bit program's call fills the upper half only by chance once the export returns a pointer.

**What stays a number.** The parameters that no function reads (`SHChangeNotify`, a bind context) and the property values, whose meaning is in their type field.

**Checks.** Twenty of the 27 conformance cases that use shell32 pass. The other seven need the display profile, whose compositor this machine lacks. Their programs were run under a headless sway with the old and the new DLL instead: all exit 0 with the same lines, but for four window messages in `t46_comdlg32` that come and go with the old DLL too. A throwaway program called the exports and the COM methods of all four objects 8,251 times in each width, with valid and wrong arguments, damaged links and ID lists, and pointers that cannot be read. Its 15,256 lines are the same with the old and the new DLL, but for the first address touched in an unreadable GUID or item and the distance between a link's interfaces on x86. Sixteen mistakes that the types are for, such as freeing a string as an ID list or giving a link's ANSI interface to a wide method, do not compile. The code of every other DLL is the same byte for byte, but for the two calls in the 32-bit comdlg32.
