// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 14 (D280): an observation-only probe of the error CreateProcessW
// returns for a file named *.exe that is not a runnable image. It makes no
// verdict and has no golden: the values are what native Windows does, and
// they settle the rule that m9_createprocess's errors-not-an-image check
// asserts. Microsoft's documentation does not name the code for these files.
//
// Each probe writes its file into the program's directory, starts it with
// lpApplicationName set to its name and no arguments, and prints one line:
//   probe <name> size=<bytes> ok exit=<code>     (it started)
//   probe <name> size=<bytes> err=<GetLastError> (it did not)
// A probe that started is waited for 5 s and then terminated if still
// running. The program prints "m9 exe probe: done" and exits 0.

#include "k32.h"

static unsigned char buf[512];

static void zero(void) {
    for (int i = 0; i < 512; i++)
        buf[i] = 0;
}

static void put16(int at, unsigned v) {
    buf[at] = (unsigned char)(v & 0xFF);
    buf[at + 1] = (unsigned char)((v >> 8) & 0xFF);
}

static void put32(int at, unsigned long v) {
    for (int i = 0; i < 4; i++)
        buf[at + i] = (unsigned char)((v >> (8 * i)) & 0xFF);
}

// A DOS header whose e_lfanew points at 0x80.
static void mz(void) {
    buf[0] = 'M';
    buf[1] = 'Z';
    put32(0x3C, 0x80);
}

// A PE header at 0x80 with no sections; the optional header's magic is
// 0x20B (PE32+) or 0x10B (PE32).
static void pe(unsigned machine, unsigned magic, unsigned characteristics) {
    zero();
    mz();
    buf[0x80] = 'P';
    buf[0x81] = 'E';
    put16(0x84, machine);
    put16(0x86, 0);
    put16(0x94, 0xF0);
    put16(0x96, characteristics);
    put16(0x98, magic);
}

static void probe(const WCHAR *file, const char *label, DWORD size) {
    HANDLE f = CreateFileW(file, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE) {
        out("probe ");
        out(label);
        out(" could-not-write\n");
        return;
    }
    DWORD n = 0;
    if (size)
        WriteFile(f, buf, size, &n, 0);
    CloseHandle(f);

    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    for (unsigned i = 0; i < sizeof pi; i++)
        ((char *)&pi)[i] = 0;
    si.cb = sizeof si;

    BOOL ok = CreateProcessW(file, 0, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    out("probe ");
    out(label);
    out(" size=");
    dec(size);
    if (ok) {
        DWORD code = 0;
        WaitForSingleObject(pi.hProcess, 5000);
        GetExitCodeProcess(pi.hProcess, &code);
        if (code == STILL_ACTIVE) {
            TerminateProcess(pi.hProcess, 0xFFFF);
            WaitForSingleObject(pi.hProcess, 5000);
            GetExitCodeProcess(pi.hProcess, &code);
        }
        out(" ok exit=");
        hex(code);
        out("\n");
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    } else {
        out(" err=");
        dec((long long)GetLastError());
        out("\n");
    }
}

void entry(void) {
    zero();
    probe(L"probe-empty.exe", "empty", 0);

    zero();
    buf[0] = 'M';
    buf[1] = 'Z';
    probe(L"probe-mz2.exe", "mz2", 2);

    zero();
    const char *twelve = "not an image";
    for (int i = 0; i < 12; i++)
        buf[i] = (unsigned char)twelve[i];
    probe(L"probe-text12.exe", "text12", 12);

    zero();
    const char *fourteen = "not an image\r\n";
    for (int i = 0; i < 14; i++)
        buf[i] = (unsigned char)fourteen[i];
    probe(L"probe-text14.exe", "text14", 14);

    zero();
    for (int i = 0; i < 200; i++)
        buf[i] = 'A';
    probe(L"probe-text200.exe", "text200", 200);

    zero();
    buf[0] = 'M';
    buf[1] = 'Z';
    probe(L"probe-mz64-zero-lfanew.exe", "mz64-zero-lfanew", 64);

    zero();
    mz();
    probe(L"probe-mz-nopesig.exe", "mz-nopesig", 0x100);

    zero();
    mz();
    put32(0x3C, 0x7FFFFF00UL);
    probe(L"probe-mz-lfanew-big.exe", "mz-lfanew-big", 0x100);

    pe(0x8664, 0x20B, 0x0022);
    probe(L"probe-pe-x64.exe", "pe-x64", 0x200);

    pe(0xAA64, 0x20B, 0x0022);
    probe(L"probe-pe-arm64.exe", "pe-arm64", 0x200);

    pe(0x014C, 0x10B, 0x0102);
    probe(L"probe-pe-i386.exe", "pe-i386", 0x200);

    pe(0x8664, 0x20B, 0x2022);
    probe(L"probe-dll-x64.exe", "dll-x64", 0x200);

    out("m9 exe probe: done\n");
    ExitProcess(0);
}
