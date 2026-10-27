// level: kernel32-only
// link: rwx_dll
// cflags: -ffreestanding -fno-builtin -Wl,--image-base=0x140000000 -Wl,--disable-dynamicbase
//
// D98: writable and executable memory, as JITs, packers and hooking
// libraries use it. Generated code in PAGE_EXECUTE_READWRITE memory from
// VirtualAlloc, VirtualProtect and an executable heap, rewritten in place
// and published to a second thread; the protections queries report; a
// W+X section in this exe and in a relocated DLL (rwx_dll.c). The exe has a
// fixed base, so the DLL, which prefers the same base, is always relocated.
// Pages without execute or write access still fault as under DEP: running
// code in read-write or read-only memory, writing read-execute or read-only
// memory and the exe's own code section.

#include "k32.h"

__declspec(dllimport) int rwx_dll_call(void);
__declspec(dllimport) int rwx_dll_ptr_ok(void);
__declspec(dllimport) void *rwx_dll_code_address(void);
__declspec(dllimport) DWORD rwx_dll_call_import(void);
__declspec(dllimport) BOOL rwx_dll_patch(int v);

// This exe's own W+X section: code and an absolute pointer to it.
__asm__(".section .rwx,\"xw\"\n"
        ".globl exe_rwx_code\n"
        "exe_rwx_code:\n"
        "    movl $7, %eax\n"
        "    ret\n"
        ".p2align 3\n"
        ".globl exe_rwx_ptr\n"
        "exe_rwx_ptr:\n"
        "    .quad exe_rwx_code\n"
        ".text\n");
int exe_rwx_code(void);
extern int (*exe_rwx_ptr)(void);

// `void rx_store(void *p)`: one byte store to `p`, in ordinary code.
__asm__(".text\n"
        ".globl rx_store\n"
        "rx_store:\n"
        "    movb $0x90, (%rcx)\n"
        "    ret\n");
void rx_store(void *p);

typedef int (*fn)(void);

/// `mov eax, v; ret` at `p`.
static void emit(void *p, int v) {
    volatile unsigned char *c = p;
    c[0] = 0xB8;
    for (int i = 0; i < 4; i++)
        c[1 + i] = (unsigned char)(v >> (8 * i));
    c[5] = 0xC3;
}

static int flush(void *p) { return FlushInstructionCache(GetCurrentProcess(), p, 6); }

/// `label alloc=X prot=X type=X\n` from VirtualQuery.
static void query(const char *label, void *p) {
    MEMORY_BASIC_INFORMATION m;
    SIZE_T n = VirtualQuery(p, &m, sizeof m);
    out(label);
    out(n == sizeof m ? " alloc=" : " (failed) alloc=");
    hex(m.AllocationProtect);
    out(" prot=");
    hex(m.Protect);
    out(" type=");
    hex(m.Type);
    out("\n");
}

static void allocated(void) {
    out("-- VirtualAlloc PAGE_EXECUTE_READWRITE\n");
    char *p = VirtualAlloc(0, 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    check("allocated", p != 0);
    query("rwx", p);
    emit(p, 0x1234);
    check("flushed", flush(p));
    check("runs generated code", ((fn)p)() == 0x1234);
    int ok = 1;
    for (int i = 0; i < 1000; i++) {
        emit(p, i * 7 + 3);
        ok &= flush(p) && ((fn)p)() == i * 7 + 3;
    }
    check("rewrites in place 1000 times", ok);
    check("readable", !IsBadReadPtr(p, 16));
    check("writable", !IsBadWritePtr(p, 16));
    check("code", !IsBadCodePtr((FARPROC)p));
    DWORD old = 0;
    result("protect rx", VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old));
    show("old", old);
    query("rx", p);
    check("not writable", IsBadWritePtr(p, 16));
    check("still runs", ((fn)p)() == 999 * 7 + 3);
    result("protect rwx", VirtualProtect(p, 0x1000, PAGE_EXECUTE_READWRITE, &old));
    show("old", old);
    emit(p, 55);
    check("runs rewritten code", flush(p) && ((fn)p)() == 55);
    query("second page", p + 0x1000);
    result("free", VirtualFree(p, 0, MEM_RELEASE));
}

