# D831. Image files have no 256 MiB read limit: the loader reads up to 4 GiB of an image, and SizeOfImage stays at 2 GiB

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D840, D1064
- **Superseded by:** —

**Decision.** The runtime reads image files (the process's exe at start,
every DLL the loader maps, and the image `CreateProcess` checks in the
parent) through a reader of their own, `Client::read_image`
(`crates/runtime/src/client.rs`), which has no file-size bound: it reads
the whole file, or its first 4 GiB (`IMAGE_READ_MAX`) when the file is
longer. How large an image may be stays `pe`'s check of `SizeOfImage`
(`pe::MAX_IMAGE_SIZE`, 2 GiB), which refuses a larger one with
`PeError::BadSizeOfImage`: `STATUS_INVALID_IMAGE_FORMAT` to `LdrLoadDll`
and `CreateProcess`, and a failed start for the process's own exe. Files
that are not images, the application manifests the runtime reads (D314),
keep `Client::read_file` and its 256 MiB bound (`MAX_FILE`,
`STATUS_INSUFFICIENT_RESOURCES`), now stated as a bound on host memory for
files the runtime needs a few KiB of, not a Windows limit. The image's file
bytes are freed as soon as they are used: a DLL's once it is laid out,
before its imports load, and the exe's once the app identity and the
manifest are read, instead of when the main thread ends (it runs the guest
until the process exits).

**Context.** Hogwarts Legacy's `HogwartsLegacy.exe` (385,649,152 bytes,
`SizeOfImage` 0x17589000, no relocations, Denuvo) failed to start with
`reading …\HogwartsLegacy.exe: STATUS_INSUFFICIENT_RESOURCES`: every file
the runtime read went through one reader capped at 256 MiB, whose comment
said it kept "a hostile file" from making the runtime allocate without
bound. minwine is not a sandbox (D89), and big Unreal Engine builds ship
exes past 1 GB, so the class of program, not one game, needs the change.
`NtCreateSection(SEC_IMAGE)` (D445) was never affected: the NT layer reads
the file itself (`sections::image_core`), with no bound.

**Why 4 GiB and 2 GiB.** The PE format addresses file data with 32-bit
offsets: `PointerToRawData + SizeOfRawData` must fit in 32 bits, and `pe`
refuses one that overflows (`PeError::SizeOverflow`), so no byte the loader
reads (headers, section data, resources for the app identity and the
manifest) lies past the first 4 GiB of the file. A longer file, an image
with a large overlay, is read up to there and loads; refusing it would be a
limit Windows is not known to have. The 2 GiB `SizeOfImage` bound was
already `pe`'s; Microsoft's linker refuses to write an image larger than
0x80000000 bytes (LNK1248), so no image built by that toolchain is refused.

**Not observed.** No native run was made for this decision. These are
minwine's rules, not observed Windows behaviour:
- the largest `SizeOfImage` Windows' loader and memory manager accept, and
  the status past it (minwine: 2 GiB, `STATUS_INVALID_IMAGE_FORMAT`);
- whether Windows refuses an image file by its size (minwine: no; it reads
  the first 4 GiB of a longer file).

A later batched native run would need a probe that writes images with holes
and reports, for `LoadLibraryExW`, `CreateProcessW` and
`NtCreateSection(SEC_IMAGE)`: `SizeOfImage` 0x7FFFF000, 0x80000000,
0x80001000 and 0xF0000000 (each with a small section, so the file stays
small); an image of 256 MiB + 64 KiB of section data (the conformance
case's); and a small image with an overlay that takes the file past
4 GiB. Each line: the call, `SizeOfImage`, the file size, the status or
error.

**Measured.** A synthetic exe (`mov eax, 42; ret`, a 400 MiB read-write
section, `minwine run` of it in release, 7 interleaved runs, median):

| build | file with holes | file of random data | peak RSS | RSS while it runs |
|---|---|---|---|---|
| before, only the 256 MiB bound raised | 81 ms | 105 ms | 1210 MiB | 830 MiB |
| this decision | 81 ms | 106 ms | 1213 MiB | 425 MiB |

(an image-less exe of the same shape: 4 ms; without the raised bound the
400 MiB exe does not start at all). Reading the file in 64 KiB broker calls,
laying it out (`pe::map`) and copying it into guest memory costs about
80 ms for 400 MiB, so a file-mapped load is not needed for speed now. The
peak, three copies of the image during the load (the file's bytes, the
laid-out image, the guest pages), is transient; once loaded only the guest
copy stays. A later step can lay the image out from the file straight into
its guest pages, as image sections do (D445), which removes the first two
copies and the peak.

**Tests.** `client::tests::images_past_256_mib_are_read_whole` (a
256 MiB + 4 KiB image with holes, read whole and parsed; the same file as a
manifest is refused), `client::tests::reads_files_in_chunks_and_opens_directories`
(a read stops at the length asked for), and
`modules::tests::an_image_past_the_size_limit_is_an_invalid_image`
(`SizeOfImage` 2 GiB + 4 KiB: `STATUS_INVALID_IMAGE_FORMAT`). Conformance
case `m11_large_image` (self-checking, `tests/guest-progs/m11_large_image.c`)
writes a DLL and an exe with 256 MiB + 64 KiB of section data into
`C:\work`, loads the DLL and reads its marker, and runs the exe to its exit
code 42; the build before this decision fails both.

**Rules out.** A new fixed cap on image files, and reading images through
the manifest reader. Guest DLLs that read whole files have their own
bounds and are not changed here: `GetFileVersionInfo*` reads at most
256 MiB (D197, `ERROR_NOT_ENOUGH_MEMORY`), `WinVerifyTrust` and
`CryptQueryObject` 1 GiB (D739).
