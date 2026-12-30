// level: crt
// link: ntdll advapi32
//
// M11, an observation-only probe of the information classes: what Windows
// answers for every class of NtQuerySystemInformation (0 to 255),
// NtQuerySystemInformationEx (0 to 255), NtQueryInformationProcess (0 to 127)
// and NtQueryInformationThread (0 to 63), for each shape of the buffer, and
// what NtFlushVirtualMemory answers for each kind of address.
// m9_version_probe has shown one answer of each class only, that of a buffer
// of length 0 (D597). No verdict and no golden: the program exits 0.
// m11_wow64_ntclasses_probe is the same program in 32 bits.
//
// It runs twice: as it was started (lines "self-"), and as a child of its own
// whose token has no administrators group, no privilege but the one that all
// users have, and the medium integrity level (lines "user-"), which is what a
// program of a normal user gets.
//
// A line is "observe <self|user>-<call>-<class> <shape>=<answer> ...". An
// answer is <status>/<return length>/<bytes>:
//   return length  "-" not written, "=" the length of the buffer, else the
//                  number (">4096" in a sweep, where it may change)
//   bytes          the end of what was written to the buffer, or "-": nothing
// The shapes:
//   null           no buffer, length 0; null.norl: and no ReturnLength
//   sweep          every length from 0 to 1100 of a zeroed buffer, equal
//                  answers in one run "<first>-<last>:<answer>"
//   first          the first length that succeeds; first.*: that length with a
//                  buffer at 1, 2 or 4 bytes past an aligned address, with
//                  no buffer, or without ReturnLength
//   need.*         where no length of the sweep does: the return length, one
//                  byte less, and 8 bytes more
//   big, big.cc    a zeroed buffer of 4 MB, and one filled with 0xCC
//   big.1 ...      that zeroed buffer 1, 2 or 4 bytes past; big.norl
//   h.*            a process's or thread's: other handles
//   in*            the Ex call's: the lengths of a zeroed input
// "hang" ends a line whose calls took more than 20 seconds, "exception <code>"
// one that raised.
//
// Every call is a query, on the program's own process and thread. What a class
// returns is never printed, only that and how far something was written: no
// address, id, name, path, serial number or firmware content. The lengths
// follow the machine (processors, modules, handles): they show the form of an
// answer, and none of them is a value to copy.
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <sddl.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef LONG(NTAPI *sys_fn)(ULONG, void *, ULONG, ULONG *);
typedef LONG(NTAPI *sysex_fn)(ULONG, void *, ULONG, void *, ULONG, ULONG *);
typedef LONG(NTAPI *obj_fn)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef LONG(NTAPI *flush_fn)(HANDLE, void **, SIZE_T *, void *);

static sys_fn sys_;
static sysex_fn sysex_;
static obj_fn proc_, thread_;
static flush_fn flush_;

static const char *mode = "self";

enum { SWEEP = 1100, BIG = 4 << 20, RUNS = 40, UNSET = 0xA5A5A5A5u };

enum kind { SYSTEM, SYSTEM_EX, PROCESS, THREAD_ };

/// One class in one thread: a class that does not come back costs its line
/// only. The buffers are the job's own, as such a thread may still write.
struct job {
    enum kind kind;
    ULONG class_;
    HANDLE object;
    /// The Ex call's input.
    ULONG input;
    unsigned char *big;
    char text[16384];
    volatile unsigned len;
};

static __thread struct job *current;

static void say(struct job *j, const char *format, ...) {
    va_list a;
    va_start(a, format);
    int n = vsnprintf(j->text + j->len, sizeof j->text - j->len, format, a);
    va_end(a);
    if (n > 0 && j->len + (unsigned)n < sizeof j->text) j->len += (unsigned)n;
}

struct answer {
    ULONG status, needed;
};

static LONG call(struct job *j, void *buffer, ULONG length, ULONG *needed) {
    static _Alignas(16) unsigned char zero[64];
    switch (j->kind) {
    case SYSTEM: return sys_(j->class_, buffer, length, needed);
    case SYSTEM_EX: return sysex_(j->class_, j->input ? zero : NULL, j->input, buffer, length, needed);
    case PROCESS: return proc_(j->object, j->class_, buffer, length, needed);
    default: return thread_(j->object, j->class_, buffer, length, needed);
    }
}

