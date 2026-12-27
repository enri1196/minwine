// level: crt
// link: tbs ntdsapi
//
// M11, D1420 and D1422, self-checking (D49, oracle = no):
// bcryptprimitives.dll, bcrypt.dll, ntdsapi.dll and tbs.dll when the program's memory or handles change while a
// call runs. A page that the call touches has no access or no memory yet, so
// that the program's handler runs in the middle of the call, on every run, and
// changes there what another thread could have changed.
//
//   prng.*  ProcessPrng: a write that the handler lets go on fills the buffer;
//           one that it does not is the access violation of a write, with its
//           address
//   gen.*   BCryptGenRandom the same (that Windows' call goes on is inferred)
//   spn.*   a name that changes while DsGetSpnA reads the names; DsMakeSpnA
//           whose result goes over one of its arguments (inferred: no page
//           says that they may overlap)
//   tbs.*   with a TPM: a context closed while a call uses it. The call
//           answers as if one of the two had come first: the TPM's answer, or
//           TBS_E_INVALID_CONTEXT, and no failed device (inferred). The only
//           command sent is TPM2_GetRandom.
#define _WIN32_WINNT 0x0A00
#define NTDDI_VERSION 0x0A000000
#include <windows.h>
#include <tbs.h>
#include <ntdsapi.h>
#include <stdio.h>
#include <string.h>

// llvm-mingw's winerror.h has not all of them.
#ifndef TBS_E_INVALID_CONTEXT
#define TBS_E_INVALID_CONTEXT 0x80284004u
#endif

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// A page without access until its fault, which `act` answers; and how many
/// faults came.
static BYTE *page;
static void (*act)(void);
static int faults;
static ULONG_PTR kind, where;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    DWORD code = e->ExceptionRecord->ExceptionCode;
    // A second fault must not come here for ever.
    if (code != STATUS_ACCESS_VIOLATION || !act || faults++) return EXCEPTION_CONTINUE_SEARCH;
    if (e->ExceptionRecord->NumberParameters >= 2) {
        kind = e->ExceptionRecord->ExceptionInformation[0];
        where = e->ExceptionRecord->ExceptionInformation[1];
    }
    DWORD old;
    VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    act();
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void arm(void (*what)(void)) {
    DWORD old;
    faults = 0, kind = where = 99, act = what;
    VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
}

static void nothing(void) {}

static int filled(const BYTE *p, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (p[i]) return 1;
    return 0;
}

// ------------------------------------------------ ProcessPrng, BCryptGenRandom

typedef BOOL(WINAPI *Prng)(PBYTE, SIZE_T);
typedef LONG(WINAPI *Gen)(void *, PUCHAR, ULONG, ULONG);
static Prng prng;
static Gen gen;
static BYTE *reserved;
static SIZE_T committed;

static void commit(void) {
    VirtualAlloc(reserved + committed, 4096, MEM_COMMIT, PAGE_READWRITE);
}

/// Load the function that `name` stands for.
static int random_load(const char *name) {
    if (!strcmp(name, "prng"))
        prng = (Prng)(void *)GetProcAddress(LoadLibraryA("bcryptprimitives.dll"), "ProcessPrng");
    else
        gen = (Gen)(void *)GetProcAddress(LoadLibraryA("bcrypt.dll"), "BCryptGenRandom");
    return prng || gen;
}

static int random_bytes(BYTE *p, ULONG n) {
    const ULONG SYSTEM_PREFERRED_RNG = 2;
    return prng ? prng(p, n) != 0 : gen(NULL, p, n, SYSTEM_PREFERRED_RNG) == 0;
}

static BYTE *readonly;

/// Not a repair: the page becomes writable, and `where` says what was written.
static void allow(void) {
    DWORD old;
    VirtualProtect(readonly, 4096, PAGE_READWRITE, &old);
}

static const char *group;

static void random_check(int ok, const char *what) {
    char name[64];
    snprintf(name, sizeof name, "%s.%s", group, what);
    check(ok, name);
}

