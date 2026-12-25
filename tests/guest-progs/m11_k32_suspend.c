// level: crt
// link: ws2_32 synchronization
//
// M11 (D1106): SuspendThread, GetThreadContext, SetThreadContext and
// TerminateThread on threads that run, wait, hold a lock, or were sent away
// from a wait (D1218), and flags host code must not see (D1219). Self-checking
// (oracle = no); it checks the documented contract, except the lines marked
// "(rule)", which D1106 infers or decides for minwine. No addresses or ids.
// m11_wow64_k32_suspend.c builds it for x86 (D1190).
// "stress <rounds>" suspends and resumes threads that allocate; the other
// arguments are the children of the exit cases.
#include <winsock2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#ifdef _WIN64
#define MARK 0x5AFEC0DE12345678ull
#define IP Rip
#define SP Rsp
#define BX Rbx
#define CX Rcx
#define SP_NAME "rsp"
#else
#define MARK 0x5AFEC0DEu
#define IP Eip
#define SP Esp
#define BX Ebx
#define CX Ecx
#define SP_NAME "esp"
#endif
#define LIMIT 20000

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    return WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
}

static HANDLE start(LPTHREAD_START_ROUTINE f, void *arg) {
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (!t)
        check("a thread starts", 0);
    return t;
}

typedef struct {
    volatile LONG_PTR count;
    volatile LONG stop, ready;
    HANDLE object;
    NT_TIB *tib;
} work;

// Count until told to stop, with the mark in RBX (EBX) only.
static DWORD WINAPI spin(void *arg) {
    work *w = arg;
    w->tib = (NT_TIB *)NtCurrentTeb();
    w->ready = 1;
    __asm__ volatile("1: add %3, (%0)\n\tcmpl $0, (%1)\n\tje 1b"
                     :
                     : "r"(&w->count), "r"(&w->stop), "b"(MARK), "r"((LONG_PTR)1)
                     : "memory", "cc");
    return 3;
}

// Wait for the object, with the mark on the stack only.
static DWORD WINAPI wait_object(void *arg) {
    work *w = arg;
    volatile ULONG_PTR mark = MARK;
    w->tib = (NT_TIB *)NtCurrentTeb();
    w->ready = 1;
    DWORD r = WaitForSingleObject(w->object, INFINITE);
    return mark == MARK ? 100 + r : 0;
}

static void __cdecl landed(ULONG_PTR code) {
    ExitThread((DWORD)code);
}

static void wait_ready(work *w) {
    for (int i = 0; !w->ready && i < LIMIT; i++)
        Sleep(1);
}

static int in_module(const char *name, ULONG_PTR at) {
    BYTE *base = (BYTE *)GetModuleHandleA(name);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    return at >= (ULONG_PTR)base && at < (ULONG_PTR)base + nt->OptionalHeader.SizeOfImage;
}

// What a collector does: every word between RSP (ESP) and the stack's base.
static int scan(work *w, const CONTEXT *c) {
    ULONG_PTR *p = (ULONG_PTR *)c->SP, *end = (ULONG_PTR *)w->tib->StackBase;
    if (c->SP < (ULONG_PTR)w->tib->StackLimit || p >= end)
        return 0;
    for (; p < end; p++)
        if (*p == MARK)
            return 1;
    return 0;
}

// Continue at landed(code) on the same stack.
static void redirect(CONTEXT *c, ULONG_PTR code) {
    c->SP = ((c->SP - 256) & ~(ULONG_PTR)15) - sizeof(void *);
    c->IP = (ULONG_PTR)landed;
    c->CX = code;
#ifndef _WIN64
    ((ULONG_PTR *)c->SP)[1] = code;
#endif
}

