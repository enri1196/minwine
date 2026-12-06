// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 52 slice 1 (D729): an observation-only probe of write watches on
// native Windows. No verdict and no golden: every line is
// "observe <name> <fields...>", NTSTATUS values in hex. Addresses never
// print; a written address prints as its page index from the region's base
// (from the base of the call's range where that is stated), "u<bytes>" for
// an address that is not page aligned, "x" for an entry the call left alone.
//
// The write-watch calls are resolved at run time (resolve(): "observe
// missing <name>"), so the probe also runs where they are missing. Every
// kernel32 call prints "r=<UINT as signed> err=<GetLastError>" with the last
// error set to 12345 first; every NT call prints "st=<NTSTATUS>". A call
// whose arguments may fault runs under __try ("exc=<code>" when it did).
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// - info: page size, allocation granularity, which exports exist;
// - alloc: VirtualAlloc and NtAllocateVirtualMemory with MEM_WRITE_WATCH
//   and MEM_RESERVE, MEM_COMMIT, both or neither, each protection, the
//   other MEM_* flags, MEM_COMMIT with or without it on watched and plain
//   reservations, mapped views (SEC_COMMIT, SEC_RESERVE), NtMapViewOfSection
//   with it, the image, VirtualAlloc2 placeholders; for each success,
//   whether a write is then reported;
// - basic: GetWriteWatch/NtGetWriteWatch on an untouched region, after
//   reads, after writes in a chosen order, with and without
//   WRITE_WATCH_FLAG_RESET, a short buffer (what is returned and what is
//   reset), NULL and zero arguments, unaligned base and size, windows,
//   ranges past the region, other flags and process handles;
//   ResetWriteWatch/NtResetWriteWatch with the same edges;
// - others: ranges over a plain region, freed memory, a watched and a
//   plain region side by side, two watched regions side by side;
// - decommit: decommit, recommit, MEM_RESET, reserve-only regions, release;
// - protect: VirtualProtect to read-only, no-access, execute and back,
//   before and after writes;
// - kio: writes by the kernel: ReadFile (synchronous, overlapped,
//   FILE_FLAG_NO_BUFFERING) from a file, ReadFile from an anonymous pipe, a
//   pending named-pipe read completed later, an OVERLAPPED the kernel
//   updates, NtQueryVirtualMemory and NtQuerySystemInformation output,
//   WriteProcessMemory and ReadProcessMemory on this process;
// - query: VirtualQuery and MemoryRegionInformation of watched and plain
//   regions (is a watch visible?);
// - big: 1 MiB fully written, 64 MiB with every 16th page written (order,
//   count, the cost of a scan, a reset and a rewrite against a plain
//   region, in microseconds, informational), a 1 GiB reservation with one
//   committed window;
// - threads: one writer writing each page of 16 MiB once while the main
//   thread scans with reset: pages never reported or reported twice.
// Added for run r2, after r1 (run 47693931395) showed that a read that
// first touches a committed page reports it, and that r1's kernel writes all
// landed on pages never touched before:
// - touch: reads after a reset, first reads after a reset, after decommit
//   and MEM_RESET, on read-only and execute-read commits, VirtualLock,
//   WriteFile from a watched buffer;
// - kio2: r1's kernel writes again on pages written and reset first, plus
//   a pending read reset while it pends, a cancelled pending read, a read
//   refused for access, short reads into a 16 KiB buffer (cached and
//   FILE_FLAG_NO_BUFFERING);
// - region: MemoryRegionInformation at other lengths, QueryVirtualMemoryInformation;
// - misc: MEM_PHYSICAL with and without the flag, NtResetWriteWatch's
//   argument errors.
// r3 (after r2, run 47694833061, hung in kio2 on an end-of-file read with
// FILE_FLAG_NO_BUFFERING that failed at once and set no event): overlapped
// waits are bounded and made only for a read that pends; region adds
// information classes 3 and 7.
//
// The program prints "m9 write watch probe: done" and exits 0.

#include "m9probe.h"

#define PG 4096
#define KB64 0x10000

typedef UINT(WINAPI *gww_fn)(DWORD, PVOID, SIZE_T, PVOID *, ULONG_PTR *, LPDWORD);
typedef UINT(WINAPI *rww_fn)(LPVOID, SIZE_T);
typedef NTSTATUS_(NTAPI *ngww_fn)(HANDLE, ULONG, PVOID, SIZE_T, PVOID *, ULONG_PTR *, PULONG);
typedef NTSTATUS_(NTAPI *nrww_fn)(HANDLE, PVOID, SIZE_T);
typedef NTSTATUS_(NTAPI *nava_fn)(HANDLE, PVOID *, ULONG_PTR, SIZE_T *, ULONG, ULONG);
typedef NTSTATUS_(NTAPI *nqvm_fn)(HANDLE, PVOID, ULONG, PVOID, SIZE_T, SIZE_T *);
typedef NTSTATUS_(NTAPI *nmvs_fn)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG,
                                  ULONG);
typedef NTSTATUS_(NTAPI *nums_fn)(HANDLE, PVOID);
typedef NTSTATUS_(NTAPI *nqsi_fn)(ULONG, PVOID, ULONG, PULONG);
typedef NTSTATUS_(NTAPI *last_fn)(void);
typedef PVOID(WINAPI *va2_fn)(HANDLE, PVOID, SIZE_T, ULONG, ULONG, void *, ULONG);

static HMODULE k32_, nt_;
static gww_fn GetWriteWatch_;
static rww_fn ResetWriteWatch_;
static ngww_fn NtGetWriteWatch_;
static nrww_fn NtResetWriteWatch_;
static nava_fn NtAllocateVirtualMemory_;
static nqvm_fn NtQueryVirtualMemory_;
static nmvs_fn NtMapViewOfSection_;
static nums_fn NtUnmapViewOfSection_;
static nqsi_fn NtQuerySystemInformation_;
static last_fn RtlGetLastNtStatus_;
static va2_fn VirtualAlloc2_;

#define SELF ((HANDLE)(LONG_PTR)-1)
#define SENT ((void *)(ULONG_PTR)0x5E5E5E5E5E5E5E5EULL)
#define NO_ADDR 1
#define NO_COUNT 2
#define NO_GRAN 4

static void *addrs[16384];
static ULONG_PTR seen_[4096];

static void fill_sent(ULONG_PTR n) {
    for (ULONG_PTR i = 0; i < n && i < 16384; i++)
        addrs[i] = SENT;
}

static void put_pages(ULONG_PTR n, const char *rel) {
    out(" pages=");
    if (!n) {
        out("-");
        return;
    }
    ULONG_PTR shown = n < 40 ? n : 40;
    for (ULONG_PTR i = 0; i < shown; i++) {
        if (i)
            out(",");
        if (addrs[i] == SENT) {
            out("x");
            continue;
        }
        long long d = (const char *)addrs[i] - rel;
        if (d % PG) {
            out("u");
            dec(d);
        } else {
            dec(d / PG);
        }
    }
    if (n > shown) {
        out(",...+");
        dec((long long)(n - shown));
    }
}

/// GetWriteWatch: "r= err= count= gran= pages=" (pages only on success).
static ULONG_PTR gwk(const char *a, const char *b, DWORD flags, void *base, SIZE_T size, ULONG_PTR cap,
                     const char *rel, int mode) {
    fill_sent(cap + 1);
    ULONG_PTR count = cap;
    DWORD gran = 777;
    UINT r = 0xAAAAAAAA;
    DWORD e = 0;
    DWORD exc = 0;
    SetLastError(12345);
    __try {
        r = GetWriteWatch_(flags, base, size, (mode & NO_ADDR) ? 0 : addrs, (mode & NO_COUNT) ? 0 : &count,
                           (mode & NO_GRAN) ? 0 : &gran);
        e = GetLastError();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        exc = GetExceptionCode();
    }
    head("gw", a);
    if (b && *b) {
        out(b);
        out(" ");
    }
    if (exc) {
        out("exc=");
        hex(exc);
        out("\n");
        return (ULONG_PTR)-1;
    }
    out("r=");
    dec((int)r);
    out(" err=");
    dec(e);
    out(" count=");
    dec((long long)count);
    out(" gran=");
    dec(gran);
    if (r == 0 && !(mode & NO_ADDR))
        put_pages(count <= cap ? count : cap, rel);
    out("\n");
    return r == 0 ? count : (ULONG_PTR)-1;
}

/// NtGetWriteWatch: "st= count= gran= pages=".
static ULONG_PTR gwn(const char *a, const char *b, HANDLE process, ULONG flags, void *base, SIZE_T size,
                     ULONG_PTR cap, const char *rel, int mode) {
    fill_sent(cap + 1);
    ULONG_PTR count = cap;
    ULONG gran = 777;
    NTSTATUS_ s = 0x7777;
    DWORD exc = 0;
    __try {
        s = NtGetWriteWatch_(process, flags, base, size, (mode & NO_ADDR) ? 0 : addrs, (mode & NO_COUNT) ? 0 : &count,
                             (mode & NO_GRAN) ? 0 : &gran);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        exc = GetExceptionCode();
    }
    head("ngw", a);
    if (b && *b) {
        out(b);
        out(" ");
    }
    if (exc) {
        out("exc=");
        hex(exc);
        out("\n");
        return (ULONG_PTR)-1;
    }
    out("st=");
    hex((ULONG)s);
    out(" count=");
    dec((long long)count);
    out(" gran=");
    dec(gran);
    if (s == 0 && !(mode & NO_ADDR))
        put_pages(count <= cap ? count : cap, rel);
    out("\n");
    return s == 0 ? count : (ULONG_PTR)-1;
}

static void rwk(const char *a, const char *b, void *base, SIZE_T size) {
    SetLastError(12345);
    UINT r = ResetWriteWatch_(base, size);
    DWORD e = GetLastError();
    head("rw", a);
    if (b && *b) {
        out(b);
        out(" ");
    }
    out("r=");
    dec((int)r);
    out(" err=");
    dec(e);
    out("\n");
}

static void rwn(const char *a, const char *b, HANDLE process, void *base, SIZE_T size) {
    NTSTATUS_ s = NtResetWriteWatch_(process, base, size);
    head("nrw", a);
    if (b && *b) {
        out(b);
        out(" ");
    }
    out("st=");
    hex((ULONG)s);
    out("\n");
}