static struct answer ask(struct job *j, void *buffer, ULONG length) {
    struct answer a = {0, UNSET};
    a.status = (ULONG)call(j, buffer, length, &a.needed);
    return a;
}

static void put_needed(struct job *j, struct answer a, ULONG length, int sweep) {
    if (a.needed == UNSET)
        say(j, "/-");
    else if (a.needed == length)
        say(j, "/=");
    else if (sweep && a.needed > 4096)
        say(j, "/>4096");
    else
        say(j, "/%lu", a.needed);
}

/// Where the last byte that is not `fill` ends.
static ULONG written(const unsigned char *p, ULONG n, unsigned char fill) {
    while (n && p[n - 1] == fill) n--;
    return n;
}

static void put_written(struct job *j, ULONG end) {
    if (end)
        say(j, "/%lu", end);
    else
        say(j, "/-");
}

/// One call with a buffer of `length` bytes at `offset`, filled with `fill`.
static void shape(struct job *j, const char *name, ULONG offset, ULONG length, unsigned char fill) {
    memset(j->big, fill, BIG + 64);
    struct answer a = ask(j, j->big + offset, length);
    say(j, " %s=%08lx", name, a.status);
    put_needed(j, a, length, 0);
    put_written(j, written(j->big, BIG + 64, fill));
}

static void no_length(struct job *j, const char *name, ULONG length) {
    memset(j->big, 0, BIG + 64);
    ULONG status = (ULONG)call(j, j->big, length, NULL);
    say(j, " %s=%08lx/-", name, status);
    put_written(j, written(j->big, BIG + 64, 0));
}

static int same(struct answer a, ULONG la, struct answer b, ULONG lb) {
    if (a.status != b.status) return 0;
    if (a.needed == b.needed) return 1;
    if (a.needed == UNSET || b.needed == UNSET) return 0;
    return (a.needed == la && b.needed == lb) || (a.needed > 4096 && b.needed > 4096);
}

/// The answers of all small lengths; the first length that succeeds, or -1,
/// and the largest return length.
static long sweep(struct job *j, ULONG *need) {
    long first = -1;
    ULONG from = 0;
    unsigned runs = 0;
    struct answer was = {0, 0};
    ULONGLONG start = GetTickCount64();
    say(j, " sweep=");
    memset(j->big, 0, SWEEP + 64);
    for (ULONG n = 0; n <= SWEEP + 1; n++) {
        struct answer a = {0, 0};
        int cut = GetTickCount64() - start > 8000 || runs >= RUNS;
        if (n <= SWEEP && !cut) {
            a = ask(j, j->big, n);
            memset(j->big, 0, n + 8);
            if (first < 0 && (LONG)a.status >= 0 && n) first = (long)n;
            if (a.needed != UNSET && a.needed > *need) *need = a.needed;
        }
        if (n && (n > SWEEP || cut || !same(was, n - 1, a, n))) {
            say(j, "%s%lu", from ? "," : "", from);
            if (n - 1 != from) say(j, "-%lu", n - 1);
            say(j, ":%08lx", was.status);
            put_needed(j, was, n - 1, 1);
            from = n;
            runs++;
        }
        if (cut) {
            say(j, ",cut");
            break;
        }
        was = a;
    }
    return first;
}

