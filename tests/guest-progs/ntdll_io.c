// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M3 exit criterion (plan §5): a program that uses only ntdll prints to
// stdout and reads a file. It also covers what the M3 broker and local
// calls do for programs: files in C:\work and C:\app, relative opens from
// the current directory handle, positions, end of file, error statuses,
// stdin, process and system information, virtual memory, the Ldr* calls,
// and exiting through NtTerminateProcess. Values that differ between runs
// (addresses, pids) are printed only as comparisons.

#include "ntdll.h"

#define GENERIC_READ 0x80000000u
#define GENERIC_WRITE 0x40000000u
#define SYNCHRONIZE 0x00100000u
#define FILE_SYNCHRONOUS_IO_NONALERT 0x20
#define FILE_NON_DIRECTORY_FILE 0x40
#define FILE_OPEN 1
#define FILE_OVERWRITE_IF 5

static NTSTATUS open_file(HANDLE *h, HANDLE root, const u16 *name, u32 access, u32 disposition, u32 options,
                          IO_STATUS_BLOCK *io) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    RtlInitUnicodeString(&us, name);
    attrs(&oa, &us, root);
    *h = 0;
    return NtCreateFile(h, access | SYNCHRONIZE, &oa, io, 0, 0x80, 7, disposition,
                        options | FILE_SYNCHRONOUS_IO_NONALERT, 0, 0);
}

static void files(void) {
    static char buf[256];
    IO_STATUS_BLOCK io;
    HANDLE h;
    NTSTATUS s;

    s = open_file(&h, 0, L"\\??\\C:\\work\\data.txt", GENERIC_READ | GENERIC_WRITE, FILE_OVERWRITE_IF,
                  FILE_NON_DIRECTORY_FILE, &io);
    show("create", s);
    show("create information", io.Information);
    static const char text[] = "line one\nline two\n";
    s = NtWriteFile(h, 0, 0, 0, &io, text, sizeof text - 1, 0, 0);
    show("write", s);
    show("written", io.Information);
    i64 info[3];
    s = NtQueryInformationFile(h, &io, info, 24, 5);
    show("standard", s);
    show("end of file", info[1]);
    show("links", (u32)info[2]);
    show("directory", ((u8 *)info)[21]);
    s = NtQueryInformationFile(h, &io, info, 8, 14);
    show("position after write", info[0]);
    NtClose(h);

    // Relative to the current directory handle in the process parameters.
    HANDLE cwd = *(HANDLE *)(params() + 0x48);
    s = open_file(&h, cwd, L"DATA.TXT", GENERIC_READ, FILE_OPEN, FILE_NON_DIRECTORY_FILE, &io);
    show("open relative", s);
    show("open information", io.Information);
    s = NtReadFile(h, 0, 0, 0, &io, buf, sizeof buf, 0, 0);
    show("read", s);
    out_n(buf, (u32)io.Information);
    io.Status = 0x12345678;
    io.Information = 0x99;
    s = NtReadFile(h, 0, 0, 0, &io, buf, sizeof buf, 0, 0);
    show("read at end", s);
    show("iosb status at end", (u32)io.Status);
    show("iosb information at end", io.Information);
    i64 pos = 5;
    s = NtSetInformationFile(h, &io, &pos, 8, 14);
    show("set position", s);
    s = NtReadFile(h, 0, 0, 0, &io, buf, 3, 0, 0);
    out("after seek: ");
    out_n(buf, (u32)io.Information);
    out("\n");
    i64 off = 9;
    s = NtReadFile(h, 0, 0, 0, &io, buf, sizeof buf, &off, 0);
    out("at offset 9: ");
    out_n(buf, (u32)io.Information);
    s = NtQueryInformationFile(h, &io, info, 8, 14);
    show("position after offset read", info[0]);
    s = NtWriteFile(h, 0, 0, 0, &io, "x", 1, 0, 0);
    show("write to read-only handle", s);
    NtClose(h);

    // The exe itself, under C:\app.
    s = open_file(&h, 0, L"\\??\\C:\\app\\ntdll_io.exe", GENERIC_READ, FILE_OPEN, 0, &io);
    show("open exe", s);
    s = NtReadFile(h, 0, 0, 0, &io, buf, 2, 0, 0);
    out("exe starts with ");
    out_n(buf, 2);
    out("\n");
    NtClose(h);

    // Errors.
    show("missing file", open_file(&h, 0, L"\\??\\C:\\work\\missing.txt", GENERIC_READ, FILE_OPEN, 0, &io));
    show("missing directory", open_file(&h, 0, L"\\??\\C:\\work\\nope\\x.txt", GENERIC_READ, FILE_OPEN, 0, &io));
    show("directory as a file",
         open_file(&h, 0, L"\\??\\C:\\work", GENERIC_READ, FILE_OPEN, FILE_NON_DIRECTORY_FILE, &io));
    show("close bad handle", NtClose((HANDLE)0x1234));
    show("close current process", NtClose(CURRENT_PROCESS));
}

static void std_input(void) {
    static char buf[64];
    IO_STATUS_BLOCK io;
    NTSTATUS s = NtReadFile(std_handle(0), 0, 0, 0, &io, buf, sizeof buf, 0, 0);
    show("stdin", s);
    out("stdin says: ");
    out_n(buf, (u32)io.Information);
}

