// level: crt
//
// M11, D1643 and D1644. What the PEB points at lies in ntdll's image: Ldr,
// FastPebLock, TlsBitmap, TlsExpansionBitmap and LoaderLock. A program may look
// for ntdll's header below such an address, 64 KB at a time. And kernel32's
// functions that need winmm or advapi32 are code of kernel32's, which loads
// those DLLs at the first call and not before.
//
// Self-checking (D49). That the five are ntdll's variables is known from its
// public symbols; no native run has shown it.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>

static int failed;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed += !ok;
}

#ifdef _WIN64
enum { LDR = 0x18, FAST_LOCK = 0x38, TLS = 0x78, LOADER_LOCK = 0x110, EXPANSION = 0x238 };
static BYTE *peb(void) { return (BYTE *)__readgsqword(0x60); }
#else
enum { LDR = 0x0C, FAST_LOCK = 0x1C, TLS = 0x40, LOADER_LOCK = 0xA0, EXPANSION = 0x150 };
static BYTE *peb(void) { return (BYTE *)__readfsdword(0x30); }
#endif

// The header found from `field` of the PEB, reading only what is mapped.
static BYTE *module_below(int field) {
    BYTE *at = (BYTE *)((uintptr_t) * (BYTE **)(peb() + field) & ~(uintptr_t)0xFFFF);
    for (int i = 0; i < 1024 && at; i++, at -= 0x10000) {
        MEMORY_BASIC_INFORMATION m;
        if (!VirtualQuery(at, &m, sizeof m) || m.State != MEM_COMMIT)
            return NULL;
        if (*(WORD *)at == IMAGE_DOS_SIGNATURE)
            return at;
    }
    return NULL;
}

int main(void) {
    BYTE *ntdll = (BYTE *)GetModuleHandleA("ntdll.dll");
    HMODULE kernel32 = GetModuleHandleA("kernel32.dll");
    check("Ldr", module_below(LDR) == ntdll);
    check("FastPebLock", module_below(FAST_LOCK) == ntdll);
    check("TlsBitmap", module_below(TLS) == ntdll);
    check("LoaderLock", module_below(LOADER_LOCK) == ntdll);
    check("TlsExpansionBitmap", module_below(EXPANSION) == ntdll);

    // The lists still start and end at the head in PEB.Ldr.
    LIST_ENTRY *head = (LIST_ENTRY *)(*(BYTE **)(peb() + LDR) + (sizeof(void *) == 8 ? 0x10 : 0x0C));
    int n = 0;
    LIST_ENTRY *e = head->Flink;
    for (; e != head && n < 100 && e->Flink->Blink == e; e = e->Flink)
        n++;
    check("the load order list", e == head && n >= 3 && head->Blink->Flink == head);

    DWORD slot = TlsAlloc();
    RTL_CRITICAL_SECTION *lock = *(RTL_CRITICAL_SECTION **)(peb() + FAST_LOCK);
    ULONG *bits = *(ULONG **)(*(BYTE **)(peb() + TLS) + sizeof(void *));
    check("a TLS slot's bit", slot < 32 && (bits[0] >> slot & 1));
    EnterCriticalSection(lock);
    check("the PEB lock is held", (DWORD)(ULONG_PTR)lock->OwningThread == GetCurrentThreadId());
    LeaveCriticalSection(lock);

    check("winmm is not loaded yet", !GetModuleHandleA("winmm.dll"));
    check("advapi32 is not loaded yet", !GetModuleHandleA("advapi32.dll"));
    typedef DWORD(WINAPI * Time)(void);
    typedef UINT(WINAPI * Period)(UINT);
    typedef UINT(WINAPI * Caps)(UINT *, UINT);
    typedef BOOL(WINAPI * AsUser)(HANDLE, LPCSTR, LPSTR, void *, void *, BOOL, DWORD, void *, LPCSTR, STARTUPINFOA *,
                                  PROCESS_INFORMATION *);
    Time time = (Time)(void *)GetProcAddress(kernel32, "timeGetTime");
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery((void *)time, &m, sizeof m);
    check("timeGetTime is kernel32's", m.AllocationBase == (void *)kernel32);
    check("winmm is still not loaded", !GetModuleHandleA("winmm.dll"));
    DWORD first = time(), second = time();
    check("timeGetTime", second - first < 60000);
    UINT caps[2] = {0, 0};
    check("timeGetDevCaps", ((Caps)(void *)GetProcAddress(kernel32, "timeGetDevCaps"))(caps, sizeof caps) == 0);
    check("  its period", caps[0] == 1);
    check("timeBeginPeriod", ((Period)(void *)GetProcAddress(kernel32, "timeBeginPeriod"))(1) == 0);
    check("timeEndPeriod", ((Period)(void *)GetProcAddress(kernel32, "timeEndPeriod"))(1) == 0);
    UINT when[3] = {1, 0, 0};
    check("timeGetSystemTime",
          ((Caps)(void *)GetProcAddress(kernel32, "timeGetSystemTime"))(when, sizeof when) == 0 && when[0] == 1);
    STARTUPINFOA startup = {sizeof startup};
    PROCESS_INFORMATION out;
    AsUser as_user = (AsUser)(void *)GetProcAddress(kernel32, "CreateProcessAsUserA");
    BOOL made = as_user(NULL, "C:\\no\\such.exe", NULL, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &out);
    check("CreateProcessAsUserA", !made && GetLastError() == ERROR_PATH_NOT_FOUND);
    return failed;
}