/// The other handles, with a length that the program's own one may have.
static void handles(struct job *j, ULONG length) {
    static const struct {
        const char *name;
        DWORD access;
    } of_process[] = {{"limited", PROCESS_QUERY_LIMITED_INFORMATION},
                      {"query", PROCESS_QUERY_INFORMATION},
                      {"read", PROCESS_VM_READ},
                      {"sync", SYNCHRONIZE},
                      {"all", PROCESS_ALL_ACCESS}},
      of_thread[] = {{"limited", THREAD_QUERY_LIMITED_INFORMATION},
                     {"query", THREAD_QUERY_INFORMATION},
                     {"context", THREAD_GET_CONTEXT},
                     {"sync", SYNCHRONIZE},
                     {"all", THREAD_ALL_ACCESS}};
    HANDLE own = j->object, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (unsigned i = 0; i < 5; i++) {
        HANDLE h = j->kind == PROCESS ? OpenProcess(of_process[i].access, FALSE, GetCurrentProcessId())
                                   : OpenThread(of_thread[i].access, FALSE, GetCurrentThreadId());
        say(j, " h.%s=", j->kind == PROCESS ? of_process[i].name : of_thread[i].name);
        if (!h) {
            say(j, "not opened %lu", GetLastError());
            continue;
        }
        memset(j->big, 0, length);
        j->object = h;
        say(j, "%08lx", ask(j, j->big, length).status);
        CloseHandle(h);
    }
    HANDLE other[] = {NULL, (HANDLE)(ULONG_PTR)0x7FFFF0, event, j->kind == PROCESS ? GetCurrentThread() : GetCurrentProcess()};
    static const char *const names[] = {"null", "bad", "event", "other"};
    for (unsigned i = 0; i < 4; i++) {
        memset(j->big, 0, length);
        j->object = other[i];
        say(j, " h.%s=%08lx,%08lx", names[i], ask(j, j->big, length).status, ask(j, NULL, 0).status);
    }
    j->object = own;
    CloseHandle(event);
}

static void class_of(struct job *j) {
    struct answer a = ask(j, NULL, 0);
    say(j, " null=%08lx", a.status);
    put_needed(j, a, 0, 0);
    say(j, " null.norl=%08lx", (ULONG)call(j, NULL, 0, NULL));
    ULONG need = 0;
    long first = sweep(j, &need);
    if (first >= 0) {
        ULONG n = (ULONG)first;
        shape(j, "first", 0, n, 0);
        shape(j, "first.cc", 0, n, 0xCC);
        shape(j, "first.1", 1, n, 0);
        shape(j, "first.2", 2, n, 0);
        shape(j, "first.4", 4, n, 0);
        no_length(j, "first.norl", n);
        a = ask(j, NULL, n);
        say(j, " first.null=%08lx", a.status);
        put_needed(j, a, n, 0);
    } else if (need && need <= BIG - 8) {
        shape(j, "need.less", 0, need - 1, 0);
        shape(j, "need", 0, need, 0);
        shape(j, "need.more", 0, need + 8, 0);
    }
    shape(j, "big", 0, BIG, 0);
    shape(j, "big.cc", 0, BIG, 0xCC);
    shape(j, "big.1", 1, BIG, 0);
    shape(j, "big.2", 2, BIG, 0);
    shape(j, "big.4", 4, BIG, 0);
    no_length(j, "big.norl", BIG);
    if (j->kind == PROCESS || j->kind == THREAD_) handles(j, first > 0 ? (ULONG)first : need && need <= BIG ? need : 8);
}

/// The Ex call: every length of the input up to 40, with no output and with a
/// large one, then the shapes of the output for the inputs that callers use.
static void class_of_ex(struct job *j) {
    for (int out = 0; out < 2; out++) {
        struct answer was = {0, 0};
        ULONG from = 0, length = out ? BIG : 0;
        say(j, out ? " in.big=" : " in.null=");
        for (ULONG n = 0; n <= 41; n++) {
            struct answer a = {0, 0};
            j->input = n;
            if (n <= 40) a = ask(j, out ? j->big : NULL, length);
            if (n && (n > 40 || !same(was, length, a, length))) {
                say(j, "%s%lu", from ? "," : "", from);
                if (n - 1 != from) say(j, "-%lu", n - 1);
                say(j, ":%08lx", was.status);
                put_needed(j, was, length, 0);
                from = n;
            }
            was = a;
        }
    }
    static const ULONG inputs[] = {0, 2, 4, 8};
    for (unsigned i = 0; i < 4; i++) {
        char name[16];
        j->input = inputs[i];
        snprintf(name, sizeof name, "in%lu", inputs[i]);
        shape(j, name, 0, BIG, 0xCC);
        snprintf(name, sizeof name, "in%lu.8", inputs[i]);
        shape(j, name, 0, 8, 0);
        snprintf(name, sizeof name, "in%lu.1", inputs[i]);
        shape(j, name, 1, BIG, 0);
        snprintf(name, sizeof name, "in%lu.norl", inputs[i]);
        no_length(j, name, BIG);
    }
}

