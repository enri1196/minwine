// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `named-object-open`: OpenEventW or OpenMutexW, by name,
// of an event or a mutex another process created, alternately, and
// CloseHandle of the handle. The program starts its own exe as the
// creator ("hold <pid>"), which makes both objects, signals a named ready
// event and waits for a release event; the batch runs between the two.
// After the creator exits the names must no longer open.

#include "bench_named.h"

static WCHAR ready_name[40], release_name[40];

static void sync_names(DWORD pid) {
    named_names(pid);
    bench_hex_name(ready_name, L"MinwineBenchReady", pid);
    bench_hex_name(release_name, L"MinwineBenchRelease", pid);
}

__attribute__((noreturn)) static void hold(const WCHAR *operand) {
    sync_names(bench_parse_hex(operand));
    HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready_name);
    HANDLE release = OpenEventW(SYNCHRONIZE, FALSE, release_name);
    if (!ready || !release)
        bench_fail("child OpenEventW");
    HANDLE event, mutex;
    named_create(&event, &mutex);
    if (!SetEvent(ready) || WaitForSingleObject(release, 60000) != WAIT_OBJECT_0)
        bench_fail("child release");
    if (!CloseHandle(event) || !CloseHandle(mutex) || !CloseHandle(ready) || !CloseHandle(release))
        bench_fail("child CloseHandle");
    ExitProcess(0);
}

void entry(void) {
    const WCHAR *rest;
    if (bench_word(bench_args(), L"hold", &rest))
        hold(rest);
    sync_names(GetCurrentProcessId());
    HANDLE ready = CreateEventW(0, TRUE, FALSE, ready_name);
    HANDLE release = CreateEventW(0, TRUE, FALSE, release_name);
    if (!ready || !release)
        bench_fail("CreateEventW");
    bench_child_command(L"hold", 1);
    PROCESS_INFORMATION pi;
    bench_spawn(&pi);
    HANDLE waits[2] = {ready, pi.hProcess};
    if (WaitForMultipleObjects(2, waits, FALSE, 30000) != WAIT_OBJECT_0)
        bench_fail("child ready");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG ticks = named_batch(&checked);
    if (!SetEvent(release))
        bench_fail("SetEvent");
    bench_reap(&pi, 0);
    if (named_exist())
        bench_fail("names outlive their creator");
    if (!CloseHandle(ready) || !CloseHandle(release))
        bench_fail("CloseHandle");
    bench_report("named-object-open", OPERATIONS, frequency, 0, ticks, checked);
}