/// The last filter of a process whose program handles nothing.
static LONG WINAPI last_filter(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    ULONG_PTR at = (ULONG_PTR)readonly;
    int whole = r->ExceptionCode == (DWORD)STATUS_ACCESS_VIOLATION && r->NumberParameters == 2 &&
                r->ExceptionInformation[0] == 1 && r->ExceptionInformation[1] >= at + 100 &&
                r->ExceptionInformation[1] < at + 164;
    ExitProcess(whole ? 77 : 78);
}

/// In a process of its own: nobody repairs the page. `filter`: the last filter
/// looks at the exception.
static void random_unhandled(const char *name, int filter) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (!random_load(name)) return;
    readonly = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READONLY);
    if (filter) SetUnhandledExceptionFilter(last_filter);
    random_bytes(readonly + 100, 64);
}

static DWORD child(const char *how) {
    char self[MAX_PATH], line[MAX_PATH + 64];
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line, sizeof line, "\"%s\" %s %s", self, how, group);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 1;
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

/// The most one request to the random device serves (D576).
#define REQUEST ((SIZE_T)64 << 20)

static void random_tests(const char *name) {
    group = name;
    prng = NULL, gen = NULL;
    random_check(random_load(name), "export");
    if (!prng && !gen) return;
    random_check(child("unhandled") == (DWORD)STATUS_ACCESS_VIOLATION, "unhandled.exit-code");
    random_check(child("filtered") == 77, "unhandled.write-and-address");

    readonly = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READONLY);
    faults = 0, kind = where = 99, act = allow;
    int r = random_bytes(readonly + 100, 64);
    act = NULL;
    random_check(r && faults == 1, "read-only-once");
    random_check(kind == 1 && where >= (ULONG_PTR)readonly + 100 && where < (ULONG_PTR)readonly + 164, "read-only-address");
    random_check(filled(readonly + 100, 64) && !filled(readonly, 100) && !filled(readonly + 164, 4096 - 164), "read-only-filled");

    // Memory that the handler commits at the first touch.
    reserved = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_READWRITE);
    committed = 4096;
    VirtualAlloc(reserved, committed, MEM_COMMIT, PAGE_READWRITE);
    faults = 0, act = commit;
    r = random_bytes(reserved + 4096 - 64, 128);
    act = NULL;
    random_check(r && faults == 1, "committed-once");
    random_check(filled(reserved + 4096 - 64, 64) && filled(reserved + 4096, 64), "committed-filled");

    memset(page, 0, 4096);
    arm(nothing);
    r = random_bytes(page, 4096);
    act = NULL;
    random_check(r && faults == 1, "no-access-once");
    random_check(filled(page, 64) && filled(page + 4032, 64), "no-access-filled");

    // More than one request, of which the second meets the missing page.
    reserved = VirtualAlloc(NULL, REQUEST + 12288, MEM_RESERVE, PAGE_READWRITE);
    committed = REQUEST + 4096;
    if (!reserved || !VirtualAlloc(reserved, committed, MEM_COMMIT, PAGE_READWRITE)) {
        random_check(0, "later-request.memory");
        return;
    }
    faults = 0, kind = where = 99, act = commit;
    r = random_bytes(reserved, REQUEST + 4096 + 100);
    act = NULL;
    random_check(r && faults == 1, "later-request-once");
    random_check(kind == 1 && where >= (ULONG_PTR)reserved + committed && where < (ULONG_PTR)reserved + committed + 100,
                 "later-request-address");
    random_check(filled(reserved, 64) && filled(reserved + REQUEST - 64, 64) && filled(reserved + REQUEST, 64) &&
                     filled(reserved + committed, 100) && !filled(reserved + committed + 100, 4096 - 100),
                 "later-request-filled");
    VirtualFree(reserved, 0, MEM_RELEASE);
}

// ---------------------------------------------------------------- ntdsapi

static LPCSTR *names;
static char longer[6000];

static void rename_first(void) {
    names[0] = longer;
}

