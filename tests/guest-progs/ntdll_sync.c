// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M6: the native synchronization and thread calls and their statuses.
// Events, mutants and semaphores (create, open, query, release limits),
// named objects in \BaseNamedObjects, waits and their error statuses,
// delays, thread creation with NtCreateThreadEx and RtlCreateUserThread,
// the thread queries, and the address waits and thread alerts. Only what
// is deterministic is printed. Where the pinned Wine differs from Windows
// the check is in m6_selfcheck.c instead.

#include "ntdll.h"

static void status(const char *label, NTSTATUS s) {
    show(label, (u32)s);
}

static UNICODE_STRING name;
static OBJECT_ATTRIBUTES oa;

static OBJECT_ATTRIBUTES *named(const u16 *n) {
    RtlInitUnicodeString(&name, n);
    attrs(&oa, &name, 0);
    return &oa;
}

static void events(void) {
    HANDLE e = 0;
    status("create", NtCreateEvent(&e, 0x1F0003, 0, 0, 0));
    int prev = -1;
    status("set", NtSetEvent(e, &prev));
    show("previous", prev);
    status("set again", NtSetEvent(e, &prev));
    show("previous", prev);
    u32 info[2] = {9, 9}, len = 0;
    status("query", NtQueryEvent(e, 0, info, 8, &len));
    show("type", info[0]);
    show("state", info[1]);
    show("length", len);
    status("query bad class", NtQueryEvent(e, 1, info, 8, 0));
    status("query short", NtQueryEvent(e, 0, info, 4, 0));
    status("reset", NtResetEvent(e, &prev));
    show("previous", prev);
    status("pulse", NtPulseEvent(e, 0));
    status("clear", NtClearEvent(e));
    i64 zero = 0;
    status("wait unsignaled", NtWaitForSingleObject(e, 0, &zero));
    HANDLE bad = 0;
    status("create bad type", NtCreateEvent(&bad, 0x1F0003, 0, 2, 0));
    status("set bad handle", NtSetEvent((HANDLE)0x1234, 0));
    HANDLE m = 0;
    NtCreateMutant(&m, 0x1F0001, 0, 0);
    status("set a mutant", NtSetEvent(m, 0));
    NtClose(m);
    NtClose(e);
}

static void mutants_and_semaphores(void) {
    HANDLE m = 0;
    status("mutant owned", NtCreateMutant(&m, 0x1F0001, 0, 1));
    int info[2] = {9, 9};
    NtQueryMutant(m, 0, info, 8, 0);
    show("count", (u32)info[0]);
    show("owned by caller", info[1] & 0xFF);
    int prev = 9;
    status("release", NtReleaseMutant(m, &prev));
    show("previous", (u32)prev);
    status("release unowned", NtReleaseMutant(m, 0));
    NtClose(m);

    HANDLE s = 0;
    status("semaphore", NtCreateSemaphore(&s, 0x1F0003, 0, 1, 2));
    status("release", NtReleaseSemaphore(s, 1, &prev));
    show("previous", (u32)prev);
    status("over limit", NtReleaseSemaphore(s, 1, 0));
    status("zero count", NtReleaseSemaphore(s, 0, 0));
    NtQuerySemaphore(s, 0, info, 8, 0);
    show("current", (u32)info[0]);
    show("maximum", (u32)info[1]);
    HANDLE bad = 0;
    status("initial over maximum", NtCreateSemaphore(&bad, 0x1F0003, 0, 3, 2));
    status("zero maximum", NtCreateSemaphore(&bad, 0x1F0003, 0, 0, 0));
    NtClose(s);
}

static void names(void) {
    HANDLE a = 0, b = 0, c = 0;
    status("named", NtCreateEvent(&a, 0x1F0003, named(u"\\BaseNamedObjects\\m6-native"), 0, 0));
    status("again", NtCreateEvent(&b, 0x1F0003, named(u"\\BaseNamedObjects\\m6-native"), 0, 0));
    oa.Attributes |= 0x80; // OBJ_OPENIF
    status("again openif", NtCreateEvent(&b, 0x1F0003, &oa, 0, 0));
    status("open", NtOpenEvent(&c, 0x100000, named(u"\\BaseNamedObjects\\M6-NATIVE")));
    NtClose(c);
    status("other type", NtCreateSemaphore(&c, 0x1F0003, named(u"\\BaseNamedObjects\\m6-native"), 0, 1));
    status("open as semaphore", NtOpenSemaphore(&c, 0x100000, named(u"\\BaseNamedObjects\\m6-native")));
    status("missing", NtOpenEvent(&c, 0x100000, named(u"\\BaseNamedObjects\\m6-missing")));
    status("no directory", NtCreateEvent(&c, 0x1F0003, named(u"\\NoSuchDirectory\\x"), 0, 0));
    status("relative", NtCreateEvent(&c, 0x1F0003, named(u"m6-relative"), 0, 0));
    status("open nameless", NtOpenEvent(&c, 0x100000, 0));
    NtClose(a);
    NtClose(b);
    status("gone", NtOpenEvent(&c, 0x100000, named(u"\\BaseNamedObjects\\m6-native")));
}

