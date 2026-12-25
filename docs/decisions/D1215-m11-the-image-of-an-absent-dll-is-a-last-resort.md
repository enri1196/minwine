# D1215. M11: the empty image of an absent DLL is a last resort, behind a file in the prefix's own System32 (amends D735, D859, D928, D1084, D1140)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The empty image that stands for a DLL minwine does not have
(D735, `docs/absent-dlls.txt`) no longer hides a real file of that name. When
the prefix's own `C:\Windows\System32` has a file under the name, that file is
the one every path finds: a static import, `LoadLibrary`, `SearchPath`, an
open, an attribute query, a listing and the version functions. The empty image
answers only while there is no such file, and it is in no create's way. Every
other file of the DLL set still wins for its name (D859, D1084). The main
session asked for this on 2026-12-24, after D1189 found that Microsoft's
`X3DAudio1_7.dll` and `XAPOFX1_5.dll` in the prefix's System32 stay hidden.

## What happened before

The set beside minwine lies over the prefix's System32 (D1084) and won for
every name it has, an empty image included. Observed in a 64-bit program with
the build before this change (the new conformance case, run on it), under an
absent name:

| the program | before | now |
|---|---|---|
| overwrites the file | succeeds; the file goes to the prefix, and nothing finds it | succeeds; everything finds it |
| creates it, or copies it with "fail if it exists" | `ERROR_FILE_EXISTS` | succeeds |
| asks its version | none (error 1813), also after the install | none before the install, the file's own after |
| loads it, or imports it statically | the empty image, also after the install: no function | the installed file |
| moves it aside and back | the way back fails with "exists", the file stays under the other name | succeeds |
| deletes it | the prefix's file goes, the name stays | the same |

An installer was never told that a newer file is there: the image has no
version resource, which counts as older than any version. It was told after its
own install that no version is there, so it would install again each time.

## The rule

- **What is an empty image.** A file of the set is one when its name is on the
  list and its content is `pe::absent_dll_image` of that name. The name alone
  would also match a real DLL of the set whose entry is still on the list. Size
  and date are not looked at. An entry that leaves the list because minwine
  implements the DLL gets D859's rule by itself: the set's DLL wins.
- **Where.** In the NT layer's namespace (`crates/nt-layer/src/vfs.rs`), under
  every file call, so all of them agree. `Vfs::set_absent_images` takes the
  list and the function that makes the image, since the NT layer uses neither
  `pe` nor `loader`; `runtime::open_vfs` passes them for a first process and
  for a child. The loader is unchanged and names no DLL.
- **Creating.** `FILE_CREATE`, and a rename or a hard link that must not
  replace, succeed on a name that only the empty image has, and make the file in the
  prefix. So an installer that keeps existing files installs its own.
  `GetFileAttributes` still finds the image, as D735 wants for a program that
  looks for the DLL before it loads it. An installer that looks first and then
  skips the copy still skips it.
- **Overwriting** stays D928's: the image counts as the existing file, and
  `CREATE_ALWAYS` reports `ERROR_ALREADY_EXISTS`.
- **Deleting** the installed file brings the empty image back. Deleting the
  image succeeds and changes nothing (D928).
- **A limit.** Opening the image for writing or with `DELETE` access copies it
  into the prefix first (D928). A program that opens it so and changes nothing
  leaves that copy there: it reads the same, but is a file like any other, so a
  create that must not replace then finds it in the way.
- **One lookup.** The functions that find a name without opening it (reparse
  points, the target of a symbolic link) now use the same lookup. Before, they
  did not find a file that only the prefix's System32 has (D859).
- **The lookup-miss log** (D745) marks a miss "absent DLL" only when the
  loaded module exports nothing, so not in a real DLL of the name.

That an installed file is found, versioned, moved and deleted like any other is
Windows' ordinary behaviour. What the empty image does is minwine's own, since
Windows has no such file.

## 32-bit programs

The 32-bit set has no empty images: `cargo xtask guest-dlls` writes them into
System32 only, and `target/guest/syswow64` holds none. There a missing DLL is
missing, and a file in the prefix's SysWOW64 is found by D859's rule. The rule
above would hold there too (D1140); a unit test covers it.

## Checked

- `the_image_of_an_absent_dll_is_a_last_resort` (nt-layer) and
  `an_absent_dll_loads_and_its_imports_fail_closed` (runtime).
- The conformance case `m11_absent_replaced`: a program installs its own DLL
  under an absent name, overwrites it, moves it and deletes it, and a child
  process imports it statically.
- Microsoft's 64-bit `X3DAudio1_7.dll` and `XAPOFX1_5.dll` in a prefix's
  System32 load by name, and their functions work.

## Rules out

- A list of names in the loader, or a second search step for these DLLs.
- Hiding the empty image from file calls while no real file is there (D735).
- Letting a prefix's file go before a DLL that minwine has.
