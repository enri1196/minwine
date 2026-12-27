// level: crt
// link: ntdsapi ncrypt
//
// M11, D1420 and D1422: an observing program for Windows. It prints what the
// answers that D1420, D1422, D955 and D910 mark inferred are there; nothing is a failure.
//
//   prng.*    ProcessPrng and memory that is not writable: the exception, and
//             whether a handler that repairs the page lets the call go on
//   gen.*     BCryptGenRandom the same, and its status
//   spn.*     DsMakeSpnA whose result goes over one of its strings, and a
//             name that changes while DsGetSpnA runs
//   sspi.*    whether the SSPI tables are writable, and the same functions in
//             both
//   ncrypt.*  which argument NCryptGetProperty looks at first
//   tbs.*     which argument tbs.dll looks at first, and a context that is
//             closed twice or while its log's length is read. No command is
//             sent to the TPM.
//
// No address, name of the computer or random byte is printed.
#define _WIN32_WINNT 0x0A00
#define NTDDI_VERSION 0x0A000000
#include <windows.h>
#include <ncrypt.h>
#include <ntdsapi.h>
#include <tbs.h>
#include <stdio.h>
#include <string.h>

static BYTE *page;
static void (*act)(void);
static int faults;
static ULONG_PTR kind, where;
static DWORD parameters, code_of;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || faults++ > 8)
        return EXCEPTION_CONTINUE_SEARCH;
    code_of = e->ExceptionRecord->ExceptionCode;
    parameters = e->ExceptionRecord->NumberParameters;
    kind = parameters ? e->ExceptionRecord->ExceptionInformation[0] : 99;
    where = parameters > 1 ? e->ExceptionRecord->ExceptionInformation[1] : 0;
    DWORD old;
    VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    act();
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void arm(DWORD protection, void (*what)(void)) {
    DWORD old;
    faults = 0, kind = 99, where = 0, parameters = 0, code_of = 0, act = what;
    VirtualProtect(page, 4096, protection, &old);
}

static void nothing(void) {}

typedef BOOL(WINAPI *Prng)(PBYTE, SIZE_T);
typedef LONG(WINAPI *Gen)(void *, PUCHAR, ULONG, ULONG);

/// ProcessPrng, or BCryptGenRandom with `gen`.
static void prng(BOOL gen) {
    const char *name = gen ? "gen" : "prng";
    Prng p = (Prng)(void *)GetProcAddress(LoadLibraryA("bcryptprimitives.dll"), "ProcessPrng");
    Gen g = (Gen)(void *)GetProcAddress(LoadLibraryA("bcrypt.dll"), "BCryptGenRandom");
    if (gen ? !g : !p) {
        printf("%s: absent\n", name);
        return;
    }
    static const DWORD protections[2] = {PAGE_READONLY, PAGE_NOACCESS};
    for (int i = 0; i < 2; i++)
        for (int size = 16; size <= 4096; size *= 16) {
            memset(page, 0, 4096);
            arm(protections[i], nothing);
            const ULONG SYSTEM_PREFERRED_RNG = 2;
            LONG r = gen ? g(NULL, page, size, SYSTEM_PREFERRED_RNG) : p(page, size);
            act = NULL;
            int set = 0;
            for (int b = 0; b < size; b++) set += page[b] != 0;
            printf("%s.%s.%d result %#lx faults %d code %#lx parameters %lu kind %d inside %d filled %d\n", name,
                   i ? "no-access" : "read-only", size, r, faults, code_of, parameters, (int)kind,
                   where >= (ULONG_PTR)page && where < (ULONG_PTR)page + size, set > size / 2);
            fflush(stdout);
        }
}

static LPCSTR two[2];

static void rename_first(void) {
    two[0] = "a-much-longer-name.example";
}

static void spn(void) {
    char both[64] = "server";
    DWORD len = sizeof both;
    DWORD r = DsMakeSpnA("Host", both, NULL, 0, NULL, &len, both);
    printf("spn.overlap.name %lu length %lu [%.60s]\n", r, len, both);
    strcpy(both, "Host");
    len = sizeof both;
    r = DsMakeSpnA(both, "server", "instance", 80, NULL, &len, both);
    printf("spn.overlap.class %lu length %lu [%.60s]\n", r, len, both);
    fflush(stdout);
    strcpy((char *)page, "b.example");
    two[0] = "a", two[1] = (LPCSTR)page;
    DWORD count = 0;
    LPSTR *spns = NULL;
    arm(PAGE_NOACCESS, rename_first);
    r = DsGetSpnA(DS_SPN_SERVICE, "http", "svc", 0, 2, two, NULL, &count, &spns);
    act = NULL;
    printf("spn.changed %lu count %lu faults %d\n", r, count, faults);
    for (DWORD i = 0; r == 0 && i < count; i++) printf("spn.changed.%lu [%s]\n", i, spns[i]);
    if (r == 0) DsFreeSpnArrayA(count, spns);
    fflush(stdout);
}

