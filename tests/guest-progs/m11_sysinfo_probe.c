// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 1): an
// observation-only probe of the kernel32 functions The Last of Us Part I,
// Hogwarts Legacy and God of War Ragnarok import or look up and minwine
// lacks, for the implementation slice that adds them. No verdict and no
// golden: every line is "observe <family>-<name> <values>" and the program
// exits 0. Every function under study is resolved at run time ("observe
// missing <name>" where it is absent, and its lines are skipped).
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   glpi      GetLogicalProcessorInformation: the buffer-size protocol and
//             its errors, the record size, which relationships it returns
//             and in what order, the cache records' levels and types, and
//             how its records relate to GetLogicalProcessorInformationEx
//             (RelationAll)'s (D777; the Ex side is already observed by
//             docs/m10-evidence/witcher3/run-48574925835)
//   flush     FlushProcessWriteBuffers returns
//   perf      K32GetPerformanceInfo (and psapi's GetPerformanceInfo): cb
//             checks and the fields' relations to GlobalMemoryStatusEx and
//             to each other
//   toolhelp  CreateToolhelp32Snapshot with Process32FirstW/NextW,
//             Thread32First/Next, Module32FirstW: dwSize checks, errors, the
//             own process, threads and modules and their fields' relations
//   numa      GetNumaProcessorNode, GetNumaProcessorNodeEx,
//             GetNumaNodeProcessorMaskEx: the first node, the errors
//   psapi     K32EnumProcessModulesEx's filter flags and sizes,
//             K32GetModuleFileNameExA against GetModuleFileNameA
//   handles   GetProcessHandleCount follows a created and a closed handle
//   package   GetCurrentPackageId and its neighbours in an unpackaged
//             process
//   reg       kernel32's Reg* exports: which are forwarders and to what,
//             and that RegOpenKeyExA/RegQueryValueExA/RegCloseKey answer
//             as advapi32's do
//
// Nothing machine-specific is printed: no counts of processors, caches or
// nodes, no sizes of memory or caches, no pid, path, or name of another
// process (Windows' own "[System Process]" and "System" entries are
// compared, not printed). The runner is a VM; only structure and
// relations are printed.

#include "m11probe.h"
#include <tlhelp32.h>
#include <psapi.h>

static HMODULE k32_, kb_, adv_, psapi_;

// ------------------------------------------------------------ glpi

typedef BOOL(WINAPI *glpi_fn)(PSYSTEM_LOGICAL_PROCESSOR_INFORMATION, PDWORD);
typedef BOOL(WINAPI *glpiex_fn)(LOGICAL_PROCESSOR_RELATIONSHIP, PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, PDWORD);

static SYSTEM_LOGICAL_PROCESSOR_INFORMATION lpi_[1024];
static unsigned char lpix_[1 << 16];

/// One record as both functions can describe it.
typedef struct {
    int rel;
    ULONG_PTR mask;
    int level, assoc, line, type, flags;
    DWORD size;
    int used;
} rec_t;
static rec_t ex_[1024];
static unsigned nex_;

static int lowbit(ULONG_PTR m) {
    for (int i = 0; i < 64; i++)
        if (m >> i & 1)
            return i;
    return 64;
}

static int popc(ULONG_PTR m) {
    int n = 0;
    for (; m; m &= m - 1)
        n++;
    return n;
}

static const char *cache_type(int t) {
    return t == CacheUnified ? "u" : t == CacheInstruction ? "i" : t == CacheData ? "d" : t == CacheTrace ? "t" : "?";
}

