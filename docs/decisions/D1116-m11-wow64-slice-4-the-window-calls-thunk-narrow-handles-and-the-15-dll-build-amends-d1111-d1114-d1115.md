# D1116. M11 WoW64 slice 4: the window calls' thunk, narrow handles and the 15-DLL build (amends D1111, D1114, D1115)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The installer DLL set of D1115 is built, checked and runs: 15 DLLs go to
`Windows\SysWOW64`, `MinwineWindow` has its host-side conversion (D1115 rule
7), and every handle the window system gives a 32-bit process fits 32 bits
sign-extended. Case `m11_wow64_user32` checks it from an i386 program. This
entry was taken autonomously, and is flagged for review.

## The set and its build

1. **The set is ntdll, kernelbase, kernel32, bcryptprimitives, advapi32,
   gdi32, user32, combase, ole32, oleaut32, shell32, comctl32, comdlg32,
   shcore and winspool.** The last two and bcryptprimitives are not named by
   an installer; the DLLs of D1115 import them.
2. **The 32-bit build follows D976's two cargo selections** (the DLLs with an
   allocator, then the rest), so features do not unify across them.
3. **`check-guest-binaries` reads each 32-bit DLL's imports against the import
   libraries of its x64 counterpart's rule**, follows an `own_entry!` jump
   label to the decorated function behind it, and checks its `@N`.
4. **`.drv` files are installed in SysWOW64** like DLLs (`winspool.drv`).
5. **The x64-only parts of a 32-bit DLL are left out, not stubbed:** the
   `*LongPtr*` exports (32-bit user32 has none), and the exports whose code is
   64-bit only. A 32-bit program that imports one fails to load (invariant 5).
   `NtCreateThread` answers `STATUS_NOT_SUPPORTED`; its `CONTEXT` is x86's.

## The conversion of `MinwineWindow`

The call is `Plan::Special` in nt-abi's `wow64` thunks. Each operation that
takes or fills a pointer-bearing structure converts it in the thread's scratch
area, and a fix-up converts it back after the handler ran. The rules:

6. **`cbSize` is translated with its structure.** The x86 sizes map to the x64
   sizes; any other value, the x64 one included, becomes 0, which the handler
   refuses as Windows refuses a wrong size.
7. **Only what the caller's size covers is written back,** so the short
   `MENUITEMINFOW` (44 bytes) never has `hbmpItem` written.
8. **Values stay as given:** `lParam`, `wParam` and window longs are
   sign-extended in and truncated out; pointers and `ULONG_PTR` data are
   zero-extended (D1109).
9. **`GetRawInputBuffer` gives a 32-bit program the x64 `RAWINPUT` layout.**
   Learn documents that a WoW64 caller must correct the header's size by 8;
   `GetRawInputData` has the x86 layout.
10. **`WM_COPYDATA` between processes of different widths** crosses in the
    x64 layout; each side converts `COPYDATASTRUCT` to its own.

## Handles

11. **Menus, cursors, accelerator tables and input contexts have a narrow
    form in a 32-bit process:** one digit of kind in bits 28 to 30, 12 bits of
    generation, 16 of slot. Bit 31 is clear, so sign extension keeps the value
    (D1109). Window and GDI handles already fit. A 64-bit process keeps its
    64-bit marks: `Desktop::set_wow64` chooses once, before any handle exists.

## Sizes in the shared crates

12. **A size, stride or `cbSize` limit is written with `size_of`, `offset_of!`
    or `PTR_BYTES`, never as a number.** The port found numbers that are true
    on x64 only: `SAFEARRAY` element sizes, `WNDCLASSEXW`, `TRACKMOUSEEVENT`,
    `FLASHWINFO`, `COMBOBOXINFO`, `MSGBOXPARAMSW`, `REBARBANDINFOW` and
    `TBBUTTONINFOW` sizes, process attribute sizes and `lpcbNeeded` of
    `K32EnumProcessModules`. They type-check at both widths, so only running
    32-bit code shows them.

## New exports

13. user32 exports `GetClassInfoA/W`, `wsprintfA` and `wvsprintfA` in both
    widths: older 32-bit programs and their installers import them. The ANSI
    formatter is the UTF-16 one with the output, format and string widths
    swapped; `%p` prints 8 digits in 32-bit code.

## Notes on earlier entries

- D1114 calls the registry seed level of the 32-bit view 17. Master took 17
  for D958's `MachineGuid`, so the 32-bit view is level 18.
- D1106 to D1115 were recorded as D938 to D947 on PR #28's branch and
  renumbered when it was rebased on master, which had taken those numbers.

## Rules out

- Handing 32-bit code a handle that only survives zero extension.
- Converting window structures in user32 instead of the thunk: the host's
  handlers keep one layout.
