// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 07 follow-up (D349): an observation-only probe of
// NtQueueApcThreadEx and NtAlertResumeThread on native Windows (both
// undocumented; every status here is what decides minwine's). No verdict
// and no golden: every line is "observe <name> <value...>" and the program
// exits 0. NTSTATUS values print in hex. Both functions are resolved at run
// time ("observe missing <name>").
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// queue-ex (the reserve-handle argument: NULL, the special-APC flag, other
// values, a reserve object, an event, garbage; routine and thread checks;
// where the special APC runs), queue-ex-other (another thread's queue),
// alert-resume (a created-suspended thread whose first wait is alertable,
// a running thread in an alertable wait, a running thread not waiting,
// suspend counts, access, pseudo and exited threads, bad pointers).

#include "m9probe.h"

static HMODULE ntdll_;

typedef NTSTATUS(NTAPI *queue_ex_fn)(HANDLE, HANDLE, PVOID, PVOID, PVOID, PVOID);
typedef NTSTATUS(NTAPI *queue_fn)(HANDLE, PVOID, PVOID, PVOID, PVOID);
typedef NTSTATUS(NTAPI *alert_resume_fn)(HANDLE, PULONG);
typedef NTSTATUS(NTAPI *alert_fn)(HANDLE);
typedef NTSTATUS(NTAPI *test_alert_fn)(void);
typedef NTSTATUS(NTAPI *delay_fn)(BOOLEAN, PLARGE_INTEGER);
typedef NTSTATUS(NTAPI *wait_fn)(HANDLE, BOOLEAN, PLARGE_INTEGER);
typedef NTSTATUS(NTAPI *reserve_fn)(PHANDLE, POBJECT_ATTRIBUTES, ULONG);
typedef NTSTATUS(NTAPI *suspend_fn)(HANDLE, PULONG);

#define NF(type, name) ((type)(void *)resolve(ntdll_, #name))

static volatile LONG apc_runs;
static volatile ULONG_PTR apc_args[3];
static volatile DWORD apc_tid;

static void NTAPI apc_fn(PVOID a, PVOID b, PVOID c) {
    apc_args[0] = (ULONG_PTR)a;
    apc_args[1] = (ULONG_PTR)b;
    apc_args[2] = (ULONG_PTR)c;
    apc_tid = GetCurrentThreadId();
    InterlockedIncrement(&apc_runs);
}

static void reset_apc(void) {
    apc_runs = 0;
    apc_args[0] = apc_args[1] = apc_args[2] = 0;
    apc_tid = 0;
}

static void queue_ex(const char *name, HANDLE th, HANDLE reserve, PVOID routine) {
    reset_apc();
    NTSTATUS s = NF(queue_ex_fn, NtQueueApcThreadEx)(th, reserve, routine, (PVOID)1, (PVOID)2, (PVOID)3);
    LONG before = apc_runs;
    head("qex", name);
    hex((unsigned)s);
    out(" ran-before-wait=");
    dec(before);
    DWORD r = SleepEx(0, TRUE);
    out(" sleepex=");
    dec(r);
    out(" runs=");
    dec(apc_runs);
    out(" args=");
    dec(apc_args[0] == 1 && apc_args[1] == 2 && apc_args[2] == 3);
    out("\n");
}

static DWORD WINAPI parked_thread(void *p) {
    (void)p;
    return 0;
}

/// NtQueueApcThreadEx's status for a created-suspended thread, ended
/// without running: nothing queued there is ever called.
static void queue_ex_parked(const char *name, HANDLE reserve, PVOID routine) {
    HANDLE t = CreateThread(0, 0, parked_thread, 0, CREATE_SUSPENDED, 0);
    NTSTATUS s = NF(queue_ex_fn, NtQueueApcThreadEx)(t, reserve, routine, 0, 0, 0);
    obs_hex("qex-parked", name, (unsigned)s);
    TerminateThread(t, 0);
    WaitForSingleObject(t, 2000);
    CloseHandle(t);
}

