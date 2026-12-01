# D167. Microsoft-ABI fixtures and the toolchain they need (M8b Task 13)

- **Status:** active
- **Recorded:** 2026-11-03
- **Milestone:** M8b
- **Amended by:** D622
- **Superseded by:** —

Recorded on 2026-11-03. **Approved by the user on 2026-11-03: option 1**
(the decision at the end).

**Toolchain on this host** (checked 2026-11-03,
`target/m8b/task13/toolchain-20261103-193140/`):
- llvm-mingw 20261006, with clang 23.1.3, lld-link 23.1.3, llvm-readobj and
  its own `x86_64-w64-mingw32` import libraries. This is the pinned fixture
  toolchain (D82, D87).
- System LLVM 23.1.4: clang, clang-cl, lld-link, llvm-readobj, llvm-objdump,
  llvm-lib, llvm-dlltool, llvm-undname, llvm-pdbutil.
- rustc 1.97.0, with targets x86_64-pc-windows-gnu and x86_64-unknown-linux-gnu.
- Python 3.14.8, `wine-11.21`, winedump, cabextract.
- Absent: Microsoft's `cl.exe` and `link.exe` (`/usr/bin/link` is coreutils),
  the MSVC headers and libraries, the Windows SDK, Rust's
  x86_64-pc-windows-msvc target, zig, msitools and xwin. Nothing was
  installed or downloaded.
- No Microsoft C++ runtime is on the host except Python's bundled
  `vcruntime140*.dll`. The `msvcp140*.dll` and `vcruntime140*.dll` under
  `/usr/lib/wine`, `/opt/wine-cachyos` and Proton are Wine's and were not
  used.

**FH3 fixtures can be produced now.** `cargo xtask guest-progs` gains the
header `// abi: msvc`. Such a source is compiled with the `clang` next to
`$MINGW_CC`, overridable with `$MSVC_CC` and `$LLD_LINK`:

```text
clang --target=x86_64-pc-windows-msvc -fms-compatibility -fms-extensions -ffreestanding
      -nostdlibinc [-fexceptions -fcxx-exceptions] -O1 -Wall -Werror -c <src> -o <name>.obj
lld-link /nologo /nodefaultlib /brepro /subsystem:console /entry:entry
      /out:<name>.exe /map:<name>.map <name>.obj <// link: libs> <llvm-mingw libkernel32.a>
```

- **No MSVC files.** The build uses no MSVC header, library or startup code.
  `tests/guest-progs/msvc_abi.h` declares the kernel32 functions the
  fixtures use. It supplies `type_info`'s vftable through
  `/alternatename`, which applies only when nothing else defines it.
  `tests/guest-progs/vcruntime140_cxx.def` gives the vcruntime140 import
  library. `level: crt` is refused.
- **The first fixture.** `tests/guest-progs/cxxeh.cpp` covers, in two
  threads:
  - catches by reference, by value, of a base, of a second base and of a
    virtual base;
  - pointer catches and the const rule;
  - `catch (...)`, cleanup order and nested try blocks;
  - rethrow, a new exception from a catch, and a nested handled exception.

  Its image imports exactly `vcruntime140!_CxxThrowException`,
  `__CxxFrameHandler3` and six kernel32 functions.
- **Reproducible.** Two builds, before and after the source was renamed and
  its comments edited, are byte-identical (SHA-256 `c63afcd3…`). No conformance
  case runs it yet: it cannot pass before Task 14.
