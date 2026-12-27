// level: crt
// link: ntdll
//
// M11, D1277: activation contexts in a program's own frames
// (RtlActivateActivationContextUnsafeFast), whether a context is active, and
// the information about the active one.

#include "m11_b_p04.h"

// RTL_CALLER_ALLOCATED_ACTIVATION_CONTEXT_STACK_FRAME_EXTENDED.
typedef struct {
    SIZE_T Size;
    ULONG Format;
    void *Previous, *Context;
    ULONG Flags;
    void *Extra[4];
} Own;
__declspec(dllimport) void __fastcall RtlActivateActivationContextUnsafeFast(Own *, void *);
__declspec(dllimport) void __fastcall RtlDeactivateActivationContextUnsafeFast(Own *);
NT(BOOLEAN) RtlIsActivationContextActive(void *);
NTP(RtlQueryInformationActiveActivationContext, ULONG, void *, SIZE_T, SIZE_T *);

static HANDLE outer, inner;

static void state(const char *when) {
    HANDLE now;
    GetCurrentActCtx(&now);
    if (now)
        ReleaseActCtx(now);
    printf("%s: %s, active %d %d %d\n", when, now == outer ? "outer" : now == inner ? "inner" : now ? "another" : "none",
           RtlIsActivationContextActive(outer), RtlIsActivationContextActive(inner), RtlIsActivationContextActive(NULL));
}

int main(void) {
    char path[MAX_PATH];
    GetTempPathA(MAX_PATH, path);
    strcat(path, "p04_contexts.manifest");
    FILE *f = fopen(path, "wb");
    fputs("<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'/>", f);
    fclose(f);
    ACTCTXA a = {.cbSize = sizeof a, .lpSource = path};
    outer = CreateActCtxA(&a), inner = CreateActCtxA(&a);
    DeleteFileA(path);
    printf("made: %d\n", outer != INVALID_HANDLE_VALUE && inner != INVALID_HANDLE_VALUE);
    state("at first");

    Own one = {.Size = sizeof one, .Format = 1}, two = {.Size = sizeof two, .Format = 1};
    RtlActivateActivationContextUnsafeFast(&one, outer);
    state("one");
    printf("frame: %d %d\n", !one.Previous, one.Context == outer);
    RtlActivateActivationContextUnsafeFast(&two, inner);
    state("two");
    printf("below: %d\n", two.Previous == &one.Previous);
    RtlDeactivateActivationContextUnsafeFast(&two);
    state("one again");
    ULONG_PTR cookie;
    ActivateActCtx(inner, &cookie);
    state("pushed on it");
    RtlActivateActivationContextUnsafeFast(&two, NULL);
    state("NULL on it");
    RtlDeactivateActivationContextUnsafeFast(&two);
    DeactivateActCtx(0, cookie);

    IMPORT(RtlQueryInformationActiveActivationContext);
    ACTIVATION_CONTEXT_BASIC_INFORMATION info = {0};
    SIZE_T n = 0;
    printf("query: %lx", RtlQueryInformationActiveActivationContext(1, &info, sizeof info, &n));
    printf(" %d %d\n", info.hActCtx == outer, n == sizeof info);
    if (info.hActCtx)
        ReleaseActCtx(info.hActCtx);
    RtlDeactivateActivationContextUnsafeFast(&one);
    state("at last");
    return 0;
}
