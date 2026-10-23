// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// The M5 microbenchmark (D66), run by `cargo xtask bench`, not a
// conformance case: 10^6 trivial broker calls (NtClose of an invalid
// handle) and 10^6 calls that copy a few hundred bytes out of guest memory
// (NtWriteFile of 256 bytes to the null device), each timed with
// NtQueryPerformanceCounter (10 MHz) around the whole loop. Prints the
// nanoseconds per call; the whole path is measured: ntdll stub, gate,
// dispatcher, gateway, broker.

#include "ntdll.h"

IMPORT NTSTATUS NTAPI NtQueryPerformanceCounter(i64 *, i64 *);

#define CALLS 1000000
#define SYNCHRONIZE 0x00100000u
#define GENERIC_WRITE 0x40000000u
#define FILE_SYNCHRONOUS_IO_NONALERT 0x20
#define FILE_OPEN 1

static i64 now(void) {
    i64 t = 0;
    NtQueryPerformanceCounter(&t, 0);
    return t;
}

/// `label N ns/call\n` for `ticks` of 100 ns over CALLS calls.
static void report(const char *label, i64 ticks) {
    out(label);
    out(" ");
    dec(ticks * 100 / CALLS);
    out(" ns/call\n");
}

static const u16 nul_name[] = {'\\', '?', '?', '\\', 'N', 'U', 'L', 0};

void entry(void) {
    i64 t0 = now();
    for (int i = 0; i < CALLS; i++)
        NtClose((HANDLE)0x7FFC);
    report("NtClose(invalid)", now() - t0);

    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE h = 0;
    RtlInitUnicodeString(&us, nul_name);
    attrs(&oa, &us, 0);
    NTSTATUS s = NtCreateFile(&h, GENERIC_WRITE | SYNCHRONIZE, &oa, &io, 0, 0x80, 7, FILE_OPEN,
                              FILE_SYNCHRONOUS_IO_NONALERT, 0, 0);
    if (s != 0) {
        out("cannot open NUL\n");
        NtTerminateProcess(CURRENT_PROCESS, 1);
    }
    static char buf[256];
    for (int i = 0; i < 256; i++)
        buf[i] = (char)i;
    t0 = now();
    for (int i = 0; i < CALLS; i++)
        NtWriteFile(h, 0, 0, 0, &io, buf, sizeof buf, 0, 0);
    report("NtWriteFile(NUL, 256 bytes)", now() - t0);
    NtClose(h);
    NtTerminateProcess(CURRENT_PROCESS, 0);
}
