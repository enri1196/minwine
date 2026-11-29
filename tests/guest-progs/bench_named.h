// Shared by the named-object benchmarks: open by name, and close, an event
// and a mutex that a creator made, alternately. The event is a set
// manual-reset event, so an opened handle can be checked to be the
// creator's object. Names carry the creating run's parent process id.

#include "bench_child.h"

#define OPERATIONS 100000

static WCHAR event_name[40], mutex_name[40];

static void named_names(DWORD pid) {
    bench_hex_name(event_name, L"MinwineBenchEvent", pid);
    bench_hex_name(mutex_name, L"MinwineBenchMutex", pid);
}

/// Create the set event and the unowned mutex; neither may exist yet.
static void named_create(HANDLE *event, HANDLE *mutex) {
    *event = CreateEventW(0, TRUE, TRUE, event_name);
    if (!*event || GetLastError() == ERROR_ALREADY_EXISTS)
        bench_fail("CreateEventW");
    *mutex = CreateMutexW(0, FALSE, mutex_name);
    if (!*mutex || GetLastError() == ERROR_ALREADY_EXISTS)
        bench_fail("CreateMutexW");
}

/// Whether either name still opens.
static int named_exist(void) {
    HANDLE e = OpenEventW(SYNCHRONIZE, FALSE, event_name);
    HANDLE m = OpenMutexW(SYNCHRONIZE, FALSE, mutex_name);
    if (e)
        CloseHandle(e);
    if (m)
        CloseHandle(m);
    return e || m;
}

/// The timed batch: OPERATIONS opens, each closed; returns the ticks and
/// counts the checked operations in `*checked`.
static LONGLONG named_batch(long long *checked) {
    HANDLE h = OpenEventW(SYNCHRONIZE, FALSE, event_name);
    if (!h || WaitForSingleObject(h, 0) != WAIT_OBJECT_0 || !CloseHandle(h))
        bench_fail("the creator's event");
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        h = i & 1 ? OpenMutexW(SYNCHRONIZE, FALSE, mutex_name)
                  : OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, FALSE, event_name);
        if (!h)
            bench_fail(i & 1 ? "OpenMutexW" : "OpenEventW");
        if (!CloseHandle(h))
            bench_fail("CloseHandle");
        ++*checked;
    }
    return bench_now() - start;
}