static void waits(void) {
    HANDLE e[2] = {0, 0};
    NtCreateEvent(&e[0], 0x1F0003, 0, 0, 1);
    NtCreateEvent(&e[1], 0x1F0003, 0, 1, 0);
    i64 zero = 0, short_wait = -10 * 10000;
    status("any", NtWaitForMultipleObjects(2, e, 1, 0, &zero));
    status("all missing", NtWaitForMultipleObjects(2, e, 0, 0, &short_wait));
    status("count 0", NtWaitForMultipleObjects(0, e, 1, 0, &zero));
    status("count 65", NtWaitForMultipleObjects(65, e, 1, 0, &zero));
    status("bad handle", NtWaitForSingleObject((HANDLE)0x1234, 0, &zero));
    status("signal and wait", NtSignalAndWaitForSingleObject(e[1], e[1], 0, &zero));
    status("delay", NtDelayExecution(0, &short_wait));
    status("delay alertable", NtDelayExecution(1, &zero));
    NTSTATUS y = NtYieldExecution();
    check("yield", y == 0 || y == 0x40000024);
    NtClose(e[0]);
    NtClose(e[1]);
}

static u32 WINAPI_ret(void *p) {
    return (u32)(u64)p;
}

static volatile int alerted_value;

static u32 waiter(void *p) {
    (void)p;
    int undesired = 0;
    while (alerted_value == undesired)
        RtlWaitOnAddress((const void *)&alerted_value, &undesired, 4, 0);
    return alerted_value;
}

static void threads(void) {
    HANDLE t = 0;
    CLIENT_ID cid = {0, 0};
    struct {
        u64 total;
        u64 attribute, size;
        void *value;
        u64 *ret;
    } list = {sizeof list, 0x10003, sizeof cid, &cid, 0};
    status("create", NtCreateThreadEx(&t, 0x1FFFFF, 0, CURRENT_PROCESS, (void *)WINAPI_ret, (void *)0x2A, 1, 0, 0, 0,
                                      &list));
    check("client id", cid.UniqueThread != 0 && cid.UniqueProcess != 0);
    struct {
        NTSTATUS exit;
        void *teb;
        CLIENT_ID cid;
        u64 affinity;
        int priority, base;
    } basic;
    status("query", NtQueryInformationThread(t, 0, &basic, sizeof basic, 0));
    show("exit status", (u32)basic.exit);
    check("same id", basic.cid.UniqueThread == cid.UniqueThread);
    u32 n = 9;
    status("suspend count", NtQueryInformationThread(t, 35, &n, 4, 0));
    show("count", n);
    status("resume", NtResumeThread(t, &n));
    show("previous", n);
    status("wait", NtWaitForSingleObject(t, 0, 0));
    NtQueryInformationThread(t, 0, &basic, sizeof basic, 0);
    show("exit status", (u32)basic.exit);
    u32 ended = 9;
    status("terminated", NtQueryInformationThread(t, 20, &ended, 4, 0));
    show("is terminated", ended);
    HANDLE o = 0;
    OBJECT_ATTRIBUTES none;
    attrs(&none, 0, 0);
    status("open", NtOpenThread(&o, 0x100000, &none, &cid));
    NtClose(o);
    NtClose(t);
    CLIENT_ID bad = {0, (HANDLE)3};
    status("open bad id", NtOpenThread(&o, 0x100000, &none, &bad));
    u32 last = 9;
    status("am i last", NtQueryInformationThread(CURRENT_THREAD, 12, &last, 4, 0));
    show("last", last);

    alerted_value = 0;
    status("rtl create", RtlCreateUserThread(CURRENT_PROCESS, 0, 0, 0, 0, 0, (void *)waiter, 0, &t, &cid));
    i64 wait = -20 * 10000;
    NtDelayExecution(0, &wait);
    alerted_value = 7;
    RtlWakeAddressSingle((const void *)&alerted_value);
    NtWaitForSingleObject(t, 0, 0);
    NtQueryInformationThread(t, 0, &basic, sizeof basic, 0);
    show("woken with", (u32)basic.exit);
    NtClose(t);

    int value = 1, other = 2;
    status("address different", RtlWaitOnAddress(&value, &other, 4, 0));
    i64 short_wait = -10 * 10000;
    status("address timeout", RtlWaitOnAddress(&value, &value, 4, &short_wait));
    status("address bad size", RtlWaitOnAddress(&value, &value, 3, &short_wait));
    u64 me = (u64)*(HANDLE *)(teb() + 0x48);
    status("alert self", NtAlertThreadByThreadId((HANDLE)me));
    status("wait alerted", NtWaitForAlertByThreadId(&value, &short_wait));
    status("wait timeout", NtWaitForAlertByThreadId(&value, &short_wait));
}

void entry(void) {
    out("events\n");
    events();
    out("mutants and semaphores\n");
    mutants_and_semaphores();
    out("names\n");
    names();
    out("waits\n");
    waits();
    out("threads\n");
    threads();
    out("done\n");
    NtTerminateProcess(CURRENT_PROCESS, 0);
}
