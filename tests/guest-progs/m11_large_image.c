// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11 (D831): images larger than 256 MiB load. Hogwarts Legacy's exe is
// 385,649,152 bytes (SizeOfImage 0x17589000), and big Unreal Engine builds
// pass 1 GB; minwine refused any image file over 256 MiB with
// STATUS_INSUFFICIENT_RESOURCES. This program writes two images into
// C:\work, each with a read-write `.big` section of 256 MiB + 64 KiB of
// raw data (a hole but for the `BIGIMAGE` marker at its end, so the files
// take no disk space where the file system supports holes):
//
//   dll        large.dll (no imports, no entry point) loads with
//              LoadLibraryA, and the marker reads at the end of `.big`
//   exe        large.exe (no imports, `mov eax, 42; ret`) starts with
//              CreateProcessA and exits with 42
//
// D840 (amends D831), against native run 48995863837 of
// m11_large_image_probe (docs/m11-evidence/three-games/run-48995863837/):
//
//   too-big    SizeOfImage 0x7FFFF000 and 0xF0000000: LoadLibraryA and
//              CreateProcessA fail with 193 (the probe's gap-* lines)
//   overlay    a valid image in a file of 4 GiB (a hole after the image):
//              193 for both (the probe's overlay-4g lines)
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. It removes what it writes.

#include "k32.h"

#define BIG 0x10010000u /* 256 MiB + 64 KiB */

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static unsigned char head[0x600];

static void p16(unsigned o, unsigned short v) {
    head[o] = (unsigned char)v;
    head[o + 1] = (unsigned char)(v >> 8);
}
static void p32(unsigned o, unsigned v) {
    for (int i = 0; i < 4; i++)
        head[o + i] = (unsigned char)(v >> (8 * i));
}

/// Headers (0x400 bytes), `.text` at RVA 0x1000 (file 0x400), `.big` at
/// RVA 0x2000 (file 0x600, BIG bytes); SizeOfImage `soi` (0: 0x2000 + BIG),
/// the file `length` bytes long (0: the image's own end).
static int write_image_as(const char *name, int dll, unsigned soi, LONGLONG length) {
    for (unsigned i = 0; i < sizeof head; i++)
        head[i] = 0;
    head[0] = 'M';
    head[1] = 'Z';
    p32(0x3C, 0x40);
    head[0x40] = 'P';
    head[0x41] = 'E';
    p16(0x44, 0x8664);
    p16(0x46, 2);
    p16(0x54, 240);
    p16(0x56, dll ? 0x2022 : 0x22);
    unsigned o = 0x58;
    p16(o, 0x20b);
    p32(o + 16, dll ? 0 : 0x1000);
    p32(o + 24, 0);
    p32(o + 28, dll ? 2 : 1); // 0x2_0000_0000, 0x1_0000_0000
    p32(o + 32, 0x1000);
    p32(o + 36, 0x200);
    p16(o + 40, 6);
    p16(o + 48, 6);
    p32(o + 56, soi ? soi : 0x2000 + BIG);
    p32(o + 60, 0x400);
    p16(o + 68, 3);
    p16(o + 70, 0x100); // NX compatible; not relocatable
    p32(o + 72, 0x100000);
    p32(o + 80, 0x1000);
    p32(o + 88, 0x100000);
    p32(o + 96, 0x1000);
    p32(o + 108, 16);
    static const struct {
        char name[8];
        unsigned vsize, rva, raw_size, raw, chars;
    } s[2] = {
        {".text", 0x10, 0x1000, 0x200, 0x400, 0x60000020},
        {".big", BIG, 0x2000, BIG, 0x600, 0xC0000040},
    };
    for (unsigned i = 0; i < 2; i++) {
        unsigned h = o + 240 + 40 * i;
        for (int k = 0; k < 8; k++)
            head[h + k] = (unsigned char)s[i].name[k];
        p32(h + 8, s[i].vsize);
        p32(h + 12, s[i].rva);
        p32(h + 16, s[i].raw_size);
        p32(h + 20, s[i].raw);
        p32(h + 36, s[i].chars);
    }
    static const unsigned char code[] = {0xB8, 0x2A, 0, 0, 0, 0xC3};
    for (unsigned i = 0; i < sizeof code; i++)
        head[0x400 + i] = code[i];

    HANDLE f = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w = 0;
    int ok = WriteFile(f, head, sizeof head, &w, 0) && w == sizeof head;
    LARGE_INTEGER at;
    at.QuadPart = 0x600 + (LONGLONG)BIG - 8;
    ok = ok && SetFilePointerEx(f, at, 0, FILE_BEGIN);
    ok = ok && WriteFile(f, "BIGIMAGE", 8, &w, 0) && w == 8;
    if (length) {
        at.QuadPart = length;
        ok = ok && SetFilePointerEx(f, at, 0, FILE_BEGIN) && SetEndOfFile(f);
    }
    CloseHandle(f);
    return ok;
}

