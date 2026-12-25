// level: crt
// link: ntdll
//
// M11, D1277: ntdll's registered waits, work items and the older timer calls,
// compared with Wine: when the callbacks run and with what, and what
// deregistering answers with a callback running.

#include "m11_b_p04.h"

typedef VOID(CALLBACK *Waited)(void *, BOOLEAN);
NTP(RtlRegisterWait, HANDLE *, HANDLE, Waited, void *, ULONG, ULONG);
NTP(RtlDeregisterWait, HANDLE);
NTP(RtlDeregisterWaitEx, HANDLE, HANDLE);
NTP(RtlQueueWorkItem, void(NTAPI *)(void *), void *, ULONG);

static HANDLE object, ran, inside, leave, wait;
static LONG calls, timeouts;
static ULONG own;

static VOID CALLBACK count(void *context, BOOLEAN timed_out) {
    InterlockedIncrement((LONG *)context);
    if (timed_out)
        InterlockedIncrement(&timeouts);
    SetEvent(ran);
}
static VOID CALLBACK slow(void *context, BOOLEAN timed_out) {
    (void)context;
    (void)timed_out;
    SetEvent(inside);
    WaitForSingleObject(leave, 10000);
    InterlockedIncrement(&calls);
}
static VOID CALLBACK ends_itself(void *context, BOOLEAN timed_out) {
    (void)timed_out;
    own = RtlDeregisterWaitEx(wait, context);
    SetEvent(ran);
}
static VOID NTAPI work(void *context) {
    *(int *)context = 42;
    SetEvent(ran);
}
static DWORD WINAPI let_go(void *context) {
    (void)context;
    Sleep(100);
    SetEvent(leave);
    return 0;
}

static const char *waited(HANDLE h, DWORD ms) {
    return WaitForSingleObject(h, ms) == WAIT_OBJECT_0 ? "yes" : "no";
}

int main(void) {
    if (!(IMPORT(RtlRegisterWait) && IMPORT(RtlDeregisterWait) && IMPORT(RtlDeregisterWaitEx) &&
          IMPORT(RtlQueueWorkItem)))
        return 1;
    object = CreateEventW(NULL, FALSE, FALSE, NULL);
    ran = CreateEventW(NULL, FALSE, FALSE, NULL);
    inside = CreateEventW(NULL, FALSE, FALSE, NULL);
    leave = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);

    printf("register: %lx\n", RtlRegisterWait(&wait, object, count, &calls, INFINITE, WT_EXECUTEDEFAULT));
    for (int i = 0; i < 3; i++) {
        SetEvent(object);
        printf("called: %s\n", waited(ran, 5000));
    }
    printf("calls %ld, timed out %ld\n", calls, timeouts);
    printf("deregister, blocking: %lx\n", RtlDeregisterWaitEx(wait, INVALID_HANDLE_VALUE));
    SetEvent(object);
    printf("called after: %s\n", waited(ran, 100));
    ResetEvent(object);

    calls = 0;
    printf("once: %lx\n", RtlRegisterWait(&wait, object, count, &calls, 20, WT_EXECUTEONLYONCE));
    printf("called: %s\n", waited(ran, 5000));
    printf("called again: %s\n", waited(ran, 100));
    printf("calls %ld, timed out %ld\n", calls, timeouts);
    printf("deregister, blocking: %lx\n", RtlDeregisterWaitEx(wait, INVALID_HANDLE_VALUE));

    calls = 0;
    RtlRegisterWait(&wait, object, slow, NULL, INFINITE, WT_EXECUTEONLYONCE);
    SetEvent(object);
    printf("running: %s\n", waited(inside, 5000));
    printf("deregister, running: %lx\n", RtlDeregisterWaitEx(wait, done));
    printf("done: %s\n", waited(done, 50));
    SetEvent(leave);
    printf("done: %s, calls %ld\n", waited(done, 5000), calls);

    RtlRegisterWait(&wait, object, slow, NULL, INFINITE, WT_EXECUTEONLYONCE);
    SetEvent(object);
    printf("running: %s\n", waited(inside, 5000));
    HANDLE thread = CreateThread(NULL, 0, let_go, NULL, 0, NULL);
    printf("deregister, blocking and running: %lx, calls %ld\n", RtlDeregisterWaitEx(wait, INVALID_HANDLE_VALUE), calls);
    WaitForSingleObject(thread, 5000);

    RtlRegisterWait(&wait, object, ends_itself, done, INFINITE, WT_EXECUTEDEFAULT);
    SetEvent(object);
    printf("called: %s\n", waited(ran, 5000));
    printf("deregister in its callback: %lx, done: %s\n", own, waited(done, 5000));

    int answer = 0;
    printf("work item: %lx\n", RtlQueueWorkItem(work, &answer, WT_EXECUTEDEFAULT));
    printf("ran: %s, %d\n", waited(ran, 5000), answer);

    printf("deregister nothing: %lx\n", RtlDeregisterWait(NULL));
    RtlRegisterWait(&wait, object, count, &calls, INFINITE, WT_EXECUTEDEFAULT);
    printf("deregister, idle: %lx\n", RtlDeregisterWait(wait));

    // The Win32 calls over them.
    HANDLE win32;
    calls = 0;
    printf("RegisterWaitForSingleObject: %d\n", RegisterWaitForSingleObject(&win32, object, slow, NULL, INFINITE, 8));
    SetEvent(object);
    printf("running: %s\n", waited(inside, 5000));
    SetLastError(0);
    BOOL ok = UnregisterWaitEx(win32, done);
    printf("UnregisterWaitEx, running: %d, error %lu\n", ok, GetLastError());
    SetEvent(leave);
    printf("done: %s, calls %ld\n", waited(done, 5000), calls);
    SetLastError(0);
    ok = UnregisterWait(NULL);
    printf("UnregisterWait of NULL: %d, error %lu\n", ok, GetLastError());
    return 0;
}
