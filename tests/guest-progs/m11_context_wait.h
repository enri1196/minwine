// Two sections of m11_wow64_context_probe.c and m11_wow64_context_probe64.c:
// what Windows does where D1218 and D1219 infer. Observation only, no
// addresses.
#ifdef _WIN64
#define CW_IP Rip
#define CW_SP Rsp
#define CW_SP_NAME "rsp"
#else
#define CW_IP Eip
#define CW_SP Esp
#define CW_SP_NAME "esp"
#endif

typedef BOOL(WINAPI *cw_wait_t)(volatile void *, void *, SIZE_T, DWORD);
typedef void(WINAPI *cw_wake_t)(void *);

static cw_wait_t cw_wait;
static volatile LONG cw_place, cw_other, cw_ready, cw_back, cw_new, cw_flags;

static DWORD WINAPI cw_waiter(void *arg) {
    LONG zero = 0;
    (void)arg;
    cw_ready = 1;
    cw_wait(&cw_place, &zero, sizeof zero, INFINITE);
    InterlockedIncrement(&cw_back);
    return 7;
}

static void cw_elsewhere(void) {
    LONG zero = 0;
    cw_new = 1;
    cw_wait(&cw_other, &zero, sizeof zero, INFINITE);
    ExitThread(8);
}

static HANDLE cw_start(LPTHREAD_START_ROUTINE f, DWORD_PTR arg) {
    cw_ready = 0;
    HANDLE t = CreateThread(NULL, 0, f, (void *)arg, 0, NULL);
    for (int i = 0; !cw_ready && i < 5000; i++)
        Sleep(1);
    Sleep(100);
    return t;
}

static void cw_end(const char *what, HANDLE t) {
    DWORD code = 0;
    int ok = TerminateThread(t, 9);
    DWORD r = WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &code);
    printf("%s: TerminateThread %d, ended %d, code %lu, new code ran %ld\n", what, ok, r == WAIT_OBJECT_0, code, cw_new);
    CloseHandle(t);
}

static void cw_send(HANDLE t) {
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    SuspendThread(t);
    GetThreadContext(t, &c);
    c.CW_SP = ((c.CW_SP - 1024) & ~(ULONG_PTR)15) - sizeof(void *);
    c.CW_IP = (ULONG_PTR)cw_elsewhere;
    printf("changed while it waits: %d\n", SetThreadContext(t, &c));
}

// A thread in WaitOnAddress whose context another one changes: does the new
// code run if the thread is ended first, does the change end the wait, and
// who gets the address's next wake-up.
static void context_wait(void) {
    HMODULE m = LoadLibraryA("kernelbase.dll");
    cw_wake_t wake = (cw_wake_t)(void *)GetProcAddress(m, "WakeByAddressSingle");
    cw_wait = (cw_wait_t)(void *)GetProcAddress(m, "WaitOnAddress");
    HANDLE t = cw_start(cw_waiter, 0), u;
    cw_send(t);
    cw_end("changed, then ended while suspended", t);
    cw_new = 0;

    t = cw_start(cw_waiter, 0);
    cw_send(t);
    ResumeThread(t);
    Sleep(200);
    printf("the change ends the wait: %ld\n", cw_new);
    u = cw_start(cw_waiter, 0);
    cw_place = 1;
    for (int i = 0; i < 3; i++) {
        wake((void *)&cw_place);
        Sleep(200);
        printf("wake-up %d: new code ran %ld, the second waiter is back %ld\n", i + 1, cw_new, cw_back);
    }
    cw_end("the changed one, in a wait elsewhere", t);
    cw_end("the second waiter", u);
    cw_place = 0;
    LONG zero = 0;
    SetLastError(0);
    int ok = cw_wait(&cw_place, &zero, sizeof zero, 100);
    printf("the address afterwards: %d error %lu\n", ok, GetLastError());
}

static DWORD WINAPI cw_flagged(void *arg) {
    ULONG_PTR got;
    __asm__ volatile("pushf\n\tor %0, (%%" CW_SP_NAME ")\n\tpopf" : : "r"((ULONG_PTR)arg) : "memory", "cc");
    Sleep(1);
    __asm__ volatile("pushf\n\tpop %0" : "=r"(got));
    cw_flags = (LONG)got;
    cw_ready = 1;
    for (;;)
        Sleep(20);
}

// AC (0x40000) and NT (0x4000) set by the program: which outlive a call, and
// what a get of the thread in a call says of them.
static void context_flags(void) {
    static const DWORD bits[] = {0x4000, 0x40000, 0x44000, 0x200000};
    for (int i = 0; i < 4; i++) {
        HANDLE t = cw_start(cw_flagged, bits[i]);
        CONTEXT c = {.ContextFlags = CONTEXT_FULL};
        SuspendThread(t);
        int ok = GetThreadContext(t, &c);
        printf("eflags %#lx: after a call %#lx, a get in one %d %#lx\n", bits[i], cw_flags & 0x244000, ok, c.EFlags & 0x244000);
        ok = SetThreadContext(t, &c);
        ResumeThread(t);
        Sleep(50);
        printf("  the same context set: %d, still runs %d\n", ok, WaitForSingleObject(t, 0) == WAIT_TIMEOUT);
        cw_end("  it", t);
    }
}

// Every flag, and selectors no program code has.
static void context_odd(void) {
    HANDLE t = cw_start(cw_flagged, 0);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL | CONTEXT_SEGMENTS};
    SuspendThread(t);
    GetThreadContext(t, &c);
    static BYTE raw[0x2000] __attribute__((aligned(64)));
    static const DWORD flags[] = {0xFFFFFFFF, 0xFFFFFFFF & ~0x40, 0x00800000 | CONTEXT_FULL, 0x00810000 | CONTEXT_FULL};
    for (int i = 0; i < 4; i++) {
        CONTEXT *d = (CONTEXT *)raw;
        memset(raw, 0, sizeof raw);
        d->ContextFlags = flags[i];
        SetLastError(0);
        int ok = GetThreadContext(t, d);
        printf("get with flags %#lx: %d error %lu, flags after %#lx, same ip %d sp %d\n", flags[i], ok, GetLastError(),
               d->ContextFlags, d->CW_IP == c.CW_IP, d->CW_SP == c.CW_SP);
    }
    CONTEXT d = c;
    d.SegCs = 0x10;
    d.SegSs = d.SegDs = d.SegEs = d.SegFs = d.SegGs = 0;
    SetLastError(0);
    int ok = SetThreadContext(t, &d);
    DWORD error = GetLastError();
    d = (CONTEXT){.ContextFlags = CONTEXT_FULL | CONTEXT_SEGMENTS};
    GetThreadContext(t, &d);
    printf("set cs 0x10 and the others 0 in a call: %d error %lu, reads cs %#x ss %#x ds %#x es %#x fs %#x gs %#x\n", ok, error,
           (unsigned)d.SegCs, (unsigned)d.SegSs, (unsigned)d.SegDs, (unsigned)d.SegEs, (unsigned)d.SegFs, (unsigned)d.SegGs);
    cw_end("that thread", t);
}
