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
