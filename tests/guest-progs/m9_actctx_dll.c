// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
// M9 Task 20, D685: m9_actctx_probe's observer of DLL_THREAD_ATTACH. For
// each thread that attaches, DllMain records the context GetCurrentActCtx
// answers there (the handle, its result and error). The probe loads it from
// its own directory and asks for a thread's record with actctx_dll_seen.
#include "k32.h"

#define SLOTS 64

static volatile LONG used;
static DWORD tids[SLOTS];
static HANDLE handles[SLOTS];
static BOOL oks[SLOTS];
static DWORD errs[SLOTS];
static volatile LONG done[SLOTS];

/// The record of thread `tid`'s DLL_THREAD_ATTACH: TRUE with the handle,
/// GetCurrentActCtx's result and its error, FALSE when it has none.
__declspec(dllexport) BOOL actctx_dll_seen(DWORD tid, HANDLE *h, BOOL *ok, DWORD *err) {
    LONG n = used < SLOTS ? used : SLOTS;
    for (LONG i = 0; i < n; i++) {
        if (done[i] && tids[i] == tid) {
            *h = handles[i];
            *ok = oks[i];
            *err = errs[i];
            return TRUE;
        }
    }
    return FALSE;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (reason != DLL_THREAD_ATTACH)
        return TRUE;
    LONG i = InterlockedIncrement(&used) - 1;
    if (i >= SLOTS)
        return TRUE;
    HANDLE h = (HANDLE)1;
    SetLastError(0);
    BOOL ok = GetCurrentActCtx(&h);
    errs[i] = GetLastError();
    oks[i] = ok;
    handles[i] = h;
    if (ok && h)
        ReleaseActCtx(h);
    tids[i] = GetCurrentThreadId();
    InterlockedExchange(&done[i], 1);
    return TRUE;
}
