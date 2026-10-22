# Test fixtures

## `min.exe`

A freestanding PE32+ image with no CRT and no imports, used by the
`crates/pe` golden test. `min.exe.golden` is `minwine inspect min.exe`,
cross-checked by hand against `llvm-readobj --file-headers --sections`.

Built with:

```sh
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -c min.c -o min.obj
lld-link /nologo /nodefaultlib /entry:entry /subsystem:console /Brepro /out:min.exe min.obj
```

Tool versions used: clang 18.1.3, lld 18.1.3.
SHA-256: `b96f52c3367d12fbd964679c4c915641e13b39cb5ce2d2987c9c9a8534fc3457`.

If you rebuild it with other versions the bytes may change; regenerate the
golden file and re-check it against `llvm-readobj` before committing.

## `fixdll.dll` and `fixexe.exe`

The M1 loader fixtures, used by `crates/loader/tests/m1_fixtures.rs`. The
tests load both at non-preferred bases against a mock module table.

- `fixdll.dll` (`fixdll.c`, `fixdll.def`) exports `fix_add` (@1), `fix_mul`
  (@2), the ordinal-only `fix_hidden` (@3 NONAME) and the data export
  `fix_data` (@4). It has forwarders to itself by name (`fix_fwd_self`) and
  by `#ordinal` (`fix_fwd_ord`), a two-hop chain (`fix_fwd_chain`), and
  forwarders to `kernel32.ExitProcess` and to the API set
  `api-ms-win-core-processthreads-l1-1-0`. It has a hand-built TLS
  directory (template, index slot, two callbacks, 16 bytes of zero fill)
  because `-nostdlib` leaves out the CRT's `_tls_used`. It imports nothing.
- `fixexe.exe` (`fixexe.c`) imports from `fixdll.dll` by name and by ordinal
  (2 and 3, through `fixdll-imports.def`), imports `ExitProcess` and
  `GetCurrentProcessId` through `api-ms-win-core-processthreads-l1-1-0.dll`
  and `Sleep` through `api-ms-win-core-synch-l1-2-0.dll`, and delay-loads
  `fixdelay.dll!delayed_fn`. Its relocation block ends with ABSOLUTE padding.

Built from this directory with llvm-mingw 20261006 (clang and lld 23.1.3,
D15), import libraries in a scratch directory:

```sh
T=$(mktemp -d)
x86_64-w64-mingw32-clang -O1 -Wall -Werror -shared -nostdlib -Wl,--entry,DllEntry \
    -Wl,--no-insert-timestamp -o fixdll.dll fixdll.c fixdll.def
for d in fixdll-imports processthreads synch fixdelay; do
    x86_64-w64-mingw32-dlltool -d $d.def -l $T/lib$d.a
done
x86_64-w64-mingw32-clang -O1 -Wall -Werror -nostdlib -e entry -Wl,--subsystem,console \
    -Wl,--no-insert-timestamp -o fixexe.exe fixexe.c \
    $T/libfixdll-imports.a $T/libprocessthreads.a $T/libsynch.a $T/libfixdelay.a \
    -Wl,-Xlink=-delayload:fixdelay.dll
```

llvm-dlltool cannot write a delay-import library, so the delay import comes
from lld-link's `/delayload`, passed through the MinGW driver with `-Xlink`.
`__delayLoadHelper2` is a placeholder in `fixexe.c`. The build is
reproducible: with the same toolchain the bytes are identical.

SHA-256:

```text
a5defa986ab91b645ed200232469c9a7e419bd257fb04dce8d4fcaa18f6de4ee  fixdll.dll
b295c3b9a8ea520083d68ed49d2180494896c8d38dad5098104d17b1d6c22299  fixexe.exe
```

The tests read the expected export, import and relocation tables from the
files independently (goblin and a separate `.reloc` walk), so a rebuild that
changes layout only needs the hashes above updated; check the result with
`llvm-readobj --coff-exports --coff-imports --coff-basereloc --coff-tls-directory`.