static void process(void) {
    u64 pbi[6];
    u32 len = 0;
    NTSTATUS s = NtQueryInformationProcess(CURRENT_PROCESS, 0, pbi, sizeof pbi, &len);
    show("process basic information", s);
    show("return length", len);
    show("exit status while running", (u32)pbi[0]);
    check("peb matches", pbi[1] == (u64)peb());
    check("pid matches teb", pbi[4] == *(u64 *)(teb() + 0x40));
    show("wrong length", NtQueryInformationProcess(CURRENT_PROCESS, 0, pbi, 40, &len));

    u32 sbi[16];
    s = NtQuerySystemInformation(0, sbi, sizeof sbi, &len);
    show("system basic information", s);
    show("page size", sbi[2]);
    show("allocation granularity", sbi[6]);
    check("processors", ((u8 *)sbi)[56] > 0);
}

static void memory(void) {
    void *base = 0;
    u64 size = 0x100000;
    NTSTATUS s = NtAllocateVirtualMemory(CURRENT_PROCESS, &base, 0, &size, 0x2000, 4);
    show("reserve", s);
    show("reserved size", size);
    char *b = base;
    void *c = b + 0x1234;
    u64 csize = 0x1000;
    s = NtAllocateVirtualMemory(CURRENT_PROCESS, &c, 0, &csize, 0x1000, 4);
    show("commit", s);
    show("committed offset", (char *)c - b);
    show("committed size", csize);
    b[0x1000] = 'A';
    b[0x2fff] = 'Z';
    check("memory works", b[0x1000] == 'A' && b[0x2fff] == 'Z');
    u32 old = 0;
    void *p = b + 0x2000;
    u64 psize = 1;
    s = NtProtectVirtualMemory(CURRENT_PROCESS, &p, &psize, 2, &old);
    show("protect", s);
    show("old protection", old);
    u64 mbi[6];
    u64 rl = 0;
    s = NtQueryVirtualMemory(CURRENT_PROCESS, b + 0x2100, 0, mbi, sizeof mbi, &rl);
    show("query", s);
    show("query return length", rl);
    show("region offset", (char *)mbi[0] - b);
    check("allocation base", mbi[1] == (u64)b);
    show("allocation protect", (u32)mbi[2]);
    show("region size", mbi[3]);
    show("state", ((u32 *)mbi)[8]);
    show("protection", ((u32 *)mbi)[9]);
    show("type", ((u32 *)mbi)[10]);
    p = b + 0x1000;
    psize = 0x1000;
    s = NtFreeVirtualMemory(CURRENT_PROCESS, &p, &psize, 0x4000);
    show("decommit", s);
    NtQueryVirtualMemory(CURRENT_PROCESS, b + 0x1000, 0, mbi, sizeof mbi, &rl);
    show("decommitted state", ((u32 *)mbi)[8]);
    p = b + 0x1000;
    psize = 0;
    show("release not at base", NtFreeVirtualMemory(CURRENT_PROCESS, &p, &psize, 0x8000));
    p = b;
    psize = 0;
    s = NtFreeVirtualMemory(CURRENT_PROCESS, &p, &psize, 0x8000);
    show("release", s);
    show("released size", psize);
    NtQueryVirtualMemory(CURRENT_PROCESS, b, 0, mbi, sizeof mbi, &rl);
    show("released state", ((u32 *)mbi)[8]);
    show("released protection", ((u32 *)mbi)[9]);
}

typedef u32(NTAPI *get_last_error_fn)(void);
typedef void(NTAPI *set_last_error_fn)(u32);

static void loader(void) {
    UNICODE_STRING name;
    STRING proc;
    void *ntdll = 0, *fn = 0, *kb = 0, *kb2 = 0;
    RtlInitUnicodeString(&name, L"NTDLL.DLL");
    show("ntdll handle", LdrGetDllHandle(0, 0, &name, &ntdll));
    check("ntdll handle is not null", ntdll != 0);
    RtlInitAnsiString(&proc, "NtClose");
    show("NtClose address", LdrGetProcedureAddress(ntdll, &proc, 0, &fn));
    check("matches the import", fn == (void *)NtClose);
    RtlInitAnsiString(&proc, "NoSuchFunction");
    // Windows' status is 0xC0000139 (run 52106714478), Wine's 0xC000007A.
    check("missing procedure is an error", LdrGetProcedureAddress(ntdll, &proc, 0, &fn) < 0);
    RtlInitUnicodeString(&name, L"nosuch.dll");
    show("missing dll", LdrLoadDll(0, 0, &name, &kb));
    RtlInitUnicodeString(&name, L"kernelbase.dll");
    show("load kernelbase", LdrLoadDll(0, 0, &name, &kb));
    RtlInitUnicodeString(&name, L"KernelBase");
    show("kernelbase handle", LdrGetDllHandle(0, 0, &name, &kb2));
    check("same module", kb == kb2);
    void *set = 0, *get = 0;
    RtlInitAnsiString(&proc, "SetLastError");
    LdrGetProcedureAddress(kb, &proc, 0, &set);
    RtlInitAnsiString(&proc, "GetLastError");
    LdrGetProcedureAddress(kb, &proc, 0, &get);
    ((set_last_error_fn)set)(1234);
    show("last error through kernelbase", ((get_last_error_fn)get)());
}

void entry(void) {
    out("hello from ntdll\n");
    files();
    std_input();
    process();
    memory();
    loader();
    out("bye\n");
    NtTerminateProcess(CURRENT_PROCESS, 7);
}
