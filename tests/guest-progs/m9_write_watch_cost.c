// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 52 slice 2 (D730): the cost of write watches, informational (no
// verdict, no case). Over a 64 MiB MEM_RESERVE | MEM_COMMIT |
// MEM_WRITE_WATCH region with 0%, 1% (every 100th page) and 100% of its
// pages written: GetWriteWatch without reset, and with
// WRITE_WATCH_FLAG_RESET (the pages written again before each rep); then
// the cost per page of a first write to a fresh watched page, of the first
// write after a reset, of a later write, and of a first write to a plain
// region. Each line is "cost <name> median=<x> min=<y>" over REPS reps, in
// microseconds for a call and nanoseconds per page for writes. The numbers
// are filed in docs/m9-evidence/task52-slice2/README.md.

#include "k32.h"

#define PG 4096
#define SIZE ((SIZE_T)64 << 20)
#define PAGES (SIZE / PG)
#define REPS 9

static void *addrs[PAGES];
static LARGE_INTEGER freq;

static long long now_ns(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return (long long)((double)t.QuadPart * 1e9 / (double)freq.QuadPart);
}

static void sort(long long *v, int n) {
    for (int i = 1; i < n; i++)
        for (int j = i; j > 0 && v[j - 1] > v[j]; j--) {
            long long t = v[j];
            v[j] = v[j - 1];
            v[j - 1] = t;
        }
}

static void line(const char *name, long long *v, int n, long long div) {
    sort(v, n);
    out("cost ");
    out(name);
    out(" median=");
    dec(v[n / 2] / div);
    out(" min=");
    dec(v[0] / div);
    out("\n");
}

/// Write one byte of every `step`-th page (none for step 0).
static void write_pages(volatile char *r, SIZE_T step) {
    if (!step)
        return;
    for (SIZE_T p = 0; p < PAGES; p += step)
        r[p * PG] = (char)(r[p * PG] + 1);
}

/// The time of one GetWriteWatch over the region, in nanoseconds; the
/// count returned in `*count`.
static long long scan(char *r, DWORD flags, ULONG_PTR *count) {
    *count = PAGES;
    DWORD gran = 0;
    long long t0 = now_ns();
    UINT u = GetWriteWatch(flags, r, SIZE, addrs, count, &gran);
    long long t = now_ns() - t0;
    if (u != 0) {
        out("cost getwritewatch-failed ");
        dec(GetLastError());
        out("\n");
        ExitProcess(1);
    }
    return t;
}

static void scans(char *r, const char *pct, SIZE_T step) {
    long long v[REPS];
    ULONG_PTR count = 0;
    char name[64];
    ResetWriteWatch(r, SIZE);
    write_pages(r, step);
    for (int i = 0; i < REPS; i++)
        v[i] = scan(r, 0, &count);
    unsigned k = 0;
    for (const char *s = "scan-"; *s;)
        name[k++] = *s++;
    for (const char *s = pct; *s;)
        name[k++] = *s++;
    name[k] = 0;
    line(name, v, REPS, 1000);
    out("cost pages-");
    out(pct);
    out(" ");
    dec((long long)count);
    out("\n");
    for (int i = 0; i < REPS; i++) {
        write_pages(r, step);
        v[i] = scan(r, WRITE_WATCH_FLAG_RESET, &count);
    }
    name[k++] = '-';
    for (const char *s = "reset"; *s;)
        name[k++] = *s++;
    name[k] = 0;
    line(name, v, REPS, 1000);
}

static void writes(void) {
    long long fresh[REPS], after_reset[REPS], later[REPS], plain[REPS];
    for (int i = 0; i < REPS; i++) {
        char *r = (char *)VirtualAlloc(0, SIZE, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        char *p = (char *)VirtualAlloc(0, SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        if (!r || !p) {
            out("cost alloc-failed\n");
            ExitProcess(1);
        }
        long long t0 = now_ns();
        write_pages(r, 1);
        fresh[i] = now_ns() - t0;
        ResetWriteWatch(r, SIZE);
        t0 = now_ns();
        write_pages(r, 1);
        after_reset[i] = now_ns() - t0;
        t0 = now_ns();
        write_pages(r, 1);
        later[i] = now_ns() - t0;
        t0 = now_ns();
        write_pages(p, 1);
        plain[i] = now_ns() - t0;
        VirtualFree(r, 0, MEM_RELEASE);
        VirtualFree(p, 0, MEM_RELEASE);
    }
    line("first-write-fresh-ns-per-page", fresh, REPS, PAGES);
    line("first-write-after-reset-ns-per-page", after_reset, REPS, PAGES);
    line("later-write-ns-per-page", later, REPS, PAGES);
    line("plain-first-write-ns-per-page", plain, REPS, PAGES);
}

void entry(void) {
    QueryPerformanceFrequency(&freq);
    char *r = (char *)VirtualAlloc(0, SIZE, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r) {
        out("cost alloc-failed ");
        dec(GetLastError());
        out("\n");
        ExitProcess(1);
    }
    // Populate every page once, then reset: the scans run over present,
    // write-protected pages, as a program's steady state does.
    write_pages(r, 1);
    ResetWriteWatch(r, SIZE);
    scans(r, "0", 0);
    scans(r, "1", 100);
    scans(r, "100", 1);
    VirtualFree(r, 0, MEM_RELEASE);
    writes();
    out("cost done\n");
    ExitProcess(0);
}
