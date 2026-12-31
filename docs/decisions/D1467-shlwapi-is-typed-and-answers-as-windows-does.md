# D1467. shlwapi is typed, holds what other threads change, and answers as Windows does

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1450
- **Superseded by:** —

**Decision.** shlwapi is converted as `docs/plans/typed-guest-dlls.md` says. The defects that this found are repaired, and
where native runs C41 to C49 (`docs/m11-evidence/typed/`) show another answer than ours, Windows' is taken but for the
list below. It amends D1324, which made these functions from Learn, and D740, D909 and D1418. An `HUSKEY` belongs to
kernelbase (D1449): shlwapi asks for its keys and never looks at its block.

**Types.** `Text` is a text of shlwapi's own with its length and a NUL; `Unit` is the width of a function; `Owned<H>`
closes a file, a search or a key; `WindowDc` gives a DC and its font back; `Found` has the keys of one association query;
`View` and `Process` are a shared section and the process that a handle comes from.

**Races and memory, shown on the old DLL** (cases `m11_shlwapi_races`, `m11_shlwapi_strict`, `m11_shlwapi_closed_key`,
`m11_shlwapi_new_key`; the numbers are of 64 bits, those of 32 are alike):
1. `PathCompactPathEx` measured a path and copied it with its end: one that changed had none (11,771 wrong answers).
   `PathMakeSystemFolder` and its kin checked one path and changed another. A registry value that grew was missed.
2. After a bad address that the program catches there stayed the memory of a size, a date, a path, an item's name, a
   class's text or a box's text (one or two blocks for each call), a DC, a section with its view, and a key.
3. A closed `HUSKEY` counted as open when its memory was the program's again or was copied: ten functions used the keys
   that stood there. Two threads that wrote through one `HUSKEY` left a key open in 1,950 of 2,000 rounds.
4. Two threads with one `IQueryAssociations`: one closed the keys that the other was reading.
5. A title that another thread changed was taken for the items of `SHMessageBoxCheck`'s dialog.
6. By reading, not shown: a text of a version resource without an end was read past its block.

**What differed from Windows, and is repaired.** The `m11_b_p17_*_learn` cases have an example of each, with its run.
- *Texts.* `wnsprintf`'s signs, zeros and `%Z`; dates and times of `SHFormatDateTime`; case and order of `ChrCmpI`, whose
  A form reads two bytes; which text is a GUID.
- *Paths.* `PathMatchSpec` skips blanks and has Windows' rule for the last pattern; short paths and mnemonics; the path in
  a control is whole without a font.
- *Colours.* `ColorHLSToRGB` and `ColorAdjustLuma` round as Windows does.
- *Associations.* Which key is asked first (the class, `Unknown`, the kind of file); that `BaseClass` counts for nothing;
  the program of a command, also behind `rundll32`; that a missing icon is the program of the verb `open`; the names of
  programs and classes that lack one; which error stands for what is missing; the room and the counts of the A forms;
  which extensions are dangerous and what type they have.
- *Boxes.* `SHMessageBoxCheck` has the buttons of all seven types, stores its answer where Windows does, and closes as a
  box of Windows does. The program's name stands for a missing title, and not the owner's, as Learn has it.
- *Shared memory and lists.* The place of the bytes in a section, blocks of no bytes, lists of up to 65,535 bytes.

The rules are in `crates/shell`. Nothing outside shlwapi calls one whose answer changed (the lead looked through all users of the
crate); `PathMatchSpecEx` in kernelbase and the filter of comdlg32 keep the older, inferred rules.

**What stays different.**
- *Better on purpose.* Windows has the leaks of 2 and loses the key of 3 (C46 to C48), and two threads with one
  `IQueryAssociations` end the program (C46). An object that is asked before `Init` answers an error where Windows faults;
  `AssocQueryStringByKeyA` without a verb uses the default one, where Windows finds nothing (C46). A UTF-8 text of `wnsprintf` keeps the letters after a broken character. A
  program without a description has a name also before COM is started.
- *Ours for want of a class.* `ASSOCKEY_BASECLASS` gives the class of `BaseClass` when the registry has no `*`. Windows
  always has one and gives that (C45); this goes when minwine's registry has it. In the same way a file that nothing is known of has
  the protocols `*:` and the DDE topic `System`, which on Windows come from the class `Unknown`; its command,
  `OpenWith.exe`, and its icon are missing.
- *Missing.* `SHAutoComplete` is `E_NOTIMPL`. A section cannot be shared with another process, because `DuplicateHandle`
  into one fails.
- *Not repaired: the rights of an `HUSKEY`.* On Windows a key that a write makes is opened with the rights that the
  handle was made with, so with `KEY_READ` the write itself is refused, and a handle that was opened for the machine alone
  never gets a key of the user's (C47). Here both work. It needs a change of D1449's two functions.

**Locks.** An `IQueryAssociations` has one, around the pointer to its keys: a query counts the keys up, `Init` puts new
ones there. No other DLL and no memory of the program is reached under it, and the old keys close after it.

**Speed**, old and new in turns, x64: `wnsprintfW` 86 to 78 ns, A 97 to 72; `PathMatchSpecW` 84 to 131, A 336 to 161;
`PathMakePretty` 474 to 17; `AssocQueryString` 79 to 62 µs; `ChrCmpIW` 3 to 43, because it asks the system's order now;
`PathCompactPathExW` 36 to 55, A 33 to 54, because the path is copied before it is looked at. `StrCpyW` of 4000 units
measures 505 to 800 ns for the same machine code: that is where the function lies. The code grew from 107,206 to 166,710
bytes in 64 bits and from 98,901 to 146,789 in 32.
