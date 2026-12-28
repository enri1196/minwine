// level: crt
// cflags: -fms-extensions
//
// M11, D1426: what Windows does where m11_ntdll_state does not say it. Prints
// answers, no addresses and no paths.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
NT(ULONG, RtlGetCurrentDirectory_U, ULONG, WCHAR *);
NT(ULONG, RtlGetFullPathName_U, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(LONG, RtlSetCurrentDirectory_U, STRING16 *);
NT(LONG, RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlQueryEnvironmentVariable_U, void *, STRING16 *, STRING16 *);
NT(LONG, RtlExpandEnvironmentStrings_U, void *, STRING16 *, STRING16 *, ULONG *);
NT(LONG, RtlExpandEnvironmentStrings, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlSetEnvironmentVariable, void **, STRING16 *, STRING16 *);
NT(LONG, RtlCreateEnvironment, BOOLEAN, void **);
NT(LONG, RtlCreateProcessParametersEx, void **, STRING16 *, STRING16 *, STRING16 *, STRING16 *, void *, STRING16 *,
   STRING16 *, STRING16 *, STRING16 *, ULONG);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(LONG, LdrAddDllDirectory, STRING16 *, void **);
NT(LONG, RtlEnumProcessHeaps, LONG(NTAPI *)(void *, void *), void *);
NT(BOOLEAN, RtlValidateProcessHeaps, void);
NT(ULONG, RtlTryAcquirePebLock, void);
NT(void, RtlReleasePebLock, void);
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, WCHAR *text) {
    s->Buffer = text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

/// What a call answers: a status or number, or the exception it raises.
#define SEE(what, call)                                                         \
    do {                                                                        \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(call));                                              \
        if (raised) printf("observe %s: raises %#lx\n", what, raised);          \
        else printf("observe %s: %#lx\n", what, r_);                            \
    } while (0)

static WCHAR variable[] = L"m11state";

static void faults_seen(void) {
    GET(RtlGetCurrentDirectory_U); GET(RtlGetFullPathName_U); GET(RtlSetCurrentDirectory_U);
    GET(RtlQueryEnvironmentVariable); GET(RtlQueryEnvironmentVariable_U);
    GET(RtlExpandEnvironmentStrings_U); GET(RtlExpandEnvironmentStrings);
    GET(RtlSetEnvironmentVariable); GET(RtlCreateEnvironment); GET(RtlCreateProcessParametersEx);
    GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(LdrAddDllDirectory);
    void *bad = no_page(), *made = NULL;
    WCHAR value[64], path[] = L"C:\\Windows", text[] = L"%m11state%";
    SIZE_T n = 0;
    ULONG un = 0;
    STRING16 name, v = {0, 128, value}, bad_text = {8, 16, bad}, image, source;
    set(&name, variable), set(&image, path), set(&source, text);
    SetEnvironmentVariableW(variable, L"value");
    SEE("RtlGetCurrentDirectory_U buffer", RtlGetCurrentDirectory_U(400, bad));
    SEE("RtlGetFullPathName_U name", RtlGetFullPathName_U(bad, 128, value, NULL));
    SEE("RtlGetFullPathName_U buffer", RtlGetFullPathName_U(path, 128, bad, NULL));
    SEE("RtlGetFullPathName_U part", RtlGetFullPathName_U(path, 128, value, bad));
    SEE("RtlSetCurrentDirectory_U string", RtlSetCurrentDirectory_U(bad));
    SEE("RtlSetCurrentDirectory_U text", RtlSetCurrentDirectory_U(&bad_text));
    SEE("RtlQueryEnvironmentVariable name", RtlQueryEnvironmentVariable(NULL, bad, 8, value, 64, &n));
    SEE("RtlQueryEnvironmentVariable value", RtlQueryEnvironmentVariable(NULL, variable, 8, bad, 64, &n));
    SEE("RtlQueryEnvironmentVariable length", RtlQueryEnvironmentVariable(NULL, variable, 8, value, 64, bad));
    SEE("RtlQueryEnvironmentVariable no length", RtlQueryEnvironmentVariable(NULL, variable, 8, value, 64, NULL));
    SEE("RtlQueryEnvironmentVariable block", RtlQueryEnvironmentVariable(bad, variable, 8, value, 64, &n));
    SEE("RtlQueryEnvironmentVariable_U name", RtlQueryEnvironmentVariable_U(NULL, bad, &v));
    SEE("RtlQueryEnvironmentVariable_U name text", RtlQueryEnvironmentVariable_U(NULL, &bad_text, &v));
    SEE("RtlQueryEnvironmentVariable_U value", RtlQueryEnvironmentVariable_U(NULL, &name, bad));
    SEE("RtlQueryEnvironmentVariable_U value text", RtlQueryEnvironmentVariable_U(NULL, &name, &bad_text));
    SEE("RtlExpandEnvironmentStrings source", RtlExpandEnvironmentStrings(NULL, bad, 8, value, 64, &n));
    SEE("RtlExpandEnvironmentStrings target", RtlExpandEnvironmentStrings(NULL, text, 10, bad, 64, &n));
    SEE("RtlExpandEnvironmentStrings length", RtlExpandEnvironmentStrings(NULL, text, 10, value, 64, bad));
    SEE("RtlExpandEnvironmentStrings_U source", RtlExpandEnvironmentStrings_U(NULL, bad, &v, &un));
    SEE("RtlExpandEnvironmentStrings_U target", RtlExpandEnvironmentStrings_U(NULL, &source, bad, &un));
    SEE("RtlExpandEnvironmentStrings_U target text", RtlExpandEnvironmentStrings_U(NULL, &source, &bad_text, &un));
    SEE("RtlExpandEnvironmentStrings_U length", RtlExpandEnvironmentStrings_U(NULL, &source, &v, bad));
    SEE("RtlSetEnvironmentVariable name", RtlSetEnvironmentVariable(NULL, bad, &v));
    SEE("RtlSetEnvironmentVariable name text", RtlSetEnvironmentVariable(NULL, &bad_text, &v));
    SEE("RtlSetEnvironmentVariable value", RtlSetEnvironmentVariable(NULL, &name, bad));
    SEE("RtlSetEnvironmentVariable value text", RtlSetEnvironmentVariable(NULL, &name, &bad_text));
    SEE("RtlSetEnvironmentVariable block", RtlSetEnvironmentVariable(bad, &name, &v));
    SEE("RtlCreateEnvironment out", RtlCreateEnvironment(TRUE, bad));
    SEE("RtlCreateProcessParametersEx out", RtlCreateProcessParametersEx(bad, &image, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0));
    SEE("RtlCreateProcessParametersEx image", RtlCreateProcessParametersEx(&made, bad, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0));
    SEE("RtlCreateProcessParametersEx image text", RtlCreateProcessParametersEx(&made, &bad_text, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0));
    SEE("RtlDosPathNameToNtPathName_U out", RtlDosPathNameToNtPathName_U_WithStatus(path, bad, NULL, NULL));
    SEE("LdrAddDllDirectory cookie", LdrAddDllDirectory(&image, bad));
    GetEnvironmentVariableW(variable, value, 64);
    printf("observe the variable afterwards: %s\n", wcscmp(value, L"value") ? "changed" : "as it was");
}