static LONG CALLBACK raised(EXCEPTION_POINTERS *e) {
    if (current && e->ExceptionRecord->ExceptionCode >= 0xC0000000u) {
        say(current, " exception %08lx", e->ExceptionRecord->ExceptionCode);
        ExitThread(1);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD WINAPI worker(void *p) {
    struct job *j = current = p;
    j->object = j->kind == THREAD_ ? GetCurrentThread() : GetCurrentProcess();
    j->kind == SYSTEM_EX ? class_of_ex(j) : class_of(j);
    return 0;
}

static void classes(enum kind kind, const char *name, ULONG count, void *fn) {
    if (!fn) {
        printf("observe missing %s\n", name);
        return;
    }
    static struct job *j;
    // Past the last class of the range too.
    const ULONG beyond[] = {0x100, 0x1000, 0x7FFFFFFF, 0x80000000u, 0xFFFFFFFFu};
    for (ULONG i = 0; i < count + 5; i++) {
        if (!j) j = VirtualAlloc(NULL, sizeof *j, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (j && !j->big) j->big = VirtualAlloc(NULL, BIG + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (!j || !j->big) {
            printf("observe %s-%s-%lu no memory\n", mode, name, i);
            return;
        }
        j->kind = kind;
        j->class_ = i < count ? i : beyond[i - count];
        j->len = 0;
        j->text[0] = 0;
        j->input = 0;
        HANDLE t = CreateThread(NULL, 0, worker, j, 0, NULL);
        int hung = WaitForSingleObject(t, 20000) != WAIT_OBJECT_0;
        printf("observe %s-%s-%lu%.*s%s\n", mode, name, j->class_, (int)j->len, j->text, hung ? " hang" : "");
        fflush(stdout);
        CloseHandle(t);
        if (hung) j = NULL;
    }
}

// ------------------------------------------------------------ pointers

/// What a pointer that cannot be written, or is misaligned, is worth, and
/// which check comes first.
static void pointers(void) {
    static _Alignas(16) unsigned char room[4096];
    unsigned char *ro = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY);
    unsigned char *none = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    unsigned char *kernel = (unsigned char *)(sizeof(void *) == 8 ? (ULONG_PTR)0xFFFF800000000000ull : (ULONG_PTR)0xFFFF0000u);
    const struct {
        const char *name;
        void *at;
    } places[] = {{"low", (void *)8}, {"odd", (void *)9}, {"readonly", ro}, {"reserved", none}, {"kernel", kernel}};
    // SystemBasicInformation, SystemProcessorInformation,
    // SystemPerformanceInformation, SystemProcessInformation,
    // SystemProcessorPerformanceInformation, one that is refused, the last.
    static const ULONG of_system[] = {0, 1, 2, 5, 8, 20, 255};
    // ProcessBasicInformation, ProcessDebugPort, ProcessImageFileName, one
    // that is refused.
    static const ULONG of_process[] = {0, 7, 27, 5};
    static const ULONG lengths[] = {0, 1, 8, 12, 44, 48, 64, 4096};
    for (unsigned c = 0; c < 11; c++) {
        int system = c < 7;
        ULONG class_ = system ? of_system[c] : of_process[c - 7];
        for (unsigned p = 0; p < 5; p++) {
            printf("observe %s-ptr-%s-%lu-%s buffer=", mode, system ? "sys" : "proc", class_, places[p].name);
            for (unsigned l = 0; l < 8; l++) {
                ULONG rl = UNSET;
                LONG s = system ? sys_(class_, places[p].at, lengths[l], &rl)
                                : proc_(GetCurrentProcess(), class_, places[p].at, lengths[l], &rl);
                printf("%s%lu:%08lx/%s", l ? "," : "", lengths[l], (ULONG)s, rl == UNSET ? "-" : "set");
            }
            printf(" rl=");
            for (unsigned l = 0; l < 8; l++) {
                memset(room, 0, sizeof room);
                LONG s = system ? sys_(class_, room, lengths[l], places[p].at)
                                : proc_(GetCurrentProcess(), class_, room, lengths[l], places[p].at);
                printf("%s%lu:%08lx/%s", l ? "," : "", lengths[l], (ULONG)s, written(room, sizeof room, 0) ? "set" : "-");
            }
            printf("\n");
        }
        // A return length at an odd address that can be written.
        printf("observe %s-ptr-%s-%lu-rl-odd", mode, system ? "sys" : "proc", class_);
        for (unsigned l = 0; l < 8; l++) {
            static _Alignas(16) unsigned char rl[16];
            memset(rl, 0xA5, sizeof rl);
            LONG s = system ? sys_(class_, room, lengths[l], (ULONG *)(void *)(rl + 1))
                            : proc_(GetCurrentProcess(), class_, room, lengths[l], (ULONG *)(void *)(rl + 1));
            printf(" %lu:%08lx/%s", lengths[l], (ULONG)s, written(rl, sizeof rl, 0xA5) ? "set" : "-");
        }
        printf("\n");
        fflush(stdout);
    }
}

// ------------------------------------------------------------ flush

static _Alignas(4096) unsigned char data_page[8192] = {1};

static void flush_case(const char *name, HANDLE process, void *base, SIZE_T size) {
    void *b = base;
    SIZE_T n = size;
    struct {
        ULONG_PTR status, information;
    } io = {0x12345678, 0x77};
    LONG s = flush_(process, &b, &n, &io);
    printf("observe %s-flush-%s %08lx base=%s%lld size=%llu->%llu io=", mode, name, (ULONG)s,
           (ULONG_PTR)b < (ULONG_PTR)base ? "-" : "+",
           (long long)((ULONG_PTR)b < (ULONG_PTR)base ? (ULONG_PTR)base - (ULONG_PTR)b : (ULONG_PTR)b - (ULONG_PTR)base),
           (unsigned long long)size, (unsigned long long)n);
    if (io.status == 0x12345678 && io.information == 0x77)
        printf("-\n");
    else
        printf("%08lx/%llu\n", (ULONG)io.status, (unsigned long long)io.information);
}

/// The sizes 0, 1, a page and more than the region, at its start and inside it.
static void flush_region(const char *name, void *at, SIZE_T size) {
    static const char *const sizes[] = {"0", "1", "page", "all", "more"};
    const SIZE_T n[] = {0, 1, 4096, size, size + 0x100000};
    char line[80];
    for (unsigned i = 0; i < 5; i++) {
        snprintf(line, sizeof line, "%s-%s", name, sizes[i]);
        flush_case(line, GetCurrentProcess(), at, n[i]);
        snprintf(line, sizeof line, "%s-inside-%s", name, sizes[i]);
        flush_case(line, GetCurrentProcess(), (char *)at + 0x123, n[i]);
    }
}

static void flushes(void) {
    if (!flush_) {
        printf("observe missing NtFlushVirtualMemory\n");
        return;
    }
    const SIZE_T size = 0x4000;
    char *p = VirtualAlloc(NULL, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    flush_region("private", p, size);
    p[0] = 1;
    flush_region("private-written", p, size);
    char *x = VirtualAlloc(NULL, size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    x[0] = 1;
    flush_region("private-exec", x, size);
    char *r = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_READWRITE);
    flush_region("reserved", r, size);
    char *f = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_READWRITE);
    VirtualFree(f, 0, MEM_RELEASE);
    flush_region("free", f, size);
    flush_region("stack", (void *)((ULONG_PTR)&size & ~(ULONG_PTR)4095), 4096);
    flush_region("heap", HeapAlloc(GetProcessHeap(), 0, 64), 64);

    HMODULE self = GetModuleHandleW(NULL), nt = GetModuleHandleW(L"ntdll.dll");
    flush_region("exe-headers", self, 4096);
    flush_region("exe-code", (void *)((ULONG_PTR)flushes & ~(ULONG_PTR)4095), 4096);
    flush_region("exe-data", data_page, 4096);
    data_page[1] = 2;
    flush_region("exe-data-written", data_page, 4096);
    DWORD old;
    if (VirtualProtect(data_page, 4096, PAGE_EXECUTE_READWRITE, &old)) flush_region("exe-data-exec", data_page, 4096);
    flush_region("ntdll-headers", nt, 4096);
    flush_region("ntdll-code", (void *)((ULONG_PTR)flush_ & ~(ULONG_PTR)4095), 4096);

    // A section of the paging file, mapped in each way, written and not.
    static const struct {
        const char *name;
        DWORD access;
    } views[] = {{"read", FILE_MAP_READ}, {"write", FILE_MAP_WRITE}, {"copy", FILE_MAP_COPY}};
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    HANDLE file = INVALID_HANDLE_VALUE;
    if (GetTempFileNameW(dir, L"ntc", 0, path))
        file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    for (int of_file = 0; of_file < 2; of_file++) {
        if (of_file && file == INVALID_HANDLE_VALUE) {
            printf("observe %s-flush-file not made\n", mode);
            break;
        }
        HANDLE s = CreateFileMappingW(of_file ? file : INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x4000, NULL);
        for (unsigned i = 0; i < 3; i++) {
            char line[40];
            char *v = MapViewOfFile(s, views[i].access, 0, 0, 0);
            if (!v) continue;
            snprintf(line, sizeof line, "%s-%s", of_file ? "file" : "section", views[i].name);
            flush_region(line, v, size);
            if (i) {
                v[0] = 1;
                snprintf(line, sizeof line, "%s-%s-written", of_file ? "file" : "section", views[i].name);
                flush_region(line, v, size);
            }
            UnmapViewOfFile(v);
        }
        CloseHandle(s);
    }
    // The program's own file, mapped as an image.
    WCHAR own[MAX_PATH];
    GetModuleFileNameW(NULL, own, MAX_PATH);
    HANDLE exe = CreateFileW(own, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE image = CreateFileMappingW(exe, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    void *v = image ? MapViewOfFile(image, FILE_MAP_READ, 0, 0, 0) : NULL;
    if (v) flush_region("image-view", v, 4096);

    // Handles and addresses.
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE limited = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    HANDLE operation = OpenProcess(PROCESS_VM_OPERATION, FALSE, GetCurrentProcessId());
    flush_case("handle-null", NULL, p, 4096);
    flush_case("handle-bad", (HANDLE)(ULONG_PTR)0x7FFFF0, p, 4096);
    flush_case("handle-event", event, p, 4096);
    flush_case("handle-limited", limited, p, 4096);
    flush_case("handle-operation", operation, p, 4096);
    flush_case("base-null", GetCurrentProcess(), NULL, 0);
    flush_case("base-null-page", GetCurrentProcess(), NULL, 4096);
    flush_case("base-low", GetCurrentProcess(), (void *)0x1000, 4096);
    flush_case("base-kernel", GetCurrentProcess(),
               (void *)(sizeof(void *) == 8 ? (ULONG_PTR)0xFFFF800000000000ull : (ULONG_PTR)0xFFFF0000u), 4096);
    flush_case("size-huge", GetCurrentProcess(), p, ~(SIZE_T)0);
    void *b = p;
    SIZE_T n = 4096;
    printf("observe %s-flush-io-null %08lx\n", mode, (ULONG)flush_(GetCurrentProcess(), &b, &n, NULL));
    ULONG_PTR io[2];
    printf("observe %s-flush-base-pointer-null %08lx\n", mode, (ULONG)flush_(GetCurrentProcess(), NULL, &n, io));
    printf("observe %s-flush-size-pointer-null %08lx\n", mode, (ULONG)flush_(GetCurrentProcess(), &b, NULL, io));
    fflush(stdout);
    if (file != INVALID_HANDLE_VALUE) CloseHandle(file);
}

// ------------------------------------------------------------ the token

static void token(void) {
    HANDLE t;
    DWORD n;
    TOKEN_ELEVATION e = {0};
    static union {
        TOKEN_MANDATORY_LABEL label;
        TOKEN_PRIVILEGES privileges;
        unsigned char room[4096];
    } u;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t)) return;
    GetTokenInformation(t, TokenElevation, &e, sizeof e, &n);
    printf("observe %s-token elevated=%lu", mode, e.TokenIsElevated);
    if (GetTokenInformation(t, TokenIntegrityLevel, &u, sizeof u, &n)) {
        PSID s = u.label.Label.Sid;
        printf(" integrity=%lu", *GetSidSubAuthority(s, (DWORD)(*GetSidSubAuthorityCount(s) - 1)));
    }
    if (GetTokenInformation(t, TokenPrivileges, &u, sizeof u, &n))
        for (DWORD i = 0; i < u.privileges.PrivilegeCount; i++)
            printf("%s%lu%s", i ? "," : " privileges=", u.privileges.Privileges[i].Luid.LowPart,
                   u.privileges.Privileges[i].Attributes & SE_PRIVILEGE_ENABLED ? "+" : "");
    printf("\n");
    CloseHandle(t);
}

/// This program again, with the token of a normal user.
static void as_user(void) {
    HANDLE t = NULL, r = NULL;
    PSID admins = NULL, medium = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t);
    ConvertStringSidToSidW(L"S-1-5-32-544", &admins);
    ConvertStringSidToSidW(L"S-1-16-8192", &medium);
    SID_AND_ATTRIBUTES deny = {admins, 0};
    if (!CreateRestrictedToken(t, DISABLE_MAX_PRIVILEGE, 1, &deny, 0, NULL, 0, NULL, &r)) {
        printf("observe user-child no token, error %lu\n", GetLastError());
        return;
    }
    TOKEN_MANDATORY_LABEL label = {{medium, SE_GROUP_INTEGRITY}};
    if (!SetTokenInformation(r, TokenIntegrityLevel, &label, sizeof label + GetLengthSid(medium)))
        printf("observe user-child no medium level, error %lu\n", GetLastError());
    // An elevated token gives what it makes to the administrators only: here to
    // the user, as a normal user's token does.
    static union {
        TOKEN_USER user;
        ACL acl;
        unsigned char room[1024];
    } user, dacl;
    DWORD n;
    if (GetTokenInformation(t, TokenUser, &user, sizeof user, &n) &&
        InitializeAcl(&dacl.acl, sizeof dacl, ACL_REVISION) &&
        AddAccessAllowedAce(&dacl.acl, ACL_REVISION, GENERIC_ALL, user.user.User.Sid)) {
        TOKEN_DEFAULT_DACL d = {&dacl.acl};
        if (!SetTokenInformation(r, TokenDefaultDacl, &d, sizeof d))
            printf("observe user-child no default DACL, error %lu\n", GetLastError());
    }
    WCHAR own[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameW(NULL, own, MAX_PATH);
    _snwprintf(line, MAX_PATH + 16, L"\"%s\" user", own);
    STARTUPINFOW si = {.cb = sizeof si, .dwFlags = STARTF_USESTDHANDLES};
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    SetHandleInformation(si.hStdError, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    PROCESS_INFORMATION pi;
    fflush(stdout);
    if (!CreateProcessAsUserW(r, own, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("observe user-child not started, error %lu\n", GetLastError());
        return;
    }
    DWORD code = 0;
    if (WaitForSingleObject(pi.hProcess, 400000) != WAIT_OBJECT_0) TerminateProcess(pi.hProcess, 99);
    WaitForSingleObject(pi.hProcess, 5000);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("observe user-child exit %lu\n", code);
}

int main(int argc, char **argv) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    sys_ = (sys_fn)(void *)GetProcAddress(nt, "NtQuerySystemInformation");
    sysex_ = (sysex_fn)(void *)GetProcAddress(nt, "NtQuerySystemInformationEx");
    proc_ = (obj_fn)(void *)GetProcAddress(nt, "NtQueryInformationProcess");
    thread_ = (obj_fn)(void *)GetProcAddress(nt, "NtQueryInformationThread");
    flush_ = (flush_fn)(void *)GetProcAddress(nt, "NtFlushVirtualMemory");
    int child = argc > 1 && !strcmp(argv[1], "user");
    if (child) mode = "user";
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    AddVectoredExceptionHandler(1, raised);
    token();
    // The short families first: a class that ends the process costs the least.
    flushes();
    pointers();
    classes(PROCESS, "proc", 128, (void *)proc_);
    classes(THREAD_, "thread", 64, (void *)thread_);
    classes(SYSTEM, "sys", 256, (void *)sys_);
    classes(SYSTEM_EX, "sysex", 256, (void *)sysex_);
    if (!child) as_user();
    printf("observe %s-end\n", mode);
    fflush(stdout);
    // A thread that hangs does not keep the process.
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