- **clang cannot produce FH4.** clang 23 ignores `/d2FH4` ("argument
  unused") and still names `__CxxFrameHandler3`. The string
  `__CxxFrameHandler4` does not occur in `libLLVM.so` or
  `libclang-cpp.so`.

**Metadata inspection.** `tools/cxxeh/inspect.py` (standard library only,
run with `python3 -I`) decodes D165's layouts from a PE image and checks
every record. It finds handlers through import thunks and import slots, and
ThrowInfo through the map file or the `lea rdx` before a call to
`_CxxThrowException`. It executes nothing. Results:
- **Fixture.** `cxxeh.exe` passes: 26 FH3 function parts and 3 FuncInfos,
  one with 40 states and 20 try blocks. All 20 try entries equal clang's
  annotated assembly. 8 ThrowInfos decode, including the second-base PMD
  `(4, -1, 0)` and the virtual-base PMD `(0, 0, 4)`.
- **Real FH3.** hexyl, b3sum and bat (rustc/LLVM) pass: 380, 565 and 1,361
  function parts.
- **Real FH4.** glslang passes: 925 parts, 2 ThrowInfos (`bad_alloc`,
  `bad_array_new_length`). A mutation test changes four fields of its only
  try function: a reserved header bit, an unwind back distance, a handler
  RVA and an IP delta. Each is caught once.

**FH4 fixtures need Microsoft's compiler (prerequisite).** glslang is
authentic FH4 evidence, but it is not a fixture: it has one try block and
none of the unverified features. The same `cxxeh.cpp` compiled by cl gives
the FH4 form, and an MSVC-built FH3 form as well. These are the options:
1. **The user's Windows machine with MSVC**, as used for
   `tools/windows-capture`. In an x64 Developer Command Prompt, from
   `tests/guest-progs`:

   ```text
   cl /nologo /c /EHsc /O1 /GS- /d2FH4 /Fo:cxxeh_fh4.obj cxxeh.cpp
   link /nologo /nodefaultlib /entry:entry /subsystem:console /map:cxxeh_fh4.map
        /out:cxxeh_fh4.exe cxxeh_fh4.obj vcruntime.lib kernel32.lib
   ```

   The same commands with `/d2FH4-` give `cxxeh_fh3msvc.exe`.
   - **Running them there.** Run `cxxeh_fh4.exe` and `cxxeh_fh3msvc.exe`,
     and the clang-built `cxxeh.exe` from `target/guest-progs/`, against
     Microsoft's runtime. Each should print only `yes` lines and exit 0.
     That would also validate the fixture's own expectations.
   - **What comes back.** The images, the map files, `cl`'s version banner
     and the output. The binaries would be committed under
     `tests/guest-progs/msvc/` with their SHA-256, as the corpus binaries
     are. That needs the user's approval.
   - **Cost.** Minutes on that machine, and no download here. The commands
     have not been tried, because there is no cl on this host.
2. **MSVC Build Tools under Wine on this host.** This is a download from
   Microsoft's installer manifests of roughly 1.5 to 3 GB, several GB on
   disk, and acceptance of the Visual Studio Build Tools license. cl.exe would
   then run under Wine as a build tool only, outside the runtime. It needs
   the user's authorization, and the toolset version must be pinned.
3. **No FH4 fixtures.** FH4 would rest on glslang's metadata alone. That
   leaves D165's unverified FH4 features unverified, which does not satisfy
   Task 13's "authentic fixtures can be produced". Not recommended.

**The user's decision (2026-11-03): option 1.**
- The user compiles `tests/guest-progs/cxxeh.cpp` on their Windows machine
  with MSVC, using the commands above, for both `/d2FH4` and `/d2FH4-`.
- The user returns the images, the map files, `cl`'s version banner, and the
  output of `cxxeh_fh4.exe`, `cxxeh_fh3msvc.exe` and the clang-built
  `cxxeh.exe`.
- Committing those binaries needs the user's separate approval. Until it is
  given, they are evidence under `target/m8b/task13/`.
- Option 2 (MSVC under Wine) is not authorized, and nothing is downloaded on
  this host.
- Task 13 stays `[PROGRESS]` until the returned images pass D165's checks in
  `tools/cxxeh/inspect.py`, and the unverified FH4 features are confirmed or
  corrected.

**The Windows results (2026-11-03).** The user ran the build in GitHub
Actions (the `cxx-fixtures` workflow, run 41706842621). The artifacts are
kept unmodified in `target/m8b/task13/windows-20261103-205414/`, and every
file matches its `SHA256SUMS.local` entry (20 files).
- **The toolchain.** cl 19.51.36260 for x64 and link 14.51.36260.0, on
  Windows Server 2025 Datacenter 10.0.26100. System32's `vcruntime140.dll`
  and `vcruntime140_1.dll` are both 14.51.36247.0, byte-identical to Python's
  bundled copies.
- **The build.** It used exactly the commands above, with `/d2FH4` and
  `/d2FH4-`. cl warns once (C5051: `[[maybe_unused]]` needs `/std:c++17`
  and is ignored). The attribute is redundant, and the source is left as
  built.
- **The images:**
  - `cxxeh_fh4.exe` (SHA-256 `a8eb6c72…`) imports
    `VCRUNTIME140_1!__CxxFrameHandler4`.
  - `cxxeh_fh3msvc.exe` (`9c53e6d0…`) imports `VCRUNTIME140!__CxxFrameHandler3`.
  - The clang image (`c63afcd3…`, the same bytes as this host's build)
    imports `__CxxFrameHandler3` as well.
  - All three import `_CxxThrowException`, and only kernel32 besides.
- **The run.** All three programs exit 0 with identical output: 39 `yes`
  lines, no `no`, and `failures 0`. This checks the fixture's expectations
  against Microsoft's runtime, for clang FH3, MSVC FH3 and MSVC FH4.
- **Inspection.** The first decoder run gave 22 failures on
  `cxxeh_fh4.exe`, all "is no funclet start", across 4 of its 6
  FuncInfo4s. The decoder had treated only function parts that name a C++
  frame handler as funclets. MSVC's FH4 catch funclets without exception
  handling of their own have `.pdata` with no language handler (for example
  `?catch$1@?0??catch_matching@@YAXXZ@4HA` at 0x171c: it saves RDX, sets
  RBP from it, and returns index 0). D165's FH4 text said the same wrong
  thing and is corrected.
- **The decoder now:**
  - checks each handler against every non-chained `RUNTIME_FUNCTION`
    start;
  - for FH3, requires that part to name `__CxxFrameHandler3` with the
    parent's own FuncInfo, a stricter check that every FH3 image passes;
  - for FH4, requires no language handler, or `__CxxFrameHandler4` with
    `isCatch`;
  - reports D165's unsupported FH4 forms as failures.

  No check was loosened.
- **The reruns** (`target/m8b/task13/fh4-verify-20261103-205705/`) all give
  `checks: ok (0 failures)`:
  - `cxxeh_fh4.exe`: 6 FuncInfo4, 8 ThrowInfo;
  - `cxxeh_fh3msvc.exe`: 28 parts, 5 FuncInfo;
  - the clang image, from Windows and local: 26 parts, 3 FuncInfo;
  - glslang: 925 parts;
  - hexyl, b3sum and bat: 380, 565 and 1,361 parts.
- **Mutations.** The four glslang mutations are each still caught once. A
  fifth, a handler address of `cxxeh_fh4.exe` moved 4 bytes into its
  handler-less funclet, is caught as well.
- **Committing the binaries.** The returned binaries are not committed. That
  awaits the user's approval, and they remain evidence.

**Route change, pending the user's approval (2026-11-03).** The user asked
whether the FH4 images can come from GitHub's Windows runner instead of the
user's machine. `.github/workflows/cxx-fixtures.yml` (manual trigger only)
does that: job `clang-image` (Ubuntu, pinned llvm-mingw) builds the clang
`cxxeh.exe`, and job `msvc-images` (windows-latest) compiles `cxxeh.cpp` with
`/d2FH4` and `/d2FH4-`, runs all three images, and uploads the outputs with
SHA256SUMS as a workflow artifact. Nothing is committed to the repository.
This replaces option 1 only once the user approves it. The runner's MSVC
version is whatever `windows-latest` provides, and the workflow records it.
Workflows run only after the commits are on GitHub: until then the workflow
cannot run. Option 1 remains the fallback.
