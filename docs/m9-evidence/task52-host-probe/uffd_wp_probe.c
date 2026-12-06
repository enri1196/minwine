// M9 Task 52 slice 1 (D729): host probe of userfaultfd write-protect in
// async mode (UFFD_FEATURE_WP_ASYNC) read and reset with PAGEMAP_SCAN, on
// memory backed the way minwine backs guest private memory
// (crates/sys/src/mm.rs, crates/runtime/src/lib.rs LinuxHost):
// - reserve: mmap(addr, len, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS |
//   MAP_FIXED_NOREPLACE);
// - commit: mprotect(addr, len, prot);
// - reserve and commit at once: the same mmap with prot;
// - decommit: mprotect(PROT_NONE) then madvise(MADV_DONTNEED);
// - release: munmap.
// Observation only: every line is "<name> <fields>". Build and run:
//   gcc -O2 -Wall -o uffd_wp_probe uffd_wp_probe.c -luring -lpthread
//   ./uffd_wp_probe [quick]
// It writes and deletes a scratch file in the current directory (O_DIRECT
// needs a file system that supports it; /tmp is tmpfs here).

#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/userfaultfd.h>
#include <liburing.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

#define PG 4096UL
#define BASE 0x200000000000UL

static int uffd = -1;  // the user-mode-only fd with WP_ASYNC
static int pagemap = -1;
static uintptr_t next_base = BASE;
static int quick;

// ------------------------------------------------------------ helpers

static uint64_t now_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000ULL + (uint64_t)t.tv_nsec;
}

/// A fresh, 1 GiB-aligned address for a region (regions never overlap).
static char *slot(size_t len) {
    uintptr_t a = next_base;
    next_base += (len + (1UL << 30) - 1) & ~((1UL << 30) - 1);
    next_base += 1UL << 30;
    return (char *)a;
}

