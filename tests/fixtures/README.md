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

## `ntdll_min.dll`

The `ntdll.dll` of the host tests of `minwine run` (`crates/cli/tests/run.rs`,
D46). The runtime always loads ntdll and calls its entry point, and the host
CI job has no llvm-mingw to build the real one. Its entry point returns TRUE;
it exports nothing. Built with llvm-mingw 20261006:

```sh
x86_64-w64-mingw32-clang -O1 -Wall -Werror -shared -nostdlib -Wl,--entry,DllEntry \
    -Wl,--no-insert-timestamp -o ntdll_min.dll ntdll_min.c
```

SHA-256: `bc93016c68fc5eef7efba21a27edfebf5d8e63e37c3d6c0de6f753944428231d`.

## `thunk.exe`

The fail-closed thunk fixture of `crates/cli/tests/run.rs` (D54, D55):
`thunk.c` imports `user32.dll!MessageBoxA` (a known DLL that minwine
synthesizes) and `ntdll.dll!MinwineNoSuchExport` (missing from a DLL that
exists), and calls MessageBoxA. Built with llvm-mingw 20261006, import
libraries in a scratch directory:

```sh
T=$(mktemp -d)
for d in thunk-user32 thunk-ntdll; do
    x86_64-w64-mingw32-dlltool -d $d.def -l $T/lib$d.a
done
x86_64-w64-mingw32-clang -O1 -Wall -Werror -nostdlib -e entry -Wl,--subsystem,console \
    -Wl,--no-insert-timestamp -o thunk.exe thunk.c $T/libthunk-user32.a $T/libthunk-ntdll.a
```

SHA-256: `b176fe869c9a4b95779b60b68c1846b13b382ccf78f7b6a69714afb9662758d0`.

The same tests run a hand-assembled guest that calls the broker through the
gate page (`a_guest_calls_the_broker_through_the_gate`). Its source, assembled
with `x86_64-w64-mingw32-clang -c` and dumped with `llvm-objdump -d`:

```asm
sub rsp, 0xD8
mov dword ptr [rsp+32], 2            ; RawCall.nr = NtWriteFile
mov dword ptr [rsp+36], 9            ; argc
mov qword ptr [rsp+40], 8            ; STD_OUTPUT
mov qword ptr [rsp+48], 0
mov qword ptr [rsp+56], 0
mov qword ptr [rsp+64], 0
lea rax, [rsp+176]                   ; IO_STATUS_BLOCK
mov qword ptr [rsp+72], rax
mov dword ptr [rsp+200], 0x0a6968    ; "hi\n"
lea rax, [rsp+200]
mov qword ptr [rsp+80], rax
mov qword ptr [rsp+88], 3
mov qword ptr [rsp+96], 0
mov qword ptr [rsp+104], 0
lea rcx, [rsp+32]
mov rax, qword ptr [0x7FFD0000]      ; the gate page's entry slot
call rax
test eax, eax
jnz 1f
mov dword ptr [rsp+32], 1            ; NtTerminateProcess
mov dword ptr [rsp+36], 2
mov qword ptr [rsp+40], -1
mov qword ptr [rsp+48], 42
lea rcx, [rsp+32]
mov rax, qword ptr [0x7FFD0000]
call rax
mov eax, 99                          ; not reached
1:
add rsp, 0xD8
ret
```

## `msi/install.msi`

Installer slice 3d's install fixture (D925): a per-machine x64 Windows
Installer package with an embedded cabinet, Registry rows of every value
form in both registry views, custom actions of types 19, 35 and 51, raw
`RegLocator` searches, a launch condition and a detect-only `Upgrade` row.
`crates/msi-package/src/tests/fixtures.rs` builds it; write it with
`MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures`. A plain
`cargo test -p msi-package` fails when the committed file differs. The
native probe `tests/guest-progs/m11_msi_install_probe.c` installs it on
Windows (`m11-three-games-windows.yml`). The same test writes and checks
the copy the conformance case `m11_msi_install` runs (D927).

## `media/halves-h264-aac.mp4`

One second of H.264 and AAC in an MP4 (D1660), 64x48 at 30 pictures a second: the
left half is red for half a second and then blue, the right half white above and
black below; the sound is a soft 440 Hz tone. Made with FFmpeg's `color` and `sine`
sources, `libx264` (`-preset veryslow -bf 2 -g 15 -pix_fmt yuv420p`) and `aac`
(`-b:a 32k`, `volume=0.1`), with `-fflags +bitexact`. `m11_media_engine` and
`m11_shared_texture` have it compiled in (`tests/guest-progs/m11_media_clip.h`).

## `media/tone-wmav2.xwma` and `media/parts-wmav2.xwma`

WMA v2 as xWMA, 44100 Hz stereo, 6000 bytes a second, packets of 744 bytes
(D1602). `tone` is a second of 1000 Hz, the left at 16000 of 32768 and the
right at 8000. `parts` is 600 Hz on the left for 1.5 s, then 900 Hz on the
right for as long, each at 16000. What the packets decode to is 2048 frames
later than that, the encoder's own delay.

No free tool writes xWMA, so `media/xwma.py` packs the frames of FFmpeg's
`wmav2` encoder. FFmpeg gives each frame a packet of its own; a copy of its
`libavcodec/wmaenc.c`, built outside the repository, writes the frames down:

- `encode_frame` keeps `put_bits_count(&s->pb)`, taken just before
  `align_put_bits`, in a variable `frame_bits`;
- after it, `encode_superframe` appends `frame_bits` (32 bits) and the first
  `(frame_bits + 7) / 8` bytes of `avpkt->data` to the file `$WMA_FRAMES`.

```sh
WMA_FRAMES=f.bin ffmpeg -i tone.wav -c:a wmav2 -b:a 48000 -f asf /dev/null
python3 tests/fixtures/media/xwma.py f.bin 44100 2 6000 744 tone-wmav2.xwma
```

## `media/tone-wmapro.xwma`

WMA Pro as xWMA, 44100 Hz stereo, 8003 bytes a second, 3 packets of 2973 bytes
(D1604): a second of 1000 Hz, the left at 0.5 and the right at 0.25.
`m11_xaudio2_native_probe` made the tone and gave it to Windows' own encoder in
native run 52524971790. The packets are the `pro-file` lines of its output in
`docs/m11-evidence/xaudio2-r1-windows/`; the decoded sizes are those that
Windows' decoder gave in the same run, as 16-bit samples.