static void sspi(void) {
    HMODULE m = LoadLibraryA("secur32.dll");
    typedef void **(WINAPI * Init)(void);
    void **w = ((Init)(void *)GetProcAddress(m, "InitSecurityInterfaceW"))();
    void **a = ((Init)(void *)GetProcAddress(m, "InitSecurityInterfaceA"))();
    MEMORY_BASIC_INFORMATION i;
    VirtualQuery(w, &i, sizeof i);
    printf("sspi.wide protection %#lx type %#lx\n", i.Protect, i.Type);
    VirtualQuery(a, &i, sizeof i);
    printf("sspi.ansi protection %#lx type %#lx\n", i.Protect, i.Type);
    printf("sspi.same-functions");
    for (int s = 1; s < 32; s++) printf(" %d", w[s] == a[s]);
    printf("\nsspi.same-table-again %d\n", w == ((Init)(void *)GetProcAddress(m, "InitSecurityInterfaceW"))());
    fflush(stdout);
}

static void ncrypt(void) {
    DWORD n = 7;
    BYTE b[16];
    printf("ncrypt.free.null %#lx\n", NCryptFreeObject(0));
    printf("ncrypt.get.null-handle %#lx\n", NCryptGetProperty(0, L"Name", b, sizeof b, &n, 0));
    printf("ncrypt.get.null-handle-and-name %#lx\n", NCryptGetProperty(0, NULL, b, sizeof b, &n, 0));
    printf("ncrypt.get.null-handle-and-result %#lx\n", NCryptGetProperty(0, L"Name", b, sizeof b, NULL, 0));
    printf("ncrypt.get.null-handle-and-flags %#lx result %lu\n", NCryptGetProperty(0, L"Name", b, sizeof b, &n, 0xFFFF), n);
    fflush(stdout);
}

static TBS_RESULT(WINAPI *create)(PCTBS_CONTEXT_PARAMS, PTBS_HCONTEXT);
static TBS_RESULT(WINAPI *closing)(TBS_HCONTEXT);
static TBS_RESULT(WINAPI *get_log)(TBS_HCONTEXT, PBYTE, PUINT32);
static TBS_HCONTEXT context;

static void close_context(void) {
    printf("tbs.log.close-during %#x\n", (unsigned)closing(context));
}

static void tbs(void) {
    HMODULE m = LoadLibraryA("tbs.dll");
    *(FARPROC *)&create = GetProcAddress(m, "Tbsi_Context_Create");
    *(FARPROC *)&closing = GetProcAddress(m, "Tbsip_Context_Close");
    *(FARPROC *)&get_log = GetProcAddress(m, "Tbsi_Get_TCG_Log");
    if (!create || !closing || !get_log) {
        printf("tbs: absent\n");
        return;
    }
    TBS_CONTEXT_PARAMS2 p = {0};
    p.version = 3;
    p.includeTpm20 = 1;
    printf("tbs.create.nulls %#x\n", (unsigned)create(NULL, NULL));
    printf("tbs.create.null-out %#x\n", (unsigned)create((PCTBS_CONTEXT_PARAMS)&p, NULL));
    printf("tbs.create.version-3 %#x\n", (unsigned)create((PCTBS_CONTEXT_PARAMS)&p, &context));
    p.version = TBS_CONTEXT_VERSION_TWO;
    TBS_RESULT r = create((PCTBS_CONTEXT_PARAMS)&p, &context);
    printf("tbs.create %#x\n", (unsigned)r);
    fflush(stdout);
    if (r != TBS_SUCCESS) return;
    UINT32 n = 0;
    r = get_log(context, NULL, &n);
    printf("tbs.log.size %#x some %d\n", (unsigned)r, n != 0);
    printf("tbs.log.null-length %#x\n", (unsigned)get_log(context, NULL, NULL));
    n = 5;
    r = get_log(context, NULL, &n);
    printf("tbs.log.null-buffer %#x left %d\n", (unsigned)r, n == 5);
    *(UINT32 *)page = 0;
    arm(PAGE_NOACCESS, close_context);
    r = get_log(context, NULL, (UINT32 *)page);
    act = NULL;
    printf("tbs.log.closed-during %#x faults %d some %d\n", (unsigned)r, faults, *(UINT32 *)page != 0);
    printf("tbs.close-again %#x\n", (unsigned)closing(context));
    fflush(stdout);
}

int main(void) {
    AddVectoredExceptionHandler(1, handler);
    page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    spn();
    sspi();
    ncrypt();
    tbs();
    prng(TRUE);
    // Last: a ProcessPrng that gives up ends the process.
    prng(FALSE);
    printf("done\n");
    return 0;
}
