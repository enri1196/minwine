// level: crt
// link: advapi32 ntdll
//
// M11, D1301, self-checking (D49, oracle = no: Wine lacks the reserve kinds'
// rules and the session calls): reserve objects, the session and activity
// references. What a reserve for an APC answers is native run r2 of
// m9_apc_ex_probe (docs/m9-evidence/task07-apc-ex-probe-r2-windows); the rest
// is phnt's and run 51923981536's (D1331). "observe" lines are inferred rules, for a native run.
#include "m11_b_p05.h"

#define E_PARAM_2 ((ST)0xC00000F0)

static int runs;
static ULONG_PTR seen;

static void NTAPI routine(void *a, void *b, void *c) {
    runs++;
    seen = (ULONG_PTR)a * 100 + (ULONG_PTR)b * 10 + (ULONG_PTR)c;
}

static void reserves(void) {
    FN(ST, NtAllocateReserveObject, HANDLE *, OBJECT_ATTRIBUTES *, int);
    FN(ST, NtQueueApcThreadEx, HANDLE, HANDLE, void *, void *, void *, void *);
    FN(ST, NtSetIoCompletionEx, HANDLE, HANDLE, void *, void *, ST, ULONG_PTR);
    HANDLE apc = NULL, packet = NULL, none = NULL, me = GetCurrentThread();
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    WANT(NtAllocateReserveObject(&apc, NULL, 0), OK);
    WANT(NtAllocateReserveObject(&packet, NULL, 1), OK);
    WANT(NtAllocateReserveObject(&none, NULL, 2), E_PARAM);
    WANT(NtAllocateReserveObject(NULL, NULL, 0), E_AV);
    // A reserve has no name (known only from Wine).
    WCHAR text[] = L"\\BaseNamedObjects\\p05-reserve";
    UNICODE_STRING us = {sizeof text - 2, sizeof text, text};
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, &us, 0, NULL, NULL);
    WANT(NtAllocateReserveObject(&none, &oa, 0), E_NAME_INVALID);

    WANT(NtQueueApcThreadEx(me, apc, (void *)routine, (void *)1, (void *)2, (void *)3), OK);
    observe("an APC reserve in use", (ULONG)NtQueueApcThreadEx(me, apc, (void *)routine, NULL, NULL, NULL));
    check("not yet", runs == 0);
    check("the wait ends for it", SleepEx(0, TRUE) == WAIT_IO_COMPLETION);
    check("run once", runs == 1 && seen == 123);
    WANT(NtQueueApcThreadEx(me, apc, (void *)routine, (void *)4, (void *)5, (void *)6), OK);
    check("run again", SleepEx(0, TRUE) == WAIT_IO_COMPLETION && runs == 2 && seen == 456);
    WANT(NtQueueApcThreadEx(me, packet, (void *)routine, NULL, NULL, NULL), E_TYPE);
    WANT(NtQueueApcThreadEx(me, event, (void *)routine, NULL, NULL, NULL), E_TYPE);

    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    DWORD n;
    ULONG_PTR key;
    OVERLAPPED *o;
    WANT(NtSetIoCompletionEx(port, packet, (void *)7, (void *)8, OK, 9), OK);
    WANT(NtSetIoCompletionEx(port, packet, (void *)7, (void *)8, OK, 9), E_PARAM_2);
    check("the packet", GetQueuedCompletionStatus(port, &n, &key, &o, 0) && n == 9 && key == 7 && o == (void *)8);
    check("only one", !GetQueuedCompletionStatus(port, &n, &key, &o, 0));
    WANT(NtSetIoCompletionEx(port, packet, (void *)1, NULL, OK, 0), OK);
    WANT(NtSetIoCompletionEx(port, apc, NULL, NULL, OK, 0), E_TYPE);
    WANT(NtSetIoCompletionEx(port, event, NULL, NULL, OK, 0), E_TYPE);
    WANT(NtSetIoCompletionEx(port, STALE_HANDLE, NULL, NULL, OK, 0), E_HANDLE_);
    // The packet is still there without the handle.
    CloseHandle(packet);
    check("the second packet", GetQueuedCompletionStatus(port, &n, &key, &o, 0) && key == 1);
    CloseHandle(apc), CloseHandle(event), CloseHandle(port);
}

static void session(void) {
    FN(ST, NtOpenSession, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
    FN(ST, NtNotifyChangeSession, HANDLE, ULONG, LARGE_INTEGER *, int, int, int, void *, ULONG);
    FN(ST, NtAcquireProcessActivityReference, HANDLE *, HANDLE, int);
    WCHAR name[64];
    UNICODE_STRING us = {0, sizeof name, name};
    OBJECT_ATTRIBUTES oa;
    HANDLE h = NULL, a = NULL;
    DWORD id = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &id);
    check("the PEB's session", NtCurrentTeb()->ProcessEnvironmentBlock->SessionId == id);
    us.Length = (USHORT)(2 * swprintf(name, 64, L"\\KernelObjects\\Session%lu", (unsigned long)id));
    InitializeObjectAttributes(&oa, &us, 0, NULL, NULL);
    WANT(NtOpenSession(&h, 1, &oa), OK);
    // An administrator has it (that run).
    observe("the right to change it", (ULONG)NtOpenSession(&a, 2, &oa));
    LARGE_INTEGER now = {0};
    char payload[0x101] = {0};
    WANT(NtNotifyChangeSession(h, 1, &now, 0, 3, 3, payload, sizeof payload), (ST)0xC00000F4);
    WANT(NtNotifyChangeSession(h, 1, &now, 0, 3, 3, NULL, 0), E_DENIED);
    CloseHandle(h);
    name[us.Length / 2 - 1] = L'x';
    WANT(NtOpenSession(&h, 1, &oa), E_NAME_NOT_FOUND);
    WANT(NtOpenSession(NULL, 1, &oa), E_AV);

    // Refused to an administrator too, before the handle is looked at.
    WANT(NtAcquireProcessActivityReference(&a, GetCurrentProcess(), 0), E_DENIED);
    WANT(NtAcquireProcessActivityReference(&a, GetCurrentProcess(), 1), (ST)0xC00000F1);
    WANT(NtAcquireProcessActivityReference(&a, STALE_HANDLE, 0), E_DENIED);
    WANT(NtAcquireProcessActivityReference(&a, GetCurrentThread(), 0), E_DENIED);
}

int main(void) {
    const char *const names[] = {"AllocateReserveObject", "OpenSession", "NotifyChangeSession",
                                 "AcquireProcessActivityReference"};
    twins(names, 4);
    reserves();
    session();
    printf("failures: %d\n", fails);
    return fails != 0;
}