static void protected(void) {
    out("-- read-write made executable\n");
    char *p = VirtualAlloc(0, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    emit(p, 21);
    DWORD old = 0;
    result("protect rwx", VirtualProtect(p, 0x1000, PAGE_EXECUTE_READWRITE, &old));
    show("old", old);
    query("rwx", p);
    check("runs", flush(p) && ((fn)p)() == 21);
    result("protect rx", VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old));
    show("old", old);
    check("runs", ((fn)p)() == 21);
    result("protect rw", VirtualProtect(p, 0x1000, PAGE_READWRITE, &old));
    show("old", old);
    VirtualFree(p, 0, MEM_RELEASE);
}

// An access violation while `armed`: record it and return from the
// faulting function (a leaf, so its return address is at RSP) with -1.
static volatile int armed;
static volatile DWORD fault_code;
static volatile ULONG_PTR fault_kind, fault_address;

static LONG CALLBACK on_fault(EXCEPTION_POINTERS *e) {
    if (!armed || e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION)
        return EXCEPTION_CONTINUE_SEARCH;
    armed = 0;
    fault_code = e->ExceptionRecord->ExceptionCode;
    fault_kind = e->ExceptionRecord->NumberParameters >= 2 ? e->ExceptionRecord->ExceptionInformation[0] : 99;
    fault_address = e->ExceptionRecord->ExceptionInformation[1];
    CONTEXT *c = e->ContextRecord;
    c->Rip = *(DWORD64 *)c->Rsp;
    c->Rsp += 8;
    c->Rax = (DWORD64)-1;
    return EXCEPTION_CONTINUE_EXECUTION;
}

/// `label faulted=yes|no kind=N at-target=yes|no\n`. Kind 8 is an
/// instruction fetch (DEP), 1 a write.
static void fault_result(const char *label, void *target) {
    out(label);
    out(!armed && fault_code == EXCEPTION_ACCESS_VIOLATION ? " faulted=yes kind=" : " faulted=no kind=");
    dec(fault_kind);
    out(fault_address == (ULONG_PTR)target ? " at-target=yes\n" : " at-target=no\n");
}

static void run_faulting(const char *label, void *code) {
    fault_code = 0, fault_kind = 0, fault_address = 0, armed = 1;
    int r = ((fn)code)();
    fault_result(label, code);
    check("  returned through the handler", r == -1);
}

static void store_faulting(const char *label, void *target) {
    unsigned char before = *(volatile unsigned char *)target;
    fault_code = 0, fault_kind = 0, fault_address = 0, armed = 1;
    rx_store(target);
    fault_result(label, target);
    check("  memory unchanged", *(volatile unsigned char *)target == before);
}

static void faults(void) {
    out("-- pages without the access still fault\n");
    PVOID veh = AddVectoredExceptionHandler(1, on_fault);
    char *p = VirtualAlloc(0, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    emit(p, 5);
    run_faulting("execute read-write", p);
    DWORD old;
    VirtualProtect(p, 0x1000, PAGE_READONLY, &old);
    run_faulting("execute read-only", p);
    store_faulting("write read-only", p);
    VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old);
    check("read-execute runs", ((fn)p)() == 5);
    store_faulting("write read-execute", p);
    VirtualProtect(p, 0x1000, PAGE_EXECUTE_READWRITE, &old);
    check("read-write-execute runs", ((fn)p)() == 5);
    VirtualProtect(p, 0x1000, PAGE_READWRITE, &old);
    show("old", old);
    run_faulting("execute after dropping execute", p);
    store_faulting("write exe code section", (void *)rx_store);
    VirtualFree(p, 0, MEM_RELEASE);
    check("handler removed", RemoveVectoredExceptionHandler(veh));
}

