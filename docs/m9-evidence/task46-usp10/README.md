# Task 46 follow-up: usp10 structure layouts (D752)

`layout.c` declares one object of each Uniscribe structure usp10's seven
functions take. `layout-records.txt` is clang's record layout dump of it,
kept to those records:

```
x86_64-w64-mingw32-clang -target x86_64-w64-windows-gnu -c layout.c \
    -Xclang -fdump-record-layouts-simple
```

with llvm-mingw release 20261006
(`llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64.tar.xz`, SHA-256
`5f9c6ed95b2d4bdb2869a488c5fd5857fbdabcf288a0aa3eb1da43f6a08d8ab4`) and its
`usp10.h`. Sizes and `FieldOffsets` are in bits; a bit field's offset is
its first bit inside the storage word. These are the layouts D752 §2
records and `nt_types::abi::usp10`'s assertions check. Every bit field of
a structure shares one storage type (WORD or DWORD), so MSVC's and
clang's layouts agree.

No native run was made: the layouts come from the header, not from
Windows.
