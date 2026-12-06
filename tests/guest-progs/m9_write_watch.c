// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 52 slice 2 (D729, D730): write watches, self-checking. It runs the
// native probe (m9_write_watch_run.exe beside it: m9_write_watch_probe.c
// compiled in unchanged, ReadProcessMemory and WriteProcessMemory resolved
// at run time) and compares every line it prints with the line of the same
// name native run r3 printed on Windows Server 2025 (run 47695812491, built
// from 51e9b6de), embedded unedited from
// docs/m9-evidence/task52-r3-windows/m9_write_watch_probe-stdout.txt.
//
// Lines with minwine's own expected value (MW: the line must be minwine's
// value or r3's), each a difference D730 records:
// - a read that first touches a committed page is not a write (basic
//   `*-after-reads` and the lines after them until the reset, decommit
//   page 11, touch `*-read-*`);
// - a request's whole buffer is not reported, only the pages written (kio
//   and kio2: a read at end of file, a short read, a pending read's buffer
//   at submission, the output of a call failing for its length);
// - an own-process handle other than NtCurrentProcess() is
//   STATUS_INVALID_HANDLE (current process only, as the other
//   virtual-memory calls).
// Lines left out (SKIP), none of them write watches:
// - VirtualAlloc2 (not exported by minwine's kernelbase); MEM_PHYSICAL
//   (refused, D730); PAGE_GUARD, PAGE_NOCACHE and PAGE_WRITECOMBINE on
//   private memory (refused as without the flag); a SEC_RESERVE view and
//   NtMapViewOfSection with it;
// - VirtualProtect's OldProtect on a refused protection, VirtualFree's last
//   error on success (decommit-page3), VirtualLock (fails closed),
//   ReadProcessMemory and WriteProcessMemory (not exported);
//   MemoryRegionInformation and QueryVirtualMemoryInformation (D730: class
//   7's bit comes with the class); an overlapped unbuffered read at end of
//   file (minwine pends it, Windows fails it at once);
// - the timings (`us=`, `-us`) and the thread race's counts, which vary
//   between runs: `threads-never` must still be 0.
// Overlapped ReadFile results (OVL) may be an immediate completion ("1 0")
// where r3 shows a pending one ("0 997"): both are documented ReadFile
// answers for an overlapped handle, and which one minwine gives depends on
// timing (D392); the write-watch lines after them are compared exactly.
// Output: "FAIL <line> | want <r3 line>" for a difference, "<family>:
// ok|fail" per family, "m9 write watch: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_write_watch_run.exe"

#define SKIP_ 1
#define TIMED 2
#define OVL 3
#define MW(key, value) {key, 100 + __COUNTER__, value}