static void running(void) {
    printf("-- a thread that runs\n");
    work w = {0};
    CONTEXT c = {0}, d = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    while (!w.count)
        Sleep(0);
    check("suspends", SuspendThread(t) == 0);
    c.ContextFlags = CONTEXT_FULL;
    check("its context", GetThreadContext(t, &c));
    check("has its registers", c.BX == MARK && in_module(NULL, c.IP));
    check("and its stack", c.SP > (ULONG_PTR)w.tib->StackLimit && c.SP < (ULONG_PTR)w.tib->StackBase);
    LONG_PTR n = w.count;
    Sleep(30);
    check("does not run", w.count == n);
    check("counts", SuspendThread(t) == 1 && ResumeThread(t) == 2 && ResumeThread(t) == 1);
    for (int i = 0; w.count == n && i < LIMIT; i++)
        Sleep(1);
    check("runs again", w.count != n);
    SuspendThread(t);
    GetThreadContext(t, &c);
    redirect(&c, 41);
    check("another context", SetThreadContext(t, &c));
    d.ContextFlags = CONTEXT_FULL;
    check("reads back", GetThreadContext(t, &d) && d.IP == c.IP && d.SP == c.SP && d.CX == 41 && d.BX == MARK);
    ResumeThread(t);
    check("continues there", ended(t, 41));
    SetLastError(0);
    check("an ended thread does not suspend", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_ACCESS_DENIED);
    check("and has no context", !GetThreadContext(t, &c));
    CloseHandle(t);
}