static void spn_tests(void) {
    memset(longer, 'x', sizeof longer - 1);
    // The second name is on the page without access: the first has been measured
    // when the handler puts another in its place.
    LPCSTR two[2] = {"a", (LPCSTR)page};
    names = two;
    strcpy((char *)page, "b.example");
    DWORD count = 0;
    LPSTR *spns = NULL;
    arm(rename_first);
    DWORD r = DsGetSpnA(DS_SPN_SERVICE, "http", "svc", 0, 2, names, NULL, &count, &spns);
    act = NULL;
    check(r == ERROR_SUCCESS && count == 2 && faults == 1, "spn.changed.result");
    if (r != ERROR_SUCCESS || count != 2) return;
    // Where the strings are is Windows' own affair: it has them elsewhere than in
    // the array's block (native run L1). What a program sees is the names, as they
    // were when they were measured, and a heap that is whole.
    int whole = HeapValidate(GetProcessHeap(), 0, NULL);
    check(whole, "spn.changed.heap-is-whole");
    check(!strcmp(spns[0], "http/a/svc"), "spn.changed.first");
    check(!strcmp(spns[1], "http/b.example/svc"), "spn.changed.second");
    if (whole) DsFreeSpnArrayA(count, spns);

    char both[64] = "server";
    DWORD len = sizeof both;
    r = DsMakeSpnA("Host", both, NULL, 0, NULL, &len, both);
    check(r == ERROR_SUCCESS && len == 12 && !strcmp(both, "Host/server"), "spn.overlap.name");
    strcpy(both, "Host");
    len = sizeof both;
    r = DsMakeSpnA(both, "server", "instance", 80, NULL, &len, both);
    check(r == ERROR_SUCCESS && len == 24 && !strcmp(both, "Host/instance:80/server"), "spn.overlap.class");
}

// ---------------------------------------------------------------- tbs

#define INVALID ((TBS_RESULT)TBS_E_INVALID_CONTEXT)

static const BYTE GET_RANDOM[12] = {0x80, 0x01, 0, 0, 0, 12, 0, 0, 0x01, 0x7B, 0, 8};
static TBS_HCONTEXT context;
static TBS_RESULT closed;

static TBS_RESULT create(TBS_HCONTEXT *h) {
    TBS_CONTEXT_PARAMS2 p = {0};
    p.version = TBS_CONTEXT_VERSION_TWO;
    p.includeTpm20 = 1;
    return Tbsi_Context_Create((PCTBS_CONTEXT_PARAMS)&p, h);
}

static HANDLE events[8];