static void family_queue_ex(void) {
    HANDLE self = GetCurrentThread();
    queue_ex("null-reserve", self, 0, (PVOID)apc_fn);
    queue_ex("special-flag", self, (HANDLE)1, (PVOID)apc_fn);
    queue_ex("value-2", self, (HANDLE)2, (PVOID)apc_fn);
    queue_ex("value-3", self, (HANDLE)3, (PVOID)apc_fn);
    queue_ex("value-4", self, (HANDLE)4, (PVOID)apc_fn);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    queue_ex("event-reserve", self, ev, (PVOID)apc_fn);
    queue_ex("garbage-reserve", self, (HANDLE)0x1234, (PVOID)apc_fn);
    queue_ex("minus-one-reserve", self, (HANDLE)(LONG_PTR)-1, (PVOID)apc_fn);
    queue_ex("minus-two-reserve", self, (HANDLE)(LONG_PTR)-2, (PVOID)apc_fn);
    // A real reserve object (type 0: a user APC reserve).
    HANDLE r = 0;
    NTSTATUS s = NF(reserve_fn, NtAllocateReserveObject)(&r, 0, 0);
    obs_hex("reserve-alloc", "", (unsigned)s);
    if (s == 0 && r) {
        queue_ex("reserve-object", self, r, (PVOID)apc_fn);
        queue_ex("reserve-object-reused", self, r, (PVOID)apc_fn);
        CloseHandle(r);
    }
    HANDLE r1 = 0;
    obs_hex("reserve-alloc-type1", "", (unsigned)NF(reserve_fn, NtAllocateReserveObject)(&r1, 0, 1));
    if (r1) {
        queue_ex("reserve-object-type1", self, r1, (PVOID)apc_fn);
        CloseHandle(r1);
    }
    // Routine checks, on a suspended thread that never runs them.
    queue_ex_parked("null-routine", 0, 0);
    queue_ex_parked("routine-outside-image", 0, (PVOID)0x12340000);
    queue_ex("bad-thread", (HANDLE)0x1234, 0, (PVOID)apc_fn);
    queue_ex("null-thread", 0, 0, (PVOID)apc_fn);
    queue_ex("event-thread", ev, 0, (PVOID)apc_fn);
    queue_ex("process-pseudo", GetCurrentProcess(), 0, (PVOID)apc_fn);
    HANDLE weak = 0;
    DuplicateHandle(GetCurrentProcess(), self, GetCurrentProcess(), &weak, THREAD_QUERY_INFORMATION, FALSE, 0);
    queue_ex("no-set-context-access", weak, 0, (PVOID)apc_fn);
    CloseHandle(weak);
    HANDLE ctx = 0;
    DuplicateHandle(GetCurrentProcess(), self, GetCurrentProcess(), &ctx, THREAD_SET_CONTEXT, FALSE, 0);
    queue_ex("set-context-access", ctx, 0, (PVOID)apc_fn);
    CloseHandle(ctx);
    // NtQueueApcThread's own answers, to compare.
    HANDLE pk = CreateThread(0, 0, parked_thread, 0, CREATE_SUSPENDED, 0);
    obs_hex("q-null-routine", "", (unsigned)NF(queue_fn, NtQueueApcThread)(pk, 0, 0, 0, 0));
    obs_hex("q-outside-image", "", (unsigned)NF(queue_fn, NtQueueApcThread)(pk, (PVOID)0x12340000, 0, 0, 0));
    TerminateThread(pk, 0);
    WaitForSingleObject(pk, 2000);
    CloseHandle(pk);
    // The special APC: where does it run? Before the call returns, at the
    // next system call, or only in an alertable wait?
    reset_apc();
    s = NF(queue_ex_fn, NtQueueApcThreadEx)(self, (HANDLE)1, (PVOID)apc_fn, (PVOID)1, (PVOID)2, (PVOID)3);
    LONG at_return = apc_runs;
    GetTickCount();
    LONG after_tick = apc_runs;
    Sleep(0);
    LONG after_sleep0 = apc_runs;
    head("qex-special-where", "");
    hex((unsigned)s);
    out(" at-return=");
    dec(at_return);
    out(" after-gettickcount=");
    dec(after_tick);
    out(" after-sleep0=");
    dec(after_sleep0);
    SleepEx(0, TRUE);
    out(" after-alertable=");
    dec(apc_runs);
    out("\n");
    // kernel32's QueueUserAPC2 (Windows 11), if there.
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    obs("kernel32-has-QueueUserAPC2", "", has_export(k32, "QueueUserAPC2"));
    CloseHandle(ev);
}

static HANDLE spin_stop;
static volatile LONG spin_seen;
static DWORD WINAPI spin_thread(void *p) {
    (void)p;
    while (WaitForSingleObject(spin_stop, 0) != WAIT_OBJECT_0)
        spin_seen = apc_runs;
    return 0;
}

