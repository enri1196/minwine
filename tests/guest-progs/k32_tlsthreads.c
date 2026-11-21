// level: kernel32-only
// link: k32_tlsthr k32_nothr
// cflags: -ffreestanding -fno-builtin
//
// M6 exit criterion: TLS and DLL_THREAD_ATTACH, run 1000 times in a row
// under both gateways. Static TLS in an imported DLL and in the exe, one
// copy per thread from the template; DllMain's thread notifications, in
// and out, and DisableThreadLibraryCalls; TlsFree clearing the slot in
// every thread; FLS callbacks when a thread ends; and a TLS DLL loaded
// while threads run, which gets a block in each of them but no
// DLL_THREAD_ATTACH for them.

#include "k32.h"

__declspec(dllimport) int tlsthr_get(void);
__declspec(dllimport) void tlsthr_set(int v);
__declspec(dllimport) LONG tlsthr_calls(DWORD reason);
__declspec(dllimport) BOOL nothr_disable(void);
__declspec(dllimport) LONG nothr_attaches(void);
__declspec(dllimport) LONG nothr_detaches(void);

#define WORKERS 8

static __thread int own = 5;

K32_TLS_DIRECTORY(0);

static DWORD WINAPI isolated(LPVOID p) {
    int me = (int)(ULONG_PTR)p;
    int ok = tlsthr_get() == 42 && own == 5;
    tlsthr_set(1000 + me);
    own = me;
    Sleep(5);
    ok = ok && tlsthr_get() == 1000 + me && own == me;
    return ok;
}

static HANDLE ev_set, ev_freed;
static DWORD slot;

static DWORD WINAPI slot_user(LPVOID p) {
    (void)p;
    TlsSetValue(slot, (LPVOID)0x55);
    SetEvent(ev_set);
    WaitForSingleObject(ev_freed, INFINITE);
    // The slot was freed and allocated again meanwhile: it reads 0 here.
    return (DWORD)(ULONG_PTR)TlsGetValue(slot);
}

static volatile LONG fls_calls;
static volatile LONG_PTR fls_sum;

static void WINAPI fls_callback(PVOID v) {
    InterlockedIncrement(&fls_calls);
    InterlockedAdd64((LONG64 *)&fls_sum, (LONG_PTR)v);
}

static DWORD fls;

static DWORD WINAPI fls_user(LPVOID p) {
    FlsSetValue(fls, p);
    return 0;
}

static HANDLE ev_loaded;
static int (*dyn_get)(void);

static DWORD WINAPI late_user(LPVOID p) {
    (void)p;
    WaitForSingleObject(ev_loaded, INFINITE);
    int a = dyn_get();
    int b = dyn_get();
    return a * 100 + b;
}

static DWORD run(LPTHREAD_START_ROUTINE f, LPVOID arg) {
    HANDLE t = CreateThread(0, 0, f, arg, 0, 0);
    WaitForSingleObject(t, INFINITE);
    DWORD code;
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

void entry(void) {
    show("process attach", tlsthr_calls(DLL_PROCESS_ATTACH));
    show("thread attach before", tlsthr_calls(DLL_THREAD_ATTACH));
    show("main sees template", tlsthr_get());
    tlsthr_set(9);

    HANDLE t[WORKERS];
    for (int i = 0; i < WORKERS; i++)
        t[i] = CreateThread(0, 0, isolated, (LPVOID)(ULONG_PTR)i, 0, 0);
    WaitForMultipleObjects(WORKERS, t, TRUE, INFINITE);
    int ok = 0;
    for (int i = 0; i < WORKERS; i++) {
        DWORD code;
        GetExitCodeThread(t[i], &code);
        ok += code == 1;
        CloseHandle(t[i]);
    }
    show("isolated threads", ok);
    show("main kept its value", tlsthr_get());
    show("exe tls kept", own);
    show("thread attach", tlsthr_calls(DLL_THREAD_ATTACH));
    show("thread detach", tlsthr_calls(DLL_THREAD_DETACH));
    show("nothr attach", nothr_attaches());
    show("nothr detach", nothr_detaches());
    check("disable", nothr_disable());
    run(isolated, 0);
    show("nothr attach after disable", nothr_attaches());
    show("tlsthr still notified", tlsthr_calls(DLL_THREAD_ATTACH));

    slot = TlsAlloc();
    ev_set = CreateEventA(0, FALSE, FALSE, 0);
    ev_freed = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE u = CreateThread(0, 0, slot_user, 0, 0, 0);
    WaitForSingleObject(ev_set, INFINITE);
    check("free", TlsFree(slot));
    check("same slot again", TlsAlloc() == slot);
    SetEvent(ev_freed);
    WaitForSingleObject(u, INFINITE);
    DWORD seen;
    GetExitCodeThread(u, &seen);
    show("other thread's slot after free", seen);
    CloseHandle(u);
    TlsFree(slot);

    fls = FlsAlloc(fls_callback);
    check("fls alloc", fls != FLS_OUT_OF_INDEXES);
    run(fls_user, (LPVOID)0x10);
    run(fls_user, (LPVOID)0x20);
    run(fls_user, 0);
    show("fls callbacks at thread exit", fls_calls);
    show("fls sum", fls_sum);
    FlsSetValue(fls, (LPVOID)0x100);
    check("fls free", FlsFree(fls));
    show("fls callbacks after free", fls_calls);
    show("fls sum after free", fls_sum);

    // A callback at an odd address, as an MSVC incremental-linking thunk
    // is (5 bytes each): movabs rax, fls_callback; jmp rax, at page + 1.
    unsigned char *page = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    check("thunk page", page != 0);
    unsigned char *thunk = page + 1;
    ULONG_PTR target = (ULONG_PTR)fls_callback;
    thunk[0] = 0x48;
    thunk[1] = 0xB8;
    for (int i = 0; i < 8; i++)
        thunk[2 + i] = (unsigned char)(target >> (8 * i));
    thunk[10] = 0xFF;
    thunk[11] = 0xE0;
    fls = FlsAlloc((PFLS_CALLBACK_FUNCTION)thunk);
    check("odd fls alloc", fls != FLS_OUT_OF_INDEXES);
    run(fls_user, (LPVOID)0x1000);
    show("odd fls callbacks at thread exit", fls_calls);
    show("odd fls sum", fls_sum);
    FlsSetValue(fls, (LPVOID)0x2000);
    check("odd fls free", FlsFree(fls));
    show("odd fls callbacks after free", fls_calls);
    show("odd fls sum after free", fls_sum);

    ev_loaded = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE late = CreateThread(0, 0, late_user, 0, 0, 0);
    Sleep(10);
    HMODULE dyn = LoadLibraryA("k32_tlsdyn.dll");
    check("dynamic tls load", dyn != 0);
    dyn_get = (int (*)(void))GetProcAddress(dyn, "tlsdyn_get");
    LONG (*dyn_attaches)(void) = (LONG (*)(void))GetProcAddress(dyn, "tlsdyn_attaches");
    show("main dynamic tls", dyn_get());
    SetEvent(ev_loaded);
    WaitForSingleObject(late, INFINITE);
    GetExitCodeThread(late, &seen);
    show("running thread's dynamic tls", seen);
    CloseHandle(late);
    show("dynamic attaches for running threads", dyn_attaches());
    show("new thread's dynamic tls", run(late_user, 0));
    show("dynamic attaches after", dyn_attaches());
    check("unload", FreeLibrary(dyn));
    ExitProcess(0);
}
