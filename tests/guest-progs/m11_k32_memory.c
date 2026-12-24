// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1111: locking, writing and advising pages, and the mapping
// functions' newer forms, each by its documented contract. Self-checking
// (D49, oracle = no): Wine's offers and discards differ and it lacks some
// forms. "observe" lines hold what Microsoft does not document and never
// fail. No addresses are printed.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fails++;
    }
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t p##name = (name##_t)(void *)proc_of(#name)
#define SELF GetCurrentProcess()
#define REFUSED(call, code) (SetLastError(0), !(call) && GetLastError() == (code))
#define OBSERVE(what, call)                                                                                            \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(call);                                                                              \
        observe(what, r_, GetLastError());                                                                             \
    } while (0)
#define PAGE 4096

static char *pages(int n, DWORD protect) {
    return VirtualAlloc(NULL, (SIZE_T)n * PAGE, MEM_RESERVE | MEM_COMMIT, protect);
}

static int all(const char *p, size_t n, char c) {
    while (n--)
        if (*p++ != c)
            return 0;
    return 1;
}

static void locks(void) {
    char *p = pages(64, PAGE_READWRITE);
    memset(p, 'l', 64 * PAGE);
    check("lock", VirtualLock(p, 4 * PAGE));
    check("lock-again", VirtualLock(p, 4 * PAGE));
    check("unlock-once", VirtualUnlock(p, 4 * PAGE));
    check("unlock-twice", REFUSED(VirtualUnlock(p, 4 * PAGE), ERROR_NOT_LOCKED));
    // A byte range covers every page it touches.
    check("lock-unaligned", VirtualLock(p + PAGE - 1, 2) && VirtualUnlock(p, 2 * PAGE));
    check("unlock-partly", VirtualLock(p, PAGE) && REFUSED(VirtualUnlock(p, 2 * PAGE), ERROR_NOT_LOCKED));
    VirtualUnlock(p, PAGE);
    // The default minimum working set is 50 pages.
    check("lock-past-limit", REFUSED(VirtualLock(p, 64 * PAGE), ERROR_WORKING_SET_QUOTA));
    check("lock-raised-limit",
          SetProcessWorkingSetSize(SELF, 200 * PAGE, 400 * PAGE) && VirtualLock(p, 64 * PAGE));
    check("lock-contents", all(p, 64 * PAGE, 'l'));
    // Freeing locked pages needs no unlock.
    check("free-locked", VirtualFree(p, 0, MEM_RELEASE));
    char *r = VirtualAlloc(NULL, PAGE, MEM_RESERVE, PAGE_READWRITE);
    check("lock-reserved", !VirtualLock(r, PAGE));
    OBSERVE("lock-reserved-error", VirtualLock(r, PAGE));
    VirtualFree(r, 0, MEM_RELEASE);
    char *n = pages(1, PAGE_NOACCESS);
    check("lock-noaccess", !VirtualLock(n, PAGE));
    OBSERVE("lock-noaccess-error", VirtualLock(n, PAGE));
    VirtualFree(n, 0, MEM_RELEASE);
    char x = 0;
    OBSERVE("lock-size-0", VirtualLock(&x, 0));
}

typedef int (*answer_t)(void);