/// Close the context, and make objects that can get its handle's value.
static void close_context(void) {
    closed = Tbsip_Context_Close(context);
    for (int i = 0; i < 8; i++) events[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
}

static void close_events(void) {
    for (int i = 0; i < 8; i++) CloseHandle(events[i]);
}

static TBS_RESULT submit(TBS_HCONTEXT h, BYTE *out, UINT32 *len) {
    return Tbsip_Submit_Command(h, TBS_COMMAND_LOCALITY_ZERO, TBS_COMMAND_PRIORITY_NORMAL, GET_RANDOM, sizeof GET_RANDOM,
                                out, len);
}

typedef struct {
    BYTE out[64];
    UINT32 len;
    TBS_RESULT r;
} Sent;

static DWORD WINAPI sender(void *p) {
    Sent *s = p;
    s->len = sizeof s->out;
    s->r = submit(context, s->out, &s->len);
    return 0;
}

static volatile LONG stop, right, wrong;

static DWORD WINAPI user(void *p) {
    (void)p;
    while (!stop) {
        UINT32 size = 0;
        TBS_RESULT r = Tbsi_Get_TCG_Log(InterlockedCompareExchangePointer(&context, NULL, NULL), NULL, &size);
        // No event log is an answer of the TPM's too.
        if (r == TBS_SUCCESS || r == (TBS_RESULT)TBS_E_INTERNAL_ERROR)
            InterlockedIncrement(&right);
        else if (r != INVALID)
            InterlockedIncrement(&wrong);
    }
    return 0;
}

static void tbs_tests(void) {
    TBS_RESULT r = create(&context);
    if (r != TBS_SUCCESS) {
        printf("tbs: no TPM\n");
        // That is the answer whatever version is asked for (native run L1).
        TBS_CONTEXT_PARAMS2 other = {0};
        TBS_HCONTEXT none = NULL;
        other.version = 3, other.includeTpm20 = 1;
        check(Tbsi_Context_Create((PCTBS_CONTEXT_PARAMS)&other, &none) == r, "tbs.no-tpm-before-the-version");
        return;
    }
    // The log's length is on the page without access: the context is closed after
    // the call has found it.
    UINT32 size = 0;
    TBS_RESULT want = Tbsi_Get_TCG_Log(context, NULL, &size);
    *(UINT32 *)page = 0;
    arm(close_context);
    r = Tbsi_Get_TCG_Log(context, NULL, (UINT32 *)page);
    act = NULL;
    check(faults == 1 && closed == TBS_SUCCESS, "tbs.log.closed-during");
    check(r == INVALID ? *(UINT32 *)page == 0 : r == want && *(UINT32 *)page == size, "tbs.log.answer");
    close_events();
    check(Tbsi_Get_TCG_Log(context, NULL, &size) == INVALID, "tbs.log.closed-after");

    // A command that waits for the process heap while its context is closed.
    int sent = 0, held = 0;
    for (int i = 0; i < 20; i++) {
        Sent s = {0};
        if (create(&context) != TBS_SUCCESS) break;
        HeapLock(GetProcessHeap());
        HANDLE t = CreateThread(NULL, 0, sender, &s, 0, NULL);
        held += WaitForSingleObject(t, 50) == WAIT_TIMEOUT;
        close_context();
        HeapUnlock(GetProcessHeap());
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        close_events();
        int whole = s.r == TBS_SUCCESS && s.len > 10 && s.out[0] == 0x80;
        sent += closed == TBS_SUCCESS && (s.r == INVALID || whole);
    }
    printf("observe tbs.submit.held %s\n", held == 20 ? "always" : held ? "sometimes" : "never");
    check(sent == 20, "tbs.submit.closed-during");

    // And with nothing that holds a call up: one context after the other
    // closed under three threads that use them.
    HANDLE t[3];
    create(&context);
    for (int i = 0; i < 3; i++) t[i] = CreateThread(NULL, 0, user, NULL, 0, NULL);
    for (int i = 0; i < 1500; i++) {
        TBS_HCONTEXT next;
        if (create(&next) != TBS_SUCCESS) break;
        TBS_HCONTEXT last = InterlockedExchangePointer(&context, next);
        if (Tbsip_Context_Close(last) != TBS_SUCCESS) InterlockedIncrement(&wrong);
        HANDLE e = CreateEventA(NULL, FALSE, FALSE, NULL);
        CloseHandle(e);
    }
    InterlockedExchange(&stop, 1);
    WaitForMultipleObjects(3, t, TRUE, INFINITE);
    for (int i = 0; i < 3; i++) CloseHandle(t[i]);
    Tbsip_Context_Close(context);
    check(right > 0 && wrong == 0, "tbs.many.closed-during");
    // Every context was closed: there is room for as many as before.
    TBS_HCONTEXT all[64];
    int room = 0;
    while (room < 64 && create(&all[room]) == TBS_SUCCESS) room++;
    for (int i = 0; i < room; i++) Tbsip_Context_Close(all[i]);
    check(room == 64, "tbs.many.none-left");
}

/// With an argument, only that DLL's: a failing one can end the process.
int main(int argc, char **argv) {
    const char *only = argc > 1 ? argv[1] : NULL;
    if (argc > 2) {
        random_unhandled(argv[2], !strcmp(only, "filtered"));
        return 1;
    }
    AddVectoredExceptionHandler(1, handler);
    page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!only || !strcmp(only, "tbs")) tbs_tests();
    if (!only || !strcmp(only, "prng")) random_tests("prng");
    if (!only || !strcmp(only, "gen")) random_tests("gen");
    if (!only || !strcmp(only, "spn")) spn_tests();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
