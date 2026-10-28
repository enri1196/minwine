// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 07 (D119): msvcrt's per-thread data on threads the CRT did not
// create (CreateThread), and exit. Each such thread gets its own errno and
// doserrno, starting at 0, without its first lookup disturbing
// GetLastError; errno lives in a heap block, and that block is freed when
// the thread ends. Which heap, and where in the block errno is, are not
// compared: the block is found by asking every heap of the process. Two
// live threads have different errno, many threads in turn each start at
// 0, and none of them touches the main thread's. It ends in exit(7),
// which runs atexit and _onexit functions last in, first out.

#include "k32.h"

__declspec(dllimport) int *__cdecl _errno(void);
__declspec(dllimport) unsigned long *__cdecl __doserrno(void);
// exit, atexit and _onexit come from <windows.h>'s <stdlib.h>.

#define SEQUENTIAL 32

struct probe {
    int value;
    HANDLE ready, go;
    int *e;
    HANDLE heap;
    char *block;
    int found, initial, doserr, last_error_kept, value_kept;
};

/// The heap block holding `e`: the first of the process's heaps that
/// validates a block start at most 64 bytes before it.
static int find_block(int *e, HANDLE *heap, char **block) {
    HANDLE heaps[64];
    DWORD n = GetProcessHeaps(64, heaps);
    for (DWORD i = 0; i < n && i < 64; i++)
        for (int k = 0; k <= 64; k += 8)
            if (HeapValidate(heaps[i], 0, (char *)e - k)) {
                *heap = heaps[i];
                *block = (char *)e - k;
                return 1;
            }
    return 0;
}

static DWORD WINAPI worker(LPVOID arg) {
    struct probe *p = arg;
    SetLastError(1234);
    p->e = _errno();
    p->last_error_kept = GetLastError() == 1234;
    p->initial = *p->e;
    p->doserr = (int)*__doserrno();
    *p->e = p->value;
    *__doserrno() = p->value + 1;
    p->found = find_block(p->e, &p->heap, &p->block);
    if (p->ready) {
        SetEvent(p->ready);
        WaitForSingleObject(p->go, 10000);
    }
    p->value_kept = _errno() == p->e && *_errno() == p->value && *__doserrno() == (unsigned long)p->value + 1;
    return 0;
}

static void run(struct probe *p) {
    HANDLE t = CreateThread(0, 0, worker, p, 0, 0);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
}

static int freed(struct probe *p) {
    return p->found && !HeapValidate(p->heap, 0, p->block);
}

static void one_thread(void) {
    struct probe p = {.value = 21};
    run(&p);
    check("first errno lookup keeps the last error", p.last_error_kept);
    out("new thread starts with errno ");
    dec(p.initial);
    out(" doserrno ");
    dec(p.doserr);
    out("\n");
    check("its errno is in a heap block", p.found);
    check("the thread keeps its errno", p.value_kept);
    check("the block is freed when the thread ends", freed(&p));
}

static void two_threads(void) {
    HANDLE go = CreateEventA(0, TRUE, FALSE, 0);
    struct probe a = {.value = 31, .ready = CreateEventA(0, TRUE, FALSE, 0), .go = go};
    struct probe b = {.value = 41, .ready = CreateEventA(0, TRUE, FALSE, 0), .go = go};
    HANDLE ta = CreateThread(0, 0, worker, &a, 0, 0);
    HANDLE tb = CreateThread(0, 0, worker, &b, 0, 0);
    WaitForSingleObject(a.ready, 10000);
    WaitForSingleObject(b.ready, 10000);
    check("two live threads have different errno", a.e && b.e && a.e != b.e);
    SetEvent(go);
    WaitForSingleObject(ta, 10000);
    WaitForSingleObject(tb, 10000);
    check("each keeps its own value", a.value_kept && b.value_kept);
    check("both blocks are freed", freed(&a) && freed(&b));
    CloseHandle(ta);
    CloseHandle(tb);
    CloseHandle(a.ready);
    CloseHandle(b.ready);
    CloseHandle(go);
}

static void in_turn(void) {
    int zero = 1, all_freed = 1;
    for (int i = 0; i < SEQUENTIAL; i++) {
        struct probe p = {.value = 100 + i};
        run(&p);
        zero &= p.initial == 0 && p.doserr == 0 && p.value_kept;
        all_freed &= freed(&p);
    }
    check("threads in turn each start at 0", zero);
    check("threads in turn each free their block", all_freed);
}

static void __cdecl exit_a(void) { out("atexit a\n"); }
static int __cdecl exit_b(void) {
    out("onexit b\n");
    return 0;
}
static void __cdecl exit_c(void) { out("atexit c\n"); }

void entry(void) {
    *_errno() = 3;
    *__doserrno() = 4;
    one_thread();
    two_threads();
    in_turn();
    check("the main thread's errno is untouched", *_errno() == 3 && *__doserrno() == 4);
    check("atexit returns 0", atexit(exit_a) == 0);
    check("onexit returns the function", _onexit(exit_b) == exit_b);
    check("atexit again returns 0", atexit(exit_c) == 0);
    out("exit 7\n");
    exit(7);
    out("exit returned\n");
    ExitProcess(1);
}
