// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 07 follow-up (D349): NtQueueApcThreadEx and NtAlertResumeThread,
// self-checking. It runs the native probe (m9_apc_ex_probe.exe, beside it)
// and compares every line it prints with the line of the same name native
// run r2 printed on Windows Server 2025 (run 44079918869, built from
// 6a56425), embedded unedited from
// docs/m9-evidence/task07-apc-ex-probe-r2-windows/m9_apc_ex_probe-stdout.txt.
// Lines left out (SKIP), each a difference D349 records or a native value
// that changed between runs:
// - special user APCs (QUEUE_USER_APC_FLAGS_SPECIAL_USER_APC): they
//   interrupt a running thread, which minwine cannot do, so it refuses them
//   with STATUS_NOT_SUPPORTED; NtQueueApcThreadEx2 and QueueUserAPC2 (not
//   rows of this work);
// - reserve objects: minwine has no NtAllocateReserveObject; handle value 4
//   names an object on Windows and nothing here;
// - a NULL routine or one outside every image: refused since D250;
// - an APC to a thread started just before it: delivered at the thread's
//   start in run r1 and in its wait in r2 (qex-other-running-normal,
//   qex-other-alertable-ended).
// Output: "FAIL <line> | want <r2 line>" for a difference, "<family>:
// ok|fail" per family, "m9 apc ex: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_apc_ex_probe.exe"

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"ntdll-has-NtQueueApcThreadEx2 ", 1},
    {"kernel32-has-QueueUserAPC2 ", 1},
    {"qex-special-", 1},
    {"qex-other-running-special ", 1},
    {"reserve-alloc", 1},
    {"qex-reserve-object", 1},
    {"qex-value-4 ", 1},
    {"qex-parked-null-routine ", 1},
    {"qex-parked-routine-outside-image ", 1},
    {"q-null-routine ", 1},
    {"q-outside-image ", 1},
    {"qex-other-running-normal ", 1},
    {"qex-other-alertable-ended ", 1},
    {0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r2's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task07-apc-ex-probe-r2-windows/m9_apc_ex_probe-stdout.txt"
    , 0};

#include "probecmp.h"

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    (void)rule;
    return same_n(g, gn, w, wn);
}

void entry(void) {
    probe_fixture("m9 apc ex");
}