static void glpi(void) {
    glpi_fn f = OPT(glpi_fn, k32_, "GetLogicalProcessorInformation");
    glpiex_fn fx = OPT(glpiex_fn, k32_, "GetLogicalProcessorInformationEx");
    if (!f)
        return;
    obs("glpi", "record-size", sizeof(SYSTEM_LOGICAL_PROCESSOR_INFORMATION));
    DWORD len = 0;
    SetLastError(12345);
    BOOL r = f(0, &len);
    DWORD e = GetLastError();
    head("glpi", "null-buffer");
    dec(r), out(" "), dec(e), out(" len-positive="), out(yn(len > 0)), out(" len-multiple-of-32=");
    out(yn(len % 32 == 0)), out("\n");
    DWORD need = len;
    if (!need || need > sizeof lpi_)
        return;
    // A buffer one byte short, one record short, exact, larger; the length
    // written back each time and whether the short buffer was touched.
    static const struct {
        const char *name;
        int delta;
    } sizes[] = {{"short-1", -1}, {"short-record", -32}, {"exact", 0}, {"larger-64", 64}, {"zero-len-buffer", -100000}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        DWORD l = sizes[i].delta == -100000 ? 0 : (DWORD)((int)need + sizes[i].delta);
        if ((int)l < 0)
            continue;
        fill(lpi_, sizeof lpi_, 0xcc);
        SetLastError(12345);
        r = f(lpi_, &l);
        e = GetLastError();
        head("glpi", sizes[i].name);
        dec(r), out(" "), dec(e), out(" len-is-need="), out(yn(l == need));
        out(" len-unchanged="), out(yn(l == (sizes[i].delta == -100000 ? 0 : (DWORD)((int)need + sizes[i].delta))));
        out(" first-byte-untouched="), out(yn(((unsigned char *)lpi_)[0] == 0xcc)), out("\n");
    }
    DWORD l = need;
    GRE("glpi", "null-length", f(lpi_, 0));
    l = need;
    GRE("glpi", "null-buffer-with-length", f(0, &l));
    obs_yn("glpi", "null-buffer-with-length-len-is-need", l == need);
    l = need;
    if (!f(lpi_, &l))
        return;
    unsigned n = l / sizeof lpi_[0];

    // Kinds by first appearance and the runs of kinds (collapsed, at most 16).
    head("glpi", "kinds-first-seen");
    int seen[8] = {0};
    for (unsigned i = 0; i < n; i++) {
        int k = lpi_[i].Relationship;
        if (k >= 0 && k < 8 && !seen[k]) {
            seen[k] = 1;
            dec(k), out(" ");
        } else if (k >= 8) {
            out("other:"), dec(k), out(" ");
        }
    }
    out("\n");
    head("glpi", "kind-runs");
    int last = -1;
    unsigned runs = 0;
    for (unsigned i = 0; i < n; i++) {
        int k = lpi_[i].Relationship;
        if (k != last) {
            runs++;
            if (runs <= 16)
                dec(k), out(" ");
            last = k;
        }
    }
    if (runs > 16)
        out("... more-than-16-runs");
    out("\n");
    obs_yn("glpi", "relation-group-present", seen[4]);
    int sorted_kind = 1, cores_sorted = 1, caches_lvl = 1, caches_mask = 1, private_follow = 1;
    int prev_core = -1;
    for (unsigned i = 1; i < n; i++)
        if (lpi_[i].Relationship < lpi_[i - 1].Relationship)
            sorted_kind = 0;
    int pl = -1, pt = -1, pm = -1;
    int ql = -1, qt = -1, qm = -1;
    ULONG_PTR cur_core = 0;
    int in_core = 0;
    for (unsigned i = 0; i < n; i++) {
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION *p = &lpi_[i];
        if (p->Relationship == RelationProcessorCore) {
            if (lowbit(p->ProcessorMask) < prev_core)
                cores_sorted = 0;
            prev_core = lowbit(p->ProcessorMask);
            cur_core = p->ProcessorMask;
            in_core = 1;
        } else if (p->Relationship == RelationCache) {
            int lv = p->Cache.Level, ty = p->Cache.Type, m = lowbit(p->ProcessorMask);
            // (level, type, mask) order
            if (lv < pl || (lv == pl && (ty < pt || (ty == pt && m < pm))))
                caches_lvl = 0;
            pl = lv, pt = ty, pm = m;
            // (mask, level, type) order
            if (m < qm || (m == qm && (lv < ql || (lv == ql && ty < qt))))
                caches_mask = 0;
            ql = lv, qt = ty, qm = m;
            // A cache inside the current core's mask must come while that
            // core's group is open; one outside closes the group.
            if ((p->ProcessorMask & ~cur_core) == 0 && !in_core)
                private_follow = 0;
            if ((p->ProcessorMask & ~cur_core) != 0)
                in_core = 0;
        } else {
            in_core = 0;
        }
    }
    // Private caches that appear before any core, or after a non-cache
    // record, also break "follow".
    for (unsigned i = 0; i < n; i++) {
        if (lpi_[i].Relationship != RelationCache)
            continue;
        int found_core_before = 0;
        for (unsigned j = 0; j < i; j++)
            if (lpi_[j].Relationship == RelationProcessorCore && (lpi_[i].ProcessorMask & ~lpi_[j].ProcessorMask) == 0)
                found_core_before = 1;
        int private_cache = 0;
        for (unsigned j = 0; j < n; j++)
            if (lpi_[j].Relationship == RelationProcessorCore && (lpi_[i].ProcessorMask & ~lpi_[j].ProcessorMask) == 0)
                private_cache = 1;
        if (private_cache && !found_core_before)
            private_follow = 0;
    }
    obs_yn("glpi", "sorted-by-kind", sorted_kind);
    obs_yn("glpi", "cores-ascending-by-first-processor", cores_sorted);
    obs_yn("glpi", "caches-ordered-level-type-processor", caches_lvl);
    obs_yn("glpi", "caches-ordered-processor-level-type", caches_mask);
    obs_yn("glpi", "private-caches-follow-their-core", private_follow);

    // Cache keys: the (level,type) pairs present and the order of the first
    // core's private caches.
    head("glpi", "cache-kinds-present");
    static const int lv_[] = {1, 1, 1, 2, 2, 2, 3, 3, 3};
    static const int ty_[] = {CacheData, CacheInstruction, CacheUnified, CacheData, CacheInstruction, CacheUnified,
                              CacheData, CacheInstruction, CacheUnified};
    for (unsigned k = 0; k < 9; k++) {
        int any = 0;
        for (unsigned i = 0; i < n; i++)
            any |= lpi_[i].Relationship == RelationCache && lpi_[i].Cache.Level == lv_[k] &&
                   (int)lpi_[i].Cache.Type == ty_[k];
        if (any)
            dec(lv_[k]), out(cache_type(ty_[k])), out(" ");
    }
    out("\n");
    head("glpi", "first-core-group");
    int started = 0;
    for (unsigned i = 0; i < n; i++) {
        if (lpi_[i].Relationship == RelationProcessorCore) {
            if (started)
                break;
            started = 1;
            out("core ");
        } else if (started && lpi_[i].Relationship == RelationCache) {
            out("L"), dec(lpi_[i].Cache.Level), out(cache_type(lpi_[i].Cache.Type)), out(" ");
        } else if (started) {
            out("kind"), dec(lpi_[i].Relationship), out(" ");
        }
    }
    out("\n");
    // Field checks that hold on any machine.
    int smt_flag = 1, numa0 = 0, assoc_ok = 1, line64 = 1, reserved_zero = 1;
    for (unsigned i = 0; i < n; i++) {
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION *p = &lpi_[i];
        if (p->Relationship == RelationProcessorCore && p->ProcessorCore.Flags != (popc(p->ProcessorMask) > 1))
            smt_flag = 0;
        if (p->Relationship == RelationNumaNode && p->NumaNode.NodeNumber == 0)
            numa0 = 1;
        if (p->Relationship == RelationCache && p->Cache.LineSize != 64)
            line64 = 0;
        if (p->Relationship == RelationCache && p->Cache.Associativity == 0)
            assoc_ok = 0;
        if (p->Relationship == RelationProcessorCore || p->Relationship == RelationProcessorPackage) {
            const unsigned char *b = (const unsigned char *)&p->Reserved;
            for (int k = 1; k < 16; k++)
                if (b[k])
                    reserved_zero = 0;
        }
    }
    obs_yn("glpi", "core-flags-is-smt", smt_flag);
    obs_yn("glpi", "numa-node-0-present", numa0);
    obs_yn("glpi", "cache-line-64", line64);
    obs_yn("glpi", "cache-associativity-nonzero", assoc_ok);
    obs_yn("glpi", "core-package-rest-zero", reserved_zero);
    for (unsigned i = 0; i < n; i++)
        if (lpi_[i].Relationship == RelationCache && lpi_[i].Cache.Associativity == CACHE_FULLY_ASSOCIATIVE) {
            obs_yn("glpi", "a-fully-associative-cache", 1);
            break;
        }

    // Against the Ex records of group 0.
    if (!fx)
        return;
    DWORD lx = sizeof lpix_;
    if (!fx(RelationAll, (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)lpix_, &lx)) {
        obs("glpi", "ex-failed", GetLastError());
        return;
    }
    nex_ = 0;
    int ex_kinds_other = 0;
    for (DWORD at = 0; at < lx && nex_ < 1024;) {
        PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX x = (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(lpix_ + at);
        rec_t *t = &ex_[nex_];
        zero(t, sizeof *t);
        t->rel = x->Relationship;
        if (x->Relationship == RelationProcessorCore || x->Relationship == RelationProcessorPackage) {
            t->mask = x->Processor.GroupMask[0].Group == 0 ? x->Processor.GroupMask[0].Mask : 0;
            t->flags = x->Processor.Flags;
            nex_++;
        } else if (x->Relationship == RelationCache) {
            t->mask = x->Cache.GroupMask.Group == 0 ? x->Cache.GroupMask.Mask : 0;
            t->level = x->Cache.Level, t->assoc = x->Cache.Associativity, t->line = x->Cache.LineSize;
            t->type = x->Cache.Type, t->size = x->Cache.CacheSize;
            nex_++;
        } else if (x->Relationship == RelationNumaNode) {
            t->mask = x->NumaNode.GroupMask.Group == 0 ? x->NumaNode.GroupMask.Mask : 0;
            t->flags = (int)x->NumaNode.NodeNumber;
            nex_++;
        } else if (x->Relationship != RelationGroup) {
            ex_kinds_other = 1;
        }
        if (!x->Size)
            break;
        at += x->Size;
    }
    obs_yn("glpi", "ex-has-other-kinds-than-0-to-4", ex_kinds_other);
    unsigned matched = 0, glpi_rel = 0, order_same = 1, kept = 0;
    for (unsigned i = 0; i < n; i++) {
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION *p = &lpi_[i];
        if (p->Relationship > RelationProcessorPackage)
            continue;
        glpi_rel++;
        for (unsigned j = 0; j < nex_; j++) {
            rec_t *t = &ex_[j];
            if (t->used || t->rel != (int)p->Relationship || t->mask != p->ProcessorMask)
                continue;
            if (p->Relationship == RelationCache &&
                (t->level != p->Cache.Level || t->type != (int)p->Cache.Type || t->assoc != p->Cache.Associativity ||
                 t->line != p->Cache.LineSize || t->size != p->Cache.Size))
                continue;
            if (p->Relationship == RelationProcessorCore && t->flags != p->ProcessorCore.Flags)
                continue;
            if (p->Relationship == RelationNumaNode && t->flags != (int)p->NumaNode.NodeNumber)
                continue;
            t->used = 1;
            matched++;
            break;
        }
    }
    unsigned ex_rel = 0;
    for (unsigned j = 0; j < nex_; j++)
        ex_rel += ex_[j].mask != 0;
    obs_yn("glpi", "every-record-matches-an-ex-record", matched == glpi_rel);
    obs_yn("glpi", "as-many-records-as-ex-group0", glpi_rel == ex_rel);
    // The order against Ex's, and against Ex's stably sorted by kind.
    for (unsigned i = 0, j = 0; i < n; i++) {
        if (lpi_[i].Relationship > RelationProcessorPackage)
            continue;
        while (j < nex_ && !ex_[j].mask)
            j++;
        if (j >= nex_ || ex_[j].rel != (int)lpi_[i].Relationship || ex_[j].mask != lpi_[i].ProcessorMask)
            order_same = 0;
        j++;
        kept++;
    }
    obs_yn("glpi", "same-order-as-ex", order_same);
    int by_kind_same = 1;
    unsigned i2 = 0;
    for (int k = 0; k <= 3 && by_kind_same; k++)
        for (unsigned j = 0; j < nex_; j++) {
            if (ex_[j].rel != k || !ex_[j].mask)
                continue;
            while (i2 < n && lpi_[i2].Relationship > RelationProcessorPackage)
                i2++;
            if (i2 >= n || (int)lpi_[i2].Relationship != k || lpi_[i2].ProcessorMask != ex_[j].mask) {
                by_kind_same = 0;
                break;
            }
            i2++;
        }
    obs_yn("glpi", "same-order-as-ex-sorted-by-kind", by_kind_same);
    (void)kept;
}

// ------------------------------------------------------------ flush

static void flush(void) {
    typedef VOID(WINAPI * fpwb_fn)(void);
    fpwb_fn f = OPT(fpwb_fn, k32_, "FlushProcessWriteBuffers");
    if (!f)
        return;
    LARGE_INTEGER a, b, q;
    QueryPerformanceFrequency(&q);
    QueryPerformanceCounter(&a);
    f();
    f();
    QueryPerformanceCounter(&b);
    obs_yn("flush", "returns-twice", 1);
    obs_yn("flush", "under-100ms", (b.QuadPart - a.QuadPart) * 10 < q.QuadPart);
    obs_yn("flush", "kernelbase-same-address", kb_ && GetProcAddress(kb_, "FlushProcessWriteBuffers") == (FARPROC)f);
}

// ------------------------------------------------------------ perf

typedef BOOL(WINAPI *perf_fn)(PPERFORMANCE_INFORMATION, DWORD);
static unsigned toolhelp_processes_;

static void perf_one(const char *who, perf_fn f) {
    static PERFORMANCE_INFORMATION pi[2];
    obs(who, "struct-size", sizeof pi[0]);
    static const DWORD cbs[] = {0, 4, sizeof(PERFORMANCE_INFORMATION) - 1, sizeof(PERFORMANCE_INFORMATION),
                                sizeof(PERFORMANCE_INFORMATION) + 8};
    static const char *names[] = {"cb-0", "cb-4", "cb-size-1", "cb-size", "cb-size+8"};
    for (unsigned i = 0; i < 5; i++) {
        fill(pi, sizeof pi, 0xcc);
        SetLastError(12345);
        BOOL r = f(pi, cbs[i]);
        DWORD e = GetLastError();
        head(who, names[i]);
        dec(r), out(" "), dec(e), out(" cb-field-written="), out(yn(pi[0].cb != 0xcccccccc));
        out(" cb-field-is-size="), out(yn(pi[0].cb == sizeof pi[0])), out(" past-struct-untouched=");
        out(yn(((unsigned char *)&pi[1])[0] == 0xcc)), out("\n");
    }
    GRE(who, "null", f(0, sizeof pi[0]));
    zero(pi, sizeof pi);
    if (!f(pi, sizeof pi[0]))
        return;
    PERFORMANCE_INFORMATION *p = &pi[0];
    MEMORYSTATUSEX ms;
    zero(&ms, sizeof ms);
    ms.dwLength = sizeof ms;
    GlobalMemoryStatusEx(&ms);
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    ULONGLONG pg = p->PageSize;
    obs_yn(who, "page-size-4096", p->PageSize == 4096);
    obs_yn(who, "page-size-is-system-info", p->PageSize == si.dwPageSize);
    obs_yn(who, "commit-total-le-limit", p->CommitTotal <= p->CommitLimit);
    obs_yn(who, "commit-peak-ge-total", p->CommitPeak >= p->CommitTotal);
    obs_yn(who, "physical-available-le-total", p->PhysicalAvailable <= p->PhysicalTotal);
    obs_yn(who, "system-cache-le-physical", p->SystemCache <= p->PhysicalTotal);
    obs_yn(who, "kernel-total-is-paged-plus-nonpaged", p->KernelTotal == p->KernelPaged + p->KernelNonpaged);
    obs_yn(who, "physical-total-pages-is-total-phys", p->PhysicalTotal * pg == ms.ullTotalPhys);
    obs_yn(who, "physical-total-within-1pct-of-total-phys",
           p->PhysicalTotal * pg * 100 >= ms.ullTotalPhys * 99 && p->PhysicalTotal * pg * 100 <= ms.ullTotalPhys * 101);
    obs_yn(who, "commit-limit-pages-is-total-page-file", p->CommitLimit * pg == ms.ullTotalPageFile);
    ULONGLONG used = ms.ullTotalPageFile - ms.ullAvailPageFile;
    obs_yn(who, "commit-total-within-5pct-of-page-file-used",
           p->CommitTotal * pg * 100 >= used * 95 && p->CommitTotal * pg * 100 <= used * 105);
    ULONGLONG av = p->PhysicalAvailable * pg;
    obs_yn(who, "physical-available-within-5pct-of-avail-phys",
           av * 100 >= ms.ullAvailPhys * 95 && av * 100 <= ms.ullAvailPhys * 105);
    obs_yn(who, "handles-gt-processes", p->HandleCount > p->ProcessCount);
    obs_yn(who, "threads-ge-processes", p->ThreadCount >= p->ProcessCount);
    obs_yn(who, "processes-positive", p->ProcessCount > 0);
    if (toolhelp_processes_) {
        long long d = (long long)p->ProcessCount - (long long)toolhelp_processes_;
        obs_yn(who, "processes-within-5-of-toolhelp", d >= -5 && d <= 5);
    }
}

static void perf(void) {
    perf_fn f = OPT(perf_fn, k32_, "K32GetPerformanceInfo");
    if (f)
        perf_one("perf", f);
    perf_fn g = psapi_ ? OPT(perf_fn, psapi_, "GetPerformanceInfo") : 0;
    if (g)
        obs_yn("perf", "psapi-same-address-as-k32", g == f);
}

// ------------------------------------------------------------ toolhelp

typedef HANDLE(WINAPI *snap_fn)(DWORD, DWORD);
typedef BOOL(WINAPI *p32w_fn)(HANDLE, LPPROCESSENTRY32W);
typedef BOOL(WINAPI *t32_fn)(HANDLE, LPTHREADENTRY32);
typedef BOOL(WINAPI *m32w_fn)(HANDLE, LPMODULEENTRY32W);
typedef LONG(NTAPI *nqip_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);

static PROCESSENTRY32W pe_[2];
static THREADENTRY32 te_[2];
static MODULEENTRY32W me_;
static WCHAR own_path_[MAX_PATH];

static const WCHAR *base_name(const WCHAR *p) {
    const WCHAR *b = p;
    for (; *p; p++)
        if (*p == '\\' || *p == '/')
            b = p + 1;
    return b;
}

static volatile LONG stop_worker_;
static DWORD WINAPI worker(void *a) {
    (void)a;
    while (!stop_worker_)
        Sleep(5);
    return 0;
}

static void toolhelp(void) {
    snap_fn snap = OPT(snap_fn, k32_, "CreateToolhelp32Snapshot");
    p32w_fn pf = OPT(p32w_fn, k32_, "Process32FirstW");
    p32w_fn pn = OPT(p32w_fn, k32_, "Process32NextW");
    t32_fn tf = OPT(t32_fn, k32_, "Thread32First");
    t32_fn tn = OPT(t32_fn, k32_, "Thread32Next");
    m32w_fn mf = OPT(m32w_fn, k32_, "Module32FirstW");
    m32w_fn mn = OPT(m32w_fn, k32_, "Module32NextW");
    OPT(FARPROC, k32_, "Process32First");
    OPT(FARPROC, k32_, "Process32Next");
    if (!snap)
        return;
    GetModuleFileNameW(0, own_path_, MAX_PATH);
    DWORD me = GetCurrentProcessId(), my_tid = GetCurrentThreadId();
    HANDLE w = CreateThread(0, 0, worker, 0, 0, 0);
    SetThreadPriority(w, THREAD_PRIORITY_HIGHEST);
    DWORD wtid = GetThreadId(w);

    obs("toolhelp", "processentry32w-size", sizeof(PROCESSENTRY32W));
    obs("toolhelp", "threadentry32-size", sizeof(THREADENTRY32));
    obs("toolhelp", "moduleentry32w-size", sizeof(MODULEENTRY32W));
    SetLastError(12345);
    HANDLE s = snap(TH32CS_SNAPPROCESS, 0);
    obs2("toolhelp", "snap-process", s != INVALID_HANDLE_VALUE && s != 0, GetLastError());
    if (pf && pn && s != INVALID_HANDLE_VALUE) {
        static const DWORD sizes[] = {0, sizeof(PROCESSENTRY32W) - 1, sizeof(PROCESSENTRY32), sizeof(PROCESSENTRY32W) + 8};
        static const char *names[] = {"first-size-0", "first-size-minus-1", "first-size-ansi", "first-size-plus-8"};
        for (unsigned i = 0; i < 4; i++) {
            fill(pe_, sizeof pe_, 0xcc);
            pe_[0].dwSize = sizes[i];
            SetLastError(12345);
            BOOL r = pf(s, &pe_[0]);
            DWORD e = GetLastError();
            head("toolhelp", names[i]);
            dec(r), out(" "), dec(e), out(" dwSize-kept="), out(yn(pe_[0].dwSize == sizes[i])), out(" pid-written=");
            out(yn(pe_[0].th32ProcessID != 0xcccccccc)), out("\n");
        }
        GRE("toolhelp", "first-null-entry", pf(s, 0));
        zero(pe_, sizeof pe_);
        pe_[0].dwSize = sizeof pe_[0];
        SetLastError(12345);
        BOOL r = pf(s, &pe_[0]);
        obs2("toolhelp", "first", r, GetLastError());
        obs_yn("toolhelp", "first-pid-0", pe_[0].th32ProcessID == 0);
        obs_yn("toolhelp", "first-name-is-system-process", weq(pe_[0].szExeFile, L"[System Process]"));
        obs_yn("toolhelp", "first-parent-0", pe_[0].th32ParentProcessID == 0);
        obs_yn("toolhelp", "first-dwsize-kept", pe_[0].dwSize == sizeof pe_[0]);
        unsigned count = 1, own = 0, second_ok = 0, all_zero_fields = 1, names_plain = 1;
        PROCESSENTRY32W mine;
        zero(&mine, sizeof mine);
        for (;;) {
            pe_[0].dwSize = sizeof pe_[0];
            SetLastError(12345);
            r = pn(s, &pe_[0]);
            if (!r) {
                obs2("toolhelp", "next-at-end", r, GetLastError());
                break;
            }
            count++;
            if (count == 2)
                second_ok = pe_[0].th32ProcessID == 4 && weq(pe_[0].szExeFile, L"System");
            if (pe_[0].cntUsage || pe_[0].th32DefaultHeapID || pe_[0].th32ModuleID || pe_[0].dwFlags)
                all_zero_fields = 0;
            for (unsigned k = 0; pe_[0].szExeFile[k]; k++)
                if (pe_[0].szExeFile[k] == '\\')
                    names_plain = 0;
            if (pe_[0].th32ProcessID == me) {
                own++;
                cp_(&mine, &pe_[0], sizeof mine);
            }
            if (count > 100000)
                break;
        }
        toolhelp_processes_ = count;
        SetLastError(12345);
        r = pn(s, &pe_[0]);
        obs2("toolhelp", "next-after-end", r, GetLastError());
        obs_yn("toolhelp", "second-is-pid-4-system", second_ok);
        obs_yn("toolhelp", "more-than-2-processes", count > 2);
        obs("toolhelp", "own-process-entries", own);
        obs_yn("toolhelp", "usage-heap-module-flags-zero", all_zero_fields);
        obs_yn("toolhelp", "names-have-no-path", names_plain);
        obs_yn("toolhelp", "own-name-is-exe-base-name", wieq(mine.szExeFile, base_name(own_path_)));
        obs("toolhelp", "own-pri-class-base", mine.pcPriClassBase);
        obs_yn("toolhelp", "own-threads-ge-2", mine.cntThreads >= 2);
        nqip_fn nqip = (nqip_fn)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationProcess");
        if (nqip) {
            PROCESS_BASIC_INFORMATION pbi;
            zero(&pbi, sizeof pbi);
            nqip(GetCurrentProcess(), 0, &pbi, sizeof pbi, 0);
            obs_yn("toolhelp", "own-parent-is-inherited-from",
                   pbi.InheritedFromUniqueProcessId == (ULONG_PTR)mine.th32ParentProcessID);
        }
        pe_[0].dwSize = sizeof pe_[0];
        r = pf(s, &pe_[0]);
        obs_yn("toolhelp", "first-again-restarts", r && pe_[0].th32ProcessID == 0);
        if (tf) {
            te_[0].dwSize = sizeof te_[0];
            GRE("toolhelp", "thread-first-on-process-snapshot", tf(s, &te_[0]));
        }
        unsigned mine_threads = mine.cntThreads;
        CloseHandle(s);

        // Threads.
        if (tf && tn) {
            SetLastError(12345);
            HANDLE t = snap(TH32CS_SNAPTHREAD, me);
            obs2("toolhelp", "snap-thread", t != INVALID_HANDLE_VALUE, GetLastError());
            static const DWORD tsz[] = {0, sizeof(THREADENTRY32) - 1, sizeof(THREADENTRY32) + 8};
            static const char *tnm[] = {"thread-first-size-0", "thread-first-size-minus-1", "thread-first-size-plus-8"};
            for (unsigned i = 0; i < 3; i++) {
                fill(te_, sizeof te_, 0xcc);
                te_[0].dwSize = tsz[i];
                SetLastError(12345);
                BOOL rr = tf(t, &te_[0]);
                DWORD e = GetLastError();
                head("toolhelp", tnm[i]);
                dec(rr), out(" "), dec(e), out(" tid-written="), out(yn(te_[0].th32ThreadID != 0xcccccccc)), out("\n");
            }
            unsigned total = 0, own_threads = 0, others = 0, usage0 = 1, delta0 = 1, flags0 = 1;
            int main_pri = -99, worker_pri = -99, main_seen = 0, worker_seen = 0;
            zero(te_, sizeof te_);
            te_[0].dwSize = sizeof te_[0];
            for (BOOL rr = tf(t, &te_[0]); rr; rr = tn(t, &te_[0])) {
                total++;
                if (te_[0].th32OwnerProcessID == me) {
                    own_threads++;
                    if (te_[0].th32ThreadID == my_tid)
                        main_seen = 1, main_pri = te_[0].tpBasePri;
                    if (te_[0].th32ThreadID == wtid)
                        worker_seen = 1, worker_pri = te_[0].tpBasePri;
                } else {
                    others++;
                }
                if (te_[0].cntUsage)
                    usage0 = 0;
                if (te_[0].tpDeltaPri)
                    delta0 = 0;
                if (te_[0].dwFlags)
                    flags0 = 0;
                te_[0].dwSize = sizeof te_[0];
                if (total > 1000000)
                    break;
            }
            obs2("toolhelp", "thread-next-at-end", 0, GetLastError());
            obs_yn("toolhelp", "threads-of-other-processes-listed", others > 0);
            obs_yn("toolhelp", "own-thread-count-is-process-entry-count", own_threads == mine_threads);
            obs_yn("toolhelp", "calling-thread-listed", main_seen);
            obs_yn("toolhelp", "highest-priority-thread-listed", worker_seen);
            obs("toolhelp", "calling-thread-base-pri", main_pri);
            obs("toolhelp", "highest-priority-thread-base-pri", worker_pri);
            obs_yn("toolhelp", "thread-usage-zero", usage0);
            obs_yn("toolhelp", "thread-delta-pri-zero", delta0);
            obs_yn("toolhelp", "thread-flags-zero", flags0);
            if (pf) {
                pe_[0].dwSize = sizeof pe_[0];
                GRE("toolhelp", "process-first-on-thread-snapshot", pf(t, &pe_[0]));
            }
            CloseHandle(t);
        }
    }
    // Modules of this process.
    if (mf && mn) {
        SetLastError(12345);
        HANDLE m = snap(TH32CS_SNAPMODULE, 0);
        obs2("toolhelp", "snap-module-pid-0", m != INVALID_HANDLE_VALUE, GetLastError());
        zero(&me_, sizeof me_);
        me_.dwSize = sizeof me_;
        BOOL r = mf(m, &me_);
        obs_yn("toolhelp", "module-first", r);
        obs_yn("toolhelp", "module-first-is-exe", r && me_.hModule == GetModuleHandleW(0));
        obs_yn("toolhelp", "module-base-is-hmodule", (HMODULE)me_.modBaseAddr == me_.hModule);
        obs_yn("toolhelp", "module-path-is-module-file-name", weq(me_.szExePath, own_path_));
        obs_yn("toolhelp", "module-name-is-base-name", weq(me_.szModule, base_name(own_path_)));
        obs("toolhelp", "module-id", me_.th32ModuleID);
        obs("toolhelp", "module-glbl-cnt", me_.GlblcntUsage);
        obs("toolhelp", "module-proc-cnt", me_.ProccntUsage);
        obs_yn("toolhelp", "module-pid-is-own", me_.th32ProcessID == me);
        unsigned nm = r ? 1 : 0;
        int k32_seen = 0;
        while (mn(m, &me_)) {
            nm++;
            if (me_.hModule == k32_)
                k32_seen = 1;
        }
        obs_yn("toolhelp", "module-kernel32-listed", k32_seen);
        static HMODULE mods[512];
        DWORD need = 0;
        if (K32EnumProcessModules(GetCurrentProcess(), mods, sizeof mods, &need))
            obs_yn("toolhelp", "module-count-is-enum-process-modules", nm == need / sizeof(HMODULE));
        CloseHandle(m);
    }
    GREX("toolhelp", "snap-flags-0", snap(0, 0));
    GREX("toolhelp", "snap-module-bad-pid", snap(TH32CS_SNAPMODULE, 0xfffffff0));
    GREX("toolhelp", "snap-process-bad-pid-ignored", snap(TH32CS_SNAPPROCESS, 0xfffffff0) != INVALID_HANDLE_VALUE);
    stop_worker_ = 1;
    WaitForSingleObject(w, 5000);
    CloseHandle(w);
}

// ------------------------------------------------------------ numa

static void numa(void) {
    typedef BOOL(WINAPI * node_fn)(UCHAR, PUCHAR);
    typedef BOOL(WINAPI * nodeex_fn)(PPROCESSOR_NUMBER, PUSHORT);
    typedef BOOL(WINAPI * maskex_fn)(USHORT, PGROUP_AFFINITY);
    node_fn n1 = OPT(node_fn, k32_, "GetNumaProcessorNode");
    nodeex_fn nx = OPT(nodeex_fn, k32_, "GetNumaProcessorNodeEx");
    maskex_fn mx = OPT(maskex_fn, k32_, "GetNumaNodeProcessorMaskEx");
    OPT(FARPROC, k32_, "GetNumaNodeProcessorMask2");
    DWORD active = GetActiveProcessorCount(0);
    if (n1) {
        UCHAR node = 0xcc;
        GRE("numa", "node-of-0", n1(0, &node));
        obs("numa", "node-of-0-value", node);
        node = 0xcc;
        GRE("numa", "node-past-last", n1((UCHAR)(active < 255 ? active : 255), &node));
        obs("numa", "node-past-last-value", node);
        node = 0xcc;
        GRE("numa", "node-of-255", n1(255, &node));
        obs("numa", "node-of-255-value", node);
        GRE("numa", "node-null", n1(0, 0));
    }
    if (nx) {
        PROCESSOR_NUMBER pn;
        USHORT node = 0xcccc;
        zero(&pn, sizeof pn);
        GRE("numa", "ex-node-of-0", nx(&pn, &node));
        obs("numa", "ex-node-of-0-value", node);
        pn.Number = (BYTE)(active < 64 ? active : 63);
        node = 0xcccc;
        GRE("numa", "ex-node-past-last", nx(&pn, &node));
        obs("numa", "ex-node-past-last-value", node);
        pn.Number = 0, pn.Group = 1;
        node = 0xcccc;
        GRE("numa", "ex-group-1", nx(&pn, &node));
        obs("numa", "ex-group-1-value", node);
        pn.Group = 0, pn.Reserved = 1;
        node = 0xcccc;
        GRE("numa", "ex-reserved-1", nx(&pn, &node));
        obs("numa", "ex-reserved-1-value", node);
        pn.Reserved = 0;
        GRE("numa", "ex-null-node", nx(&pn, 0));
        GRE("numa", "ex-null-processor", nx(0, &node));
        // Every active processor's node is 0 when there is one node.
        ULONG highest = 0;
        GetNumaHighestNodeNumber(&highest);
        int all0 = 1;
        for (DWORD i = 0; i < active && i < 64; i++) {
            pn.Number = (BYTE)i;
            if (!nx(&pn, &node) || node != 0)
                all0 = 0;
        }
        obs_yn("numa", "one-node", highest == 0);
        obs_yn("numa", "ex-every-processor-in-node-0", all0);
    }
    if (mx) {
        GROUP_AFFINITY ga;
        fill(&ga, sizeof ga, 0xcc);
        GRE("numa", "mask-ex-node-0", mx(0, &ga));
        ULONGLONG m0 = 0;
        GetNumaNodeProcessorMask(0, &m0);
        DWORD_PTR own = 0, sys = 0;
        GetProcessAffinityMask(GetCurrentProcess(), &own, &sys);
        obs_yn("numa", "mask-ex-is-node-mask", ga.Mask == m0);
        obs_yn("numa", "mask-ex-is-system-affinity", ga.Mask == sys);
        obs("numa", "mask-ex-group", ga.Group);
        obs_yn("numa", "mask-ex-reserved-zero", !ga.Reserved[0] && !ga.Reserved[1] && !ga.Reserved[2]);
        fill(&ga, sizeof ga, 0xcc);
        GRE("numa", "mask-ex-node-1", mx(1, &ga));
        obs_yn("numa", "mask-ex-node-1-untouched", ga.Group == 0xcccc);
        GRE("numa", "mask-ex-node-ffff", mx(0xffff, &ga));
        GRE("numa", "mask-ex-null", mx(0, 0));
    }
}

// ------------------------------------------------------------ psapi

static char abuf2_[MAX_PATH + 8];
static char abuf3_[MAX_PATH + 8];

static void psapi(void) {
    typedef BOOL(WINAPI * epmx_fn)(HANDLE, HMODULE *, DWORD, LPDWORD, DWORD);
    typedef DWORD(WINAPI * gmfnx_fn)(HANDLE, HMODULE, LPSTR, DWORD);
    epmx_fn ex = OPT(epmx_fn, k32_, "K32EnumProcessModulesEx");
    gmfnx_fn fa = OPT(gmfnx_fn, k32_, "K32GetModuleFileNameExA");
    if (ex) {
        static HMODULE a[1024], b[1024];
        DWORD na = 0, nb = 0;
        K32EnumProcessModules(GetCurrentProcess(), a, sizeof a, &na);
        static const DWORD flags[] = {LIST_MODULES_DEFAULT, LIST_MODULES_32BIT, LIST_MODULES_64BIT, LIST_MODULES_ALL, 4,
                                      0xff};
        static const char *names[] = {"ex-default", "ex-32bit", "ex-64bit", "ex-all", "ex-flag-4", "ex-flag-ff"};
        for (unsigned i = 0; i < 6; i++) {
            nb = 0xcccc;
            SetLastError(12345);
            BOOL r = ex(GetCurrentProcess(), b, sizeof b, &nb, flags[i]);
            DWORD e = GetLastError();
            int same = r && nb == na;
            for (DWORD k = 0; same && k < na / sizeof(HMODULE); k++)
                same = a[k] == b[k];
            head("psapi", names[i]);
            dec(r), out(" "), dec(e), out(" needed-is-enum-process-modules="), out(yn(nb == na));
            out(" same-list="), out(yn(same)), out(" needed-zero="), out(yn(nb == 0)), out("\n");
        }
        nb = 0;
        SetLastError(12345);
        BOOL r = ex(GetCurrentProcess(), b, sizeof(HMODULE), &nb, LIST_MODULES_ALL);
        head("psapi", "ex-one-slot");
        dec(r), out(" "), dec(GetLastError()), out(" needed-is-full="), out(yn(nb == na)), out(" first-is-exe=");
        out(yn(b[0] == GetModuleHandleW(0))), out("\n");
        nb = 0;
        GRE("psapi", "ex-zero-cb-null-array", ex(GetCurrentProcess(), 0, 0, &nb, LIST_MODULES_ALL));
        obs_yn("psapi", "ex-zero-cb-needed-is-full", nb == na);
        GRE("psapi", "ex-null-needed", ex(GetCurrentProcess(), b, sizeof b, 0, LIST_MODULES_ALL));
        GRE("psapi", "ex-bad-handle", ex((HANDLE)(ULONG_PTR)0x1234, b, sizeof b, &nb, LIST_MODULES_ALL));
        HANDLE lim = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
        GRE("psapi", "ex-limited-handle", ex(lim, b, sizeof b, &nb, LIST_MODULES_ALL));
        if (lim)
            CloseHandle(lim);
    }
    if (fa) {
        DWORD want = GetModuleFileNameA(0, abuf3_, MAX_PATH);
        fill(abuf2_, sizeof abuf2_, 'x');
        SetLastError(12345);
        DWORD r = fa(GetCurrentProcess(), 0, abuf2_, MAX_PATH);
        DWORD e = GetLastError();
        head("psapi", "name-ex-exe");
        out(yn(r == want)), out(" "), dec(e), out(" same-text="), out(yn(same(abuf2_, abuf3_))), out("\n");
        DWORD wk = GetModuleFileNameA(k32_, abuf3_, MAX_PATH);
        r = fa(GetCurrentProcess(), k32_, abuf2_, MAX_PATH);
        obs_yn("psapi", "name-ex-kernel32-same", r == wk && same(abuf2_, abuf3_));
        GetModuleFileNameA(0, abuf3_, MAX_PATH);
        fill(abuf2_, sizeof abuf2_, 'x');
        SetLastError(12345);
        r = fa(GetCurrentProcess(), 0, abuf2_, 5);
        e = GetLastError();
        head("psapi", "name-ex-5-units");
        dec(r), out(" "), dec(e), out(" unit4-nul="), out(yn(abuf2_[4] == 0)), out(" unit5-untouched=");
        out(yn(abuf2_[5] == 'x')), out(" prefix-same="), out(yn(abuf2_[0] == abuf3_[0] && abuf2_[3] == abuf3_[3]));
        out("\n");
        fill(abuf2_, sizeof abuf2_, 'x');
        GRE("psapi", "name-ex-0-units", fa(GetCurrentProcess(), 0, abuf2_, 0));
        obs_yn("psapi", "name-ex-0-units-untouched", abuf2_[0] == 'x');
        GRE("psapi", "name-ex-bad-module", fa(GetCurrentProcess(), (HMODULE)(ULONG_PTR)0x10000, abuf2_, MAX_PATH));
        GRE("psapi", "name-ex-bad-process", fa((HANDLE)(ULONG_PTR)0x1234, 0, abuf2_, MAX_PATH));
        HANDLE lim = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
        GRE("psapi", "name-ex-limited-handle", fa(lim, 0, abuf2_, MAX_PATH));
        if (lim)
            CloseHandle(lim);
        HANDLE full = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, GetCurrentProcessId());
        r = fa(full, 0, abuf2_, MAX_PATH);
        obs_yn("psapi", "name-ex-opened-handle-same", r == want && same(abuf2_, abuf3_));
        if (full)
            CloseHandle(full);
    }
}

