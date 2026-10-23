// A minimal ntdll.dll for the host tests of `minwine run`
// (crates/cli/tests/run.rs): the runtime always loads ntdll and calls its
// entry point before the exe's (D46), and the host CI job has no
// llvm-mingw to build the real one. It exports nothing.

int DllEntry(void *instance, unsigned reason, void *reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return 1;
}