/// Both, the same arguments, no reset: kernel32 then ntdll.
static void gw2(const char *a, void *base, SIZE_T size, ULONG_PTR cap, const char *rel) {
    gwk(a, "", 0, base, size, cap, rel, 0);
    gwn(a, "", SELF, 0, base, size, cap, rel, 0);
}

static void reset_all(void *base, SIZE_T size) {
    ResetWriteWatch_(base, size);
}

static void touch(char *p) {
    *(volatile char *)p = (char)(*(volatile char *)p + 1);
}

static void peek(char *p) {
    (void)*(volatile char *)p;
}

/// A write under __try: "1" written, "0" faulted.
static int try_touch(char *p) {
    __try {
        touch(p);
        return 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

static ULONG last_nt(void) {
    return (ULONG)RtlGetLastNtStatus_();
}

/// VirtualAlloc: "ok|fail err= nt=" (nt on failure).
static char *va(const char *a, const char *b, void *base, SIZE_T size, DWORD type, DWORD prot) {
    SetLastError(12345);
    void *p = VirtualAlloc(base, size, type, prot);
    DWORD e = GetLastError();
    head(a, b);
    if (p) {
        out("ok");
        if (base) {
            out(" same-base=");
            dec(p == base);
        }
    } else {
        out("fail err=");
        dec(e);
        out(" nt=");
        hex(last_nt());
    }
    out("\n");
    return (char *)p;
}

/// NtAllocateVirtualMemory on this process: "st=".
static char *nva(const char *a, const char *b, void *base, SIZE_T size, ULONG type, ULONG prot) {
    PVOID p = base;
    SIZE_T s = size;
    NTSTATUS_ st = NtAllocateVirtualMemory_(SELF, &p, 0, &s, type, prot);
    head(a, b);
    out("st=");
    hex((ULONG)st);
    if (st == 0) {
        out(" size=");
        dec((long long)s);
        if (base) {
            out(" same-base=");
            dec(p == base);
        }
    }
    out("\n");
    return st == 0 ? (char *)p : 0;
}

static void release(void *p) {
    if (p)
        VirtualFree(p, 0, MEM_RELEASE);
}

static void query_line(const char *a, const char *b, void *p, const char *rel) {
    MEMORY_BASIC_INFORMATION m;
    zero(&m, sizeof m);
    SIZE_T n = VirtualQuery(p, &m, sizeof m);
    head(a, b);
    out("n=");
    dec((long long)n);
    out(" base-page=");
    dec(((char *)m.BaseAddress - rel) / PG);
    out(" alloc-base-page=");
    dec(((char *)m.AllocationBase - rel) / PG);
    out(" alloc-protect=");
    hex(m.AllocationProtect);
    out(" size-pages=");
    dec((long long)(m.RegionSize / PG));
    out(" state=");
    hex(m.State);
    out(" protect=");
    hex(m.Protect);
    out(" type=");
    hex(m.Type);
    out("\n");
}

// ------------------------------------------------------------ info

static void f_info(void) {
    SYSTEM_INFO si;
    zero(&si, sizeof si);
    GetSystemInfo(&si);
    obs("page-size", "", si.dwPageSize);
    obs("allocation-granularity", "", si.dwAllocationGranularity);
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    obs("export-kernel32-GetWriteWatch", "", has_export(k32, "GetWriteWatch"));
    obs("export-kernel32-ResetWriteWatch", "", has_export(k32, "ResetWriteWatch"));
    obs("export-kernelbase-GetWriteWatch", "", has_export(kb, "GetWriteWatch"));
    obs("export-kernelbase-ResetWriteWatch", "", has_export(kb, "ResetWriteWatch"));
    obs("export-ntdll-NtGetWriteWatch", "", has_export(nt, "NtGetWriteWatch"));
    obs("export-ntdll-NtResetWriteWatch", "", has_export(nt, "NtResetWriteWatch"));
    obs("export-ntdll-ZwGetWriteWatch", "", has_export(nt, "ZwGetWriteWatch"));
    obs("export-ntdll-ZwResetWriteWatch", "", has_export(nt, "ZwResetWriteWatch"));
    // kernel32's are forwarders or its own code? Equal pointers mean the
    // same function.
    obs("kernel32-GetWriteWatch-is-kernelbase", "",
        k32 && kb && GetProcAddress(k32, "GetWriteWatch") == GetProcAddress(kb, "GetWriteWatch"));
    obs("ntdll-Zw-is-Nt", "", nt && GetProcAddress(nt, "ZwGetWriteWatch") == GetProcAddress(nt, "NtGetWriteWatch"));
}

// ------------------------------------------------------------ alloc

typedef struct {
    const char *name;
    DWORD type;
    DWORD prot;
    int writable;  // a committed page may be written
} Case;

static const Case cases_[] = {
    {"reserve-rw", MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE, 0},
    {"reserve-noaccess", MEM_RESERVE | MEM_WRITE_WATCH, PAGE_NOACCESS, 0},
    {"reserve-readonly", MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READONLY, 0},
    {"reserve-commit-rw", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE, 1},
    {"commit-only-rw", MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE, 1},
    {"ww-alone-rw", MEM_WRITE_WATCH, PAGE_READWRITE, 0},
    {"reserve-commit-readonly", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READONLY, 0},
    {"reserve-commit-noaccess", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_NOACCESS, 0},
    {"reserve-commit-xrw", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_EXECUTE_READWRITE, 1},
    {"reserve-commit-xr", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_EXECUTE_READ, 0},
    {"reserve-commit-x", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_EXECUTE, 0},
    {"reserve-commit-writecopy", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_WRITECOPY, 0},
    {"reserve-commit-rw-guard", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE | PAGE_GUARD, 0},
    {"reserve-commit-rw-nocache", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE | PAGE_NOCACHE, 1},
    {"reserve-commit-rw-wc", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE | PAGE_WRITECOMBINE, 1},
    {"reserve-commit-prot0", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, 0, 0},
    {"reserve-commit-topdown", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH | MEM_TOP_DOWN, PAGE_READWRITE, 1},
    {"reserve-commit-reset", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH | MEM_RESET, PAGE_READWRITE, 1},
    {"reserve-largepages", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH | MEM_LARGE_PAGES, PAGE_READWRITE, 1},
    {"reserve-physical", MEM_RESERVE | MEM_WRITE_WATCH | MEM_PHYSICAL, PAGE_READWRITE, 0},
    {"reserve-commit-unknown-bit", MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH | 0x100, PAGE_READWRITE, 1},
};

/// After a successful allocation of `p`: write its first page if it may,
/// then whether a scan reports it.
static void after_alloc(const char *pre, const char *name, char *p, SIZE_T size, int writable) {
    if (!p)
        return;
    MEMORY_BASIC_INFORMATION m;
    zero(&m, sizeof m);
    VirtualQuery(p, &m, sizeof m);
    head(pre, name);
    out("state=");
    hex(m.State);
    out(" protect=");
    hex(m.Protect);
    out(" alloc-protect=");
    hex(m.AllocationProtect);
    out(" type=");
    hex(m.Type);
    out(" size-pages=");
    dec((long long)(m.RegionSize / PG));
    out(" wrote=");
    dec(writable && m.State == MEM_COMMIT ? try_touch(p) : -1);
    out("\n");
    char nb[96];
    int n = 0;
    for (const char *s = pre; *s && n < 40; s++)
        nb[n++] = *s;
    nb[n++] = '-';
    for (const char *s = name; *s && n < 94; s++)
        nb[n++] = *s;
    nb[n] = 0;
    gwk(nb, "", 0, p, size, 16, p, 0);
}

static void f_alloc(void) {
    for (unsigned i = 0; i < sizeof cases_ / sizeof cases_[0]; i++) {
        const Case *c = &cases_[i];
        char *p = va("va", c->name, 0, KB64, c->type, c->prot);
        after_alloc("va-after", c->name, p, KB64, c->writable);
        release(p);
        p = nva("nva", c->name, 0, KB64, c->type, c->prot);
        after_alloc("nva-after", c->name, p, KB64, c->writable);
        release(p);
    }

    // MEM_COMMIT with and without the flag on watched and plain reservations.
    char *plain = va("va", "plain-reserve", 0, KB64, MEM_RESERVE, PAGE_READWRITE);
    if (plain) {
        char *c = va("va", "plain-reserve-commit-ww", plain, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        after_alloc("va-after", "plain-reserve-commit-ww", c, PG, 1);
        c = nva("nva", "plain-reserve-commit-ww", plain + PG, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        after_alloc("nva-after", "plain-reserve-commit-ww", c, PG, 1);
        c = va("va", "plain-reserve-commit", plain + 2 * PG, PG, MEM_COMMIT, PAGE_READWRITE);
        after_alloc("va-after", "plain-reserve-commit", c, PG, 1);
        c = va("va", "plain-reserve-reserve-ww", plain, KB64, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
        release(plain);
    }
    char *ww = va("va", "ww-reserve", 0, KB64, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (ww) {
        char *c = va("va", "ww-reserve-commit", ww, PG, MEM_COMMIT, PAGE_READWRITE);
        after_alloc("va-after", "ww-reserve-commit", c, PG, 1);
        c = va("va", "ww-reserve-commit-ww", ww + PG, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        after_alloc("va-after", "ww-reserve-commit-ww", c, PG, 1);
        c = nva("nva", "ww-reserve-commit", ww + 2 * PG, PG, MEM_COMMIT, PAGE_READWRITE);
        after_alloc("nva-after", "ww-reserve-commit", c, PG, 1);
        c = nva("nva", "ww-reserve-commit-ww", ww + 3 * PG, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        after_alloc("nva-after", "ww-reserve-commit-ww", c, PG, 1);
        // Committing pages already committed, with the flag.
        c = va("va", "ww-recommit-ww", ww, 2 * PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        // A whole-region scan: pages 0 to 3 were written once each.
        gwk("ww-reserve-all", "", 0, ww, KB64, 16, ww, 0);
        release(ww);
    }

    // Mapped views: SEC_COMMIT and SEC_RESERVE sections of the paging file.
    HANDLE sc = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, KB64, 0);
    char *view = sc ? (char *)MapViewOfFile(sc, FILE_MAP_WRITE, 0, 0, 0) : 0;
    obs("view-commit-mapped", "", view != 0);
    if (view) {
        va("va", "view-commit-ww", view, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        va("va", "view-commit", view, PG, MEM_COMMIT, PAGE_READWRITE);
        nva("nva", "view-commit-ww", view, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        touch(view);
        gwk("view", "", 0, view, KB64, 16, view, 0);
        gwn("view", "", SELF, 0, view, KB64, 16, view, 0);
        rwk("view", "", view, KB64);
        rwn("view", "", SELF, view, KB64);
        UnmapViewOfFile(view);
    }
    if (sc)
        CloseHandle(sc);
    HANDLE sr = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE | SEC_RESERVE, 0, KB64, 0);
    view = sr ? (char *)MapViewOfFile(sr, FILE_MAP_WRITE, 0, 0, 0) : 0;
    obs("view-reserve-mapped", "", view != 0);
    if (view) {
        va("va", "view-reserve-commit-ww", view, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        nva("nva", "view-reserve-commit-ww", view, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
        va("va", "view-reserve-commit", view + PG, PG, MEM_COMMIT, PAGE_READWRITE);
        gwk("view-reserve", "", 0, view, KB64, 16, view, 0);
        UnmapViewOfFile(view);
    }
    if (sr) {
        // NtMapViewOfSection with MEM_WRITE_WATCH as the allocation type.
        PVOID b = 0;
        SIZE_T vs = 0;
        NTSTATUS_ s = NtMapViewOfSection_(sr, SELF, &b, 0, 0, 0, &vs, 2, MEM_WRITE_WATCH, PAGE_READWRITE);
        obs_hex("nmvs-ww", "", (ULONG)s);
        if (s >= 0)
            NtUnmapViewOfSection_(SELF, b);
        b = 0;
        vs = 0;
        s = NtMapViewOfSection_(sr, SELF, &b, 0, 0, 0, &vs, 2, MEM_WRITE_WATCH | MEM_RESERVE, PAGE_READWRITE);
        obs_hex("nmvs-ww-reserve", "", (ULONG)s);
        if (s >= 0)
            NtUnmapViewOfSection_(SELF, b);
        CloseHandle(sr);
    }

    // The image: this program's headers page.
    char *image = (char *)GetModuleHandleW(0);
    va("va", "image-commit-ww", image, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READONLY);
    nva("nva", "image-commit-ww", image, PG, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READONLY);
    gwk("image", "", 0, image, PG, 16, image, 0);
    gwn("image", "", SELF, 0, image, PG, 16, image, 0);
    rwk("image", "", image, PG);

    // VirtualAlloc2: a placeholder with the flag, and an ordinary watched
    // allocation through it.
    if (VirtualAlloc2_) {
        SetLastError(12345);
        char *p = (char *)VirtualAlloc2_(0, 0, KB64, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER | MEM_WRITE_WATCH,
                                         PAGE_NOACCESS, 0, 0);
        obs2("va2-placeholder-ww", "", p != 0, p ? 0 : GetLastError());
        release(p);
        SetLastError(12345);
        p = (char *)VirtualAlloc2_(0, 0, KB64, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE, 0, 0);
        obs2("va2-reserve-commit-ww", "", p != 0, p ? 0 : GetLastError());
        after_alloc("va2-after", "reserve-commit-ww", p, KB64, 1);
        release(p);
    }
}

// ------------------------------------------------------------ basic

static void f_basic(void) {
    const SIZE_T n = 64;
    char *r = (char *)VirtualAlloc(0, n * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    obs("basic-alloc", "", r != 0);
    if (!r)
        return;
    gw2("untouched", r, n * PG, 64, r);
    for (SIZE_T i = 0; i < n; i++)
        peek(r + i * PG);
    gw2("after-reads", r, n * PG, 64, r);
    // Writes in the order 5, 2, 9, 2, then one 12-byte write across the
    // boundary of pages 20 and 21.
    touch(r + 5 * PG + 7);
    touch(r + 2 * PG);
    touch(r + 9 * PG + 4095);
    touch(r + 2 * PG + 100);
    for (int i = 0; i < 12; i++)
        r[20 * PG + 4090 + i] = (char)i;
    gw2("after-writes", r, n * PG, 64, r);
    gw2("again", r, n * PG, 64, r);
    gwk("reset", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 64, r, 0);
    gw2("after-reset", r, n * PG, 64, r);
    touch(r + 9 * PG);
    gwn("nt-reset", "", SELF, WRITE_WATCH_FLAG_RESET, r, n * PG, 64, r, 0);
    gw2("after-nt-reset", r, n * PG, 64, r);

    // A short buffer: six pages written, room for two.
    for (int i = 30; i < 36; i++)
        touch(r + i * PG);
    gwk("short-2", "", 0, r, n * PG, 2, r, 0);
    gwn("short-2", "", SELF, 0, r, n * PG, 2, r, 0);
    gwk("short-2-reset", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 2, r, 0);
    gw2("after-short-2-reset", r, n * PG, 64, r);
    gwn("short-2-reset", "", SELF, WRITE_WATCH_FLAG_RESET, r, n * PG, 2, r, 0);
    gw2("after-nt-short-2-reset", r, n * PG, 64, r);
    gwk("count0", "", 0, r, n * PG, 0, r, 0);
    gwn("count0", "", SELF, 0, r, n * PG, 0, r, 0);
    gwk("count0-reset", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 0, r, 0);
    gw2("after-count0-reset", r, n * PG, 64, r);
    reset_all(r, n * PG);

    // NULL and zero arguments.
    touch(r + 3 * PG);
    gwk("null-addrs", "", 0, r, n * PG, 4, r, NO_ADDR);
    gwn("null-addrs", "", SELF, 0, r, n * PG, 4, r, NO_ADDR);
    gwk("null-addrs-count0", "", 0, r, n * PG, 0, r, NO_ADDR);
    gwn("null-addrs-count0", "", SELF, 0, r, n * PG, 0, r, NO_ADDR);
    gwk("null-count", "", 0, r, n * PG, 4, r, NO_COUNT);
    gwn("null-count", "", SELF, 0, r, n * PG, 4, r, NO_COUNT);
    gwk("null-gran", "", 0, r, n * PG, 4, r, NO_GRAN);
    gwn("null-gran", "", SELF, 0, r, n * PG, 4, r, NO_GRAN);
    gwk("null-addrs-reset", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 4, r, NO_ADDR);
    gw2("after-null-addrs-reset", r, n * PG, 64, r);
    reset_all(r, n * PG);

    // Unaligned base and size, windows, ranges past the region.
    touch(r + 0 * PG);
    touch(r + 4 * PG);
    touch(r + 7 * PG);
    touch(r + 63 * PG);
    gw2("base+1", r + 1, n * PG - 1, 64, r);
    gw2("base+1-fullsize", r + 1, n * PG, 64, r);
    gw2("base+4095", r + 4095, 4 * PG, 64, r);
    gw2("size1", r, 1, 64, r);
    gw2("size4097", r, 4097, 64, r);
    gw2("size-n-minus-1", r, n * PG - 1, 64, r);
    gw2("window-4-4", r + 4 * PG, 4 * PG, 64, r);
    gw2("window-63-1", r + 63 * PG, PG, 64, r);
    gw2("size0", r, 0, 64, r);
    gw2("past-end-1page", r, (n + 1) * PG, 64, r);
    gw2("past-end-1byte", r, n * PG + 1, 64, r);
    gw2("before-start", r - PG, 2 * PG, 64, r);
    gw2("huge-size", r, (SIZE_T)1 << 46, 64, r);
    gwk("flags2", "", 2, r, n * PG, 64, r, 0);
    gwn("flags2", "", SELF, 2, r, n * PG, 64, r, 0);
    gwk("flags3", "", 3, r, n * PG, 64, r, 0);
    gwn("flags3", "", SELF, 3, r, n * PG, 64, r, 0);
    gwk("flags-all", "", 0xFFFFFFFF, r, n * PG, 64, r, 0);
    gwn("flags-all", "", SELF, 0xFFFFFFFF, r, n * PG, 64, r, 0);
    gw2("after-bad-flags", r, n * PG, 64, r);
    gwn("process-null", "", 0, 0, r, n * PG, 64, r, 0);
    gwn("process-thread-pseudo", "", (HANDLE)(LONG_PTR)-2, 0, r, n * PG, 64, r, 0);
    HANDLE own = OpenProcess(PROCESS_VM_OPERATION, FALSE, GetCurrentProcessId());
    if (own) {
        gwn("process-own-vmop", "", own, 0, r, n * PG, 64, r, 0);
        CloseHandle(own);
    }
    own = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, GetCurrentProcessId());
    if (own) {
        gwn("process-own-query", "", own, 0, r, n * PG, 64, r, 0);
        rwn("process-own-query", "", own, r, n * PG);
        CloseHandle(own);
    }
    gwk("unaligned-reset-base+1", "", WRITE_WATCH_FLAG_RESET, r + 4 * PG + 1, PG, 64, r, 0);
    gw2("after-unaligned-reset", r, n * PG, 64, r);

    // ResetWriteWatch's edges.
    reset_all(r, n * PG);
    for (int i = 10; i < 20; i++)
        touch(r + i * PG);
    rwk("window-12-2", "", r + 12 * PG, 2 * PG);
    gw2("after-rw-window-12-2", r, n * PG, 64, r);
    rwk("base+1", "", r + 14 * PG + 1, PG);
    gw2("after-rw-base+1", r, n * PG, 64, r);
    rwk("size1", "", r + 16 * PG, 1);
    gw2("after-rw-size1", r, n * PG, 64, r);
    rwk("size0", "", r + 17 * PG, 0);
    gw2("after-rw-size0", r, n * PG, 64, r);
    rwk("past-end", "", r, (n + 1) * PG);
    rwn("past-end", "", SELF, r, (n + 1) * PG);
    gw2("after-rw-past-end", r, n * PG, 64, r);
    rwk("before-start", "", r - PG, 2 * PG);
    rwn("before-start", "", SELF, r - PG, 2 * PG);
    rwn("process-null", "", 0, r, n * PG);
    rwn("window-18-1", "", SELF, r + 18 * PG, PG);
    gw2("after-nrw-window-18-1", r, n * PG, 64, r);
    rwk("all", "", r, n * PG);
    gw2("after-rw-all", r, n * PG, 64, r);
    release(r);
    gw2("after-release", r, n * PG, 64, r);
    rwk("after-release", "", r, n * PG);
    rwn("after-release", "", SELF, r, n * PG);
}

// ------------------------------------------------------------ others

static void f_others(void) {
    char *p = (char *)VirtualAlloc(0, KB64, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (p) {
        touch(p);
        gw2("plain", p, KB64, 16, p);
        rwk("plain", "", p, KB64);
        rwn("plain", "", SELF, p, KB64);
        gwk("plain-reset", "", WRITE_WATCH_FLAG_RESET, p, KB64, 16, p, 0);
        gwn("plain-unaligned", "", SELF, 0, p + 1, 5, 16, p, 0);
        gwn("plain-size0", "", SELF, 0, p, 0, 16, p, 0);
        release(p);
        gw2("freed", p, KB64, 16, p);
        rwk("freed", "", p, KB64);
        rwn("freed", "", SELF, p, KB64);
    }
    gw2("null-base", 0, KB64, 16, 0);
    gw2("kernel-address", (void *)(ULONG_PTR)0xFFFF800000000000ULL, KB64, 16, 0);
    rwn("kernel-address", "", SELF, (void *)(ULONG_PTR)0xFFFF800000000000ULL, KB64);

    // Side by side: reserve 128 KiB, release it, and place two 64 KiB
    // regions there.
    char *both = (char *)VirtualAlloc(0, 2 * KB64, MEM_RESERVE, PAGE_NOACCESS);
    if (!both)
        return;
    release(both);
    char *a = (char *)VirtualAlloc(both, KB64, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    char *b = (char *)VirtualAlloc(both + KB64, KB64, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    obs("side-ww-plain", "", a == both && b == both + KB64);
    if (a == both && b == both + KB64) {
        touch(a + PG);
        touch(b + PG);
        gw2("ww-then-plain", a, 2 * KB64, 64, a);
        gw2("plain-then-ww", b - KB64 + PG * 15, 2 * PG, 64, a);
        rwk("ww-then-plain", "", a, 2 * KB64);
        rwn("ww-then-plain", "", SELF, a, 2 * KB64);
        gw2("after-rw-ww-then-plain", a, KB64, 64, a);
    }
    release(a);
    release(b);
    a = (char *)VirtualAlloc(both, KB64, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    b = (char *)VirtualAlloc(both + KB64, KB64, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    obs("side-ww-ww", "", a == both && b == both + KB64);
    if (a == both && b == both + KB64) {
        touch(a + PG);
        touch(b + PG);
        gw2("ww-then-ww", a, 2 * KB64, 64, a);
        gw2("ww-then-ww-second", b, KB64, 64, a);
        rwk("ww-then-ww", "", a, 2 * KB64);
        gw2("after-rw-ww-then-ww-first", a, KB64, 64, a);
    }
    release(a);
    release(b);
}

// ------------------------------------------------------------ decommit

static void f_decommit(void) {
    char *r = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r)
        return;
    touch(r + 1 * PG);
    touch(r + 3 * PG);
    touch(r + 5 * PG);
    obs2("decommit-page3", "", VirtualFree(r + 3 * PG, PG, MEM_DECOMMIT), GetLastError());
    gw2("after-decommit-3", r, 16 * PG, 16, r);
    gw2("decommitted-only", r + 3 * PG, PG, 16, r);
    gw2("from-decommitted", r + 3 * PG, 4 * PG, 16, r);
    obs("recommit-page3", "", VirtualAlloc(r + 3 * PG, PG, MEM_COMMIT, PAGE_READWRITE) != 0);
    gw2("after-recommit-3", r, 16 * PG, 16, r);
    touch(r + 3 * PG);
    gw2("after-recommit-3-write", r, 16 * PG, 16, r);
    reset_all(r, 16 * PG);
    // An unwritten page decommitted and committed again.
    obs2("decommit-page9", "", VirtualFree(r + 9 * PG, PG, MEM_DECOMMIT), GetLastError());
    obs("recommit-page9", "", VirtualAlloc(r + 9 * PG, PG, MEM_COMMIT, PAGE_READWRITE) != 0);
    gw2("after-decommit-recommit-9", r, 16 * PG, 16, r);
    // A written page reset, decommitted, recommitted (contents zero?).
    touch(r + 11 * PG);
    reset_all(r, 16 * PG);
    VirtualFree(r + 11 * PG, PG, MEM_DECOMMIT);
    VirtualAlloc(r + 11 * PG, PG, MEM_COMMIT, PAGE_READWRITE);
    obs("page11-after-recommit-byte", "", r[11 * PG]);
    gw2("after-reset-decommit-recommit-11", r, 16 * PG, 16, r);
    // MEM_RESET on a written page, and MEM_RESET_UNDO.
    touch(r + 5 * PG);
    va("va", "mem-reset-page5", r + 5 * PG, PG, MEM_RESET, PAGE_READWRITE);
    gw2("after-mem-reset-5", r, 16 * PG, 16, r);
    va("va", "mem-reset-undo-page5", r + 5 * PG, PG, MEM_RESET_UNDO, PAGE_READWRITE);
    gw2("after-mem-reset-undo-5", r, 16 * PG, 16, r);
    reset_all(r, 16 * PG);
    // The whole region decommitted: the scan, then recommitted and written.
    obs2("decommit-all", "", VirtualFree(r, 16 * PG, MEM_DECOMMIT), GetLastError());
    gw2("all-decommitted", r, 16 * PG, 16, r);
    rwk("all-decommitted", "", r, 16 * PG);
    obs("recommit-all", "", VirtualAlloc(r, 16 * PG, MEM_COMMIT, PAGE_READWRITE) != 0);
    gw2("after-recommit-all", r, 16 * PG, 16, r);
    touch(r + 7 * PG);
    gw2("after-recommit-all-write-7", r, 16 * PG, 16, r);
    release(r);

    // Reserve only, then commit a part.
    r = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r)
        return;
    gw2("reserved-only", r, 16 * PG, 16, r);
    rwk("reserved-only", "", r, 16 * PG);
    obs("commit-2-4", "", VirtualAlloc(r + 2 * PG, 3 * PG, MEM_COMMIT, PAGE_READWRITE) != 0);
    gw2("after-commit-2-4", r, 16 * PG, 16, r);
    touch(r + 3 * PG);
    gw2("after-commit-2-4-write-3", r, 16 * PG, 16, r);
    gw2("committed-part-only", r + 2 * PG, 3 * PG, 16, r);
    release(r);
}

// ------------------------------------------------------------ protect

static void prot(const char *name, char *p, DWORD np) {
    DWORD old = 0;
    SetLastError(12345);
    BOOL ok = VirtualProtect(p, PG, np, &old);
    DWORD e = GetLastError();
    head("vp", name);
    out(ok ? "ok old=" : "fail old=");
    hex(old);
    out(" err=");
    dec(ok ? 0 : e);
    out("\n");
}

static void f_protect(void) {
    char *r = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r)
        return;
    touch(r + 1 * PG);
    prot("p1-ro", r + 1 * PG, PAGE_READONLY);
    gw2("p1-ro", r, 16 * PG, 16, r);
    gwk("p1-ro-reset", "", WRITE_WATCH_FLAG_RESET, r, 16 * PG, 16, r, 0);
    prot("p1-rw", r + 1 * PG, PAGE_READWRITE);
    gw2("p1-back-rw", r, 16 * PG, 16, r);
    touch(r + 1 * PG);
    gw2("p1-back-rw-write", r, 16 * PG, 16, r);
    reset_all(r, 16 * PG);
    prot("p2-ro", r + 2 * PG, PAGE_READONLY);
    prot("p2-rw", r + 2 * PG, PAGE_READWRITE);
    gw2("p2-unwritten-ro-rw", r, 16 * PG, 16, r);
    touch(r + 3 * PG);
    prot("p3-noaccess", r + 3 * PG, PAGE_NOACCESS);
    gw2("p3-noaccess", r, 16 * PG, 16, r);
    prot("p3-rw", r + 3 * PG, PAGE_READWRITE);
    gw2("p3-back-rw", r, 16 * PG, 16, r);
    reset_all(r, 16 * PG);
    prot("p4-xrw", r + 4 * PG, PAGE_EXECUTE_READWRITE);
    touch(r + 4 * PG);
    gw2("p4-xrw-write", r, 16 * PG, 16, r);
    prot("p5-writecopy", r + 5 * PG, PAGE_WRITECOPY);
    prot("p5-xwritecopy", r + 5 * PG, PAGE_EXECUTE_WRITECOPY);
    prot("p6-rw-guard", r + 6 * PG, PAGE_READWRITE | PAGE_GUARD);
    prot("p7-rw-nocache", r + 7 * PG, PAGE_READWRITE | PAGE_NOCACHE);
    reset_all(r, 16 * PG);
    // A write while read-only faults; is anything recorded?
    prot("p8-ro", r + 8 * PG, PAGE_READONLY);
    obs("p8-ro-write", "", try_touch(r + 8 * PG));
    gw2("p8-ro-faulted-write", r, 16 * PG, 16, r);
    release(r);

    // A watched region allocated read-only, then made writable.
    r = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READONLY);
    obs("ro-region", "", r != 0);
    if (r) {
        prot("ro-region-p0-rw", r, PAGE_READWRITE);
        touch(r);
        gw2("ro-region-p0", r, 16 * PG, 16, r);
        release(r);
    }
}

// ------------------------------------------------------------ kio

static unsigned char *plain_buf;

static void data_check(const char *name, const unsigned char *p, unsigned n, unsigned file_off) {
    unsigned bad = 0;
    for (unsigned i = 0; i < n; i++)
        if (p[i] != (unsigned char)((file_off + i) * 13 + 1))
            bad++;
    obs("kio-data-bad", name, bad);
}

static HANDLE open_file(DWORD flags) {
    return CreateFileW(L"ww-probe.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                       OPEN_EXISTING, flags, 0);
}

static void f_kio(void) {
    const SIZE_T n = 32;
    char *r = (char *)VirtualAlloc(0, n * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    plain_buf = (unsigned char *)VirtualAlloc(0, 64 * PG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!r || !plain_buf)
        return;
    // The file: 64 KiB of a pattern, on disk.
    for (unsigned i = 0; i < 16 * PG; i++)
        plain_buf[i] = (unsigned char)(i * 13 + 1);
    HANDLE w = CreateFileW(L"ww-probe.bin", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD got = 0;
    obs("kio-file-create", "", w != INVALID_HANDLE_VALUE);
    obs("kio-file-write", "", WriteFile(w, plain_buf, 16 * PG, &got, 0) && got == 16 * PG);
    obs("kio-file-flush", "", FlushFileBuffers(w));
    CloseHandle(w);
    reset_all(r, n * PG);
    gw2("kio-start", r, n * PG, 32, r);

    // Synchronous ReadFile, a page, into page 1.
    HANDLE f = open_file(FILE_ATTRIBUTE_NORMAL);
    got = 0;
    obs2("kio-sync-read", "", ReadFile(f, r + 1 * PG, PG, &got, 0), got);
    data_check("sync", (unsigned char *)r + 1 * PG, PG, 0);
    gwk("kio-sync-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // 100 bytes across pages 3 and 4.
    SetFilePointer(f, 0, 0, FILE_BEGIN);
    got = 0;
    obs2("kio-sync-read-straddle", "", ReadFile(f, r + 4 * PG - 50, 100, &got, 0), got);
    gwk("kio-sync-read-straddle", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // Zero bytes asked, and zero bytes read at the end of the file.
    got = 0;
    obs2("kio-sync-read-0", "", ReadFile(f, r + 5 * PG, 0, &got, 0), got);
    SetFilePointer(f, 0, 0, FILE_END);
    got = 0;
    obs2("kio-sync-read-eof", "", ReadFile(f, r + 6 * PG, PG, &got, 0), got);
    gwk("kio-sync-read-0-eof", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);

    // Overlapped ReadFile into page 8, with the OVERLAPPED in plain memory.
    f = open_file(FILE_FLAG_OVERLAPPED);
    OVERLAPPED *o = (OVERLAPPED *)(plain_buf + 40 * PG);
    zero(o, sizeof *o);
    o->hEvent = CreateEventW(0, TRUE, FALSE, 0);
    o->Offset = PG;
    BOOL ok = ReadFile(f, r + 8 * PG, PG, 0, o);
    DWORD e = GetLastError();
    got = 0;
    BOOL done = GetOverlappedResult(f, o, &got, TRUE);
    head("kio-ov-read", "");
    dec(ok);
    out(" ");
    dec(ok ? 0 : e);
    out(" ");
    dec(done);
    out(" ");
    dec(got);
    out("\n");
    data_check("ov", (unsigned char *)r + 8 * PG, PG, PG);
    gwk("kio-ov-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // The OVERLAPPED itself in the watched page 17, the buffer in plain memory.
    OVERLAPPED *o2 = (OVERLAPPED *)(r + 17 * PG);
    HANDLE ev = o->hEvent;
    ResetEvent(ev);
    // Fill the OVERLAPPED from plain memory first, then reset: only the
    // kernel's own updates are left to see.
    zero(plain_buf + 41 * PG, sizeof *o2);
    ((OVERLAPPED *)(plain_buf + 41 * PG))->hEvent = ev;
    ((OVERLAPPED *)(plain_buf + 41 * PG))->Offset = 0;
    for (unsigned i = 0; i < sizeof *o2; i++)
        ((char *)o2)[i] = (char)plain_buf[41 * PG + i];
    reset_all(r, n * PG);
    ok = ReadFile(f, plain_buf + 44 * PG, PG, 0, o2);
    e = GetLastError();
    WaitForSingleObject(ev, 5000);
    head("kio-ov-in-watched", "");
    dec(ok);
    out(" ");
    dec(ok ? 0 : e);
    out(" internal=");
    hex(o2->Internal);
    out(" internal-high=");
    dec((long long)o2->InternalHigh);
    out("\n");
    gwk("kio-ov-in-watched", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);

    // FILE_FLAG_NO_BUFFERING: overlapped into page 10, synchronous into 11.
    f = open_file(FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED);
    obs("kio-nobuf-open", "", f != INVALID_HANDLE_VALUE);
    zero(o, sizeof *o);
    o->hEvent = ev;
    ResetEvent(ev);
    o->Offset = 2 * PG;
    ok = ReadFile(f, r + 10 * PG, PG, 0, o);
    e = GetLastError();
    got = 0;
    done = GetOverlappedResult(f, o, &got, TRUE);
    head("kio-nobuf-ov-read", "");
    dec(ok);
    out(" ");
    dec(ok ? 0 : e);
    out(" ");
    dec(done);
    out(" ");
    dec(got);
    out("\n");
    data_check("nobuf-ov", (unsigned char *)r + 10 * PG, PG, 2 * PG);
    gwk("kio-nobuf-ov-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);
    f = open_file(FILE_FLAG_NO_BUFFERING);
    got = 0;
    SetFilePointer(f, 3 * PG, 0, FILE_BEGIN);
    obs2("kio-nobuf-sync-read", "", ReadFile(f, r + 11 * PG, 2 * PG, &got, 0), got);
    data_check("nobuf-sync", (unsigned char *)r + 11 * PG, 2 * PG, 3 * PG);
    gwk("kio-nobuf-sync-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);

    // An anonymous pipe: data written first, then read into page 13.
    HANDLE pr, pw;
    if (CreatePipe(&pr, &pw, 0, 0)) {
        got = 0;
        WriteFile(pw, plain_buf, 3000, &got, 0);
        got = 0;
        obs2("kio-pipe-read", "", ReadFile(pr, r + 13 * PG, PG, &got, 0), got);
        data_check("pipe", (unsigned char *)r + 13 * PG, got, 0);
        gwk("kio-pipe-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
        CloseHandle(pr);
        CloseHandle(pw);
    }

    // A named pipe read that pends, completed by a later write, into page 14.
    WCHAR name[64];
    const WCHAR *pre = L"\\\\.\\pipe\\m9-ww-probe-";
    int k = 0;
    while (pre[k]) {
        name[k] = pre[k];
        k++;
    }
    DWORD pid = GetCurrentProcessId();
    char t[16];
    int m = 0;
    do {
        t[m++] = (char)('0' + pid % 10);
        pid /= 10;
    } while (pid);
    while (m)
        name[k++] = (WCHAR)t[--m];
    name[k] = 0;
    HANDLE srv = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, PG, PG, 0, 0);
    HANDLE cli = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    obs("kio-npipe", "", srv != INVALID_HANDLE_VALUE && cli != INVALID_HANDLE_VALUE);
    if (srv != INVALID_HANDLE_VALUE && cli != INVALID_HANDLE_VALUE) {
        zero(o, sizeof *o);
        o->hEvent = ev;
        ResetEvent(ev);
        ok = ReadFile(srv, r + 14 * PG, PG, 0, o);
        e = GetLastError();
        obs2("kio-npipe-read-pending", "", ok, ok ? 0 : e);
        gwk("kio-npipe-while-pending", "", 0, r, n * PG, 32, r, 0);
        got = 0;
        WriteFile(cli, plain_buf, 500, &got, 0);
        got = 0;
        done = GetOverlappedResult(srv, o, &got, TRUE);
        obs2("kio-npipe-done", "", done, got);
        data_check("npipe", (unsigned char *)r + 14 * PG, got, 0);
        gwk("kio-npipe-completed", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    }
    if (cli != INVALID_HANDLE_VALUE)
        CloseHandle(cli);
    if (srv != INVALID_HANDLE_VALUE)
        CloseHandle(srv);

    // Kernel copy-out of a system call's result into page 18 and 19.
    SIZE_T rl = 0;
    NTSTATUS_ s = NtQueryVirtualMemory_(SELF, r, 0, r + 18 * PG, sizeof(MEMORY_BASIC_INFORMATION), &rl);
    obs_hex("kio-nqvm", "", (ULONG)s);
    gwk("kio-nqvm", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    ULONG ql = 0;
    s = NtQuerySystemInformation_(0, r + 19 * PG, 64, &ql);
    obs_hex("kio-nqsi", "", (ULONG)s);
    gwk("kio-nqsi", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);

    // WriteProcessMemory into page 20; ReadProcessMemory into page 21.
    SIZE_T moved = 0;
    obs2("kio-wpm", "", WriteProcessMemory(GetCurrentProcess(), r + 20 * PG, plain_buf, 64, &moved), (long long)moved);
    gwk("kio-wpm", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    moved = 0;
    obs2("kio-rpm", "", ReadProcessMemory(GetCurrentProcess(), plain_buf, r + 21 * PG, 64, &moved), (long long)moved);
    gwk("kio-rpm", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // WriteProcessMemory into a read-only watched page (it makes it
    // writable for the copy on Windows).
    DWORD old = 0;
    VirtualProtect(r + 22 * PG, PG, PAGE_READONLY, &old);
    moved = 0;
    ok = WriteProcessMemory(GetCurrentProcess(), r + 22 * PG, plain_buf, 64, &moved);
    e = GetLastError();
    head("kio-wpm-readonly", "");
    dec(ok);
    out(" ");
    dec(ok ? 0 : e);
    out(" ");
    dec((long long)moved);
    out("\n");
    gwk("kio-wpm-readonly", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    MEMORY_BASIC_INFORMATION mb;
    zero(&mb, sizeof mb);
    VirtualQuery(r + 22 * PG, &mb, sizeof mb);
    obs_hex("kio-wpm-readonly-protect-after", "", mb.Protect);
    // The read buffer of a ReadFile that fails (a bad handle) in page 23.
    got = 0;
    obs2("kio-read-bad-handle", "", ReadFile((HANDLE)(ULONG_PTR)0x1234, r + 23 * PG, PG, &got, 0), GetLastError());
    gwk("kio-read-bad-handle", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(ev);
    DeleteFileW(L"ww-probe.bin");
    release(r);
    release(plain_buf);
}

// ------------------------------------------------------------ query

typedef struct {
    PVOID AllocationBase;
    ULONG AllocationProtect;
    ULONG RegionType;
    SIZE_T RegionSize;
    SIZE_T CommitSize;
    ULONG_PTR PartitionId;
    ULONG_PTR NodePreference;
} RegionInfo;

static void region_line(const char *name, char *p) {
    RegionInfo ri;
    zero(&ri, sizeof ri);
    SIZE_T rl = 0;
    NTSTATUS_ s = NtQueryVirtualMemory_(SELF, p, 2 /* MemoryRegionInformation */, &ri, sizeof ri, &rl);
    head("region", name);
    out("st=");
    hex((ULONG)s);
    out(" len=");
    dec((long long)rl);
    out(" alloc-protect=");
    hex(ri.AllocationProtect);
    out(" region-type=");
    hex(ri.RegionType);
    out(" size-pages=");
    dec((long long)(ri.RegionSize / PG));
    out(" commit-pages=");
    dec((long long)(ri.CommitSize / PG));
    out("\n");
}

static void f_query(void) {
    char *w = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    char *p = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    char *wr = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    char *pr = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE, PAGE_READWRITE);
    if (!w || !p || !wr || !pr)
        return;
    touch(w + PG);
    query_line("vq", "ww", w, w);
    query_line("vq", "plain", p, p);
    query_line("vq", "ww-reserved", wr, wr);
    query_line("vq", "plain-reserved", pr, pr);
    region_line("ww", w);
    region_line("plain", p);
    region_line("ww-reserved", wr);
    region_line("plain-reserved", pr);
    // A protection change in the middle of the watched region.
    DWORD old;
    VirtualProtect(w + 4 * PG, PG, PAGE_READONLY, &old);
    query_line("vq", "ww-split-0", w, w);
    query_line("vq", "ww-split-4", w + 4 * PG, w);
    query_line("vq", "ww-split-5", w + 5 * PG, w);
    region_line("ww-split", w + 4 * PG);
    release(w);
    release(p);
    release(wr);
    release(pr);
}

// ------------------------------------------------------------ big

static LARGE_INTEGER freq_;

static long long us_since(LARGE_INTEGER t0) {
    LARGE_INTEGER t1;
    QueryPerformanceCounter(&t1);
    return (t1.QuadPart - t0.QuadPart) * 1000000 / freq_.QuadPart;
}

/// GetWriteWatch's count, first and last page, whether ascending, no line
/// for the pages.
static void gw_summary(const char *name, DWORD flags, char *base, SIZE_T size, ULONG_PTR cap) {
    fill_sent(cap);
    ULONG_PTR count = cap;
    DWORD gran = 0;
    LARGE_INTEGER t0;
    QueryPerformanceCounter(&t0);
    UINT r = GetWriteWatch_(flags, base, size, addrs, &count, &gran);
    long long us = us_since(t0);
    int asc = 1;
    for (ULONG_PTR i = 1; i < count && i < cap; i++)
        if ((char *)addrs[i] <= (char *)addrs[i - 1])
            asc = 0;
    head("big", name);
    out("r=");
    dec((int)r);
    out(" count=");
    dec((long long)count);
    out(" gran=");
    dec(gran);
    if (r == 0 && count) {
        out(" first=");
        dec(((char *)addrs[0] - base) / PG);
        out(" last=");
        dec(((char *)addrs[(count <= cap ? count : cap) - 1] - base) / PG);
    }
    out(" ascending=");
    dec(asc);
    out(" us=");
    dec(us);
    out("\n");
}

static void f_big(void) {
    QueryPerformanceFrequency(&freq_);
    // 1 MiB, every page written.
    char *r = (char *)VirtualAlloc(0, 256 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (r) {
        for (int i = 0; i < 256; i++)
            touch(r + i * PG);
        gw_summary("1m-all-cap256", 0, r, 256 * PG, 256);
        gw_summary("1m-all-cap255", 0, r, 256 * PG, 255);
        gw_summary("1m-all-cap255-reset", WRITE_WATCH_FLAG_RESET, r, 256 * PG, 255);
        gw_summary("1m-after-cap255-reset", 0, r, 256 * PG, 256);
        gw_summary("1m-reset", WRITE_WATCH_FLAG_RESET, r, 256 * PG, 256);
        gw_summary("1m-none", 0, r, 256 * PG, 256);
        release(r);
    }
    // 64 MiB: every 16th page written; costs against a plain region.
    const SIZE_T pages = 16384;
    r = (char *)VirtualAlloc(0, pages * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    char *p = (char *)VirtualAlloc(0, pages * PG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (r && p) {
        LARGE_INTEGER t0;
        QueryPerformanceCounter(&t0);
        for (SIZE_T i = 0; i < pages; i++)
            touch(r + i * PG);
        obs("big-64m-ww-first-write-all-us", "", us_since(t0));
        QueryPerformanceCounter(&t0);
        for (SIZE_T i = 0; i < pages; i++)
            touch(p + i * PG);
        obs("big-64m-plain-first-write-all-us", "", us_since(t0));
        gw_summary("64m-all", 0, r, pages * PG, 16384);
        gw_summary("64m-all-reset", WRITE_WATCH_FLAG_RESET, r, pages * PG, 16384);
        gw_summary("64m-none", 0, r, pages * PG, 16384);
        QueryPerformanceCounter(&t0);
        for (SIZE_T i = 0; i < pages; i++)
            touch(r + i * PG);
        obs("big-64m-ww-rewrite-all-after-reset-us", "", us_since(t0));
        QueryPerformanceCounter(&t0);
        for (SIZE_T i = 0; i < pages; i++)
            touch(p + i * PG);
        obs("big-64m-plain-rewrite-all-us", "", us_since(t0));
        QueryPerformanceCounter(&t0);
        for (SIZE_T i = 0; i < pages; i++)
            touch(r + i * PG);
        obs("big-64m-ww-rewrite-all-no-reset-us", "", us_since(t0));
        QueryPerformanceCounter(&t0);
        ResetWriteWatch_(r, pages * PG);
        obs("big-64m-reset-us", "", us_since(t0));
        for (SIZE_T i = 0; i < pages; i += 16)
            touch(r + i * PG);
        gw_summary("64m-every16", 0, r, pages * PG, 16384);
        gw_summary("64m-every16-cap100", 0, r, pages * PG, 100);
        gw_summary("64m-every16-reset", WRITE_WATCH_FLAG_RESET, r, pages * PG, 16384);
        for (SIZE_T i = 0; i < pages; i += 100)
            touch(r + i * PG);
        gw_summary("64m-every100", 0, r, pages * PG, 16384);
        ResetWriteWatch_(r, pages * PG);
        gw_summary("64m-none-after-reset", 0, r, pages * PG, 16384);
    }
    release(r);
    release(p);
    // 1 GiB reserved, 64 KiB committed in its middle.
    r = (char *)VirtualAlloc(0, (SIZE_T)1 << 30, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    obs("big-1g-reserve", "", r != 0);
    if (r) {
        char *mid = r + ((SIZE_T)1 << 29);
        obs("big-1g-commit", "", VirtualAlloc(mid, KB64, MEM_COMMIT, PAGE_READWRITE) != 0);
        touch(mid + PG);
        gw_summary("1g-reserved-one-written", 0, r, (SIZE_T)1 << 30, 16);
        gw_summary("1g-reset", WRITE_WATCH_FLAG_RESET, r, (SIZE_T)1 << 30, 16);
        gw_summary("1g-none", 0, r, (SIZE_T)1 << 30, 16);
        release(r);
    }
}

// ------------------------------------------------------------ threads

static char *tr_;
static volatile LONG writer_done_;

static DWORD WINAPI writer(void *arg) {
    (void)arg;
    for (int i = 0; i < 4096; i++) {
        tr_[i * PG] = 1;
        for (volatile int k = 0; k < 2000; k++) {
        }
    }
    InterlockedExchange(&writer_done_, 1);
    return 0;
}

static void f_threads(void) {
    tr_ = (char *)VirtualAlloc(0, 4096 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!tr_)
        return;
    for (int i = 0; i < 4096; i++)
        seen_[i] = 0;
    // Fault the pages in first (a read), so the writer's writes are only
    // the watch's.
    for (int i = 0; i < 4096; i++)
        peek(tr_ + i * PG);
    ResetWriteWatch_(tr_, 4096 * PG);
    writer_done_ = 0;
    HANDLE th = CreateThread(0, 0, writer, 0, 0, 0);
    long long scans = 0;
    for (;;) {
        int last = writer_done_ != 0;
        ULONG_PTR count = 4096;
        DWORD gran;
        if (GetWriteWatch_(WRITE_WATCH_FLAG_RESET, tr_, 4096 * PG, addrs, &count, &gran) == 0)
            for (ULONG_PTR i = 0; i < count; i++)
                seen_[((char *)addrs[i] - tr_) / PG]++;
        scans++;
        if (last)
            break;
    }
    WaitForSingleObject(th, 30000);
    CloseHandle(th);
    long long never = 0, once = 0, twice = 0;
    for (int i = 0; i < 4096; i++) {
        if (seen_[i] == 0)
            never++;
        else if (seen_[i] == 1)
            once++;
        else
            twice++;
    }
    obs("threads-pages", "", 4096);
    obs("threads-scans-gt-10", "", scans > 10);
    obs("threads-never", "", never);
    obs("threads-once", "", once);
    obs("threads-more", "", twice);
    release(tr_);
}

// ------------------------------------------------------------ touch (r2)

static void f_touch(void) {
    const SIZE_T n = 32;
    char *r = (char *)VirtualAlloc(0, n * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r)
        return;
    gw2("touch-untouched", r, n * PG, 32, r);
    for (int i = 0; i < 4; i++)
        peek(r + i * PG);
    gwk("touch-read-0-3", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    for (int i = 0; i < 4; i++)
        peek(r + i * PG);
    gw2("touch-reread-0-3-after-reset", r, n * PG, 32, r);
    peek(r + 4 * PG);
    gwk("touch-first-read-4-after-reset", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // Decommit pages 0 and 1 (read before), recommit, read page 0 only.
    VirtualFree(r, 2 * PG, MEM_DECOMMIT);
    VirtualAlloc(r, 2 * PG, MEM_COMMIT, PAGE_READWRITE);
    gw2("touch-decommit-recommit-0-1", r, n * PG, 32, r);
    peek(r);
    gwk("touch-decommit-recommit-read-0", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // MEM_RESET of a written, reset page, then a read.
    touch(r + 2 * PG);
    ResetWriteWatch_(r, n * PG);
    VirtualAlloc(r + 2 * PG, PG, MEM_RESET, PAGE_READWRITE);
    gw2("touch-mem-reset-2", r, n * PG, 32, r);
    peek(r + 2 * PG);
    gwk("touch-mem-reset-2-read", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // A write to a page MEM_RESET discarded, then MEM_RESET_UNDO.
    touch(r + 3 * PG);
    ResetWriteWatch_(r, n * PG);
    VirtualAlloc(r + 3 * PG, PG, MEM_RESET, PAGE_READWRITE);
    VirtualAlloc(r + 3 * PG, PG, MEM_RESET_UNDO, PAGE_READWRITE);
    gwk("touch-mem-reset-undo-3", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // VirtualLock and VirtualUnlock of written, reset pages.
    for (int i = 8; i < 12; i++)
        touch(r + i * PG);
    ResetWriteWatch_(r, n * PG);
    SetLastError(12345);
    BOOL lk = VirtualLock(r + 8 * PG, 2 * PG);
    obs2("touch-virtuallock-8-9", "", lk, lk ? 0 : GetLastError());
    gw2("touch-after-virtuallock-8-9", r, n * PG, 32, r);
    VirtualUnlock(r + 8 * PG, 2 * PG);
    gwk("touch-after-virtualunlock-8-9", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // VirtualLock of never-touched pages 12 and 13.
    lk = VirtualLock(r + 12 * PG, 2 * PG);
    obs("touch-virtuallock-untouched-12-13", "", lk);
    VirtualUnlock(r + 12 * PG, 2 * PG);
    gwk("touch-after-virtuallock-untouched-12-13", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    // WriteFile from written, reset pages 16 and 17 (the kernel reads them).
    for (int i = 16; i < 18; i++)
        touch(r + i * PG);
    ResetWriteWatch_(r, n * PG);
    HANDLE f = CreateFileW(L"ww-probe-w.bin", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0);
    DWORD got = 0;
    obs2("touch-writefile-16-17", "", WriteFile(f, r + 16 * PG, 2 * PG, &got, 0), got);
    gwk("touch-writefile-16-17", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);
    f = CreateFileW(L"ww-probe-w2.bin", GENERIC_WRITE, 0, 0, CREATE_ALWAYS,
                    FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_NO_BUFFERING, 0);
    got = 0;
    obs2("touch-writefile-nobuf-16-17", "", WriteFile(f, r + 16 * PG, 2 * PG, &got, 0), got);
    gwk("touch-writefile-nobuf-16-17", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 32, r, 0);
    CloseHandle(f);
    release(r);

    // Read-only and execute-read commits: first reads, then a change to
    // read-write.
    r = (char *)VirtualAlloc(0, 8 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READONLY);
    if (r) {
        peek(r);
        peek(r + PG);
        gw2("touch-ro-read-0-1", r, 8 * PG, 8, r);
        DWORD old;
        VirtualProtect(r, 8 * PG, PAGE_READWRITE, &old);
        gw2("touch-ro-read-0-1-then-rw", r, 8 * PG, 8, r);
        peek(r + 2 * PG);
        gw2("touch-ro-then-rw-read-2", r, 8 * PG, 8, r);
        release(r);
    }
    r = (char *)VirtualAlloc(0, 8 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_EXECUTE_READ);
    if (r) {
        peek(r);
        gw2("touch-xr-read-0", r, 8 * PG, 8, r);
        release(r);
    }
    // A reserve-only watched region committed read-write later: first read.
    r = (char *)VirtualAlloc(0, 8 * PG, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_NOACCESS);
    if (r) {
        VirtualAlloc(r, 8 * PG, MEM_COMMIT, PAGE_READWRITE);
        peek(r + 5 * PG);
        gw2("touch-reserved-commit-read-5", r, 8 * PG, 8, r);
        release(r);
    }
}

// ------------------------------------------------------------ kio2 (r2)

/// The pages of `r` written and reset, so a kernel write is not a first touch.
static void prefault(char *r, SIZE_T n) {
    for (SIZE_T i = 0; i < n; i++)
        touch(r + i * PG);
    ResetWriteWatch_(r, n * PG);
}

static void ov_read(const char *name, HANDLE f, char *dst, DWORD len, DWORD off, OVERLAPPED *o, HANDLE ev) {
    zero(o, sizeof *o);
    o->hEvent = ev;
    ResetEvent(ev);
    o->Offset = off;
    BOOL ok = ReadFile(f, dst, len, 0, o);
    DWORD e = GetLastError();
    DWORD got = 0;
    // A read that failed at once sets no event (r2 waited forever on an
    // end-of-file read with FILE_FLAG_NO_BUFFERING).
    if (ok || e == ERROR_IO_PENDING)
        WaitForSingleObject(ev, 5000);
    BOOL done = GetOverlappedResult(f, o, &got, FALSE);
    DWORD e2 = GetLastError();
    head(name, "");
    dec(ok);
    out(" ");
    dec(ok ? 0 : e);
    out(" ");
    dec(done);
    out(" ");
    dec(done ? 0 : e2);
    out(" ");
    dec(got);
    out("\n");
}

static void f_kio2(void) {
    const SIZE_T n = 48;
    char *r = (char *)VirtualAlloc(0, n * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    unsigned char *pb = (unsigned char *)VirtualAlloc(0, 64 * PG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!r || !pb)
        return;
    for (unsigned i = 0; i < 16 * PG; i++)
        pb[i] = (unsigned char)(i * 13 + 1);
    HANDLE w = CreateFileW(L"ww-probe2.bin", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD got = 0;
    obs("kio2-file", "", w != INVALID_HANDLE_VALUE && WriteFile(w, pb, 16 * PG, &got, 0) && FlushFileBuffers(w));
    CloseHandle(w);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    OVERLAPPED *o = (OVERLAPPED *)(pb + 40 * PG);
    prefault(r, n);
    gw2("kio2-start", r, n * PG, 48, r);

    HANDLE f = CreateFileW(L"ww-probe2.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    got = 0;
    obs2("kio2-sync-read-1", "", ReadFile(f, r + 1 * PG, PG, &got, 0), got);
    data_check("kio2-sync", (unsigned char *)r + 1 * PG, PG, 0);
    gwk("kio2-sync-read-1", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    SetFilePointer(f, 0, 0, FILE_BEGIN);
    got = 0;
    obs2("kio2-sync-read-straddle-3-4", "", ReadFile(f, r + 4 * PG - 50, 100, &got, 0), got);
    gwk("kio2-sync-read-straddle-3-4", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    got = 0;
    obs2("kio2-sync-read-0-len-5", "", ReadFile(f, r + 5 * PG, 0, &got, 0), got);
    gwk("kio2-sync-read-0-len-5", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    SetFilePointer(f, 0, 0, FILE_END);
    got = 0;
    obs2("kio2-sync-read-eof-6", "", ReadFile(f, r + 6 * PG, PG, &got, 0), got);
    gwk("kio2-sync-read-eof-6", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    // 4 KiB left in the file, a 16 KiB buffer over pages 20 to 23.
    SetFilePointer(f, 15 * PG, 0, FILE_BEGIN);
    got = 0;
    obs2("kio2-sync-read-short-20-23", "", ReadFile(f, r + 20 * PG, 4 * PG, &got, 0), got);
    gwk("kio2-sync-read-short-20-23", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(f);

    f = CreateFileW(L"ww-probe2.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED, 0);
    ov_read("kio2-ov-read-8", f, r + 8 * PG, PG, PG, o, ev);
    data_check("kio2-ov", (unsigned char *)r + 8 * PG, PG, PG);
    gwk("kio2-ov-read-8", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    ov_read("kio2-ov-read-eof-9", f, r + 9 * PG, PG, 16 * PG, o, ev);
    gwk("kio2-ov-read-eof-9", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(f);

    f = CreateFileW(L"ww-probe2.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING,
                    FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED, 0);
    ov_read("kio2-nobuf-ov-read-10", f, r + 10 * PG, PG, 2 * PG, o, ev);
    data_check("kio2-nobuf-ov", (unsigned char *)r + 10 * PG, PG, 2 * PG);
    gwk("kio2-nobuf-ov-read-10", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    ov_read("kio2-nobuf-ov-read-short-24-27", f, r + 24 * PG, 4 * PG, 15 * PG, o, ev);
    gwk("kio2-nobuf-ov-read-short-24-27", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    ov_read("kio2-nobuf-ov-read-eof-28", f, r + 28 * PG, PG, 16 * PG, o, ev);
    gwk("kio2-nobuf-ov-read-eof-28", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(f);
    f = CreateFileW(L"ww-probe2.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING,
                    FILE_FLAG_NO_BUFFERING, 0);
    SetFilePointer(f, 3 * PG, 0, FILE_BEGIN);
    got = 0;
    obs2("kio2-nobuf-sync-read-11-12", "", ReadFile(f, r + 11 * PG, 2 * PG, &got, 0), got);
    gwk("kio2-nobuf-sync-read-11-12", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(f);
    // A handle without read access: refused before any transfer.
    f = CreateFileW(L"ww-probe2.bin", FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0,
                    0);
    got = 0;
    BOOL ok = ReadFile(f, r + 29 * PG, PG, &got, 0);
    obs2("kio2-read-no-access-29", "", ok, ok ? 0 : GetLastError());
    gwk("kio2-read-no-access-29", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(f);

    HANDLE pr, pw;
    if (CreatePipe(&pr, &pw, 0, 0)) {
        got = 0;
        WriteFile(pw, pb, 3000, &got, 0);
        got = 0;
        obs2("kio2-pipe-read-13", "", ReadFile(pr, r + 13 * PG, PG, &got, 0), got);
        gwk("kio2-pipe-read-13", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
        CloseHandle(pr);
        CloseHandle(pw);
    }

    // Named pipe: a pending read, scanned with reset while it pends, then
    // completed; a second pending read cancelled.
    WCHAR name[64];
    const WCHAR *pre = L"\\\\.\\pipe\\m9-ww-probe2-";
    int k = 0;
    while (pre[k]) {
        name[k] = pre[k];
        k++;
    }
    DWORD pid = GetCurrentProcessId();
    char t[16];
    int m = 0;
    do {
        t[m++] = (char)('0' + pid % 10);
        pid /= 10;
    } while (pid);
    while (m)
        name[k++] = (WCHAR)t[--m];
    name[k] = 0;
    HANDLE srv = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, PG, PG, 0, 0);
    HANDLE cli = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (srv != INVALID_HANDLE_VALUE && cli != INVALID_HANDLE_VALUE) {
        zero(o, sizeof *o);
        o->hEvent = ev;
        ResetEvent(ev);
        ok = ReadFile(srv, r + 14 * PG, PG, 0, o);
        obs2("kio2-npipe-pending-14", "", ok, ok ? 0 : GetLastError());
        gwk("kio2-npipe-while-pending-14", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
        gwk("kio2-npipe-while-pending-14-again", "", 0, r, n * PG, 48, r, 0);
        got = 0;
        WriteFile(cli, pb, 500, &got, 0);
        got = 0;
        WaitForSingleObject(ev, 5000);
        obs2("kio2-npipe-done-14", "", GetOverlappedResult(srv, o, &got, FALSE), got);
        gwk("kio2-npipe-completed-14", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
        zero(o, sizeof *o);
        o->hEvent = ev;
        ResetEvent(ev);
        ok = ReadFile(srv, r + 15 * PG, PG, 0, o);
        obs2("kio2-npipe-pending-15", "", ok, ok ? 0 : GetLastError());
        gwk("kio2-npipe-while-pending-15", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
        obs2("kio2-npipe-cancel-15", "", CancelIoEx(srv, o), GetLastError());
        got = 0;
        WaitForSingleObject(ev, 5000);
        BOOL done = GetOverlappedResult(srv, o, &got, FALSE);
        obs2("kio2-npipe-cancelled-15", "", done, done ? 0 : GetLastError());
        gwk("kio2-npipe-cancelled-15", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    }
    if (cli != INVALID_HANDLE_VALUE)
        CloseHandle(cli);
    if (srv != INVALID_HANDLE_VALUE)
        CloseHandle(srv);

    SIZE_T rl = 0;
    obs_hex("kio2-nqvm-18", "", (ULONG)NtQueryVirtualMemory_(SELF, r, 0, r + 18 * PG, sizeof(MEMORY_BASIC_INFORMATION), &rl));
    gwk("kio2-nqvm-18", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    ULONG ql = 0;
    obs_hex("kio2-nqsi-19", "", (ULONG)NtQuerySystemInformation_(0, r + 19 * PG, 64, &ql));
    gwk("kio2-nqsi-19", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    // A query that fails for its length (the output is not written).
    obs_hex("kio2-nqsi-short-30", "", (ULONG)NtQuerySystemInformation_(0, r + 30 * PG, 4, &ql));
    gwk("kio2-nqsi-short-30", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    SIZE_T moved = 0;
    obs2("kio2-wpm-31", "", WriteProcessMemory(GetCurrentProcess(), r + 31 * PG, pb, 64, &moved), (long long)moved);
    gwk("kio2-wpm-31", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    moved = 0;
    obs2("kio2-rpm-32", "", ReadProcessMemory(GetCurrentProcess(), pb, r + 32 * PG, 64, &moved), (long long)moved);
    gwk("kio2-rpm-32", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    moved = 0;
    obs2("kio2-rpm-from-33", "", ReadProcessMemory(GetCurrentProcess(), r + 33 * PG, pb, 64, &moved), (long long)moved);
    gwk("kio2-rpm-from-33", "", WRITE_WATCH_FLAG_RESET, r, n * PG, 48, r, 0);
    CloseHandle(ev);
    DeleteFileW(L"ww-probe2.bin");
    release(r);
    release(pb);
}

// ------------------------------------------------------------ region (r2)

typedef BOOL(WINAPI *qvmi_fn)(HANDLE, const void *, int, void *, SIZE_T, SIZE_T *);

static void region_try(const char *name, char *p, ULONG cls, SIZE_T len) {
    static unsigned char buf[256];
    for (unsigned i = 0; i < sizeof buf; i++)
        buf[i] = 0xCC;
    SIZE_T rl = 777;
    NTSTATUS_ s = NtQueryVirtualMemory_(SELF, p, cls, buf, len, &rl);
    head("region2", name);
    out("class=");
    dec(cls);
    out(" len=");
    dec((long long)len);
    out(" st=");
    hex((ULONG)s);
    out(" ret=");
    dec((long long)rl);
    if (s == 0) {
        out(" region-type=");
        hex(*(ULONG *)(buf + 12));
        out(" bytes=");
        put_hexbytes(buf + 8, 8);
    }
    out("\n");
}

static void f_region(void) {
    char *w = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    char *p = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!w || !p)
        return;
    SIZE_T lens[] = {0x20, 0x28, 0x30, 0x38, 0x40};
    for (unsigned i = 0; i < 5; i++) {
        region_try("ww", w, 2, lens[i]);
        region_try("plain", p, 2, lens[i]);
    }
    region_try("ww-class7", w, 7, 0x40);
    // r3: class 3 (MemoryRegionInformation in phnt's numbering; r2's class 2
    // is the mapped file name).
    region_try("ww-class3", w, 3, 0x30);
    region_try("plain-class3", p, 3, 0x30);
    region_try("plain-class7", p, 7, 0x40);
    char *wr = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (wr) {
        region_try("ww-reserved-class7", wr, 7, 0x40);
        release(wr);
    }
    region_try("ww-mid", w + 3 * PG, 2, 0x30);
    region_try("image", (char *)GetModuleHandleW(0), 2, 0x30);
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    qvmi_fn q = kb ? (qvmi_fn)(void *)GetProcAddress(kb, "QueryVirtualMemoryInformation") : 0;
    obs("qvmi-present", "", q != 0);
    if (q) {
        static unsigned char buf[256];
        char *which[2] = {w, p};
        const char *names[2] = {"ww", "plain"};
        for (int j = 0; j < 2; j++) {
            for (unsigned i = 0; i < sizeof buf; i++)
                buf[i] = 0xCC;
            SIZE_T rl = 777;
            SetLastError(12345);
            BOOL ok = q(SELF, which[j], 0 /* MemoryRegionInfo */, buf, 0x30, &rl);
            DWORD e = GetLastError();
            head("qvmi", names[j]);
            dec(ok);
            out(" err=");
            dec(ok ? 0 : e);
            out(" ret=");
            dec((long long)rl);
            if (ok) {
                out(" region-type=");
                hex(*(ULONG *)(buf + 12));
            }
            out("\n");
        }
    }
    release(w);
    release(p);
}

// ------------------------------------------------------------ misc (r2)

static void f_misc(void) {
    char *a = va("va", "physical-reserve", 0, KB64, MEM_RESERVE | MEM_PHYSICAL, PAGE_READWRITE);
    if (a) {
        query_line("vq", "physical-reserve", a, a);
        va("va", "physical-reserve-commit", a, PG, MEM_COMMIT, PAGE_READWRITE);
        gwk("physical-reserve", "", 0, a, KB64, 16, a, 0);
        release(a);
    }
    a = va("va", "physical-ww", 0, KB64, MEM_RESERVE | MEM_PHYSICAL | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (a) {
        query_line("vq", "physical-ww", a, a);
        char *c = va("va", "physical-ww-commit", a, PG, MEM_COMMIT, PAGE_READWRITE);
        if (c)
            touch(c);
        gwk("physical-ww", "", 0, a, KB64, 16, a, 0);
        release(a);
    }
    char *r = (char *)VirtualAlloc(0, 16 * PG, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    if (!r)
        return;
    touch(r + 2 * PG);
    rwn("size0", "", SELF, r, 0);
    rwn("unaligned", "", SELF, r + 2 * PG + 5, 1);
    gw2("after-nrw-unaligned", r, 16 * PG, 16, r);
    touch(r + 2 * PG);
    rwn("process-thread-pseudo", "", (HANDLE)(LONG_PTR)-2, r, 16 * PG);
    rwn("huge-size", "", SELF, r, (SIZE_T)1 << 46);
    rwn("null-base", "", SELF, 0, PG);
    rwk("null-base", "", 0, PG);
    gwn("count0-reset", "", SELF, WRITE_WATCH_FLAG_RESET, r, 16 * PG, 0, r, 0);
    gw2("after-ngw-count0-reset", r, 16 * PG, 16, r);
    // The address array overlapping the watched region itself.
    void **inside = (void **)(r + 5 * PG);
    ResetWriteWatch_(r, 16 * PG);
    touch(r + 7 * PG);
    ULONG_PTR count = 4;
    DWORD gran = 0;
    UINT u = GetWriteWatch_(WRITE_WATCH_FLAG_RESET, r, 16 * PG, inside, &count, &gran);
    head("gw-array-in-region", "");
    out("r=");
    dec((int)u);
    out(" count=");
    dec((long long)count);
    out(" first-page=");
    dec(count ? ((char *)inside[0] - r) / PG : -1);
    out("\n");
    gw2("after-array-in-region", r, 16 * PG, 16, r);
    release(r);
}

// ------------------------------------------------------------ entry

void entry(void) {
    nt_ = GetModuleHandleW(L"ntdll.dll");
    k32_ = GetModuleHandleW(L"kernel32.dll");
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    GetWriteWatch_ = (gww_fn)(void *)resolve(k32_, "GetWriteWatch");
    ResetWriteWatch_ = (rww_fn)(void *)resolve(k32_, "ResetWriteWatch");
    NtGetWriteWatch_ = (ngww_fn)(void *)resolve(nt_, "NtGetWriteWatch");
    NtResetWriteWatch_ = (nrww_fn)(void *)resolve(nt_, "NtResetWriteWatch");
    NtAllocateVirtualMemory_ = (nava_fn)(void *)resolve(nt_, "NtAllocateVirtualMemory");
    NtQueryVirtualMemory_ = (nqvm_fn)(void *)resolve(nt_, "NtQueryVirtualMemory");
    NtMapViewOfSection_ = (nmvs_fn)(void *)resolve(nt_, "NtMapViewOfSection");
    NtUnmapViewOfSection_ = (nums_fn)(void *)resolve(nt_, "NtUnmapViewOfSection");
    NtQuerySystemInformation_ = (nqsi_fn)(void *)resolve(nt_, "NtQuerySystemInformation");
    RtlGetLastNtStatus_ = (last_fn)(void *)resolve(nt_, "RtlGetLastNtStatus");
    VirtualAlloc2_ = kb ? (va2_fn)(void *)GetProcAddress(kb, "VirtualAlloc2") : 0;
    obs("virtualalloc2-present", "", VirtualAlloc2_ != 0);
    fam("info", f_info);
    fam("alloc", f_alloc);
    fam("basic", f_basic);
    fam("others", f_others);
    fam("decommit", f_decommit);
    fam("protect", f_protect);
    fam("kio", f_kio);
    fam("query", f_query);
    fam("big", f_big);
    fam("threads", f_threads);
    fam("touch", f_touch);
    fam("kio2", f_kio2);
    fam("region", f_region);
    fam("misc", f_misc);
    out("m9 write watch probe: done\n");
    ExitProcess(0);
}