static const struct {
    const char *prefix;
    int rule;
    const char *minwine;
} RULES[] = {
    // Not write watches (see above).
    {"virtualalloc2-present ", SKIP_, 0},
    {"va2-", SKIP_, 0},
    {"gw-va2-", SKIP_, 0},
    {"va-reserve-commit-rw-guard ", SKIP_, 0},
    {"nva-reserve-commit-rw-guard ", SKIP_, 0},
    {"va-after-reserve-commit-rw-guard ", SKIP_, 0},
    {"nva-after-reserve-commit-rw-guard ", SKIP_, 0},
    {"gw-va-after-reserve-commit-rw-guard ", SKIP_, 0},
    {"gw-nva-after-reserve-commit-rw-guard ", SKIP_, 0},
    {"va-reserve-commit-rw-nocache ", SKIP_, 0},
    {"nva-reserve-commit-rw-nocache ", SKIP_, 0},
    {"va-after-reserve-commit-rw-nocache ", SKIP_, 0},
    {"nva-after-reserve-commit-rw-nocache ", SKIP_, 0},
    {"gw-va-after-reserve-commit-rw-nocache ", SKIP_, 0},
    {"gw-nva-after-reserve-commit-rw-nocache ", SKIP_, 0},
    {"va-reserve-commit-rw-wc ", SKIP_, 0},
    {"nva-reserve-commit-rw-wc ", SKIP_, 0},
    {"va-after-reserve-commit-rw-wc ", SKIP_, 0},
    {"nva-after-reserve-commit-rw-wc ", SKIP_, 0},
    {"gw-va-after-reserve-commit-rw-wc ", SKIP_, 0},
    {"gw-nva-after-reserve-commit-rw-wc ", SKIP_, 0},
    {"va-reserve-physical ", SKIP_, 0},
    {"nva-reserve-physical ", SKIP_, 0},
    {"va-after-reserve-physical ", SKIP_, 0},
    {"nva-after-reserve-physical ", SKIP_, 0},
    {"gw-va-after-reserve-physical ", SKIP_, 0},
    {"gw-nva-after-reserve-physical ", SKIP_, 0},
    {"view-reserve-mapped ", SKIP_, 0},
    {"va-view-reserve-", SKIP_, 0},
    {"nva-view-reserve-", SKIP_, 0},
    {"gw-view-reserve ", SKIP_, 0},
    {"nmvs-ww", SKIP_, 0},
    {"decommit-page3 ", SKIP_, 0},
    {"vp-p5-", SKIP_, 0},
    {"vp-p6-rw-guard ", SKIP_, 0},
    {"vp-p7-rw-nocache ", SKIP_, 0},
    {"kio-wpm", SKIP_, 0},
    {"gw-kio-wpm", SKIP_, 0},
    {"kio-rpm", SKIP_, 0},
    {"gw-kio-rpm", SKIP_, 0},
    {"kio2-wpm-31 ", SKIP_, 0},
    {"gw-kio2-wpm-31 ", SKIP_, 0},
    {"kio2-rpm-", SKIP_, 0},
    {"gw-kio2-rpm-", SKIP_, 0},
    {"kio2-nobuf-ov-read-eof-28 ", SKIP_, 0},
    {"region-", SKIP_, 0},
    {"region2-", SKIP_, 0},
    {"qvmi-", SKIP_, 0},
    {"touch-virtuallock-", SKIP_, 0},
    {"gw-touch-after-virtuallock-untouched-12-13 ", SKIP_, 0},
    {"va-physical-", SKIP_, 0},
    {"vq-physical-", SKIP_, 0},
    {"gw-physical-", SKIP_, 0},
    {"threads-once ", SKIP_, 0},
    {"threads-more ", SKIP_, 0},
    {"big-64m-ww-first-write-all-us ", SKIP_, 0},
    {"big-64m-plain-first-write-all-us ", SKIP_, 0},
    {"big-64m-ww-rewrite-all-after-reset-us ", SKIP_, 0},
    {"big-64m-plain-rewrite-all-us ", SKIP_, 0},
    {"big-64m-ww-rewrite-all-no-reset-us ", SKIP_, 0},
    {"big-64m-reset-us ", SKIP_, 0},
    {"big-", TIMED, 0},
    {"kio-ov-read ", OVL, 0},
    {"kio-ov-in-watched ", OVL, 0},
    {"kio-nobuf-ov-read ", OVL, 0},
    {"kio2-ov-read-8 ", OVL, 0},
    {"kio2-ov-read-eof-9 ", OVL, 0},
    {"kio2-nobuf-ov-read-10 ", OVL, 0},
    {"kio2-nobuf-ov-read-short-24-27 ", OVL, 0},
    // D730: a first-touch read is not a write. basic reads all 64 pages,
    // then writes pages 2, 5, 9 and 20 to 21.
    MW("gw-after-reads ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-after-reads ", "st=0x0 count=0 gran=4096 pages=-"),
    MW("gw-after-writes ", "r=0 err=12345 count=5 gran=4096 pages=2,5,9,20,21"),
    MW("ngw-after-writes ", "st=0x0 count=5 gran=4096 pages=2,5,9,20,21"),
    MW("gw-again ", "r=0 err=12345 count=5 gran=4096 pages=2,5,9,20,21"),
    MW("ngw-again ", "st=0x0 count=5 gran=4096 pages=2,5,9,20,21"),
    MW("gw-reset ", "r=0 err=12345 count=5 gran=4096 pages=2,5,9,20,21"),
    // decommit reads page 11 after its recommit.
    MW("gw-after-reset-decommit-recommit-11 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-after-reset-decommit-recommit-11 ", "st=0x0 count=0 gran=4096 pages=-"),
    MW("gw-after-mem-reset-5 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-after-mem-reset-5 ", "st=0x0 count=0 gran=4096 pages=-"),
    MW("gw-after-mem-reset-undo-5 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-after-mem-reset-undo-5 ", "st=0x0 count=0 gran=4096 pages=-"),
    MW("gw-touch-read-0-3 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-touch-first-read-4-after-reset ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-touch-decommit-recommit-read-0 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-touch-ro-then-rw-read-2 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-touch-ro-then-rw-read-2 ", "st=0x0 count=0 gran=4096 pages=-"),
    MW("gw-touch-reserved-commit-read-5 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("ngw-touch-reserved-commit-read-5 ", "st=0x0 count=0 gran=4096 pages=-"),
    // D730: only the pages a request writes.
    MW("gw-kio-sync-read-0-eof ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio-npipe-while-pending ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-sync-read-eof-6 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-sync-read-short-20-23 ", "r=0 err=12345 count=1 gran=4096 pages=20"),
    MW("gw-kio2-ov-read-eof-9 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-nobuf-ov-read-short-24-27 ", "r=0 err=12345 count=1 gran=4096 pages=24"),
    MW("gw-kio2-nobuf-ov-read-eof-28 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-npipe-while-pending-14 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-npipe-while-pending-15 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    MW("gw-kio2-nqsi-short-30 ", "r=0 err=12345 count=0 gran=4096 pages=-"),
    // D730: the current process only.
    MW("ngw-process-own-vmop ", "st=0xc0000008 count=64 gran=777"),
    MW("ngw-process-own-query ", "st=0xc0000008 count=64 gran=777"),
    MW("nrw-process-own-query ", "st=0xc0000008"),
    {0, 0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r3's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task52-r3-windows/m9_write_watch_probe-stdout.txt"
    , 0};

#include "probecmp.h"

/// The length of `s` up to " us=", the timing that ends a `big-` line.
static unsigned untimed(const char *s, unsigned n) {
    for (unsigned i = 0; i + 4 <= n; i++)
        if (same_n(s + i, 4, " us=", 4))
            return i;
    return n;
}

/// The end of the space-separated field starting at `i` of `s`.
static unsigned field_end(const char *s, unsigned n, unsigned i) {
    while (i < n && s[i] != ' ')
        i++;
    return i;
}

/// An overlapped read's "<ok> <error> <done> <error2> <bytes>": r3's
/// pending start ("0 997") may be an immediate success ("1 0") or an
/// immediate failure with the error the completion reports ("0 <error2>");
/// the completion fields must be r3's.
static int overlapped(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned g1 = field_end(g, gn, 0), g2 = field_end(g, gn, g1 + 1);
    unsigned w1 = field_end(w, wn, 0), w2 = field_end(w, wn, w1 + 1);
    if (g2 >= gn || w2 >= wn || !same_n(w, w2, "0 997", 5) || !same_n(g + g2, gn - g2, w + w2, wn - w2))
        return 0;
    if (same_n(g, g2, "1 0", 3))
        return 1;
    // "0 <error2>": the read failed at once with the completion's error.
    unsigned w3 = field_end(w, wn, w2 + 1), w4 = field_end(w, wn, w3 + 1);
    return same_n(g, g1, "0", 1) && same_n(g + g1 + 1, g2 - g1 - 1, w + w3 + 1, w4 - w3 - 1);
}

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    if (same_n(g, gn, w, wn))
        return 1;
    if (rule == TIMED)
        return same_n(g, untimed(g, gn), w, untimed(w, wn));
    if (rule == OVL)
        return overlapped(g, gn, w, wn);
    for (int r = 0; RULES[r].prefix; r++)
        if (RULES[r].rule == rule && RULES[r].minwine)
            return same_n(g, gn, RULES[r].minwine, slen(RULES[r].minwine));
    return 0;
}

void entry(void) {
    probe_fixture("m9 write watch");
}