static DWORD WINAPI alertable_thread(void *p) {
    (void)p;
    SleepEx(5000, TRUE);
    return 0;
}

static void family_queue_ex_other(void) {
    // A running thread that never waits alertably: the special APC runs
    // there (it interrupts), a normal one does not.
    spin_stop = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, spin_thread, 0, 0, 0);
    Sleep(50);
    reset_apc();
    NTSTATUS s = NF(queue_ex_fn, NtQueueApcThreadEx)(t, 0, (PVOID)apc_fn, (PVOID)1, (PVOID)2, (PVOID)3);
    Sleep(200);
    obs2("qex-other-running-normal", "", (unsigned)s, apc_runs);
    reset_apc();
    s = NF(queue_ex_fn, NtQueueApcThreadEx)(t, (HANDLE)1, (PVOID)apc_fn, (PVOID)1, (PVOID)2, (PVOID)3);
    Sleep(200);
    head("qex-other-running-special", "");
    hex((unsigned)s);
    out(" runs=");
    dec(apc_runs);
    out(" on-target=");
    dec(apc_tid == GetThreadId(t));
    out("\n");
    SetEvent(spin_stop);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    // A thread in an alertable wait.
    reset_apc();
    t = CreateThread(0, 0, alertable_thread, 0, 0, 0);
    Sleep(50);
    s = NF(queue_ex_fn, NtQueueApcThreadEx)(t, 0, (PVOID)apc_fn, (PVOID)1, (PVOID)2, (PVOID)3);
    DWORD w = WaitForSingleObject(t, 2000);
    obs2("qex-other-alertable", "", (unsigned)s, apc_runs);
    obs("qex-other-alertable-ended", "", w);
    CloseHandle(t);
    // An exited thread.
    t = CreateThread(0, 0, alertable_thread, 0, CREATE_SUSPENDED, 0);
    TerminateThread(t, 0);
    WaitForSingleObject(t, 2000);
    reset_apc();
    s = NF(queue_ex_fn, NtQueueApcThreadEx)(t, 0, (PVOID)apc_fn, 0, 0, 0);
    obs_hex("qex-exited-thread", "", (unsigned)s);
    CloseHandle(t);
    CloseHandle(spin_stop);
}

// ------------------------------------------------------------ alert-resume

static volatile NTSTATUS first_status;
static volatile NTSTATUS second_status;
static volatile LONG started;

static DWORD WINAPI delay_alertable_first(void *p) {
    (void)p;
    started = 1;
    LARGE_INTEGER t;
    t.QuadPart = -20000000; // 2 s
    first_status = NF(delay_fn, NtDelayExecution)(TRUE, &t);
    t.QuadPart = -1000000; // 100 ms
    second_status = NF(delay_fn, NtDelayExecution)(TRUE, &t);
    return 0;
}

static DWORD WINAPI wait_alertable_first(void *p) {
    started = 1;
    LARGE_INTEGER t;
    t.QuadPart = -20000000;
    first_status = NF(wait_fn, NtWaitForSingleObject)((HANDLE)p, TRUE, &t);
    return 0;
}

static DWORD WINAPI nonalertable_then_alertable(void *p) {
    (void)p;
    started = 1;
    LARGE_INTEGER t;
    t.QuadPart = -3000000; // 300 ms
    first_status = NF(delay_fn, NtDelayExecution)(FALSE, &t);
    t.QuadPart = -1000000;
    second_status = NF(delay_fn, NtDelayExecution)(TRUE, &t);
    return 0;
}

static DWORD WINAPI test_alert_first(void *p) {
    (void)p;
    started = 1;
    first_status = NF(test_alert_fn, NtTestAlert)();
    LARGE_INTEGER t;
    t.QuadPart = -1000000;
    second_status = NF(delay_fn, NtDelayExecution)(TRUE, &t);
    return 0;
}

static void reset_thread_state(void) {
    first_status = 0x7777;
    second_status = 0x7777;
    started = 0;
}

static void alert_resume(const char *name, HANDLE t, PULONG count) {
    NTSTATUS s = NF(alert_resume_fn, NtAlertResumeThread)(t, count);
    head("ar", name);
    hex((unsigned)s);
    if (count && (ULONG_PTR)count > 0x10000) {
        out(" count=");
        dec(*count == 0xdead ? -1 : (long long)*count);
    }
    out("\n");
}

