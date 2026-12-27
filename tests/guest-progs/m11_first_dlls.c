// level: crt
// link: tbs ntdsapi
//
// M11, D1420, self-checking (D49, oracle = no): bcryptprimitives.dll,
// ntdsapi.dll and tbs.dll when the program's memory or handles change while a
// call runs. A page that the call touches has no access or no memory yet, so
// that the program's handler runs in the middle of the call, on every run, and
// changes there what another thread could have changed.
//
//   prng.*  a write that the handler lets go on fills the buffer; one that it
//           does not is the access violation of a write, with its address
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

// ---------------------------------------------------------------- ProcessPrng

typedef BOOL(WINAPI *Prng)(PBYTE, SIZE_T);
static Prng prng;
static BYTE *reserved;

static void commit(void) {
    VirtualAlloc(reserved + 4096, 4096, MEM_COMMIT, PAGE_READWRITE);
}

static BYTE *readonly;

/// Not a repair: the page becomes writable, and `where` says what was written.
static void allow(void) {
    DWORD old;
    VirtualProtect(readonly, 4096, PAGE_READWRITE, &old);
}

static void prng_tests(void) {
    prng = (Prng)(void *)GetProcAddress(LoadLibraryA("bcryptprimitives.dll"), "ProcessPrng");
    check(prng != NULL, "prng.export");
    if (!prng) return;
    readonly = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READONLY);
    faults = 0, act = allow;
    BOOL r = prng(readonly + 100, 64);
    act = NULL;
    check(r && faults == 1, "prng.read-only-once");
    check(kind == 1 && where >= (ULONG_PTR)readonly + 100 && where < (ULONG_PTR)readonly + 164, "prng.read-only-address");
    check(filled(readonly + 100, 64) && !filled(readonly, 100) && !filled(readonly + 164, 4096 - 164), "prng.read-only-filled");

    // Memory that the handler commits at the first touch.
    reserved = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_READWRITE);
    VirtualAlloc(reserved, 4096, MEM_COMMIT, PAGE_READWRITE);
    faults = 0, act = commit;
    r = prng(reserved + 4096 - 64, 128);
    act = NULL;
    check(r && faults == 1, "prng.committed-once");
    check(filled(reserved + 4096 - 64, 64) && filled(reserved + 4096, 64), "prng.committed-filled");

    memset(page, 0, 4096);
    arm(nothing);
    r = prng(page, 4096);
    act = NULL;
    check(r && faults == 1, "prng.no-access-once");
    check(filled(page, 64) && filled(page + 4032, 64), "prng.no-access-filled");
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
    SIZE_T size = HeapSize(GetProcessHeap(), 0, spns);
    // Of the pointers only: a string that ran out of the block has overwritten
    // what is behind it.
    int inside = 1;
    for (int i = 0; i < 2; i++) {
        SIZE_T at = (SIZE_T)(spns[i] - (char *)spns);
        inside &= at < size && strlen(spns[i]) < size - at;
    }
    check(inside, "spn.changed.inside-its-block");
    if (inside) {
        check(!strcmp(spns[0], "http/a/svc"), "spn.changed.first");
        check(!strcmp(spns[1], "http/b.example/svc"), "spn.changed.second");
        DsFreeSpnArrayA(count, spns);
    }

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
    AddVectoredExceptionHandler(1, handler);
    page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!only || !strcmp(only, "tbs")) tbs_tests();
    if (!only || !strcmp(only, "prng")) prng_tests();
    if (!only || !strcmp(only, "spn")) spn_tests();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
