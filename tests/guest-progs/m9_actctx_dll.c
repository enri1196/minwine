// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
// M9 Task 20, D685: m9_actctx_probe's observer of DLL_THREAD_ATTACH. For
// each thread that attaches, DllMain records the context GetCurrentActCtx
// answers there (the handle, its result and error). The probe loads it from
// its own directory and asks for a thread's record with actctx_dll_seen.
// D686: DllMain also records the thread's activation stack as it is there
// (TEB.ActivationContextStackPointer at 0x2C8, x64): whether there is a
// stack and an active frame, the frame's context and Flags, how many frames
// there are, and the stack's Flags and next cookie sequence
// (actctx_dll_stack).
#include "k32.h"

#define SLOTS 64

static volatile LONG used;
static DWORD tids[SLOTS];
static HANDLE handles[SLOTS];
static BOOL oks[SLOTS];
static DWORD errs[SLOTS];
static volatile LONG done[SLOTS];
static LONG st_null[SLOTS], fr_null[SLOTS], depth[SLOTS];
static HANDLE fr_ctx[SLOTS];
static DWORD fr_flags[SLOTS], st_flags[SLOTS], st_seq[SLOTS];

static void read_stack(LONG i) {
    unsigned char *teb = (unsigned char *)__readgsqword(0x30);
    unsigned char *st = *(unsigned char **)(teb + 0x2C8);
    st_null[i] = st == 0;
    fr_null[i] = 1;
    if (!st)
        return;
    st_flags[i] = *(DWORD *)(st + 0x18);
    st_seq[i] = *(DWORD *)(st + 0x1C);
    unsigned char *f = *(unsigned char **)st;
    fr_null[i] = f == 0;
    if (f) {
        fr_ctx[i] = *(HANDLE *)(f + 8);
        fr_flags[i] = *(DWORD *)(f + 0x10);
    }
    LONG n = 0;
    for (; f && n < 16; n++)
        f = *(unsigned char **)f;
    depth[i] = n;
}

/// The stack thread `tid` had in its DLL_THREAD_ATTACH: FALSE when it has
/// no record. v: stack null, frame null, depth, frame Flags, stack Flags,
/// next cookie sequence; *ctx the active frame's context.
__declspec(dllexport) BOOL actctx_dll_stack(DWORD tid, LONG *v, HANDLE *ctx) {
    LONG n = used < SLOTS ? used : SLOTS;
    for (LONG i = 0; i < n; i++) {
        if (done[i] && tids[i] == tid) {
            v[0] = st_null[i];
            v[1] = fr_null[i];
            v[2] = depth[i];
            v[3] = (LONG)fr_flags[i];
            v[4] = (LONG)st_flags[i];
            v[5] = (LONG)st_seq[i];
            *ctx = fr_ctx[i];
            return TRUE;
        }
    }
    return FALSE;
}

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
    read_stack(i);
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
