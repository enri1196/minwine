# D1330. M11: pointer-sized values inside guest DLLs get types that say what they are (amends D1127)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1332
- **Superseded by:** —

**Decision.** Inside a guest DLL, a value that is a handle, a callback or a name has a type that says so, instead of `u64`. An export still takes `Ptr` and `SPtr`, as D1127 says; its first lines turn each one into its type, and the functions behind it take only the types. The user asked for this on 2026-12-25, starting with a trial on two files of user32.

**The types.**
- **Handles.** `guest_common::hwnd::Hwnd` is a window handle. It is `repr(transparent)` over `SPtr`, so it can stand in a callback's signature in both widths. It widens with its sign, so no caller chooses between `wide` and `wide_s`. Other handle families are added when a file that needs one is converted.
- **Callbacks.** `GuestFn<F>` (D682) with the procedure's signature from the SDK. It is made in the export, so a call with another argument count does not compile.
- **Data.** `GuestPtr<T>` and `GuestSlice<T>` (D688), as before.
- **Private to a file.** A pair of values that only make sense together becomes a type of that file. In `props.rs`, a name and its ANSI flag are `NameArg`, and a procedure and its `lParam` are `PropProc`.
- **Numbers stay numbers.** Sizes, counts, flags, `WPARAM` and `LPARAM` keep their integer types. A value only passed on, such as an enumeration's `lParam`, keeps the `SPtr` it came in.

**What it amends.** D1127 rules out newtype wrappers around pointers, because they would change the x64 types of every body. That still holds for `Ptr` and `SPtr` themselves. The new types are used by the files converted to them; the others do not change.

**Why.** Four callers of program procedures and system functions passed a wrong number of 32-bit argument slots. Each was written with an untyped `callN` helper, and x64 tests cannot show the mistake. In `props.rs` the procedure was a `u64` beside a flag that said which of two signatures it had.

**What it does not do.** A type is as right as the person who chose it: an argument given the wrong type still compiles. The types say nothing about whether a pointer is read or written, because the pinned headers do not say it for Win32 functions.

**The trial.** `props.rs` is converted whole, and `focus.rs` where it enumerates windows. Functions of `focus.rs` that other files call keep their `u64` parameters, because another branch adds callers. Other files are converted once that work is merged, one DLL at a time.

**Cost.** The x64 code of every other DLL is the same byte for byte. In user32 five functions of 910 differ: `enum_props` has four instructions more, and the four `EnumProps` exports one to three, because `PropProc` is passed in memory. `Hwnd` and `GuestFn` alone change no x64 code.
