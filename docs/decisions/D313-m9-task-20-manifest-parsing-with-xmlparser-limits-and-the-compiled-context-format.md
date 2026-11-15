# D313. M9 Task 20: manifest parsing with xmlparser, its limits, and the compiled context format

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D319
- **Superseded by:** —

**Decision.** Application and assembly manifests are parsed by a new
`no_std` crate, `crates/manifest`, without `alloc` and without `unsafe`. It
tokenizes with `xmlparser` 0.13.6 (MIT OR Apache-2.0, `default-features =
false`: core only, a zero-allocation pull tokenizer), and adds the
namespace resolution, entity handling and limits itself. The same crate
serves the host, which reads the exe's manifest at process start (D314),
and the guest DLLs, where `CreateActCtx` parses manifests in ntdll and
kernelbase; there is no private NT call for it. A parsed manifest and its
resolved dependencies (D316) compile into one byte blob, the compiled
context, written into a caller's buffer after a sizing pass; activation
contexts (D315) are views over such blobs.

The user chose this on 2026-11-15, before any code, over xmlity (std-only:
it would have confined parsing to the host and needed a private NT call),
over roxmltree (needs `alloc`, and the guest DLLs have no global
allocator) and over a fork of xmlity made `no_std` (its quick-xml backend
is std-bound, and the fork would still need `alloc`). It is the guest
workspace's first crates.io dependency; `docs/dependencies.md` lists it.

**What Windows refuses, and so the parser refuses** (native runs r1 to r3,
`docs/m9-evidence/task20-actctx-probe-r{1,2,3}-windows/`; refusal is
`ERROR_SXS_CANT_GEN_ACTCTX`, 14001, unless stated):
- malformed XML, a second root element, any DTD (`<!DOCTYPE`), an entity
  reference other than the five predefined ones and character references;
- a root other than `assembly` in `urn:schemas-microsoft-com:asm.v1`, or one
  without `manifestVersion="1.0"` (missing or `2.0`: refused);
- an element of the asm.v1 namespace the schema does not define (`<foo/>`);
  elements and attributes of other namespaces are ignored, as are
  `compatibility`, `application`/`windowsSettings` and `trustInfo` content
  the task does not use;
- a `supportedOS` `Id` that is not a GUID (an unknown but well-formed GUID
  is kept and changes nothing);
- an element nesting deeper than 1,637 (the root counts: 1,636 nested
  elements inside `<assembly>` passed, 1,637 failed, measured with
  three-character names; the limit is applied as a depth whatever the
  names);
- an empty file: `ERROR_FILE_INVALID` (1006);
- more than 8 MiB: `ERROR_SXS_MANIFEST_TOO_BIG` (14105). Windows accepted
  8,372,224 bytes and refused 64 KiB more; 8,388,608 is the limit applied,
  known to within that step.

**Accepted:** UTF-8 with or without a BOM or XML declaration, UTF-16 with a
BOM (both byte orders), prefixed asm.v1 names, `&amp;` and character
references, a root identity whose `processorArchitecture` is not amd64.

**The compiled context** is minwine's own format (magic `mwAC`, a version,
the total size and a table of sections, strings UTF-16 and offsets
relative to the blob). Its sections hold the assemblies (encoded identity,
directory, manifest path), the root's compatibility elements (GUID, type,
`maxversiontested`), its settings (namespace, name, text), its run level,
DLL redirection, window classes, COM servers and ProgIDs. The DLL
redirection and window class entries have the layout Windows returns
through `FindActCtxSectionString` (run r1 read a versioned class name
through it); the others are minwine's. `PEB.ActivationContextData` and
`PEB.SystemDefaultActivationContextData` point at compiled contexts, so a
program that parses those fields expecting Windows' `xtcA` format sees a
different magic. `RtlCreateActivationContext` takes a compiled context.

**Rules out:** fetching external entities, DTDs or assemblies over any
network; an allocator in the guest for parsing; trusting a manifest's size
or depth beyond the limits above; claiming Windows' binary context format.

The parser has a fuzz target (`fuzz/fuzz_targets/manifest_parse.rs`) and
host unit tests for each refusal above.