static char *reserve(size_t len) {
    char *a = slot(len);
    void *p = mmap(a, len, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    if (p != a) {
        printf("reserve-failed errno=%d\n", errno);
        exit(1);
    }
    return a;
}

static char *reserve_committed(size_t len) {
    char *a = slot(len);
    void *p = mmap(a, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    if (p != a) {
        printf("reserve-committed-failed errno=%d\n", errno);
        exit(1);
    }
    return a;
}

static int commit(char *a, size_t len, int prot) {
    return mprotect(a, len, prot) ? -errno : 0;
}

static int decommit(char *a, size_t len) {
    if (mprotect(a, len, PROT_NONE))
        return -errno;
    return madvise(a, len, MADV_DONTNEED) ? -errno : 0;
}

static void release(char *a, size_t len) {
    munmap(a, len);
}

static int wp_register(int fd, char *a, size_t len) {
    struct uffdio_register r;
    memset(&r, 0, sizeof r);
    r.range.start = (uintptr_t)a;
    r.range.len = len;
    r.mode = UFFDIO_REGISTER_MODE_WP;
    return ioctl(fd, UFFDIO_REGISTER, &r) ? -errno : 0;
}

static int wp_protect(int fd, char *a, size_t len, int on) {
    struct uffdio_writeprotect w;
    memset(&w, 0, sizeof w);
    w.range.start = (uintptr_t)a;
    w.range.len = len;
    w.mode = on ? UFFDIO_WRITEPROTECT_MODE_WP : 0;
    return ioctl(fd, UFFDIO_WRITEPROTECT, &w) ? -errno : 0;
}

static void touch(char *p) {
    *(volatile char *)p = (char)(*(volatile char *)p + 1);
}

static char peek(char *p) {
    return *(volatile char *)p;
}

#define VEC 65536
static struct page_region vec[VEC];
static long pages[1 << 20];  // written page indices of the last scan

enum { RESET = 1, CHECK = 2, NOZERO = 4 };

/// PAGEMAP_SCAN of [a, a+len) for PAGE_IS_WRITTEN; `max` limits pages (0
/// none). Fills `pages` with page indices from `rel`. Returns the count, or
/// -errno.
static long scan(char *a, size_t len, int mode, uint64_t max, char *rel) {
    struct pm_scan_arg s;
    memset(&s, 0, sizeof s);
    s.size = sizeof s;
    s.flags = ((mode & RESET) ? PM_SCAN_WP_MATCHING : 0) | ((mode & CHECK) ? PM_SCAN_CHECK_WPASYNC : 0);
    s.start = (uintptr_t)a;
    s.end = (uintptr_t)a + len;
    s.vec = (uintptr_t)vec;
    s.vec_len = VEC;
    s.max_pages = max;
    s.category_mask = PAGE_IS_WRITTEN;
    s.return_mask = PAGE_IS_WRITTEN;
    if (mode & NOZERO) {
        s.category_mask |= PAGE_IS_PFNZERO;
        s.category_inverted = PAGE_IS_PFNZERO;
    }
    long n = 0;
    for (;;) {
        long r = ioctl(pagemap, PAGEMAP_SCAN, &s);
        if (r < 0)
            return -errno;
        for (long i = 0; i < r; i++)
            for (uint64_t p = vec[i].start; p < vec[i].end; p += PG) {
                if (n < (long)(sizeof pages / sizeof pages[0]))
                    pages[n] = (long)((char *)p - rel) / (long)PG;
                n++;
            }
        if (s.walk_end >= s.end || (max && (uint64_t)n >= max))
            break;
        // walk_end can lie before the end of the last region returned (see
        // f_walkend): resume after both.
        uint64_t next = s.walk_end;
        if (r > 0 && vec[r - 1].end > next)
            next = vec[r - 1].end;
        if (next <= s.start)
            break;
        s.start = next;
        if (max)
            s.max_pages = max - (uint64_t)n;
    }
    return n;
}

static void show(const char *name, char *a, size_t len, int mode, uint64_t max, char *rel) {
    long n = scan(a, len, mode, max, rel);
    printf("%s st=%ld", name, n < 0 ? n : 0L);
    if (n >= 0) {
        printf(" n=%ld pages=", n);
        if (!n)
            printf("-");
        for (long i = 0; i < n && i < 40; i++)
            printf("%s%ld", i ? "," : "", pages[i]);
        if (n > 40)
            printf(",...+%ld", n - 40);
    }
    printf("\n");
}

static long vm_pte_kb(void) {
    FILE *f = fopen("/proc/self/status", "r");
    char line[256];
    long v = -1;
    while (f && fgets(line, sizeof line, f))
        if (!strncmp(line, "VmPTE:", 6))
            v = atol(line + 6);
    if (f)
        fclose(f);
    return v;
}

static void sysctl(const char *path) {
    FILE *f = fopen(path, "r");
    char b[256] = "?";
    if (f) {
        if (!fgets(b, sizeof b, f))
            strcpy(b, "?");
        fclose(f);
    }
    b[strcspn(b, "\n")] = 0;
    printf("file %s = %s\n", path, b);
}

/// A watched region the way minwine would make one: reserve, register,
/// protect, then commit `commit_pages` from the start (0: reserve only).
static char *watched(size_t len, size_t commit_bytes) {
    char *a = reserve(len);
    int r = wp_register(uffd, a, len);
    int p = wp_protect(uffd, a, len, 1);
    if (r || p)
        printf("watched-setup register=%d protect=%d\n", r, p);
    if (commit_bytes)
        commit(a, commit_bytes, PROT_READ | PROT_WRITE);
    return a;
}

// ------------------------------------------------------------ open

static void f_open(void) {
    struct utsname u;
    uname(&u);
    printf("uname %s %s %s %s %s\n", u.sysname, u.nodename, u.release, u.version, u.machine);
    sysctl("/proc/sys/vm/unprivileged_userfaultfd");
    sysctl("/sys/kernel/mm/transparent_hugepage/enabled");
    sysctl("/sys/kernel/mm/transparent_hugepage/defrag");
    sysctl("/proc/sys/kernel/io_uring_disabled");
    printf("uid %d euid %d\n", getuid(), geteuid());
    int a = (int)syscall(SYS_userfaultfd, UFFD_USER_MODE_ONLY | O_CLOEXEC);
    printf("open-user-mode-only fd-ok=%d errno=%d\n", a >= 0, a < 0 ? errno : 0);
    int b = (int)syscall(SYS_userfaultfd, O_CLOEXEC);
    printf("open-full fd-ok=%d errno=%d\n", b >= 0, b < 0 ? errno : 0);
    int d = open("/dev/userfaultfd", O_RDWR | O_CLOEXEC);
    printf("open-dev-userfaultfd fd-ok=%d errno=%d\n", d >= 0, d < 0 ? errno : 0);
    if (d >= 0) {
        int c = ioctl(d, USERFAULTFD_IOC_NEW, O_CLOEXEC);
        printf("dev-ioc-new fd-ok=%d errno=%d\n", c >= 0, c < 0 ? errno : 0);
        if (c >= 0)
            close(c);
        close(d);
    }
    if (b >= 0)
        close(b);
    if (a < 0)
        exit(1);
    close(a);

    // UFFDIO_API: what the kernel offers, then the features asked.
    int f = (int)syscall(SYS_userfaultfd, UFFD_USER_MODE_ONLY | O_CLOEXEC);
    struct uffdio_api api = {.api = UFFD_API, .features = 0};
    int r = ioctl(f, UFFDIO_API, &api);
    printf("api-features0 r=%d features=%#llx ioctls=%#llx\n", r, (unsigned long long)api.features,
           (unsigned long long)api.ioctls);
    printf("api-offers wp-async=%d wp-unpopulated=%d wp-hugetlbfs-shmem=%d pagefault-flag-wp=%d\n",
           !!(api.features & UFFD_FEATURE_WP_ASYNC), !!(api.features & UFFD_FEATURE_WP_UNPOPULATED),
           !!(api.features & UFFD_FEATURE_WP_HUGETLBFS_SHMEM), !!(api.features & UFFD_FEATURE_PAGEFAULT_FLAG_WP));
    close(f);
    uffd = (int)syscall(SYS_userfaultfd, UFFD_USER_MODE_ONLY | O_CLOEXEC);
    api.api = UFFD_API;
    api.features = UFFD_FEATURE_WP_ASYNC | UFFD_FEATURE_WP_UNPOPULATED;
    r = ioctl(uffd, UFFDIO_API, &api);
    printf("api-wp-async r=%d errno=%d features=%#llx ioctls=%#llx\n", r, r ? errno : 0,
           (unsigned long long)api.features, (unsigned long long)api.ioctls);
    if (r)
        exit(1);
    // Asking for WP_ASYNC without PAGEFAULT_FLAG_WP etc. is fine; asking
    // twice on one fd is not.
    r = ioctl(uffd, UFFDIO_API, &api);
    printf("api-twice r=%d errno=%d\n", r, r ? errno : 0);
    pagemap = open("/proc/self/pagemap", O_RDONLY | O_CLOEXEC);
    printf("pagemap-open ok=%d\n", pagemap >= 0);
}

// ------------------------------------------------------------ basic

static void f_basic(void) {
    const size_t n = 64;
    // The minwine sequence: reserve PROT_NONE, register and protect, then
    // commit by mprotect.
    char *r = reserve(n * PG);
    int rg = wp_register(uffd, r, n * PG);
    printf("basic-register-prot-none st=%d\n", rg);
    show("basic-reserved-before-protect", r, n * PG, 0, 0, r);
    int pr = wp_protect(uffd, r, n * PG, 1);
    printf("basic-protect-prot-none st=%d pte-kb=%ld\n", pr, vm_pte_kb());
    printf("basic-commit st=%d\n", commit(r, n * PG, PROT_READ | PROT_WRITE));
    show("basic-untouched", r, n * PG, CHECK, 0, r);
    for (size_t i = 0; i < n; i++)
        peek(r + i * PG);
    show("basic-after-reads", r, n * PG, CHECK, 0, r);
    touch(r + 5 * PG + 7);
    touch(r + 2 * PG);
    touch(r + 9 * PG + 4095);
    touch(r + 2 * PG + 100);
    for (int i = 0; i < 12; i++)
        r[20 * PG + 4090 + i] = (char)i;
    show("basic-after-writes", r, n * PG, CHECK, 0, r);
    show("basic-again", r, n * PG, CHECK, 0, r);
    show("basic-reset", r, n * PG, CHECK | RESET, 0, r);
    show("basic-after-reset", r, n * PG, CHECK, 0, r);
    for (size_t i = 0; i < n; i++)
        peek(r + i * PG);
    show("basic-after-reset-reads", r, n * PG, CHECK, 0, r);
    touch(r + 9 * PG);
    show("basic-rewrite-9", r, n * PG, CHECK, 0, r);
    show("basic-reset2", r, n * PG, CHECK | RESET, 0, r);
    // max_pages: six written, two asked, with reset; what is left.
    for (int i = 30; i < 36; i++)
        touch(r + i * PG);
    show("basic-max2", r, n * PG, CHECK, 2, r);
    show("basic-max2-reset", r, n * PG, CHECK | RESET, 2, r);
    show("basic-after-max2-reset", r, n * PG, CHECK, 0, r);
    show("basic-reset3", r, n * PG, CHECK | RESET, 0, r);
    // Unaligned start and end.
    touch(r + 4 * PG);
    {
        struct pm_scan_arg s;
        memset(&s, 0, sizeof s);
        s.size = sizeof s;
        s.start = (uintptr_t)r + 1;
        s.end = (uintptr_t)r + n * PG;
        s.vec = (uintptr_t)vec;
        s.vec_len = VEC;
        s.category_mask = PAGE_IS_WRITTEN;
        s.return_mask = PAGE_IS_WRITTEN;
        long x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("basic-unaligned-start r=%ld errno=%d\n", x, x < 0 ? errno : 0);
        s.start = (uintptr_t)r;
        s.end = (uintptr_t)r + n * PG - 1;
        x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("basic-unaligned-end r=%ld errno=%d walk-end-page=%ld\n", x, x < 0 ? errno : 0,
               (long)((char *)s.walk_end - r) / (long)PG);
        s.end = (uintptr_t)r + n * PG + PG;
        s.flags = PM_SCAN_CHECK_WPASYNC;
        x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("basic-past-end-check r=%ld errno=%d\n", x, x < 0 ? errno : 0);
        s.flags = 0;
        x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("basic-past-end-nocheck r=%ld errno=%d\n", x, x < 0 ? errno : 0);
        s.flags = 4;
        x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("basic-unknown-flag r=%ld errno=%d\n", x, x < 0 ? errno : 0);
    }
    show("basic-window-4-4", r + 4 * PG, 4 * PG, CHECK, 0, r);
    release(r, n * PG);

    // reserve_committed: one mmap with PROT_READ|PROT_WRITE, then watch.
    r = reserve_committed(n * PG);
    {
        int a = wp_register(uffd, r, n * PG);
        int b = wp_protect(uffd, r, n * PG, 1);
        printf("rc-register st=%d protect st=%d\n", a, b);
    }
    show("rc-untouched", r, n * PG, CHECK, 0, r);
    touch(r + 3 * PG);
    show("rc-write-3", r, n * PG, CHECK, 0, r);
    release(r, n * PG);

    // Registered but never write-protected: what does a scan say?
    r = reserve_committed(n * PG);
    wp_register(uffd, r, n * PG);
    touch(r + 1 * PG);
    show("noprotect-write-1", r, n * PG, CHECK, 0, r);
    show("noprotect-reset", r, n * PG, CHECK | RESET, 0, r);
    touch(r + 2 * PG);
    show("noprotect-after-reset-write-2", r, n * PG, CHECK, 0, r);
    release(r, n * PG);

    // Protecting by a scan with reset over an untouched range instead of
    // UFFDIO_WRITEPROTECT.
    r = reserve_committed(n * PG);
    wp_register(uffd, r, n * PG);
    show("scanprotect-reset-untouched", r, n * PG, CHECK | RESET, 0, r);
    peek(r + 6 * PG);
    touch(r + 7 * PG);
    show("scanprotect-read6-write7", r, n * PG, CHECK, 0, r);
    show("scanprotect-read6-write7-nozero", r, n * PG, CHECK | NOZERO, 0, r);
    release(r, n * PG);

    // A range that is not registered.
    r = reserve_committed(n * PG);
    touch(r);
    show("unregistered-check", r, n * PG, CHECK, 0, r);
    show("unregistered-nocheck", r, n * PG, 0, 0, r);
    show("unregistered-reset-check", r, n * PG, CHECK | RESET, 0, r);
    release(r, n * PG);
}

// ------------------------------------------------------------ interactions

static void f_interactions(void) {
    const size_t n = 16;
    char *r = watched(n * PG, n * PG);
    // Protection changes.
    touch(r + 1 * PG);
    printf("mprotect-ro st=%d\n", commit(r + 1 * PG, PG, PROT_READ));
    show("mprotect-p1-ro", r, n * PG, CHECK, 0, r);
    show("mprotect-p1-ro-reset", r, n * PG, CHECK | RESET, 0, r);
    printf("mprotect-rw st=%d\n", commit(r + 1 * PG, PG, PROT_READ | PROT_WRITE));
    show("mprotect-p1-back-rw", r, n * PG, CHECK, 0, r);
    touch(r + 1 * PG);
    show("mprotect-p1-back-rw-write", r, n * PG, CHECK | RESET, 0, r);
    touch(r + 3 * PG);
    commit(r + 3 * PG, PG, PROT_NONE);
    show("mprotect-p3-none", r, n * PG, CHECK, 0, r);
    commit(r + 3 * PG, PG, PROT_READ | PROT_WRITE);
    show("mprotect-p3-back-rw", r, n * PG, CHECK | RESET, 0, r);
    commit(r + 2 * PG, PG, PROT_READ);
    commit(r + 2 * PG, PG, PROT_READ | PROT_WRITE);
    show("mprotect-p2-unwritten-ro-rw", r, n * PG, CHECK, 0, r);
    commit(r + 4 * PG, PG, PROT_READ | PROT_WRITE | PROT_EXEC);
    touch(r + 4 * PG);
    show("mprotect-p4-rwx-write", r, n * PG, CHECK | RESET, 0, r);

    // Decommit (mprotect PROT_NONE + MADV_DONTNEED) and recommit.
    touch(r + 5 * PG);
    printf("decommit-p5 st=%d\n", decommit(r + 5 * PG, PG));
    show("decommit-p5", r, n * PG, CHECK, 0, r);
    commit(r + 5 * PG, PG, PROT_READ | PROT_WRITE);
    show("recommit-p5", r, n * PG, CHECK, 0, r);
    printf("recommit-p5-byte %d\n", peek(r + 5 * PG));
    show("recommit-p5-read", r, n * PG, CHECK, 0, r);
    show("recommit-p5-read-nozero", r, n * PG, CHECK | NOZERO, 0, r);
    show("recommit-p5-read-reset", r, n * PG, CHECK | RESET, 0, r);
    touch(r + 5 * PG);
    show("recommit-p5-write", r, n * PG, CHECK | RESET, 0, r);
    // Decommit an untouched-since-reset page, recommit, read: false write?
    decommit(r + 6 * PG, PG);
    commit(r + 6 * PG, PG, PROT_READ | PROT_WRITE);
    peek(r + 6 * PG);
    show("decommit-recommit-p6-read", r, n * PG, CHECK, 0, r);
    // The same, with UFFDIO_WRITEPROTECT again after the recommit.
    decommit(r + 7 * PG, PG);
    commit(r + 7 * PG, PG, PROT_READ | PROT_WRITE);
    printf("reprotect-p7 st=%d\n", wp_protect(uffd, r + 7 * PG, PG, 1));
    peek(r + 7 * PG);
    show("decommit-recommit-reprotect-p7-read", r, n * PG, CHECK, 0, r);
    touch(r + 7 * PG);
    show("decommit-recommit-reprotect-p7-write", r, n * PG, CHECK | RESET, 0, r);
    // Decommit then UFFDIO_WRITEPROTECT on the decommitted (PROT_NONE)
    // range at once, then recommit and read: a minwine decommit that
    // re-arms the watch.
    touch(r + 12 * PG);
    scan(r, n * PG, CHECK | RESET, 0, r);
    touch(r + 12 * PG);
    decommit(r + 12 * PG, PG);
    printf("decommit-reprotect-p12 st=%d\n", wp_protect(uffd, r + 12 * PG, PG, 1));
    show("decommit-reprotect-p12", r, n * PG, CHECK, 0, r);
    commit(r + 12 * PG, PG, PROT_READ | PROT_WRITE);
    peek(r + 12 * PG);
    show("decommit-reprotect-recommit-p12-read", r, n * PG, CHECK, 0, r);
    touch(r + 12 * PG);
    show("decommit-reprotect-recommit-p12-write", r, n * PG, CHECK | RESET, 0, r);
    // MADV_DONTNEED alone (MEM_RESET-like) on a written page.
    touch(r + 8 * PG);
    madvise(r + 8 * PG, PG, MADV_DONTNEED);
    show("dontneed-p8", r, n * PG, CHECK, 0, r);
    show("reset-all", r, n * PG, CHECK | RESET, 0, r);
    // MADV_FREE on a written page.
    touch(r + 9 * PG);
    printf("madv-free-p9 st=%d\n", madvise(r + 9 * PG, PG, MADV_FREE) ? -errno : 0);
    show("madv-free-p9", r, n * PG, CHECK | RESET, 0, r);

    // munmap of part, and a fresh mapping there.
    munmap(r + 10 * PG, 2 * PG);
    show("munmap-10-11-check", r, n * PG, CHECK, 0, r);
    show("munmap-10-11-nocheck", r, n * PG, 0, 0, r);
    void *m = mmap(r + 10 * PG, 2 * PG, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    printf("remap-10-11 ok=%d\n", m == r + 10 * PG);
    touch(r + 10 * PG);
    show("remap-10-11-check", r, n * PG, CHECK, 0, r);
    show("remap-10-11-nocheck", r, n * PG, 0, 0, r);
    {
        int a = wp_register(uffd, r + 10 * PG, 2 * PG);
        int b = wp_protect(uffd, r + 10 * PG, 2 * PG, 1);
        printf("remap-register st=%d protect st=%d\n", a, b);
    }
    touch(r + 11 * PG);
    show("remap-registered", r, n * PG, CHECK | RESET, 0, r);
    release(r, n * PG);

    // A region that is reserve only, committed later in part.
    r = watched(n * PG, 0);
    show("reserved-only", r, n * PG, CHECK, 0, r);
    commit(r + 2 * PG, 3 * PG, PROT_READ | PROT_WRITE);
    show("reserved-commit-2-4", r, n * PG, CHECK, 0, r);
    peek(r + 2 * PG);
    touch(r + 3 * PG);
    show("reserved-commit-2-4-read2-write3", r, n * PG, CHECK, 0, r);
    release(r, n * PG);
}

// ------------------------------------------------------------ kernel writes

static char *src;
static const char *scratch = "uffd-wp-probe.scratch";

static int data_ok(const char *p, size_t n, size_t off) {
    for (size_t i = 0; i < n; i++)
        if ((unsigned char)p[i] != (unsigned char)((off + i) * 13 + 1))
            return 0;
    return 1;
}

static void kio_line(const char *name, const char *which, long ret, int ok, char *r, size_t len) {
    long n = scan(r, len, CHECK | RESET, 0, r);
    printf("kio-%s-%s ret=%ld data-ok=%d st=%ld n=%ld pages=", name, which, ret, ok, n < 0 ? n : 0L, n < 0 ? 0 : n);
    if (n <= 0)
        printf("-");
    for (long i = 0; i < n && i < 40; i++)
        printf("%s%ld", i ? "," : "", pages[i]);
    printf("\n");
}

typedef long (*kio_fn)(char *dst, size_t len);

static int file_fd, direct_fd;
static struct io_uring ring;

static long k_pipe(char *dst, size_t len) {
    int p[2];
    if (pipe(p))
        return -errno;
    if (write(p[1], src, len) != (ssize_t)len)
        return -errno;
    long r = read(p[0], dst, len);
    close(p[0]);
    close(p[1]);
    return r < 0 ? -errno : r;
}

static long k_read(char *dst, size_t len) {
    lseek(file_fd, 0, SEEK_SET);
    long r = read(file_fd, dst, len);
    return r < 0 ? -errno : r;
}

static long k_pread(char *dst, size_t len) {
    long r = pread(file_fd, dst, len, 0);
    return r < 0 ? -errno : r;
}

static long k_direct(char *dst, size_t len) {
    if (direct_fd < 0)
        return -EINVAL;
    long r = pread(direct_fd, dst, len, 0);
    return r < 0 ? -errno : r;
}

static long uring_read(int fd, char *dst, size_t len, unsigned flags) {
    struct io_uring_sqe *e = io_uring_get_sqe(&ring);
    io_uring_prep_read(e, fd, dst, (unsigned)len, 0);
    e->flags |= flags;
    io_uring_submit(&ring);
    struct io_uring_cqe *c;
    int w = io_uring_wait_cqe(&ring, &c);
    if (w)
        return w;
    long r = c->res;
    io_uring_cqe_seen(&ring, c);
    return r;
}

static long k_uring(char *dst, size_t len) {
    return uring_read(file_fd, dst, len, 0);
}

static long k_uring_async(char *dst, size_t len) {
    return uring_read(file_fd, dst, len, IOSQE_ASYNC);
}

static long k_uring_direct(char *dst, size_t len) {
    return direct_fd < 0 ? -EINVAL : uring_read(direct_fd, dst, len, 0);
}

static long k_uring_pipe(char *dst, size_t len) {
    int p[2];
    if (pipe(p))
        return -errno;
    if (write(p[1], src, len) != (ssize_t)len)
        return -errno;
    long r = uring_read(p[0], dst, len, 0);
    close(p[0]);
    close(p[1]);
    return r;
}

static long k_pvw(char *dst, size_t len) {
    struct iovec l = {src, len}, rr = {dst, len};
    long r = syscall(SYS_process_vm_writev, getpid(), &l, 1, &rr, 1, 0);
    return r < 0 ? -errno : r;
}

static long k_procmem(char *dst, size_t len) {
    int f = open("/proc/self/mem", O_RDWR | O_CLOEXEC);
    if (f < 0)
        return -errno;
    long r = pwrite(f, src, len, (off_t)(uintptr_t)dst);
    close(f);
    return r < 0 ? -errno : r;
}

static long k_recv(char *dst, size_t len) {
    int s[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, s))
        return -errno;
    if (write(s[1], src, len) != (ssize_t)len)
        return -errno;
    long r = recv(s[0], dst, len, MSG_WAITALL);
    close(s[0]);
    close(s[1]);
    return r < 0 ? -errno : r;
}

static long k_getrandom(char *dst, size_t len) {
    long r = getrandom(dst, len, 0);
    return r < 0 ? -errno : r;
}

static void f_kio(void) {
    src = aligned_alloc(PG, 16 * PG);
    for (size_t i = 0; i < 16 * PG; i++)
        src[i] = (char)(i * 13 + 1);
    int w = open(scratch, O_CREAT | O_TRUNC | O_WRONLY | O_CLOEXEC, 0600);
    if (w < 0 || write(w, src, 16 * PG) != (ssize_t)(16 * PG)) {
        printf("kio-scratch-failed errno=%d\n", errno);
        return;
    }
    fsync(w);
    close(w);
    file_fd = open(scratch, O_RDONLY | O_CLOEXEC);
    direct_fd = open(scratch, O_RDONLY | O_DIRECT | O_CLOEXEC);
    printf("kio-direct-open ok=%d errno=%d\n", direct_fd >= 0, direct_fd < 0 ? errno : 0);
    printf("kio-uring-init st=%d\n", io_uring_queue_init(8, &ring, 0));
    struct {
        const char *name;
        kio_fn fn;
        int pattern;  // the data is the file's pattern
    } ks[] = {
        {"pipe-read", k_pipe, 1},       {"file-read", k_read, 1},
        {"file-pread", k_pread, 1},     {"odirect-pread", k_direct, 1},
        {"uring-read", k_uring, 1},     {"uring-read-async", k_uring_async, 1},
        {"uring-odirect", k_uring_direct, 1}, {"uring-pipe", k_uring_pipe, 1},
        {"process-vm-writev", k_pvw, 1}, {"proc-self-mem", k_procmem, 1},
        {"recv", k_recv, 1},            {"getrandom", k_getrandom, 0},
    };
    for (unsigned i = 0; i < sizeof ks / sizeof ks[0]; i++) {
        // A fresh watched region of 8 pages: page 1 populated (written then
        // reset), page 3 never touched (a uffd-wp marker), page 5 read only
        // (the zero page under a marker).
        char *r = watched(8 * PG, 8 * PG);
        touch(r + 1 * PG);
        peek(r + 5 * PG);
        scan(r, 8 * PG, CHECK | RESET, 0, r);
        long ret = ks[i].fn(r + 1 * PG, PG);
        kio_line(ks[i].name, "populated", ret, ks[i].pattern ? data_ok(r + 1 * PG, PG, 0) : -1, r, 8 * PG);
        ret = ks[i].fn(r + 3 * PG, PG);
        kio_line(ks[i].name, "unpopulated", ret, ks[i].pattern ? data_ok(r + 3 * PG, PG, 0) : -1, r, 8 * PG);
        ret = ks[i].fn(r + 5 * PG, PG);
        kio_line(ks[i].name, "zeropage", ret, ks[i].pattern ? data_ok(r + 5 * PG, PG, 0) : -1, r, 8 * PG);
        // 100 bytes across pages 6 and 7 (not for O_DIRECT).
        if (ks[i].fn != k_direct && ks[i].fn != k_uring_direct) {
            ret = ks[i].fn(r + 7 * PG - 50, 100);
            kio_line(ks[i].name, "straddle", ret, ks[i].pattern ? data_ok(r + 7 * PG - 50, 100, 0) : -1, r, 8 * PG);
        }
        release(r, 8 * PG);
    }
    io_uring_queue_exit(&ring);
    close(file_fd);
    if (direct_fd >= 0)
        close(direct_fd);
    unlink(scratch);
}

// ------------------------------------------------------------ THP

/// 4 KiB pages of [a, a+len) mapped by huge pages.
static long huge_count(char *a, size_t len) {
    struct pm_scan_arg s;
    memset(&s, 0, sizeof s);
    s.size = sizeof s;
    s.start = (uintptr_t)a;
    s.end = (uintptr_t)a + len;
    s.vec = (uintptr_t)vec;
    s.vec_len = VEC;
    s.category_mask = PAGE_IS_HUGE;
    s.return_mask = PAGE_IS_HUGE;
    long x = ioctl(pagemap, PAGEMAP_SCAN, &s);
    long huge = 0;
    for (long i = 0; i < x; i++)
        huge += (long)((vec[i].end - vec[i].start) / PG);
    return x < 0 ? -errno : huge;
}

static void f_thp(void) {
    const size_t len = 8UL << 20;  // 4 huge pages, 1 GiB-aligned base
    // Default policy (enabled=always here): register on the reservation,
    // protect, commit, write one byte.
    char *r = watched(len, len);
    touch(r + 3 * PG);
    printf("thp-default-marker huge-pages-4k=%ld\n", huge_count(r, len));
    show("thp-default-marker-write3", r, len, CHECK, 0, r);
    release(r, len);
    // Populated with huge pages first, then registered and protected.
    r = reserve_committed(len);
    madvise(r, len, MADV_HUGEPAGE);
    for (size_t i = 0; i < len; i += PG)
        touch(r + i);
    printf("thp-populated huge-pages-4k=%ld\n", huge_count(r, len));
    {
        int a = wp_register(uffd, r, len);
        int b = wp_protect(uffd, r, len, 1);
        printf("thp-register st=%d protect st=%d huge-pages-4k=%ld\n", a, b, huge_count(r, len));
    }
    show("thp-after-protect", r, len, CHECK, 0, r);
    touch(r + 3 * PG);
    show("thp-write3", r, len, CHECK, 0, r);
    show("thp-write3-reset", r, len, CHECK | RESET, 0, r);
    touch(r + 600 * PG);
    show("thp-write600", r, len, CHECK, 0, r);
    release(r, len);
    // Default policy, populated before registering (no MADV_HUGEPAGE).
    r = reserve_committed(len);
    for (size_t i = 0; i < len; i += PG)
        touch(r + i);
    printf("thp-default-populated huge-pages-4k=%ld\n", huge_count(r, len));
    wp_register(uffd, r, len);
    wp_protect(uffd, r, len, 1);
    touch(r + 3 * PG);
    show("thp-default-populated-write3", r, len, CHECK, 0, r);
    release(r, len);
    // The same with MADV_NOHUGEPAGE first.
    r = reserve_committed(len);
    madvise(r, len, MADV_NOHUGEPAGE);
    for (size_t i = 0; i < len; i += PG)
        touch(r + i);
    wp_register(uffd, r, len);
    wp_protect(uffd, r, len, 1);
    touch(r + 3 * PG);
    show("nothp-write3", r, len, CHECK, 0, r);
    release(r, len);
    // Registered and protected before population, MADV_HUGEPAGE: does a
    // fault make a huge page?
    r = reserve(len);
    madvise(r, len, MADV_HUGEPAGE);
    wp_register(uffd, r, len);
    wp_protect(uffd, r, len, 1);
    commit(r, len, PROT_READ | PROT_WRITE);
    touch(r + 3 * PG);
    printf("thp-madvise-marker huge-pages-4k=%ld\n", huge_count(r, len));
    show("thp-madvise-marker-write3", r, len, CHECK, 0, r);
    release(r, len);
}

// ------------------------------------------------------------ threads

static char *tr;
static volatile int writer_done;
static long tseen[1 << 16];
static int nwriters;

typedef struct {
    int first, step, delay;
} WArg;

static void *writer(void *p) {
    WArg *a = p;
    for (int i = a->first; i < 4096 * 4; i += a->step) {
        tr[(size_t)i * PG] = 1;
        for (volatile int k = 0; k < a->delay; k++) {
        }
    }
    __atomic_add_fetch(&writer_done, 1, __ATOMIC_SEQ_CST);
    return 0;
}

static void threads_case(const char *name, int writers, int delay, int prefault) {
    const size_t n = 4096 * 4;
    tr = watched(n * PG, n * PG);
    if (prefault) {
        for (size_t i = 0; i < n; i++)
            touch(tr + i * PG);
        scan(tr, n * PG, CHECK | RESET, 0, tr);
    }
    memset(tseen, 0, sizeof tseen);
    writer_done = 0;
    nwriters = writers;
    pthread_t th[8];
    WArg args[8];
    for (int w = 0; w < writers; w++) {
        args[w] = (WArg){w, writers, delay};
        pthread_create(&th[w], 0, writer, &args[w]);
    }
    long scans = 0;
    for (;;) {
        int last = __atomic_load_n(&writer_done, __ATOMIC_SEQ_CST) == writers;
        long c = scan(tr, n * PG, CHECK | RESET, 0, tr);
        for (long i = 0; i < c; i++)
            tseen[pages[i]]++;
        scans++;
        if (last)
            break;
    }
    for (int w = 0; w < writers; w++)
        pthread_join(th[w], 0);
    long never = 0, once = 0, more = 0;
    for (size_t i = 0; i < n; i++) {
        if (!tseen[i])
            never++;
        else if (tseen[i] == 1)
            once++;
        else
            more++;
    }
    printf("threads-%s pages=%zu writers=%d scans=%ld never=%ld once=%ld more=%ld\n", name, n, writers, scans, never,
           once, more);
    release(tr, n * PG);
}

static void f_threads(void) {
    threads_case("1w-slow-unpopulated", 1, 2000, 0);
    threads_case("1w-slow-prefaulted", 1, 2000, 1);
    threads_case("1w-fast-prefaulted", 1, 0, 1);
    threads_case("4w-fast-prefaulted", 4, 0, 1);
    threads_case("4w-fast-unpopulated", 4, 0, 0);
}

// ------------------------------------------------------------ walk_end

/// One raw PAGEMAP_SCAN call over 1 GiB with every 100th page written (2622
/// regions, more than the kernel's 512-entry bounce buffer): the regions
/// returned, the page walk_end names and the end of the last region.
static void f_walkend(void) {
    const size_t len = 1UL << 30, n = len / PG;
    char *r = watched(len, len);
    for (size_t i = 0; i < n; i += 100)
        touch(r + i * PG);
    for (int reset = 0; reset < 2; reset++) {
        struct pm_scan_arg s;
        memset(&s, 0, sizeof s);
        s.size = sizeof s;
        s.flags = reset ? PM_SCAN_WP_MATCHING | PM_SCAN_CHECK_WPASYNC : PM_SCAN_CHECK_WPASYNC;
        s.start = (uintptr_t)r;
        s.end = (uintptr_t)r + len;
        s.vec = (uintptr_t)vec;
        s.vec_len = VEC;
        s.category_mask = PAGE_IS_WRITTEN;
        s.return_mask = PAGE_IS_WRITTEN;
        for (int call = 1; call <= 3; call++) {
            long x = ioctl(pagemap, PAGEMAP_SCAN, &s);
            printf("walkend-%s call=%d ret=%ld walk-end-page=%ld last-region-end-page=%ld\n", reset ? "reset" : "noreset",
                   call, x, (long)((char *)s.walk_end - r) / (long)PG,
                   x > 0 ? (long)((char *)vec[x - 1].end - r) / (long)PG : -1L);
            if (x < 0 || s.walk_end >= s.end)
                break;
            s.start = s.walk_end;
        }
    }
    for (int vl = 511; vl <= 513; vl++) {
        for (size_t i = 0; i < n; i += 100)
            touch(r + i * PG);
        struct pm_scan_arg s;
        memset(&s, 0, sizeof s);
        s.size = sizeof s;
        s.start = (uintptr_t)r;
        s.end = (uintptr_t)r + len;
        s.vec = (uintptr_t)vec;
        s.vec_len = (uint64_t)vl;
        s.category_mask = PAGE_IS_WRITTEN;
        s.return_mask = PAGE_IS_WRITTEN;
        long x = ioctl(pagemap, PAGEMAP_SCAN, &s);
        printf("walkend-veclen-%d ret=%ld walk-end-page=%ld last-region-end-page=%ld\n", vl, x,
               (long)((char *)s.walk_end - r) / (long)PG, x > 0 ? (long)((char *)vec[x - 1].end - r) / (long)PG : -1L);
    }
    release(r, len);
}

// ------------------------------------------------------------ cost

static int cmp_u64(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return x < y ? -1 : x > y;
}

#define REPS 5

static void cost_case(size_t len, int per_mille, int populated) {
    char *r = watched(len, len);
    size_t n = len / PG;
    size_t step = per_mille ? (per_mille >= 1000 ? 1 : 1000 / (size_t)per_mille) : 0;
    if (populated) {
        for (size_t i = 0; i < n; i++)
            touch(r + i * PG);
        scan(r, len, RESET, 0, r);
    }
    uint64_t t_scan[REPS], t_reset[REPS], t_empty[REPS];
    long found = -1;
    for (int k = 0; k < REPS; k++) {
        if (step)
            for (size_t i = 0; i < n; i += step)
                touch(r + i * PG);
        uint64_t t0 = now_ns();
        long a = scan(r, len, 0, 0, r);
        uint64_t t1 = now_ns();
        long b = scan(r, len, RESET, 0, r);
        uint64_t t2 = now_ns();
        long c = scan(r, len, 0, 0, r);
        uint64_t t3 = now_ns();
        if (a != b || c != 0)
            printf("cost-mismatch a=%ld b=%ld c=%ld\n", a, b, c);
        found = a;
        t_scan[k] = t1 - t0;
        t_reset[k] = t2 - t1;
        t_empty[k] = t3 - t2;
    }
    qsort(t_scan, REPS, 8, cmp_u64);
    qsort(t_reset, REPS, 8, cmp_u64);
    qsort(t_empty, REPS, 8, cmp_u64);
    printf("cost size-mib=%zu written-per-mille=%d populated=%d pages-written=%ld scan-us=%.1f scan-reset-us=%.1f "
           "scan-after-reset-us=%.1f (medians of %d)\n",
           len >> 20, per_mille, populated, found, t_scan[REPS / 2] / 1e3, t_reset[REPS / 2] / 1e3,
           t_empty[REPS / 2] / 1e3, REPS);
    release(r, len);
}

static void f_cost(void) {
    size_t sizes[] = {1UL << 20, 64UL << 20, 1UL << 30};
    int fr[] = {0, 10, 1000};
    for (int s = 0; s < 3; s++)
        for (int f = 0; f < 3; f++)
            for (int p = 0; p < 2; p++) {
                if (quick && s == 2)
                    continue;
                cost_case(sizes[s], fr[f], p);
            }

    // Protect cost and page-table memory for a fresh reservation.
    for (int s = 0; s < 3; s++) {
        long pte0 = vm_pte_kb();
        char *r = reserve(sizes[s]);
        uint64_t t0 = now_ns();
        wp_register(uffd, r, sizes[s]);
        uint64_t t1 = now_ns();
        wp_protect(uffd, r, sizes[s], 1);
        uint64_t t2 = now_ns();
        long pte1 = vm_pte_kb();
        printf("protect-fresh size-mib=%zu register-us=%.1f writeprotect-us=%.1f vmpte-kb-added=%ld\n",
               sizes[s] >> 20, (t1 - t0) / 1e3, (t2 - t1) / 1e3, pte1 - pte0);
        release(r, sizes[s]);
    }

    // First-write costs over 64 MiB (16384 pages), per page.
    const size_t len = 64UL << 20, n = len / PG;
    // (a) ordinary write to present writable pages (unregistered).
    char *p = reserve_committed(len);
    madvise(p, len, MADV_NOHUGEPAGE);
    uint64_t t0 = now_ns();
    for (size_t i = 0; i < n; i++)
        touch(p + i * PG);
    uint64_t t_plain_first = now_ns() - t0;
    t0 = now_ns();
    for (size_t i = 0; i < n; i++)
        touch(p + i * PG);
    uint64_t t_plain_again = now_ns() - t0;
    // (b) watched: first touch of a marker page, then write after reset
    // (write-protected present page), then write with no reset.
    char *r = watched(len, 0);
    madvise(r, len, MADV_NOHUGEPAGE);
    commit(r, len, PROT_READ | PROT_WRITE);
    t0 = now_ns();
    for (size_t i = 0; i < n; i++)
        touch(r + i * PG);
    uint64_t t_ww_first = now_ns() - t0;
    scan(r, len, RESET, 0, r);
    t0 = now_ns();
    for (size_t i = 0; i < n; i++)
        touch(r + i * PG);
    uint64_t t_ww_after_reset = now_ns() - t0;
    t0 = now_ns();
    for (size_t i = 0; i < n; i++)
        touch(r + i * PG);
    uint64_t t_ww_again = now_ns() - t0;
    printf("write-cost-ns-per-page plain-first-touch=%.0f plain-present=%.1f ww-first-touch=%.0f "
           "ww-after-reset=%.0f ww-present-no-reset=%.1f (64 MiB, 4 KiB pages, no THP)\n",
           (double)t_plain_first / n, (double)t_plain_again / n, (double)t_ww_first / n, (double)t_ww_after_reset / n,
           (double)t_ww_again / n);
    release(p, len);
    release(r, len);
}

int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IOLBF, 0);
    quick = argc > 1 && !strcmp(argv[1], "quick");
    f_open();
    f_basic();
    f_interactions();
    f_kio();
    f_thp();
    f_threads();
    f_walkend();
    f_cost();
    printf("uffd wp probe: done\n");
    return 0;
}