static void refused(void) {
    out("-- refused\n");
    SetLastError(0);
    result("alloc execute-writecopy", VirtualAlloc(0, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_WRITECOPY) != 0);
    char *p = VirtualAlloc(0, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    DWORD old = 0;
    SetLastError(0);
    result("protect execute-writecopy", VirtualProtect(p, 0x1000, PAGE_EXECUTE_WRITECOPY, &old));
    SetLastError(0);
    result("protect writecopy", VirtualProtect(p, 0x1000, PAGE_WRITECOPY, &old));
    query("unchanged", p);
    VirtualFree(p, 0, MEM_RELEASE);
}

static void heap(void) {
    out("-- HEAP_CREATE_ENABLE_EXECUTE\n");
    HANDLE h = HeapCreate(HEAP_CREATE_ENABLE_EXECUTE, 0, 0);
    check("created", h != 0);
    char *p = HeapAlloc(h, 0, 64);
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(p, &m, sizeof m);
    show("prot", m.Protect);
    emit(p, 77);
    check("runs heap code", flush(p) && ((fn)p)() == 77);
    char *q = HeapAlloc(h, 0, 0x100000);
    VirtualQuery(q, &m, sizeof m);
    show("large block prot", m.Protect);
    emit(q, 78);
    check("runs large-block code", flush(q) && ((fn)q)() == 78);
    SetLastError(0);
    result("destroyed", HeapDestroy(h));
    VirtualQuery(HeapAlloc(GetProcessHeap(), 0, 64), &m, sizeof m);
    show("process heap prot", m.Protect);
}

// Cross-thread publication: the main thread rewrites code the worker has
// already run, flushes, then signals; the worker runs it after its wait.
static char *shared;
static HANDLE go, done;
static volatile int seen;

static DWORD WINAPI worker(LPVOID arg) {
    (void)arg;
    for (;;) {
        WaitForSingleObject(go, INFINITE);
        int v = ((fn)shared)();
        seen = v;
        SetEvent(done);
        if (v < 0)
            return 0;
    }
}

static void threads(void) {
    out("-- published to a second thread\n");
    shared = VirtualAlloc(0, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    go = CreateEventA(0, FALSE, FALSE, 0);
    done = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, worker, 0, 0, 0);
    int ok = t != 0;
    for (int i = 1; i <= 200 && ok; i++) {
        emit(shared, i == 200 ? -1 : i);
        flush(shared);
        SetEvent(go);
        WaitForSingleObject(done, INFINITE);
        ok = seen == (i == 200 ? -1 : i);
    }
    check("worker ran each new version", ok);
    check("worker exited", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
}

static void images(void) {
    out("-- W+X image sections\n");
    query("exe section", (void *)exe_rwx_code);
    check("exe pointer relocated correctly", exe_rwx_ptr == exe_rwx_code);
    show("exe code", exe_rwx_ptr());
    volatile unsigned char *imm = (unsigned char *)exe_rwx_code + 1;
    imm[0] = 9;
    check("exe code rewritten", flush((void *)exe_rwx_code) && exe_rwx_code() == 9);
    HMODULE dll = GetModuleHandleA("rwx_dll.dll");
    check("dll relocated", dll != 0 && dll != (HMODULE)0x140000000);
    query("dll section", rwx_dll_code_address());
    check("dll pointer relocated correctly", rwx_dll_ptr_ok());
    show("dll code", rwx_dll_call());
    check("dll import from W+X code", rwx_dll_call_import() == GetCurrentProcessId());
    check("dll patch flushed", rwx_dll_patch(42));
    show("dll code", rwx_dll_call());
}

static void flushes(void) {
    out("-- FlushInstructionCache\n");
    result("whole process", FlushInstructionCache(GetCurrentProcess(), 0, 0));
    result("range", FlushInstructionCache(GetCurrentProcess(), (void *)exe_rwx_code, 6));
}

void entry(void) {
    allocated();
    protected();
    faults();
    refused();
    heap();
    threads();
    images();
    flushes();
    ExitProcess(0);
}
