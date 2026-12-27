// level: kernel32-only
// cflags: -fno-builtin
//
// Unloading vcruntime140.dll while a thread that used it still runs (D1460).
// The DLL keeps a block for each thread that asks for its exception state, and
// a callback of its own frees that block when the thread ends. FreeLibrary must
// take the callback back with the block, or the thread's end calls into memory
// that is no longer mapped. Checked by the program itself (D49): each line is
// `label yes|no`, and the exit code is the number of `no` lines.
//
//   thread      it has a block, the DLL goes, it ends
//   slots       the process has as many fiber-local slots after 64 loads and
//               unloads as before them
//   again       the DLL loaded once more works, in a new thread too

typedef unsigned long DWORD;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) int __stdcall FreeLibrary(HANDLE);
__declspec(dllimport) HANDLE __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, __SIZE_TYPE__, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);
__declspec(dllimport) DWORD __stdcall FlsAlloc(void(__stdcall *)(void *));
__declspec(dllimport) int __stdcall FlsFree(DWORD);

#define VCRT "vcruntime140.dll"
#define NO_SLOT 0xFFFFFFFFul

typedef void **(__cdecl *Current)(void);

static int failures;

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void check(const char *label, int ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}

static HANDLE used, gone;

/// Ask the DLL for this thread's exception state; whether there is some, and
/// none is current.
static int ask(void) {
    HANDLE dll = GetModuleHandleA(VCRT);
    Current current = dll ? (Current)GetProcAddress(dll, "__current_exception") : 0;
    void **slot = current ? current() : 0;
    return slot && *slot == 0;
}

static DWORD __stdcall outlives(void *arg) {
    (void)arg;
    int ok = ask();
    SetEvent(used);
    WaitForSingleObject(gone, 0xFFFFFFFF);
    return ok ? 7 : 8;
}

static DWORD __stdcall asks(void *arg) {
    (void)arg;
    return ask() ? 7 : 8;
}

static int joined(HANDLE thread) {
    DWORD code = 0;
    int ok = thread && WaitForSingleObject(thread, 0xFFFFFFFF) == 0 && GetExitCodeThread(thread, &code) && code == 7;
    if (thread)
        CloseHandle(thread);
    return ok;
}

/// How many fiber-local slots the process can still get.
static int free_slots(void) {
    static DWORD slots[8192];
    int n = 0;
    while (n < 8192 && (slots[n] = FlsAlloc(0)) != NO_SLOT)
        n++;
    for (int i = 0; i < n; i++)
        FlsFree(slots[i]);
    return n;
}

void entry(void) {
    // vcruntime140 imports it on some systems; it stays, as in any program.
    check("ucrtbase.dll loaded", LoadLibraryA("ucrtbase.dll") != 0);
    check("vcruntime140.dll not loaded yet", GetModuleHandleA(VCRT) == 0);

    HANDLE dll = LoadLibraryA(VCRT);
    check("vcruntime140.dll loaded", dll != 0);
    used = CreateEventA(0, 1, 0, 0);
    gone = CreateEventA(0, 1, 0, 0);
    HANDLE thread = CreateThread(0, 0, outlives, 0, 0, 0);
    WaitForSingleObject(used, 0xFFFFFFFF);
    check("main thread asked", ask());
    check("vcruntime140.dll freed", FreeLibrary(dll) && GetModuleHandleA(VCRT) == 0);
    SetEvent(gone);
    check("a thread that used it ended after that", joined(thread));

    int before = free_slots(), loads = 0;
    for (int i = 0; i < 64; i++) {
        dll = LoadLibraryA(VCRT);
        loads += dll && ask() && FreeLibrary(dll) && GetModuleHandleA(VCRT) == 0;
    }
    check("loaded and freed 64 times", loads == 64);
    check("no fiber-local slot is lost", before > 0 && free_slots() == before);

    dll = LoadLibraryA(VCRT);
    check("loaded once more", dll && ask());
    check("and it works in a new thread", joined(CreateThread(0, 0, asks, 0, 0, 0)));
    out("done\n");
    ExitProcess((unsigned)failures);
}
