# D884. M11: imagehlp.dll as a minwine guest DLL with the three certificate table functions

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D1440, D1442
- **Superseded by:** —

**Decision.** `imagehlp.dll` is a minwine-owned guest DLL that exports
`ImageEnumerateCertificates`, `ImageGetCertificateHeader` and
`ImageGetCertificateData`, implemented from Microsoft's documentation and
from what Windows answered in native runs 48995863837 and 49113584341,
over our kernelbase file reads. It is not a copy of Microsoft's or Wine's
DLL: no Wine code or data is used (D1), and Microsoft's DLL is not
redistributable. Every other imagehlp function stays absent: a static
import binds to the loader's fail-closed thunk (D54) and `GetProcAddress`
returns NULL.

## Why

A target program's executable imports these three names from
`imagehlp.dll`. Until now the loader synthesized the DLL (its `synth` flag
in `docs/known-dlls.txt`), so each call ended the process with
`STATUS_NOT_IMPLEMENTED`. The three functions only read the PE
attribute certificate table, which needs no cryptography: the bytes they
return are the file's own.

## Sources

- Learn, ImageEnumerateCertificates:
  https://learn.microsoft.com/en-us/windows/win32/api/imagehlp/nf-imagehlp-imageenumeratecertificates
- Learn, ImageGetCertificateHeader:
  https://learn.microsoft.com/en-us/windows/win32/api/imagehlp/nf-imagehlp-imagegetcertificateheader
- Learn, ImageGetCertificateData:
  https://learn.microsoft.com/en-us/windows/win32/api/imagehlp/nf-imagehlp-imagegetcertificatedata
- Learn, PE Format, "The Attribute Certificate Table (Image Only)":
  https://learn.microsoft.com/en-us/windows/win32/debug/pe-format
- Native runs 48995863837 and 49113584341 of `m11-three-games-windows`,
  `m11_signature_probe-stdout.txt` in `docs/m11-evidence/three-games/`
  (the `*-enum-*`, `*-header-*`, `*-data-*` and `*-security-directory`
  lines; both runs print the same lines).

## The rules

From Learn:

- The table is found through data directory entry 4
  (`IMAGE_DIRECTORY_ENTRY_SECURITY`), whose first field is a file offset,
  not an RVA. Entries are `WIN_CERTIFICATE` records; the next one starts
  `dwLength` rounded up to 8 bytes after the current one.
- `TypeFilter` is a `wCertificateType` value, or `CERT_SECTION_TYPE_ANY`
  (0xFF) for every entry. `CertificateCount` receives the number of
  matching entries; `Indices`, when present, the indices of the first
  `IndexCount` of them. An index is the entry's position in the table,
  counting every entry.
- `ImageGetCertificateData` copies the whole entry; on input
  `*RequiredLength` is the buffer's size, on success the entry's length;
  a buffer too small is `ERROR_INSUFFICIENT_BUFFER`.

Observed on Windows (the runs above), for files signed by two tools, a
tampered copy and Windows' own files:

- A file with no security directory: the enumeration succeeds with a
  count of 0 and writes no index; the header and the data fail with
  `ERROR_INVALID_PARAMETER` (87).
- A NULL `CertificateCount`, a NULL `CertificateHeader`, a NULL
  `RequiredLength`, an index past the table and a closed handle: 87.
- A data query with `RequiredLength` 0 and no buffer, or one byte short:
  `ERROR_INSUFFICIENT_BUFFER` (122), `*RequiredLength` set to the entry's
  `dwLength`, the buffer untouched. With room, the entry's bytes as they
  are in the file, `dwLength` of them.
- The header call writes past the 8-byte header: the first byte of
  `bCertificate` changes.
- The table must end the file: with 8 bytes appended after it, the
  enumeration fails with `ERROR_BAD_EXE_FORMAT` (193) and leaves the count
  alone, even with a NULL count (so the file is checked before the count
  pointer), and the header fails with 87.

Inferred, not observed, and labelled so in the code:

- The header call copies `sizeof(WIN_CERTIFICATE)`, 12 bytes (fewer if the
  file ends first). Only the ninth byte's change was seen.
- A file that is not a PE image, an entry whose `dwLength` is below 8 or
  runs past the table, or a table too short for an entry's header, is
  malformed: 193 from the enumeration, 87 from the other two. The whole
  table is checked by all three functions, so a malformed entry anywhere
  fails each of them. A last entry whose padding the directory's size
  leaves out still ends the table.
- A directory entry with a zero offset or size, or fewer than five data
  directory entries, means no table.
- Any failure to read the handle is 87, as the closed handle is.
- A NULL `Certificate` is a size query whatever `*RequiredLength` says.
- The handle's file pointer is put back where it was before the call
  returns.
- The last error is left alone on success.

## How

- The table logic is `crates/pe-core/src/certificates.rs`, `no_std` and
  tested on the host (`pe_core::certificates::tests`), reading the headers
  through `pe_core::image`'s view. It never panics on a malformed file.
- `guest-dlls/imagehlp` (base `0x3FF8_4300_0000`, `docs/abi.md`) imports
  `GetFileSizeEx`, `SetFilePointerEx` and `ReadFile` from kernelbase and
  copies the results to the caller.
- `tests/guest-progs/m11_imagehlp_certificates.c` and the conformance case
  `m11_imagehlp_certificates` check the observed rules on fixtures the
  program makes from its own file; the inferred ones are `observe` lines.
  The case is self-checking (`oracle = no`): Wine is not the oracle.
- `imagehlp.dll` keeps its `synth` and `knowndll` flags in
  `docs/known-dlls.txt`; the loader synthesizes only a DLL minwine does not
  ship.

## What this rules out

- Copying or loading Microsoft's imagehlp.dll, or Wine's.
- Exporting more of imagehlp than these three functions without a
  program that needs them and a decision of its own.
- Verifying signatures here: the functions return bytes; trust decisions
  stay with wintrust (D739).
