# D22. Committed M1 fixtures (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** —
- **Superseded by:** —

`tests/fixtures/fixdll.dll` and `fixexe.exe` are committed together with their sources, `.def` files and build commands (`tests/fixtures/README.md`), as `min.exe` is. The host CI job therefore needs no llvm-mingw. They are built with the pinned llvm-mingw 20261006 (clang and lld 23.1.3, D15) using `--no-insert-timestamp`, and rebuilding gives identical bytes.

- llvm-dlltool cannot write delay-import libraries, so the exe's delay import comes from lld-link's `/delayload`, passed with `-Xlink`. `__delayLoadHelper2` is a placeholder in the exe.
- The DLL is `-nostdlib`, so its TLS directory (`_tls_used`, `.tls` bounds, callbacks) is written by hand in `fixdll.c`.
- The tests take their expected values from the files through goblin and a separate `.reloc` walk, not from the code under test. A rebuild that changes layout only needs the README hashes updated.