static void waiting(void) {
    printf("-- a thread that waits\n");
    work w = {0};
    CONTEXT c = {0};
    w.object = CreateEventA(NULL, FALSE, FALSE, NULL);
    HANDLE t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(30);
    check("suspends", SuspendThread(t) == 0);
    c.ContextFlags = CONTEXT_FULL;
    check("its context", GetThreadContext(t, &c));
    check("is in ntdll", in_module("ntdll", c.IP));
    check("and its stack has the mark", scan(&w, &c));
    SetEvent(w.object);
    Sleep(30);
    check("takes no signal while suspended (rule)", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    ResumeThread(t);
    check("still waits", WaitForSingleObject(t, 30) == WAIT_TIMEOUT);
    SetEvent(w.object);
    check("and gets the next one", ended(t, 100));
    CloseHandle(t);

    w.ready = 0;
    t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(30);
    SuspendThread(t);
    GetThreadContext(t, &c);
    redirect(&c, 42);
    check("another context", SetThreadContext(t, &c));
    ResumeThread(t);
    check("does not end the wait (rule)", WaitForSingleObject(t, 30) == WAIT_TIMEOUT);
    SetEvent(w.object);
    check("applies after it", ended(t, 42));
    CloseHandle(t);
    CloseHandle(w.object);
}

static DWORD WINAPI suspend_self(void *arg) {
    (void)arg;
    return 10 + SuspendThread(GetCurrentThread());
}

static volatile LONG mutual_done;
static HANDLE pair[2];

static DWORD WINAPI suspend_other(void *arg) {
    int me = (int)(INT_PTR)arg;
    for (int i = 0; i < 500; i++) {
        SuspendThread(pair[!me]);
        ResumeThread(pair[!me]);
    }
    InterlockedIncrement(&mutual_done);
    return 0;
}

static void counts(void) {
    printf("-- counts\n");
    HANDLE t = start(suspend_self, NULL);
    DWORD n = 0;
    for (int i = 0; !n && i < LIMIT; i++) {
        Sleep(1);
        n = ResumeThread(t);
    }
    check("a thread suspends itself", n == 1 && ended(t, 10));
    CloseHandle(t);

    for (int i = 0; i < 2; i++)
        pair[i] = CreateThread(NULL, 0, suspend_other, (void *)(INT_PTR)i, CREATE_SUSPENDED, NULL);
    // Each may stop the other; this thread keeps both going.
    for (int i = 0; mutual_done < 2 && i < LIMIT; i++) {
        ResumeThread(pair[0]);
        ResumeThread(pair[1]);
        Sleep(i > 100);
    }
    ResumeThread(pair[0]);
    ResumeThread(pair[1]);
    check("two threads suspend each other", WaitForMultipleObjects(2, pair, TRUE, LIMIT) == WAIT_OBJECT_0);

    work w = {0};
    t = start(spin, &w);
    int ok = 1;
    for (DWORD i = 0; i < 127; i++)
        ok &= SuspendThread(t) == i;
    check("127 levels", ok);
    SetLastError(0);
    check("and no more", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_SIGNAL_REFUSED);
    w.stop = 1;
    while (ResumeThread(t) > 1)
        ;
    check("are undone", ended(t, 3));
    CloseHandle(t);
}

static DWORD WINAPI hold_mutex(void *arg) {
    work *w = arg;
    WaitForSingleObject(w->object, INFINITE);
    w->ready = 1;
    Sleep(INFINITE);
    return 0;
}

static CRITICAL_SECTION section;
static volatile LONG entered;

static DWORD WINAPI enter(void *arg) {
    InterlockedIncrement((volatile LONG *)arg);
    EnterCriticalSection(&section);
    entered++;
    LeaveCriticalSection(&section);
    return 5;
}

static void killed(void) {
    printf("-- a thread that is ended\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    check("while it runs", TerminateThread(t, 21) && ended(t, 21));
    CloseHandle(t);

    memset(&w, 0, sizeof w);
    t = start(spin, &w);
    wait_ready(&w);
    SuspendThread(t);
    LONG_PTR n = w.count;
    check("while it is suspended", TerminateThread(t, 22) && ended(t, 22) && w.count == n);
    CloseHandle(t);

    memset(&w, 0, sizeof w);
    w.object = CreateMutexA(NULL, FALSE, NULL);
    t = start(hold_mutex, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it sleeps", TerminateThread(t, 23) && ended(t, 23));
    check("abandons its mutex", WaitForSingleObject(w.object, LIMIT) == WAIT_ABANDONED);
    CloseHandle(t);
    w.ready = 0;
    t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it waits", TerminateThread(t, 24) && ended(t, 24));
    ReleaseMutex(w.object);
    check("and takes nothing afterwards", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    CloseHandle(t);
    CloseHandle(w.object);

    // Waiters of one critical section: the others get it.
    HANDLE many[6];
    volatile LONG arrived = 0;
    InitializeCriticalSection(&section);
    EnterCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        many[i] = start(enter, (void *)&arrived);
    while (arrived < 6)
        Sleep(1);
    Sleep(50);
    int ok = 1;
    for (int i = 0; i < 6; i += 2)
        ok &= TerminateThread(many[i], 25) && ended(many[i], 25);
    LeaveCriticalSection(&section);
    for (int i = 1; i < 6; i += 2)
        ok &= ended(many[i], 5);
    check("while it waits for a critical section", ok && entered == 3);
    check("which stays usable", TryEnterCriticalSection(&section));
    LeaveCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        CloseHandle(many[i]);
}

// Threads sent away from a wait on an address (D1218).
static volatile LONG place, other, detours, new_code;

static DWORD WINAPI wait_place(void *arg) {
    work *w = arg;
    LONG zero = 0;
    w->ready = 1;
    WaitOnAddress(&place, &zero, sizeof zero, INFINITE);
    w->count = 1;
    while (!w->stop)
        ;
    return 7;
}

// What a stub that comes back runs: a wait of its own, on the same address
// or on another one, inside the one the thread was sent away from.
static void __cdecl __attribute__((used)) detour(void) {
    LONG zero = 0;
    detours++;
    WaitOnAddress(&other, &zero, sizeof zero, 20);
    WaitOnAddress(&place, &zero, sizeof zero, 20);
}

// Entered with the address to go back to on the stack, as if the code there
// had called it.
void come_back(void);
#ifdef _WIN64
__asm__(".globl come_back\ncome_back:\n\tsubq $136, %rsp\n\tcall detour\n\txorl %eax, %eax\n\taddq $136, %rsp\n\tret");
#else
__asm__(".globl _come_back\n_come_back:\n\tcall _detour\n\txorl %eax, %eax\n\tret");
#endif

static void __cdecl __attribute__((used)) stay(void) {
    LONG zero = 0;
    new_code = 1;
    WaitOnAddress(&other, &zero, sizeof zero, INFINITE);
    ExitThread(8);
}

static void __cdecl __attribute__((used)) only_run(void) {
    for (;;)
        new_code = 1;
}

static HANDLE start_waiting(work *w) {
    memset(w, 0, sizeof *w);
    HANDLE t = start(wait_place, w);
    wait_ready(w);
    Sleep(30);
    return t;
}

static int send_to(HANDLE t, void (*f)(void)) {
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    int ok = SuspendThread(t) == 0 && GetThreadContext(t, &c);
    if (f == come_back) {
        c.SP -= sizeof(void *);
        *(ULONG_PTR *)c.SP = c.IP;
    } else {
        c.SP = ((c.SP - 256) & ~(ULONG_PTR)15) - sizeof(void *);
    }
    c.IP = (ULONG_PTR)f;
    return ok && SetThreadContext(t, &c);
}

static void sent_away(void) {
    printf("-- a thread sent away from its wait\n");
    LONG zero = 0;
    work w, x;
    HANDLE t = start_waiting(&w), u;
    int ok = send_to(t, come_back) && ResumeThread(t) == 1;
    place = 1;
    WakeByAddressAll((void *)&place);
    for (int i = 0; !w.count && i < LIMIT; i++)
        Sleep(1);
    check("comes back to it after waits of its own", ok && w.count && detours == 1);
    check("and can be ended", TerminateThread(t, 26) && ended(t, 26));
    CloseHandle(t);

    place = 0;
    t = start_waiting(&w);
    ok = send_to(t, only_run);
    check("ends instead of running the new code (rule)", ok && TerminateThread(t, 27) && ended(t, 27) && !new_code);
    CloseHandle(t);

    // Ended while the change waits for the end of its wait, which no wake-up
    // ended: its stack is gone, and the next wait here must not look there.
    t = start_waiting(&w);
    ok = send_to(t, stay) && ResumeThread(t) == 1;
    Sleep(30);
    check("ends in the wait it is sent from", TerminateThread(t, 30) && ended(t, 30) && ok);
    CloseHandle(t);
    Sleep(50);
    SetLastError(0);
    check("which leaves nothing in the address's list",
          !WaitOnAddress(&place, &zero, sizeof zero, 50) && GetLastError() == ERROR_TIMEOUT);
    new_code = 0;

    t = start_waiting(&w);
    ok = send_to(t, stay) && ResumeThread(t) == 1;
    place = 1;
    WakeByAddressAll((void *)&place);
    for (int i = 0; !new_code && i < LIMIT; i++)
        Sleep(1);
    Sleep(30);
    place = 0;
    // It waits elsewhere: the one wake-up is for the thread that waits here.
    u = start_waiting(&x);
    x.stop = 1;
    place = 1;
    WakeByAddressSingle((void *)&place);
    check("leaves the address to others", ok && new_code && ended(u, 7));
    CloseHandle(u);
    check("and ends elsewhere", TerminateThread(t, 28) && ended(t, 28));
    CloseHandle(t);

    // Ended before it waits again, with its stack freed.
    place = 0;
    new_code = 0;
    t = start_waiting(&w);
    ok = send_to(t, only_run);
    ok &= ResumeThread(t) == 1;
    place = 1;
    WakeByAddressAll((void *)&place);
    for (int i = 0; !new_code && i < LIMIT; i++)
        Sleep(1);
    check("runs the new code", ok && new_code);
    check("ends there", TerminateThread(t, 29) && ended(t, 29));
    CloseHandle(t);
    place = 0;
    Sleep(50);
    SetLastError(0);
    check("and leaves nothing in the address's list",
          !WaitOnAddress(&place, &zero, sizeof zero, 50) && GetLastError() == ERROR_TIMEOUT);
}

// AC (alignment checks) and NT, set by the program: host code runs without
// them, and the program keeps them (D1219).
static DWORD WINAPI set_flags(void *arg) {
    work *w = arg;
    ULONG_PTR got;
    __asm__ volatile("pushf\n\tor %0, (%%" SP_NAME ")\n\tpopf" : : "r"((ULONG_PTR)w->object) : "memory", "cc");
    Sleep(1);
    __asm__ volatile("pushf\n\tpop %0" : "=r"(got));
    w->count = (LONG_PTR)got;
    w->ready = 1;
    for (;;)
        Sleep(1);
}

static void program_flags(void) {
    printf("-- the program's flags\n");
    static const struct {
        ULONG_PTR bits;
        const char *kept, *stops;
    } cases[] = {
        {0x40000, "AC outlives a call", "its thread stops, changes and ends (rule)"},
        {0x4000, "NT outlives a call", "its thread stops, changes and ends (rule)"},
        {0x44000, "both do", "their thread stops, changes and ends (rule)"},
    };
    for (int i = 0; i < 3; i++) {
        work w = {0};
        CONTEXT c = {.ContextFlags = CONTEXT_FULL};
        w.object = (HANDLE)cases[i].bits;
        HANDLE t = start(set_flags, &w);
        wait_ready(&w);
        check(cases[i].kept, (w.count & 0x44000) == (LONG_PTR)cases[i].bits);
        int ok = 1;
        for (int n = 0; n < 20; n++) {
            ok &= SuspendThread(t) == 0 && GetThreadContext(t, &c);
            if (n < 19)
                ok &= ResumeThread(t) == 1;
        }
        redirect(&c, 44);
        c.EFlags = 0x202;
        ok &= SetThreadContext(t, &c) && ResumeThread(t) == 1;
        check(cases[i].stops, ok && ended(t, 44));
        CloseHandle(t);
    }
}

// What a caller may pass besides the documented values.
static void odd_contexts(void) {
    printf("-- odd contexts\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    SuspendThread(t);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL}, d;
    GetThreadContext(t, &c);
#ifdef _WIN64
    // Every flag, minwine's own mark of a 32-bit context included (D1190).
    memset(&d, 0, sizeof d);
    d.ContextFlags = 0xFFFFFFFF;
    check("every flag gives whole registers (rule)", GetThreadContext(t, &d) && d.Rip == c.Rip && d.Rsp == c.Rsp);
    d.ContextFlags = 0xFFFFFFFF;
    d.Rbx = 0x123456789ABCull;
    check("and sets whole registers (rule)", SetThreadContext(t, &d) && GetThreadContext(t, &c) && c.Rip == d.Rip &&
                                                 c.Rsp == d.Rsp && c.Rbx == 0x123456789ABCull);
    memset(&d, 0, sizeof d);
    d.ContextFlags = 0xFFFFFFFF;
    check("the calling thread's too (rule)",
          GetThreadContext(GetCurrentThread(), &d) && in_module("ntdll", d.Rip) | in_module("kernelbase", d.Rip) |
                                                          in_module("kernel32", d.Rip) | in_module(NULL, d.Rip));
#else
    // Of a thread that runs, and of one in a call.
    work v;
    HANDLE both[2] = {t, start_waiting(&v)};
    int ok = SuspendThread(both[1]) == 0;
    for (int i = 0; i < 2; i++) {
        memset(&d, 0, sizeof d);
        c.ContextFlags = d.ContextFlags = CONTEXT_FULL | CONTEXT_SEGMENTS;
        ok &= GetThreadContext(both[i], &c);
        c.SegCs = 0x33;
        c.SegSs = c.SegFs = c.SegGs = c.SegDs = c.SegEs = 0;
        ok &= SetThreadContext(both[i], &c) && GetThreadContext(both[i], &d) && d.SegCs == 0x23 && d.SegSs == 0x2B &&
              d.SegDs == 0x2B && d.SegEs == 0x2B && d.SegFs == 0x53 && d.SegGs == 0x2B;
    }
    check("the selectors of 32-bit code stay (rule)", ok);
    TerminateThread(both[1], 46);
    CloseHandle(both[1]);
#endif
    check("and the thread ends", TerminateThread(t, 45) && ended(t, 45));
    CloseHandle(t);
}

static DWORD WINAPI call_accept(void *arg) {
    accept((SOCKET)arg, NULL, NULL);
    return 0;
}

static DWORD WINAPI call_recv(void *arg) {
    char b[16];
    recv((SOCKET)arg, b, sizeof b, 0);
    return 0;
}

static void sockets(void) {
    printf("-- a thread in a socket call\n");
    WSADATA d;
    WSAStartup(MAKEWORD(2, 2), &d);
    struct sockaddr_in a = {0};
    int len = sizeof a;
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    SOCKET l = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM, 0);
    bind(l, (struct sockaddr *)&a, sizeof a);
    listen(l, 1);
    getsockname(l, (struct sockaddr *)&a, &len);
    HANDLE t = start(call_accept, (void *)l);
    Sleep(50);
    check("ends in accept", TerminateThread(t, 31) && ended(t, 31));
    CloseHandle(t);
    // Without a connection the accept below would wait for good.
    if (connect(c, (struct sockaddr *)&a, sizeof a)) {
        printf("connect: error %d\n", WSAGetLastError());
        check("a client connects", 0);
        return;
    }
    SOCKET s = accept(l, NULL, NULL);
    check("the listener still accepts", s != INVALID_SOCKET);
    t = start(call_recv, (void *)s);
    Sleep(50);
    check("ends in recv", TerminateThread(t, 32) && ended(t, 32));
    CloseHandle(t);
    char b[4] = {0};
    send(c, "abc", 3, 0);
    check("the socket still receives", recv(s, b, 3, 0) == 3 && !memcmp(b, "abc", 3));
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

// Threads that allocate, take locks and wait, while this one stops them.
static SRWLOCK shared = SRWLOCK_INIT;
static volatile LONG stress_stop;

static DWORD WINAPI churn(void *arg) {
    unsigned seed = (unsigned)(UINT_PTR)arg;
    void *kept[16] = {0};
    HANDLE event = CreateEventA(NULL, FALSE, FALSE, NULL);
    while (!stress_stop) {
        seed = seed * 1103515245 + 12345;
        void **slot = &kept[seed >> 16 & 15];
        HeapFree(GetProcessHeap(), 0, *slot);
        *slot = HeapAlloc(GetProcessHeap(), 0, seed >> 20 & 1023);
        EnterCriticalSection(&section);
        entered++;
        LeaveCriticalSection(&section);
        AcquireSRWLockExclusive(&shared);
        entered--;
        ReleaseSRWLockExclusive(&shared);
        SetEvent(event);
        WaitForSingleObject(event, INFINITE);
        if (!(seed >> 16 & 255))
            WaitForSingleObject(event, 1);
    }
    CloseHandle(event);
    for (int i = 0; i < 16; i++)
        HeapFree(GetProcessHeap(), 0, kept[i]);
    return 6;
}

static void stress(int rounds) {
    HANDLE t[4];
    CONTEXT c;
    int ok = 1;
    for (int i = 0; i < 4; i++)
        t[i] = start(churn, (void *)(UINT_PTR)(i + 1));
    for (int i = 0; i < rounds; i++) {
        HANDLE h = t[i & 3];
        ok &= SuspendThread(h) == 0;
        c.ContextFlags = CONTEXT_FULL;
        ok &= GetThreadContext(h, &c) && c.SP && c.IP;
        ok &= ResumeThread(h) == 1;
    }
    stress_stop = 1;
    for (int i = 0; i < 4; i++) {
        ok &= ended(t[i], 6);
        CloseHandle(t[i]);
    }
    check("stopped and resumed while they allocate", ok);
}

static DWORD WINAPI lock_heap(void *arg) {
    HeapLock(GetProcessHeap());
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI lock_loader(void *arg) {
    typedef LONG(NTAPI * lock_t)(ULONG, ULONG *, ULONG_PTR *);
    ULONG_PTR cookie;
    ((lock_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "LdrLockLoaderLock"))(0, NULL, &cookie);
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI end_main(void *arg) {
    TerminateThread((HANDLE)arg, 50);
    WaitForSingleObject((HANDLE)arg, INFINITE);
    ExitThread(64);
}

// A child: the exit code tells the parent that the exit happened.
static int child(const char *how) {
    volatile LONG held = 0;
    HANDLE t, me;
    if (!strcmp(how, "main")) {
        DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &me, 0, FALSE,
                        DUPLICATE_SAME_ACCESS);
        CreateThread(NULL, 0, end_main, me, 0, NULL);
        Sleep(INFINITE);
    }
    t = CreateThread(NULL, 0, strcmp(how, "loader") ? lock_heap : lock_loader, (void *)&held, 0, NULL);
    while (!held)
        Sleep(1);
    if (!strcmp(how, "suspended")) {
        SuspendThread(t);
        ExitProcess(63);
    }
    TerminateThread(t, 0);
    WaitForSingleObject(t, INFINITE);
    if (!strcmp(how, "loader"))
        ExitProcess(LoadLibraryA("version.dll") ? 62 : 1);
    ExitProcess(61);
}

static void exits(void) {
    printf("-- exits\n");
    static const struct {
        const char *how, *what;
        DWORD code;
    } cases[] = {
        {"heap", "after a thread ended with the heap's lock (rule)", 61},
        {"loader", "after one ended with the loader's lock, and a load (rule)", 62},
        {"suspended", "while a suspended thread has the heap's lock (rule)", 63},
        {"main", "by the last thread, after the first was ended", 64},
    };
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (int i = 0; i < 4; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(line, sizeof line, "\"%s\" %s", self, cases[i].how);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
            check("a child starts", 0);
            return;
        }
        if (WaitForSingleObject(pi.hProcess, LIMIT) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, LIMIT);
        GetExitCodeProcess(pi.hProcess, &code);
        if (code != cases[i].code)
            printf("  exit code %lu\n", (unsigned long)code);
        check(cases[i].what, code == cases[i].code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
}

int main(int argc, char **argv) {
    if (argc == 2)
        return child(argv[1]);
    if (argc == 3) {
        InitializeCriticalSection(&section);
        stress(atoi(argv[2]));
        return fails != 0;
    }
    running();
    waiting();
    counts();
    killed();
    sent_away();
    program_flags();
    odd_contexts();
    sockets();
    printf("-- threads that allocate\n");
    stress(2000);
    exits();
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