// ------------------------------------------------------- the heaps

static HANDLE begun, go_on, ours;

static DWORD WINAPI makes_heap(void *unused) {
    (void)unused;
    return !HeapCreate(0, 0, 0);
}

static DWORD WINAPI ends_heap(void *h) { return !HeapDestroy(h); }

static LONG NTAPI in_callback(void *heap, void *parameter) {
    static BOOL asked;
    (void)heap, (void)parameter;
    if (asked) return 0;
    asked = TRUE;
    GET(RtlTryAcquirePebLock);
    GET(RtlReleasePebLock);
    HANDLE a = start(makes_heap, NULL), b = start(ends_heap, ours);
    printf("observe another thread makes a heap during the callback: %d\n", ends(a, 2000));
    printf("observe another thread ends a heap during the callback: %d\n", ends(b, 2000));
    if (RtlTryAcquirePebLock()) RtlReleasePebLock(), printf("observe the callback can take the PEB's lock\n");
    return 0;
}

static void enumerates(void) {
    GET(RtlEnumProcessHeaps);
    ours = HeapCreate(0, 0, 0);
    printf("observe RtlEnumProcessHeaps: %#lx\n", RtlEnumProcessHeaps(in_callback, NULL));
}

static DWORD WINAPI holds(void *h) {
    HeapLock(h);
    SetEvent(begun);
    WaitForSingleObject(go_on, 20000);
    HeapUnlock(h);
    return 0;
}

static DWORD WINAPI validates(void *unused) {
    GET(RtlValidateProcessHeaps);
    (void)unused;
    return RtlValidateProcessHeaps();
}

/// Validation while another thread holds a heap, and a third one makes and ends
/// heaps meanwhile.
static void validates_locked(void) {
    begun = event(TRUE), go_on = event(TRUE);
    HANDLE h = HeapCreate(0, 0, 0), t = start(holds, h);
    ours = HeapCreate(0, 0, 0);
    WaitForSingleObject(begun, 5000);
    HANDLE v = start(validates, NULL);
    printf("observe RtlValidateProcessHeaps ends while a heap is held: %d\n", ends(v, 2000));
    HANDLE a = start(makes_heap, NULL), b = start(ends_heap, ours);
    printf("observe a heap can be made meanwhile: %d\n", ends(a, 2000));
    printf("observe a heap can be ended meanwhile: %d\n", ends(b, 2000));
    SetEvent(go_on);
    DWORD r = 9;
    ends(v, 10000), GetExitCodeThread(v, &r);
    printf("observe it answers then: %lu\n", r);
    ends(t, 5000);
}

/// A heap that its own thread ends while it holds it.
static void ends_held(void) {
    HANDLE h = HeapCreate(0, 0, 0);
    HeapLock(h);
    SEE("HeapDestroy of a heap the caller holds", HeapDestroy(h));
}

static void counts(void) {
    int made = 0;
    DWORD before = GetProcessHeaps(0, NULL);
    for (int i = 0; i < 1000; i++) made += HeapCreate(0, 0, 0) != NULL;
    printf("observe 1000 heaps: %d made, %lu listed\n", made, GetProcessHeaps(0, NULL) - before);
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"faults", faults_seen, FALSE},
        {"enumerate", enumerates, FALSE},
        {"validate-locked", validates_locked, FALSE},
        {"ends-held", ends_held, FALSE},
        {"count", counts, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