static void writes(void) {
    FN(BOOL, WriteProcessMemory, HANDLE, LPVOID, LPCVOID, SIZE_T, SIZE_T *);
    if (!pWriteProcessMemory)
        return;
    char *p = pages(3, PAGE_READWRITE);
    SIZE_T n = 99;
    check("write", pWriteProcessMemory(SELF, p + PAGE - 2, "abcd", 4, &n) && n == 4 && !memcmp(p + PAGE - 2, "abcd", 4));
    check("write-null-count", pWriteProcessMemory(SELF, p, "zz", 2, NULL) && p[1] == 'z');
    HANDLE own = OpenProcess(PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_QUERY_INFORMATION, FALSE,
                             GetCurrentProcessId());
    check("write-own-handle", own && pWriteProcessMemory(own, p, "yy", 2, &n) && n == 2 && p[0] == 'y');
    CloseHandle(own);
    HANDLE limited = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, GetCurrentProcessId());
    check("write-access", REFUSED(pWriteProcessMemory(limited, p, "xx", 2, &n), ERROR_ACCESS_DENIED));
    CloseHandle(limited);
    check("write-bad-handle",
          REFUSED(pWriteProcessMemory((HANDLE)(ULONG_PTR)0x1230, p, "xx", 2, &n), ERROR_INVALID_HANDLE));
    // Code pages: mov eax, 1; ret, then patched to 2.
    static const unsigned char code[] = {0xB8, 1, 0, 0, 0, 0xC3};
    unsigned char *c = (unsigned char *)pages(1, PAGE_READWRITE);
    memcpy(c, code, sizeof code);
    DWORD old;
    VirtualProtect(c, PAGE, PAGE_EXECUTE_READ, &old);
    int before = ((answer_t)(void *)c)();
    check("write-code", pWriteProcessMemory(SELF, c + 1, "\2", 1, &n) && n == 1);
    FlushInstructionCache(SELF, c, PAGE);
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(c, &m, sizeof m);
    check("write-code-runs", before == 1 && ((answer_t)(void *)c)() == 2);
    check("write-code-protection-kept", m.Protect == PAGE_EXECUTE_READ);
    // A range that ends in a page that cannot be written writes nothing.
    VirtualProtect(p + 2 * PAGE, PAGE, PAGE_READONLY, &old);
    p[2 * PAGE - 1] = 'k';
    check("write-into-read-only", !pWriteProcessMemory(SELF, p + 2 * PAGE - 1, "no", 2, &n));
    observe("write-into-read-only-first-byte-kept", p[2 * PAGE - 1] == 'k', 0);
    OBSERVE("write-read-only", pWriteProcessMemory(SELF, p + 2 * PAGE, "no", 2, &n));
    VirtualFree(p, 0, MEM_RELEASE);
    check("write-freed", !pWriteProcessMemory(SELF, p, "no", 2, &n));
    OBSERVE("write-freed-error", pWriteProcessMemory(SELF, p, "no", 2, &n));
}

static void advice(void) {
    FN(DWORD, DiscardVirtualMemory, PVOID, SIZE_T);
    FN(DWORD, OfferVirtualMemory, PVOID, SIZE_T, int);
    FN(DWORD, ReclaimVirtualMemory, PVOID, SIZE_T);
    FN(BOOL, PrefetchVirtualMemory, HANDLE, ULONG_PTR, void *, ULONG);
    if (!pDiscardVirtualMemory || !pOfferVirtualMemory || !pReclaimVirtualMemory || !pPrefetchVirtualMemory)
        return;
    char *p = pages(4, PAGE_READWRITE);
    memset(p, 'd', 4 * PAGE);
    check("discard", pDiscardVirtualMemory(p, 2 * PAGE) == ERROR_SUCCESS);
    memset(p, 'e', 2 * PAGE);
    check("discard-usable", all(p, 2 * PAGE, 'e') && all(p + 2 * PAGE, 2 * PAGE, 'd'));
    check("discard-unaligned", pDiscardVirtualMemory(p + 1, PAGE) == ERROR_INVALID_PARAMETER);
    check("offer", pOfferVirtualMemory(p, 4 * PAGE, 4) == ERROR_SUCCESS);
    DWORD r = pReclaimVirtualMemory(p, 4 * PAGE);
    check("reclaim", r == ERROR_SUCCESS || r == ERROR_BUSY);
    check("reclaim-contents", r == ERROR_BUSY || (all(p, 2 * PAGE, 'e') && all(p + 2 * PAGE, 2 * PAGE, 'd')));
    observe("reclaim-result", r, 0);
    observe("offer-priority-0", pOfferVirtualMemory(p, PAGE, 0), 0);
    pReclaimVirtualMemory(p, PAGE);
    observe("offer-unaligned", pOfferVirtualMemory(p + 1, PAGE, 4), 0);
    DWORD old;
    VirtualProtect(p, PAGE, PAGE_READONLY, &old);
    check("discard-read-only", pDiscardVirtualMemory(p, PAGE) != ERROR_SUCCESS && all(p, PAGE, 'e'));
    observe("discard-read-only-error", pDiscardVirtualMemory(p, PAGE), 0);
    struct {
        void *address;
        SIZE_T size;
    } ranges[2] = {{p, PAGE}, {p + 2 * PAGE, 2 * PAGE}};
    check("prefetch", pPrefetchVirtualMemory(SELF, 2, ranges, 0));
    check("prefetch-flags", REFUSED(pPrefetchVirtualMemory(SELF, 2, ranges, 1), ERROR_INVALID_PARAMETER));
    OBSERVE("prefetch-none", pPrefetchVirtualMemory(SELF, 0, ranges, 0));
    VirtualFree(p, 0, MEM_RELEASE);
    observe("discard-freed", pDiscardVirtualMemory(p, PAGE), 0);
}

