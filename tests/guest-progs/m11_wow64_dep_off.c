// level: kernel32-only
// arch: x86
// cflags: -ffreestanding -fno-builtin -Wl,--disable-nxcompat
//
// D1199: an i386 program without IMAGE_DLLCHARACTERISTICS_NX_COMPAT runs with
// data execution prevention off, as the default OptIn policy has it
// (documented): code runs from every readable page, whatever its protection
// says. m11_wow64_dep_on.c is the same program with the flag, where the same
// calls fault. Self-checking against documentation; no native run was made.
// It exits 0 when everything agrees and prints "FAILED" lines otherwise.
#include <windows.h>

#ifndef DEP
#define DEP 0
#endif

static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

// mov eax, 7; ret
static const BYTE CODE[] = {0xB8, 7, 0, 0, 0, 0xC3};
static volatile BYTE data[16];
static const BYTE rdata[16] = {0xB8, 7, 0, 0, 0, 0xC3};
static DWORD_PTR target;
static int refused;

// An execute fault at the called address: return from it with 0.
static LONG CALLBACK on_fault(EXCEPTION_POINTERS *e) {
    const EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || e->ContextRecord->Eip != target) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // Documented: 8 is a data execution prevention violation.
    refused = r->ExceptionInformation[0] == 8 ? 1 : 2;
    e->ContextRecord->Eip = *(DWORD *)e->ContextRecord->Esp;
    e->ContextRecord->Esp += 4;
    e->ContextRecord->Eax = 0;
    return EXCEPTION_CONTINUE_EXECUTION;
}

// Whether the code at `at` ran (1), or its page refused it (0).
static int runs(const volatile void *at) {
    target = (DWORD_PTR)at;
    refused = 0;
    int v = ((int (*)(void))target)();
    return v == 7 && !refused ? 1 : v == 0 && refused == 1 ? 0 : -1;
}

static DWORD protection(const void *at) {
    MEMORY_BASIC_INFORMATION m;
    return VirtualQuery(at, &m, sizeof m) ? m.Protect : 0;
}

static void copy(volatile BYTE *to) {
    for (unsigned i = 0; i < sizeof CODE; i++) to[i] = CODE[i];
}

void entry(void) {
    DWORD old;
    const int want = !DEP;
    AddVectoredExceptionHandler(1, on_fault);

    copy(data);
    check("data section", runs(data) == want);
    check("read-only section", runs(rdata) == want);
    volatile BYTE stack[16];
    copy(stack);
    check("stack", runs(stack) == want);
    BYTE *heap = HeapAlloc(GetProcessHeap(), 0, 16);
    copy(heap);
    check("heap", runs(heap) == want);

    BYTE *p = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    copy(p);
    check("allocated", runs(p) == want);
    // What a query answers does not change.
    check("queried", protection(p) == PAGE_READWRITE);
    check("read-only", VirtualProtect(p, 0x1000, PAGE_READONLY, &old) && old == PAGE_READWRITE && runs(p) == want);
    check("executable", VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old) && old == PAGE_READONLY && runs(p) == 1);
    BYTE *q = VirtualAlloc(p + 0x1000, 0x1000, MEM_COMMIT, PAGE_READWRITE);
    copy(q);
    check("committed again", q == p + 0x1000 && runs(q) == want);

    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x1000, NULL);
    BYTE *v = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
    copy(v);
    check("view", runs(v) == want);

    typedef BOOL(WINAPI * get_dep)(HANDLE, DWORD *, BOOL *);
    get_dep get = (get_dep)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "GetProcessDEPPolicy");
    DWORD flags = 9;
    BOOL permanent = 9;
    check("policy", get(GetCurrentProcess(), &flags, &permanent) && (flags & 1) == DEP);
    PROCESS_MITIGATION_DEP_POLICY m = {0};
    typedef BOOL(WINAPI * get_policy)(HANDLE, int, void *, SIZE_T);
    get_policy policy =
        (get_policy)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "GetProcessMitigationPolicy");
    check("mitigation", policy(GetCurrentProcess(), 0, &m, sizeof m) && m.Enable == DEP);
    ExitProcess(fails != 0);
}