static int write_image(const char *name, int dll) {
    return write_image_as(name, dll, 0, 0);
}

/// LoadLibraryA of a DLL, and CreateProcessA of an exe, written with this
/// SizeOfImage and file length, both fail with 193 (D840).
static void refused(const char *label, unsigned soi, LONGLONG length) {
    out(label);
    out("\n");
    verify("  dll written", write_image_as("refused.dll", 1, soi, length));
    SetLastError(0);
    HMODULE m = LoadLibraryA("C:\\work\\refused.dll");
    DWORD e = GetLastError();
    verify("  load fails with 193", m == 0 && e == ERROR_BAD_EXE_FORMAT);
    if (m)
        FreeLibrary(m);
    verify("  dll removed", DeleteFileA("refused.dll") != 0);
    verify("  exe written", write_image_as("refused.exe", 0, soi, length));
    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    char cmd[] = "refused.exe";
    SetLastError(0);
    int started = CreateProcessA("C:\\work\\refused.exe", cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi) != 0;
    e = GetLastError();
    verify("  process fails with 193", !started && e == ERROR_BAD_EXE_FORMAT);
    if (started) {
        WaitForSingleObject(pi.hProcess, 60000);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    verify("  exe removed", DeleteFileA("refused.exe") != 0);
}

static void dll(void) {
    verify("dll written", write_image("large.dll", 1));
    HMODULE m = LoadLibraryA("C:\\work\\large.dll");
    verify("dll loads", m != 0);
    if (m) {
        const char *marker = (const char *)m + 0x2000 + BIG - 8;
        int same = 1;
        for (int i = 0; i < 8; i++)
            same &= marker[i] == "BIGIMAGE"[i];
        verify("  marker at the end of .big", same);
        verify("  zero before it", marker[-1] == 0 && *((const char *)m + 0x2000) == 0);
        verify("  unloads", FreeLibrary(m) != 0);
    }
    verify("  removed", DeleteFileA("large.dll") != 0);
}

static void exe(void) {
    verify("exe written", write_image("large.exe", 0));
    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    char cmd[] = "large.exe";
    int started = CreateProcessA("C:\\work\\large.exe", cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi) != 0;
    verify("exe starts", started);
    if (started) {
        DWORD code = 0;
        verify("  ends", WaitForSingleObject(pi.hProcess, 60000) == WAIT_OBJECT_0);
        verify("  exit code 42", GetExitCodeProcess(pi.hProcess, &code) && code == 42);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    verify("  removed", DeleteFileA("large.exe") != 0);
}

void entry(void) {
    dll();
    exe();
    refused("size-7ffff000", 0x7FFFF000u, 0);
    refused("size-f0000000", 0xF0000000u, 0);
    refused("overlay-4g", 0, 0x100000000LL);
    ExitProcess(failures);
}
