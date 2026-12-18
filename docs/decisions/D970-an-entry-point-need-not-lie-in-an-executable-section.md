# D970. An entry point need not lie in an executable section

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's loader accepts any `AddressOfEntryPoint` below `SizeOfImage`. A
DLL's entry point of 0 still means "no entry point". `pe` used to require
the entry point to lie in an executable section and refused other images
with `BadEntryPoint`. Now it refuses only an entry point at or past the
image's end. That end check is a choice: such an entry cannot be called at
all.

## Context

`preloader.dll` (D968) has its entry point (RVA 0x3c60) and its export 1
(0x3c40) in `.rdata`, which is not executable. Each is `ud2; ret`, with a
`.pdata` entry whose handler sets the context's `Rip` to `ImageBase +` its
handler data (0x22c0 for the entry, 0x2300 for export 1) and returns
`ExceptionContinueExecution`. A call to either faults with
`STATUS_ACCESS_VIOLATION` (DEP, execute). The exception dispatcher finds the
function in `.pdata`, and the handler moves execution into `.text`.
minwine refused the DLL with `entry point 0x3c60 is not in an executable
section` (run am7 in `docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`).

## Why

The PE format specification asks only for an RVA relative to the image
base. Windows maps such images and calls the entry, as this packer relies
on. That Windows does not check the section is inferred from the program
working there. With the check gone, minwine runs the trick as Windows does:
the execute fault, `.pdata` lookup, handler and `Rip` change all already
worked.

## Consequences

- Tests: `pe`'s `rejects_entry_outside_the_image` (entries 0x10, 0x2000 and
  0x3FFF load; 0x4000 in a 0x4000-byte image is `BadEntryPoint`), and
  `image_files_skip_the_loaders_entry_and_directory_checks`.
- `pe` survives the `pe_parse` fuzzer with the new rules.