// ------------------------------------------------------------ handles

static void handles(void) {
    typedef BOOL(WINAPI * ghc_fn)(HANDLE, PDWORD);
    ghc_fn f = OPT(ghc_fn, k32_, "GetProcessHandleCount");
    if (!f)
        return;
    DWORD a = 0, b = 0, c = 0;
    GRE("handles", "count", f(GetCurrentProcess(), &a));
    obs_yn("handles", "count-positive", a > 0);
    HANDLE e = CreateEventW(0, 0, 0, 0);
    f(GetCurrentProcess(), &b);
    CloseHandle(e);
    f(GetCurrentProcess(), &c);
    obs_yn("handles", "event-adds-1", b == a + 1);
    obs_yn("handles", "close-removes-1", c == b - 1);
    GRE("handles", "null-count", f(GetCurrentProcess(), 0));
    GRE("handles", "bad-handle", f((HANDLE)(ULONG_PTR)0x1234, &a));
    HANDLE lim = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    GRE("handles", "limited-handle", f(lim, &b));
    if (lim)
        CloseHandle(lim);
    HANDLE th = OpenThread(THREAD_ALL_ACCESS, FALSE, GetCurrentThreadId());
    GRE("handles", "thread-handle", f(th, &b));
    if (th)
        CloseHandle(th);
}