static void mappings(void) {
    FN(HANDLE, CreateFileMappingFromApp, HANDLE, void *, ULONG, ULONG64, PCWSTR);
    FN(PVOID, MapViewOfFileFromApp, HANDLE, ULONG, ULONG64, SIZE_T);
    FN(HANDLE, CreateFileMappingNumaW, HANDLE, void *, DWORD, DWORD, DWORD, LPCWSTR, DWORD);
    FN(HANDLE, CreateFileMappingNumaA, HANDLE, void *, DWORD, DWORD, DWORD, LPCSTR, DWORD);
    FN(LPVOID, MapViewOfFileExNuma, HANDLE, DWORD, DWORD, DWORD, SIZE_T, LPVOID, DWORD);
    FN(BOOL, UnmapViewOfFileEx, PVOID, ULONG);
    if (!pCreateFileMappingFromApp || !pMapViewOfFileFromApp || !pCreateFileMappingNumaW || !pCreateFileMappingNumaA ||
        !pMapViewOfFileExNuma || !pUnmapViewOfFileEx)
        return;
    HANDLE m = pCreateFileMappingFromApp(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0x20000, NULL);
    char *a = pMapViewOfFileFromApp(m, FILE_MAP_WRITE, 0, 0);
    char *b = pMapViewOfFileFromApp(m, FILE_MAP_READ, 0x10000, PAGE);
    check("from-app", m && a && b);
    if (a && b) {
        a[0x10000] = 'v';
        check("from-app-offset", b[0] == 'v');
        check("unmap-ex", pUnmapViewOfFileEx(b, 0) && pUnmapViewOfFileEx(a, 1));
    }
    check("unmap-ex-again", !pUnmapViewOfFileEx(a, 0));
    CloseHandle(m);
    check("from-app-execute", REFUSED(pCreateFileMappingFromApp(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE,
                                                                PAGE, NULL),
                                      ERROR_INVALID_PARAMETER));
    HANDLE w = pCreateFileMappingNumaW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, L"Local\\m11-k32-numa",
                                       (DWORD)-1);
    HANDLE n = pCreateFileMappingNumaA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, "Local\\m11-k32-numa", 0);
    check("numa-names-agree", w && n && GetLastError() == ERROR_ALREADY_EXISTS);
    char *v = pMapViewOfFileExNuma(n, FILE_MAP_WRITE, 0, 0, 0, NULL, 0);
    check("numa-view", v != NULL);
    if (v)
        UnmapViewOfFile(v);
    OBSERVE("numa-node-4000", pMapViewOfFileExNuma(n, FILE_MAP_WRITE, 0, 0, 0, NULL, 4000) != NULL);
    OBSERVE("unmap-placeholder", pUnmapViewOfFileEx(pMapViewOfFileFromApp(n, FILE_MAP_READ, 0, 0), 2));
    CloseHandle(w);
    CloseHandle(n);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    locks();
    writes();
    advice();
    mappings();
    printf("fails: %d\n", fails);
    return fails != 0;
}