static void after(const char *name, HANDLE t) {
    DWORD w = WaitForSingleObject(t, 5000);
    head("ar-thread", name);
    out("ended=");
    dec(w == WAIT_OBJECT_0);
    out(" started=");
    dec(started);
    out(" first=");
    hex((unsigned)first_status);
    out(" second=");
    hex((unsigned)second_status);
    out("\n");
}

static void family_alert_resume(void) {
    ULONG c;
    // A created-suspended thread whose first call is an alertable delay.
    reset_thread_state();
    HANDLE t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    c = 0xdead;
    alert_resume("suspended-delay", t, &c);
    after("suspended-delay", t);
    CloseHandle(t);
    // ... an alertable wait on an event.
    reset_thread_state();
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    t = CreateThread(0, 0, wait_alertable_first, ev, CREATE_SUSPENDED, 0);
    c = 0xdead;
    alert_resume("suspended-wait", t, &c);
    after("suspended-wait", t);
    CloseHandle(t);
    // ... NtTestAlert first.
    reset_thread_state();
    t = CreateThread(0, 0, test_alert_first, 0, CREATE_SUSPENDED, 0);
    c = 0xdead;
    alert_resume("suspended-testalert", t, &c);
    after("suspended-testalert", t);
    CloseHandle(t);
    // Suspended twice: one resume.
    reset_thread_state();
    t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    DWORD sc = SuspendThread(t);
    obs("suspend-again-previous", "", sc);
    c = 0xdead;
    alert_resume("suspended-twice", t, &c);
    Sleep(100);
    obs("suspended-twice-started", "", started);
    DWORD rc = ResumeThread(t);
    obs("suspended-twice-resume-previous", "", rc);
    after("suspended-twice", t);
    CloseHandle(t);
    // A running thread in an alertable delay.
    reset_thread_state();
    t = CreateThread(0, 0, delay_alertable_first, 0, 0, 0);
    while (!started)
        Sleep(1);
    Sleep(50);
    c = 0xdead;
    alert_resume("running-alertable", t, &c);
    after("running-alertable", t);
    CloseHandle(t);
    // A running thread in a non-alertable delay: the alert waits for the
    // next alertable wait.
    reset_thread_state();
    t = CreateThread(0, 0, nonalertable_then_alertable, 0, 0, 0);
    while (!started)
        Sleep(1);
    Sleep(50);
    c = 0xdead;
    alert_resume("running-nonalertable", t, &c);
    after("running-nonalertable", t);
    CloseHandle(t);
    // NULL count.
    reset_thread_state();
    t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    alert_resume("null-count", t, 0);
    after("null-count", t);
    CloseHandle(t);
    // Bad count pointer: is the thread resumed anyway?
    reset_thread_state();
    t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    alert_resume("bad-count", t, (PULONG)0x10);
    Sleep(100);
    obs("bad-count-started", "", started);
    ResumeThread(t);
    after("bad-count", t);
    CloseHandle(t);
    // Access.
    static const struct {
        const char *name;
        ACCESS_MASK access;
    } acc[] = {
        {"access-suspend-resume", THREAD_SUSPEND_RESUME},
        {"access-alert", 0x0004},
        {"access-suspend-resume-alert", THREAD_SUSPEND_RESUME | 0x0004},
        {"access-query", THREAD_QUERY_INFORMATION},
    };
    for (unsigned i = 0; i < sizeof acc / sizeof acc[0]; i++) {
        reset_thread_state();
        t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
        HANDLE d = 0;
        DuplicateHandle(GetCurrentProcess(), t, GetCurrentProcess(), &d, acc[i].access, FALSE, 0);
        c = 0xdead;
        alert_resume(acc[i].name, d, &c);
        Sleep(100);
        head("ar-started", acc[i].name);
        dec(started);
        out("\n");
        ResumeThread(t);
        after(acc[i].name, t);
        CloseHandle(d);
        CloseHandle(t);
    }
    // The calling thread itself.
    c = 0xdead;
    alert_resume("self-pseudo", GetCurrentThread(), &c);
    obs_hex("self-testalert-after", "", (unsigned)NF(test_alert_fn, NtTestAlert)());
    c = 0xdead;
    alert_resume("self-pseudo-again", GetCurrentThread(), &c);
    LARGE_INTEGER z;
    z.QuadPart = -10000;
    obs_hex("self-delay-alertable-after", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    obs_hex("self-delay-alertable-again", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    // Does NtTestAlert take NtAlertResumeThread's alert?
    alert_resume("self-pseudo-test", GetCurrentThread(), &c);
    obs_hex("self-test-1", "", (unsigned)NF(test_alert_fn, NtTestAlert)());
    obs_hex("self-test-1-delay", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    obs_hex("self-test-1-delay-again", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    // Both alerts: NtAlertThread's and NtAlertResumeThread's.
    alert_resume("self-pseudo-both", GetCurrentThread(), &c);
    NF(alert_fn, NtAlertThread)(GetCurrentThread());
    obs_hex("self-both-test", "", (unsigned)NF(test_alert_fn, NtTestAlert)());
    obs_hex("self-both-test-again", "", (unsigned)NF(test_alert_fn, NtTestAlert)());
    obs_hex("self-both-delay", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    obs_hex("self-both-delay-again", "", (unsigned)NF(delay_fn, NtDelayExecution)(TRUE, &z));
    // A non-alertable wait leaves it; an APC and the alert together.
    alert_resume("self-pseudo-apc", GetCurrentThread(), &c);
    reset_apc();
    NF(queue_fn, NtQueueApcThread)(GetCurrentThread(), (PVOID)apc_fn, (PVOID)1, (PVOID)2, (PVOID)3);
    obs_hex("self-apc-nonalertable-delay", "", (unsigned)NF(delay_fn, NtDelayExecution)(FALSE, &z));
    NTSTATUS d1 = NF(delay_fn, NtDelayExecution)(TRUE, &z);
    LONG r1 = apc_runs;
    NTSTATUS d2 = NF(delay_fn, NtDelayExecution)(TRUE, &z);
    head("self-apc-and-alert", "");
    hex((unsigned)d1);
    out(" runs=");
    dec(r1);
    out(" then=");
    hex((unsigned)d2);
    out(" runs=");
    dec(apc_runs);
    out("\n");
    HANDLE me = 0;
    DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &me, 0, FALSE, DUPLICATE_SAME_ACCESS);
    c = 0xdead;
    alert_resume("self-real-handle", me, &c);
    obs_hex("self-real-testalert", "", (unsigned)NF(test_alert_fn, NtTestAlert)());
    CloseHandle(me);
    // An exited thread.
    t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    TerminateThread(t, 0);
    WaitForSingleObject(t, 2000);
    c = 0xdead;
    alert_resume("exited", t, &c);
    CloseHandle(t);
    // Bad handles.
    c = 0xdead;
    alert_resume("bad-handle", (HANDLE)0x1234, &c);
    c = 0xdead;
    alert_resume("null-handle", 0, &c);
    c = 0xdead;
    alert_resume("event-handle", ev, &c);
    c = 0xdead;
    alert_resume("process-pseudo", GetCurrentProcess(), &c);
    // NtAlertThread on a suspended thread, to compare: the alert is kept.
    reset_thread_state();
    t = CreateThread(0, 0, delay_alertable_first, 0, CREATE_SUSPENDED, 0);
    obs_hex("alert-suspended", "", (unsigned)NF(alert_fn, NtAlertThread)(t));
    ResumeThread(t);
    after("alert-then-resume", t);
    CloseHandle(t);
    // NtResumeThread's own count on a running thread.
    t = CreateThread(0, 0, alertable_thread, 0, 0, 0);
    c = 0xdead;
    NTSTATUS s = NF(suspend_fn, NtResumeThread)(t, &c);
    obs2("resume-running", "", (unsigned)s, c);
    NF(alert_fn, NtAlertThread)(t);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(ev);
}

void entry(void) {
    tr_init();
    ntdll_ = GetModuleHandleW(L"ntdll.dll");
    obs("ntdll-has-NtQueueApcThreadEx", "", has_export(ntdll_, "NtQueueApcThreadEx"));
    obs("ntdll-has-ZwQueueApcThreadEx", "", has_export(ntdll_, "ZwQueueApcThreadEx"));
    obs("ntdll-has-NtQueueApcThreadEx2", "", has_export(ntdll_, "NtQueueApcThreadEx2"));
    obs("ntdll-has-NtAlertResumeThread", "", has_export(ntdll_, "NtAlertResumeThread"));
    obs("ntdll-has-ZwAlertResumeThread", "", has_export(ntdll_, "ZwAlertResumeThread"));
    if (fam("queue-ex", family_queue_ex) && fam("queue-ex-other", family_queue_ex_other) &&
        fam("alert-resume", family_alert_resume))
        out("observe done\n");
    ExitProcess(0);
}