// ------------------------------------------------------------ package

static void package(void) {
    typedef LONG(WINAPI * id_fn)(UINT32 *, BYTE *);
    typedef LONG(WINAPI * name_fn)(UINT32 *, PWSTR);
    typedef LONG(WINAPI * pname_fn)(HANDLE, UINT32 *, PWSTR);
    id_fn idf = OPT(id_fn, k32_, "GetCurrentPackageId");
    name_fn full = OPT(name_fn, k32_, "GetCurrentPackageFullName");
    name_fn fam = OPT(name_fn, k32_, "GetCurrentPackageFamilyName");
    name_fn aumid = OPT(name_fn, k32_, "GetCurrentApplicationUserModelId");
    pname_fn pfam = OPT(pname_fn, k32_, "GetPackageFamilyName");
    static BYTE buf[512];
    UINT32 len;
    if (idf) {
        len = 0;
        RK("package", "id-len-0", idf(&len, 0));
        obs("package", "id-len-0-after", len);
        len = sizeof buf;
        RK("package", "id-buffer", idf(&len, buf));
        obs_yn("package", "id-buffer-len-unchanged", len == sizeof buf);
        GRE("package", "id-null-len", idf(0, buf));
    }
    if (full) {
        len = 0;
        RK("package", "full-name-len-0", full(&len, 0));
        obs("package", "full-name-len-0-after", len);
    }
    if (fam) {
        len = 0;
        RK("package", "family-name-len-0", fam(&len, 0));
    }
    if (aumid) {
        len = 0;
        RK("package", "aumid-len-0", aumid(&len, 0));
    }
    if (pfam) {
        len = 0;
        RK("package", "process-family-name-len-0", pfam(GetCurrentProcess(), &len, 0));
    }
}

