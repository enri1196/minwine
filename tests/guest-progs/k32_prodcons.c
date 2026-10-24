// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M6 exit criterion: a producer/consumer over the broker's objects, run
// 1000 times in a row under both gateways (`cargo xtask conformance
// --repeat 1000 k32_prodcons`). Three producers put numbered items into a
// ring guarded by a mutex, with "free" and "used" semaphores counting the
// slots; three consumers take them until each has seen a stop item. The
// totals are deterministic whatever the interleaving.

#include "k32.h"

#define PRODUCERS 3
#define CONSUMERS 3
#define PER_PRODUCER 200
#define SLOTS 8
#define STOP 0

static HANDLE mutex, free_slots, used_slots, started;
static LONG ring[SLOTS];
static int put_at, take_at;
static LONG taken[CONSUMERS];
static LONGLONG sums[CONSUMERS];

static void put(LONG v) {
    WaitForSingleObject(free_slots, INFINITE);
    WaitForSingleObject(mutex, INFINITE);
    ring[put_at] = v;
    put_at = (put_at + 1) % SLOTS;
    ReleaseMutex(mutex);
    ReleaseSemaphore(used_slots, 1, 0);
}

static LONG take(void) {
    WaitForSingleObject(used_slots, INFINITE);
    WaitForSingleObject(mutex, INFINITE);
    LONG v = ring[take_at];
    take_at = (take_at + 1) % SLOTS;
    ReleaseMutex(mutex);
    ReleaseSemaphore(free_slots, 1, 0);
    return v;
}

static DWORD WINAPI producer(LPVOID p) {
    LONG base = (LONG)(ULONG_PTR)p * 1000;
    WaitForSingleObject(started, INFINITE);
    for (LONG i = 1; i <= PER_PRODUCER; i++)
        put(base + i);
    return 0;
}

static DWORD WINAPI consumer(LPVOID p) {
    int me = (int)(ULONG_PTR)p;
    WaitForSingleObject(started, INFINITE);
    for (;;) {
        LONG v = take();
        if (v == STOP)
            return taken[me];
        taken[me]++;
        sums[me] += v;
    }
}

void entry(void) {
    HANDLE threads[PRODUCERS + CONSUMERS];
    mutex = CreateMutexA(0, FALSE, 0);
    free_slots = CreateSemaphoreA(0, SLOTS, SLOTS, 0);
    used_slots = CreateSemaphoreA(0, 0, SLOTS, 0);
    started = CreateEventA(0, TRUE, FALSE, 0);
    for (int i = 0; i < PRODUCERS; i++)
        threads[i] = CreateThread(0, 0, producer, (LPVOID)(ULONG_PTR)(i + 1), 0, 0);
    for (int i = 0; i < CONSUMERS; i++)
        threads[PRODUCERS + i] = CreateThread(0, 0, consumer, (LPVOID)(ULONG_PTR)i, 0, 0);
    SetEvent(started);
    show("producers done", WaitForMultipleObjects(PRODUCERS, threads, TRUE, INFINITE));
    for (int i = 0; i < CONSUMERS; i++)
        put(STOP);
    show("consumers done", WaitForMultipleObjects(CONSUMERS, threads + PRODUCERS, TRUE, INFINITE));
    LONG n = 0;
    LONGLONG sum = 0;
    for (int i = 0; i < CONSUMERS; i++) {
        DWORD code;
        GetExitCodeThread(threads[PRODUCERS + i], &code);
        n += taken[i];
        sum += sums[i];
        check("exit code matches", code == (DWORD)taken[i]);
    }
    show("items", n);
    show("sum", sum);
    LONG left = -1;
    WaitForSingleObject(free_slots, 0);
    ReleaseSemaphore(free_slots, 1, &left);
    show("free slots at the end", left + 1);
    for (int i = 0; i < PRODUCERS + CONSUMERS; i++)
        CloseHandle(threads[i]);
    ExitProcess(0);
}