// ------------------------------------------------------------ reg

static int starts(const char *s, const char *p) {
    while (*p)
        if (*s++ != *p++)
            return 0;
    return 1;
}

static void reg(void) {
    // kernel32's Reg* exports from its export directory.
    const unsigned char *base = (const unsigned char *)k32_;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_DATA_DIRECTORY *dd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(base + dd->VirtualAddress);
    const DWORD *names = (const DWORD *)(base + ed->AddressOfNames);
    const WORD *ords = (const WORD *)(base + ed->AddressOfNameOrdinals);
    const DWORD *funcs = (const DWORD *)(base + ed->AddressOfFunctions);
    unsigned nreg = 0;
    for (DWORD i = 0; i < ed->NumberOfNames; i++) {
        const char *n = (const char *)(base + names[i]);
        if (!starts(n, "Reg"))
            continue;
        nreg++;
        DWORD rva = funcs[ords[i]];
        head("reg", "export");
        out(n);
        if (rva >= dd->VirtualAddress && rva < dd->VirtualAddress + dd->Size) {
            out(" forwarder ");
            put_a((const char *)(base + rva), 128);
        } else {
            out(" code");
        }
        out("\n");
    }
    obs("reg", "export-count", nreg);
    typedef LONG(WINAPI * open_fn)(HKEY, LPCSTR, DWORD, REGSAM, PHKEY);
    typedef LONG(WINAPI * query_fn)(HKEY, LPCSTR, LPDWORD, LPDWORD, LPBYTE, LPDWORD);
    typedef LONG(WINAPI * close_fn)(HKEY);
    open_fn ko = OPT(open_fn, k32_, "RegOpenKeyExA");
    query_fn kq = OPT(query_fn, k32_, "RegQueryValueExA");
    close_fn kc = OPT(close_fn, k32_, "RegCloseKey");
    open_fn ao = (open_fn)(void *)GetProcAddress(adv_, "RegOpenKeyExA");
    query_fn aq = (query_fn)(void *)GetProcAddress(adv_, "RegQueryValueExA");
    close_fn ac = (close_fn)(void *)GetProcAddress(adv_, "RegCloseKey");
    if (ko)
        obs_yn("reg", "open-same-address-as-advapi32", ko == ao);
    if (kq)
        obs_yn("reg", "query-same-address-as-advapi32", kq == aq);
    if (kc)
        obs_yn("reg", "close-same-address-as-advapi32", kc == ac);
    if (kb_) {
        if (ko)
            obs_yn("reg", "open-same-address-as-kernelbase", (FARPROC)ko == GetProcAddress(kb_, "RegOpenKeyExA"));
    }
    if (!ko || !kq || !kc)
        return;
    for (int side = 0; side < 2; side++) {
        open_fn o = side ? ao : ko;
        query_fn q = side ? aq : kq;
        close_fn c = side ? ac : kc;
        const char *who = side ? "reg-advapi32" : "reg-kernel32";
        HKEY k = 0;
        RK(who, "open", o(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0, KEY_READ, &k));
        DWORD type = 0, cb = 0;
        RK(who, "query-size", q(k, "CurrentBuildNumber", 0, &type, 0, &cb));
        obs(who, "query-type", type);
        DWORD need = cb;
        cb = 1;
        RK(who, "query-short", q(k, "CurrentBuildNumber", 0, &type, (BYTE *)abuf2_, &cb));
        obs_yn(who, "query-short-cb-is-need", cb == need);
        cb = sizeof abuf2_;
        RK(who, "query", q(k, "CurrentBuildNumber", 0, &type, (BYTE *)abuf2_, &cb));
        OSVERSIONINFOW v;
        zero(&v, sizeof v);
        v.dwOSVersionInfoSize = sizeof v;
        typedef LONG(NTAPI * rgv_fn)(OSVERSIONINFOW *);
        rgv_fn rgv = (rgv_fn)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlGetVersion");
        if (rgv)
            rgv(&v);
        DWORD bn = 0;
        for (DWORD i = 0; i < cb && abuf2_[i] >= '0' && abuf2_[i] <= '9'; i++)
            bn = bn * 10 + (DWORD)(abuf2_[i] - '0');
        obs_yn(who, "query-is-build-number", bn == v.dwBuildNumber && cb == need);
        obs_yn(who, "query-terminated", cb && abuf2_[cb - 1] == 0);
        cb = sizeof abuf2_;
        RK(who, "query-missing", q(k, "NoSuchValueMinwineProbe", 0, &type, (BYTE *)abuf2_, &cb));
        RK(who, "open-missing", o(HKEY_LOCAL_MACHINE, "SOFTWARE\\NoSuchKeyMinwineProbe", 0, KEY_READ, &k));
        RK(who, "close", c(k));
        RK(who, "close-again", c(k));
        HKEY k2 = 0;
        RK(who, "open-bad-root", o((HKEY)(ULONG_PTR)0x1234, "SOFTWARE", 0, KEY_READ, &k2));
        RK(who, "close-predefined", c(HKEY_LOCAL_MACHINE));
    }
}

void entry(void) {
    k32_ = GetModuleHandleA("kernel32.dll");
    kb_ = GetModuleHandleA("kernelbase.dll");
    adv_ = LoadLibraryA("advapi32.dll");
    psapi_ = LoadLibraryA("psapi.dll");
    obs_yn("probe", "kernelbase-loaded", kb_ != 0);
    obs_yn("probe", "psapi-loaded", psapi_ != 0);
    if (!fam("glpi", glpi))
        goto end;
    if (!fam("flush", flush))
        goto end;
    if (!fam("toolhelp", toolhelp))
        goto end;
    if (!fam("perf", perf))
        goto end;
    if (!fam("numa", numa))
        goto end;
    if (!fam("psapi", psapi))
        goto end;
    if (!fam("handles", handles))
        goto end;
    if (!fam("package", package))
        goto end;
    fam("reg", reg);
end:
    out("observe done 1\n");
    ExitProcess(0);
}
