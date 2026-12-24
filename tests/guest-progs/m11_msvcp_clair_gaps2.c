// level: crt
//
// M11 (D911): the second list of msvcp140 names Clair Obscur: Expedition 33
// imports (libxess.dll, libxess_fg.dll, OVRLipSync.dll and the game's other
// DLLs), found by name in msvcp140.dll at run time (a missing export is a
// FAIL line, not a load failure) and called with the Microsoft x64
// convention: `this` first, then the hidden result pointer, then the
// arguments.
//
//   ppl.*     Concurrency: _Schedule_chore and _Release_chore on the thread
//             pool, task_continuation_context, _ContextCallback's
//             _CallInContext, _Capture and _Reset, the _TaskEventLogger
//             events, _ExceptionHolder::ReportUnhandledError,
//             platform::GetCurrentThreadId, and _ReportUnobservedException
//             (in a child process, which it must end with a fast fail)
//   math.*    _Exp, _Cosh, _Sinh, _Dtest and their float forms
//   ios.*     basic_ios(streambuf *), rdbuf(streambuf *), copyfmt,
//             ios_base::Init
//   loc.*     _Locimp::_Addfac, ctype<char>::widen, codecvt<wchar_t>'s
//             _Getcat and out
//   th.*      _Mtx_init/_Mtx_destroy, _Cnd_init/_Cnd_destroy, _Thrd_start,
//             _Thrd_hardware_concurrency
//   x.*       _Xoverflow_error
//
// A thrown exception is seen by a vectored handler on a worker thread,
// which records it and ends the thread. "check" lines are the C++
// standard's rules and the STL's protocols (D911); "observe" lines print
// what D911 marks inferred. No native run yet.
//
// m11_wow64_msvcp_clair_gaps2.c builds it for x86 (D1176): msvcp_call.h
// makes the calls there.
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <stdint.h>
#include <math.h>
#include <errno.h>

#include "msvcp_call.h"

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static HMODULE msvcp, ucrt;
static void *(*c_malloc)(size_t);
static void (*c_free)(void *);

static void *need(const char *name) {
    void *f = msvcp ? msvcp_find(msvcp, name) : NULL;
    if (!f) {
        printf("FAIL missing %s\n", name);
        failures++;
    }
    return f;
}

typedef u64 (*Fn0)(void);
typedef u64 (*Fn1)(void *);
typedef u64 (*Fn2)(void *, u64);
typedef u64 (*Fn3)(void *, u64, u64);
typedef u64 (*Fn8)(void *, u64, u64, u64, u64, u64, u64, u64);

#define SB "?$basic_streambuf@DU?$char_traits@D@std@@@std@@"
#define IOS "?$basic_ios@DU?$char_traits@D@std@@@std@@"
#define CVTW "?$codecvt@_WDU_Mbstatet@@@std@@"
#define CTX "_ContextCallback@details@Concurrency@@"
#define LOG "_TaskEventLogger@details@Concurrency@@"

// ------------------------------------------------------------ exceptions seen on a worker thread

static DWORD watched;
static int seen;
static char seen_type[64], seen_what[256];

static LONG CALLBACK veh(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (GetCurrentThreadId() != watched || r->ExceptionCode != 0xE06D7363 || r->NumberParameters != CXX_PARAMETERS)
        return EXCEPTION_CONTINUE_SEARCH;
    seen = 1;
    word object = r->ExceptionInformation[1];
    snprintf(seen_type, sizeof seen_type, "%s",
             thrown_type_name(r->ExceptionInformation[2], r->ExceptionInformation[3]));
    word *vt = *(word **)object;
    snprintf(seen_what, sizeof seen_what, "%s", (const char *)((Fn1)VF(vt[1], "ptr()"))((void *)object));
    leave_thread(e->ContextRecord);
    return EXCEPTION_CONTINUE_EXECUTION;
}

typedef void (*Job)(void *);
static Job job_fn;
static void *job_arg;

static DWORD WINAPI job_thread(void *unused) {
    (void)unused;
    watched = GetCurrentThreadId();
    job_fn(job_arg);
    return 7;
}

// Run `f(arg)` on a worker; 1 if it threw (and the handler saw it).
static int throws(Job f, void *arg) {
    seen = 0;
    seen_type[0] = seen_what[0] = 0;
    job_fn = f;
    job_arg = arg;
    HANDLE t = CreateThread(NULL, 0, job_thread, NULL, 0, NULL);
    if (!t)
        return 0;
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    watched = 0;
    return seen;
}

// ------------------------------------------------------------ ppl: chores

typedef struct {
    void *work;
    void (*callback)(void *);
    void *data;
} Chore;

typedef struct {
    HANDLE done;
    volatile LONG runs;
    DWORD thread;
    void *data_seen;
} ChoreState;

static void chore_cb(void *data) {
    ChoreState *s = data;
    s->thread = GetCurrentThreadId();
    s->data_seen = data;
    InterlockedIncrement(&s->runs);
    SetEvent(s->done);
}

// ------------------------------------------------------------ ppl: a std::function<void()>

typedef struct {
    word storage[AT(7, 9)];
    void *impl;
} Function;

typedef struct {
    void *const *vt;
} FuncBase;

static int fn_calls, fn_deletes, fn_delete_arg = -1;
static void *fn_called_on;

static void MEMBER fn_unused(void *self) {
    (void)self;
    printf("FAIL ppl.function.unexpected-slot\n");
    failures++;
}
static void MEMBER fn_do_call(void *self) {
    fn_calls++;
    fn_called_on = self;
}
static void MEMBER fn_delete(void *self, unsigned char heap) {
    (void)self;
    fn_deletes++;
    fn_delete_arg = heap;
}

static void *const fn_vtable[6] = {(void *)fn_unused, (void *)fn_unused, (void *)fn_do_call,
                                    (void *)fn_unused, (void *)fn_delete, (void *)fn_unused};

// The callee empties the function it was given. On x86 that is its own
// argument on the stack, whose bytes mean nothing once it returns.
#define EMPTIED(f) (sizeof(void *) == 4 || (f).impl == NULL)

static Fn3 call_in_context;

static void job_call_empty(void *f) {
    char ctx[16] = {0};
    call_in_context(ctx, P(f), 0);
}

static void ppl(void) {
    Fn1 schedule = need("?_Schedule_chore@details@Concurrency@@YAHPEAU_Threadpool_chore@12@@Z");
    Fn1 release = need("?_Release_chore@details@Concurrency@@YAXPEAU_Threadpool_chore@12@@Z");
    Fn1 tcc_ctor = need("??0task_continuation_context@Concurrency@@AEAA@XZ");
    call_in_context = need("?_CallInContext@" CTX "QEBAXV?$function@$$A6AXXZ@std@@_N@Z");
    Fn1 capture = need("?_Capture@" CTX "AEAAXXZ");
    Fn1 reset = need("?_Reset@" CTX "AEAAXXZ");
    Fn0 thread_id = need("?GetCurrentThreadId@platform@details@Concurrency@@YAJXZ");
    Fn1 report_unhandled = need("?ReportUnhandledError@_ExceptionHolder@details@Concurrency@@AEAAXXZ");
    Fn2 log_schedule = need("?_LogScheduleTask@" LOG "QEAAX_N@Z");
    const char *log_names[] = {
        "?_LogCancelTask@" LOG "QEAAXXZ",           "?_LogTaskCompleted@" LOG "QEAAXXZ",
        "?_LogTaskExecutionCompleted@" LOG "QEAAXXZ", "?_LogWorkItemCompleted@" LOG "QEAAXXZ",
        "?_LogWorkItemStarted@" LOG "QEAAXXZ",
    };
    Fn1 logs[5];
    for (int i = 0; i < 5; i++)
        logs[i] = need(log_names[i]);
    if (!schedule || !release || !tcc_ctor || !call_in_context || !capture || !reset || !thread_id ||
        !report_unhandled || !log_schedule || !logs[0] || !logs[1] || !logs[2] || !logs[3] || !logs[4])
        return;

    // A chore: its callback runs once, on a pool thread, with its data.
    ChoreState st = {CreateEventA(NULL, TRUE, FALSE, NULL), 0, 0, NULL};
    Chore c = {NULL, chore_cb, &st};
    int r = (int)schedule(&c);
    check(r == 0 && c.work != NULL, "ppl.chore.scheduled");
    check(WaitForSingleObject(st.done, 10000) == WAIT_OBJECT_0, "ppl.chore.ran");
    Sleep(50);
    check(st.runs == 1 && st.data_seen == &st, "ppl.chore.once-with-its-data");
    check(st.thread != 0 && st.thread != GetCurrentThreadId(), "ppl.chore.on-another-thread");
    check(c.callback == chore_cb && c.data == &st, "ppl.chore.callback-and-data-kept");
    release(&c);
    check(c.work == NULL, "ppl.chore.release-clears-work");
    release(&c);
    check(c.work == NULL, "ppl.chore.release-without-work");

    // Several chores at once all run.
    enum { N = 8 };
    ChoreState many[N];
    Chore cs[N];
    int all = 1;
    for (int i = 0; i < N; i++) {
        many[i] = (ChoreState){CreateEventA(NULL, TRUE, FALSE, NULL), 0, 0, NULL};
        cs[i] = (Chore){NULL, chore_cb, &many[i]};
        all &= schedule(&cs[i]) == 0;
    }
    for (int i = 0; i < N; i++)
        all &= WaitForSingleObject(many[i].done, 10000) == WAIT_OBJECT_0;
    Sleep(50);
    for (int i = 0; i < N; i++) {
        all &= many[i].runs == 1;
        release(&cs[i]);
        CloseHandle(many[i].done);
    }
    check(all, "ppl.chore.eight-at-once");
    CloseHandle(st.done);

    // task_continuation_context(): no context, not inline.
    unsigned char ctx[16];
    memset(ctx, 0xAA, sizeof ctx);
    check(tcc_ctor(ctx) == P(ctx), "ppl.context.ctor-returns-this");
    word cb;
    memcpy(&cb, ctx, sizeof cb);
    check(cb == 0 && ctx[sizeof cb] == 0, "ppl.context.no-context-not-inline");
    capture(ctx);
    memcpy(&cb, ctx, sizeof cb);
    check(cb == 0 && ctx[sizeof cb] == 0, "ppl.context.capture-keeps-no-context");
    reset(ctx);
    memcpy(&cb, ctx, sizeof cb);
    check(cb == 0, "ppl.context.reset");

    // _CallInContext: a callable stored in the function's own storage
    // (destroyed in place, _Delete_this(false)) ...
    Function f;
    memset(&f, 0, sizeof f);
    f.storage[0] = (word)fn_vtable;
    f.impl = &f;
    call_in_context(ctx, P(&f), 1);
    check(fn_calls == 1 && fn_called_on == CLASS_ARG(&f), "ppl.call-in-context.calls-local");
    check(fn_deletes == 1 && fn_delete_arg == 0 && EMPTIED(f), "ppl.call-in-context.destroys-local");
    // ... and one on the heap (_Delete_this(true)).
    FuncBase *heap = c_malloc(sizeof *heap);
    heap->vt = fn_vtable;
    memset(&f, 0, sizeof f);
    f.impl = heap;
    call_in_context(ctx, P(&f), 0);
    check(fn_calls == 2 && fn_called_on == heap, "ppl.call-in-context.calls-heap");
    check(fn_deletes == 2 && fn_delete_arg == 1 && EMPTIED(f), "ppl.call-in-context.destroys-heap");
    c_free(heap);
    // An empty function throws bad_function_call.
    memset(&f, 0, sizeof f);
    check(throws(job_call_empty, &f) && strcmp(seen_type, ".?AVbad_function_call@std@@") == 0,
          "ppl.call-in-context.empty-throws");

    // The event logger and ReportUnhandledError leave their object alone.
    unsigned char obj[32], copy[32];
    memset(obj, 0x5A, sizeof obj);
    memcpy(copy, obj, sizeof obj);
    log_schedule(obj, 1);
    log_schedule(obj, 0);
    for (int i = 0; i < 5; i++)
        logs[i](obj);
    report_unhandled(obj);
    check(memcmp(obj, copy, sizeof obj) == 0, "ppl.logger-and-report-leave-the-object");

    check((DWORD)thread_id() == GetCurrentThreadId(), "ppl.platform.thread-id");
}

// _ReportUnobservedException in a child: it must end the process with a
// fast fail (STATUS_STACK_BUFFER_OVERRUN).
static void unobserved_child(void) {
    char self[MAX_PATH], cmd[MAX_PATH + 32];
    DWORD n = GetModuleFileNameA(NULL, self, MAX_PATH);
    if (!n || n >= MAX_PATH) {
        check(0, "ppl.unobserved.self");
        return;
    }
    snprintf(cmd, sizeof cmd, "\"%s\" unobserved", self);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(self, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        check(0, "ppl.unobserved.child-started");
        return;
    }
    DWORD code = 0;
    int waited = WaitForSingleObject(pi.hProcess, 20000) == WAIT_OBJECT_0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    check(waited && code == 0xC0000409, "ppl.unobserved.fast-fails");
}

// ------------------------------------------------------------ math

static int close_to(double a, double b) {
    if (a == b)
        return 1;
    double d = fabs(a - b), m = fabs(b);
    return d <= m * 1e-15;
}

static int close_tof(float a, float b) {
    if (a == b)
        return 1;
    return fabsf(a - b) <= fabsf(b) * 2.5e-7f;
}

static int *(*c_errno)(void);

static void math(void) {
    short (*exp_)(double *, double, short) = need("_Exp");
    short (*fexp)(float *, float, short) = need("_FExp");
    double (*cosh_)(double, double) = need("_Cosh");
    float (*fcosh)(float, float) = need("_FCosh");
    double (*sinh_)(double, double) = need("_Sinh");
    float (*fsinh)(float, float) = need("_FSinh");
    short (*dtest)(double *) = need("_Dtest");
    short (*fdtest)(float *) = need("_FDtest");
    if (!exp_ || !fexp || !cosh_ || !fcosh || !sinh_ || !fsinh || !dtest || !fdtest || !c_errno)
        return;

    double x = 1.0;
    short code = exp_(&x, 1.0, 0);
    check(code == -1 && close_to(x, 2.718281828459045), "math.exp.e");
    x = 0.0;
    code = exp_(&x, 3.0, -1);
    check(code == -1 && x == 1.5, "math.exp.eoff");
    x = 1000.0;
    code = exp_(&x, 1e-300, 0);
    check(code == -1 && close_to(x, 1.9700711140170469e134), "math.exp.big-x-small-y");
    x = -5.0;
    code = exp_(&x, -2.0, 3);
    check(code == -1 && close_to(x, -0.10780715198536747), "math.exp.negative");
    x = 2000.0;
    code = exp_(&x, 1.0, 0);
    check(code == 1 && isinf(x) && x > 0, "math.exp.overflow");
    x = 800.0;
    code = exp_(&x, -1.0, 0);
    check(code == 1 && isinf(x) && x < 0, "math.exp.overflow-negative");
    x = -2000.0;
    code = exp_(&x, 1.0, 0);
    check(code == 0 && x == 0.0, "math.exp.underflow");
    x = 5.0;
    code = exp_(&x, 0.0, 0);
    check(code == 0 && x == 0.0, "math.exp.zero-y");
    x = -744.0; /* e^-744 is subnormal */
    code = exp_(&x, 1.0, 0);
    check(code == -1 && x > 0 && x < 2.3e-308, "math.exp.subnormal-is-normal-code");

    float fx = 1.0f;
    code = fexp(&fx, 1.0f, 0);
    check(code == -1 && close_tof(fx, 2.7182817f), "math.fexp.e");
    fx = 100.0f;
    code = fexp(&fx, 1.0f, 0);
    check(code == 1 && isinf(fx), "math.fexp.overflow");
    fx = -200.0f;
    code = fexp(&fx, 1.0f, 0);
    check(code == 0 && fx == 0.0f, "math.fexp.underflow");

    check(close_to(cosh_(1.0, 1.0), 1.5430806348152437), "math.cosh.one");
    check(close_to(cosh_(-3.0, 0.5), 5.033830997888883), "math.cosh.even");
    check(cosh_(0.0, 0.25) == 0.25, "math.cosh.zero-x");
    check(cosh_(5.0, 0.0) == 0.0, "math.cosh.zero-y");
    check(isnan(cosh_(NAN, 1.0)), "math.cosh.nan");
    check(isinf(cosh_(-INFINITY, 1.0)) && cosh_(-INFINITY, 1.0) < 0, "math.cosh.infinite-x-back");
    check(close_to(cosh_(1000.0, 1e-300), 9.850355570085234e133), "math.cosh.big-x-small-y");
    *c_errno() = 0;
    double v = cosh_(800.0, 1.0);
    check(isinf(v) && *c_errno() == ERANGE, "math.cosh.overflow-erange");
    *c_errno() = 0;
    check(close_to(cosh_(20.0, 1.0), 242582597.70489514) && *c_errno() == 0, "math.cosh.big-branch");

    check(close_to(sinh_(0.5, 1.0), 0.5210953054937474), "math.sinh.half");
    check(close_to(sinh_(-2.0, 1.0), -3.6268604078470186), "math.sinh.odd");
    check(sinh_(1e-10, 0.5) == 5e-11, "math.sinh.tiny");
    check(close_to(sinh_(20.0, -0.5), -121291298.85244757), "math.sinh.big");
    double sz = sinh_(-0.0, 1.0);
    check(sz == 0.0 && signbit(sz), "math.sinh.zero-x");
    double si = sinh_(-INFINITY, 0.0);
    check(si == 0.0 && signbit(si), "math.sinh.infinite-x-zero-y");
    check(isinf(sinh_(INFINITY, 0.5)), "math.sinh.infinite-x");
    double sy = sinh_(-3.0, 0.0);
    check(sy == 0.0 && signbit(sy), "math.sinh.zero-y-sign");
    *c_errno() = 0;
    v = sinh_(-800.0, 1.0);
    check(isinf(v) && v < 0 && *c_errno() == ERANGE, "math.sinh.overflow-erange");

    check(close_tof(fcosh(1.0f, 1.0f), 1.5430807f), "math.fcosh.one");
    check(close_tof(fsinh(0.5f, 1.0f), 0.52109528f), "math.fsinh.half");
    check(close_tof(fsinh(-10.0f, 1.0f), -11013.233f), "math.fsinh.big");
    *c_errno() = 0;
    float fv = fcosh(100.0f, 1.0f);
    check(isinf(fv) && *c_errno() == ERANGE, "math.fcosh.overflow-erange");

    double d[5] = {NAN, INFINITY, 0.0, 1.0, 4.9e-324};
    short want[5] = {2, 1, 0, -1, -2};
    int ok = 1;
    for (int i = 0; i < 5; i++)
        ok &= dtest(&d[i]) == want[i];
    check(ok, "math.dtest");
    float f[5] = {NAN, -INFINITY, -0.0f, 3.0f, 1e-45f};
    ok = 1;
    for (int i = 0; i < 5; i++)
        ok &= fdtest(&f[i]) == want[i];
    check(ok, "math.fdtest");
}

// ------------------------------------------------------------ ios

static Fn1 sb_ctor, sb_dtor, rdstate;

typedef struct {
    word next;
    int index, lo;
    word vp;
} Iosarray;

typedef struct {
    word next;
    int index;
    word pfn;
} Fnarray;

// basic_ios<char>: ios_base, 8-aligned, then the buffer, the tie and the fill.
typedef struct {
    word vt;
    _Alignas(8) word stdstr;
    int state, except, fmtfl;
    long long prec, wide;
    word arr, calls, loc;
    _Alignas(8) word rdbuf;
    word tie;
    char fill;
} Ios;
_Static_assert(sizeof(Ios) == AT(0x60, 0x48), "basic_ios");

static int events[8], event_count;
static void ios_callback(int event, void *ios, int index) {
    (void)ios;
    if (event_count < 8)
        events[event_count++] = event * 100 + index;
}

static Fn2 copyfmt;
static void job_copyfmt(void *pair) {
    void **p = pair;
    copyfmt(p[0], P(p[1]));
}

static void ios(void) {
    Fn2 ctor_sb = need("??0" IOS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z");
    Fn1 ios_dtor = need("??1" IOS "UEAA@XZ");
    Fn2 rdbuf_set = need("?rdbuf@" IOS "QEAAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@PEAV32@@Z");
    copyfmt = need("?copyfmt@" IOS "QEAAAEAV12@AEBV12@@Z");
    Fn1 init_ctor = need("??0Init@ios_base@std@@QEAA@XZ");
    Fn1 init_dtor = need("??1Init@ios_base@std@@QEAA@XZ");
    if (!ctor_sb || !ios_dtor || !rdbuf_set || !copyfmt || !init_ctor || !init_dtor || !sb_ctor || !sb_dtor ||
        !rdstate)
        return;

    word sb[AT(13, 14)];
    Ios a, b;
    sb_ctor(sb);
    check(ctor_sb(&a, P(sb)) == P(&a), "ios.ctor-sb.returns-this");
    check(a.rdbuf == P(sb) && rdstate(&a) == 0, "ios.ctor-sb.buffer-and-good");
    check(a.fmtfl == 0x201 && a.prec == 6 && a.wide == 0 && a.tie == 0 && a.fill == ' ',
          "ios.ctor-sb.defaults");
    ctor_sb(&b, 0);
    check(b.rdbuf == 0 && rdstate(&b) == 4, "ios.ctor-sb.null-is-bad");

    check(rdbuf_set(&a, 0) == P(sb) && rdstate(&a) == 4, "ios.rdbuf.null-sets-badbit");
    check(rdbuf_set(&a, P(sb)) == 0 && rdstate(&a) == 0 && a.rdbuf == P(sb), "ios.rdbuf.set-clears");

    // copyfmt: b takes a's format, its nonzero iword/pword entries and
    // its callbacks; b's own callbacks see erase_event first.
    a.fmtfl = 0x4000 | 0x800;
    a.prec = 9;
    a.wide = 12;
    a.tie = 0x1234;
    a.fill = '*';
    Iosarray *n1 = c_malloc(sizeof *n1), *n2 = c_malloc(sizeof *n2);
    *n2 = (Iosarray){0, 3, 0, 0};
    *n1 = (Iosarray){(word)n2, 5, 77, 0xBEEF};
    a.arr = P(n1);
    Fnarray *cb = c_malloc(sizeof *cb);
    *cb = (Fnarray){0, 11, (word)ios_callback};
    a.calls = P(cb);
    Fnarray *bcb = c_malloc(sizeof *bcb);
    *bcb = (Fnarray){0, 22, (word)ios_callback};
    b.calls = P(bcb);
    event_count = 0;
    check(copyfmt(&b, P(&a)) == P(&b), "ios.copyfmt.returns-this");
    check(b.fmtfl == (0x4000 | 0x800) && b.prec == 9 && b.wide == 12 && b.tie == 0x1234 && b.fill == '*',
          "ios.copyfmt.format-tie-fill");
    Iosarray *bn = (Iosarray *)(uintptr_t)b.arr;
    check(bn && bn != n1 && bn->index == 5 && bn->lo == 77 && bn->vp == 0xBEEF && bn->next == 0,
          "ios.copyfmt.nonzero-words-only");
    Fnarray *bf = (Fnarray *)(uintptr_t)b.calls;
    check(bf && bf != cb && bf->index == 11 && bf->pfn == P(ios_callback) && bf->next == 0, "ios.copyfmt.callbacks");
    check(event_count == 2 && events[0] == 22 && events[1] == 211, "ios.copyfmt.erase-then-copyfmt-events");
    check(rdstate(&b) == 4, "ios.copyfmt.state-kept");
    event_count = 0;
    check(copyfmt(&b, P(&b)) == P(&b) && event_count == 0, "ios.copyfmt.self");
    // The exception mask comes last and may throw.
    b.except = 0;
    a.except = 4;
    void *pair[2] = {&b, &a};
    check(throws(job_copyfmt, pair) && strcmp(seen_type, ".?AVfailure@ios_base@std@@") == 0,
          "ios.copyfmt.exceptions-throw");
    check(b.except == 4, "ios.copyfmt.exception-mask");
    a.except = 0;
    b.except = 0;
    b.arr = b.calls = 0;
    ios_dtor(&b);
    a.calls = 0;
    ios_dtor(&a);

    // ios_base::Init: constructions and destructions nest.
    char i1[8], i2[8];
    check(init_ctor(i1) == P(i1) && init_ctor(i2) == P(i2), "ios.init.ctor-returns-this");
    init_dtor(i2);
    init_dtor(i1);
    check(1, "ios.init.dtor");
    sb_dtor(sb);
}

// ------------------------------------------------------------ locale

static Fn0 classic;
static u64 widen_seen;
static word MEMBER my_widen(void *self, word c) {
    (void)self;
    widen_seen = c & 0xFF;
    return (c + 1) & 0xFF;
}

static void loc(void) {
    Fn1 new_locimp = need("?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z");
    Fn3 addfac = need("?_Addfac@_Locimp@locale@std@@AEAAXPEAVfacet@23@_K@Z");
    Fn2 facet_ctor = need("??0facet@locale@std@@IEAA@_K@Z");
    Fn2 widen = need("?widen@?$ctype@D@std@@QEBADD@Z");
    Fn2 ctype_getcat = need("?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    word *ctype_vt = need("??_7?$ctype@D@std@@6B@");
    Fn2 getcat_w = need("?_Getcat@" CVTW "SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    Fn8 out_w = need("?out@" CVTW "QEBAHAEAU_Mbstatet@@PEB_W1AEAPEB_WPEAD3AEAPEAD@Z");
    if (!new_locimp || !addfac || !facet_ctor || !widen || !ctype_getcat || !ctype_vt || !getcat_w || !out_w ||
        !classic)
        return;
    void *classic_imp = *(void **)((char *)(uintptr_t)classic() + AT(8, 4));

    // _Addfac: the vector grows to hold the id; the facet gains a reference.
    word *imp = (word *)(uintptr_t)new_locimp(classic_imp);
    word *fac = c_malloc(16);
    facet_ctor(fac, 0);
    addfac(imp, P(fac), 50);
    word *vec = (word *)(uintptr_t)imp[2];
    check(imp[3] >= 51 && vec[50] == P(fac) && (unsigned)fac[1] == 1, "loc.addfac");

    // ctype<char>::widen calls do_widen through the vftable.
    word *ct = NULL;
    check(ctype_getcat(&ct, P(classic())) == 2 && ct, "loc.ctype-getcat");
    if (ct) {
        check((char)widen(ct, 'q') == 'q', "loc.widen.classic");
        word vt[11];
        memcpy(vt, ctype_vt, sizeof vt);
        vt[8] = (word)my_widen;
        word saved = ct[0];
        ct[0] = (word)vt;
        check((char)widen(ct, 'a') == 'b' && widen_seen == 'a', "loc.widen.through-do-widen");
        ct[0] = saved;
    }

    // codecvt<wchar_t>::_Getcat for the classic locale, then out.
    word *cv = NULL;
    check(getcat_w(&cv, P(classic())) == 2 && cv && (unsigned)cv[1] == 0, "loc.codecvt-w.getcat-new");
    word *keep = cv;
    getcat_w(&cv, P(classic()));
    check(cv == keep, "loc.codecvt-w.getcat-keeps");
    if (cv) {
        wchar_t src[] = L"hi\x00e9!";
        char dst[8] = {0};
        const wchar_t *mid1 = NULL;
        char *mid2 = NULL;
        u64 state[2] = {0, 0};
        int r = (int)out_w(cv, P(state), P(src), P(src + 4), P(&mid1), P(dst), P(dst + 8), P(&mid2));
        check(r == 0 && mid1 == src + 4 && mid2 == dst + 4 && memcmp(dst, "hi\xe9!", 4) == 0, "loc.codecvt-w.out");
        r = (int)out_w(cv, P(state), P(src), P(src + 4), P(&mid1), P(dst), P(dst + 2), P(&mid2));
        check(r == 0 && mid1 == src + 2 && mid2 == dst + 2, "loc.codecvt-w.out-room-for-two");
    }
}

// ------------------------------------------------------------ threads

static volatile LONG thread_ran;
static DWORD thread_seen;
static unsigned __stdcall thread_fn(void *arg) {
    thread_seen = GetCurrentThreadId();
    InterlockedExchange(&thread_ran, (LONG)(intptr_t)arg);
    return 33;
}

static void threads(void) {
    int (*mtx_init)(void **, int) = need("_Mtx_init");
    void (*mtx_destroy)(void *) = need("_Mtx_destroy");
    int (*mtx_lock)(void *) = need("_Mtx_lock");
    int (*mtx_unlock)(void *) = need("_Mtx_unlock");
    int (*cnd_init)(void **) = need("_Cnd_init");
    void (*cnd_destroy)(void *) = need("_Cnd_destroy");
    int (*cnd_signal)(void *) = need("_Cnd_signal");
    int (*thrd_start)(void *, void *, void *) = need("_Thrd_start");
    // _Thrd_t is by value: a reference to a copy on x64, 8 bytes on x86.
    typedef struct {
        HANDLE h;
        unsigned id;
    } Thrd;
    int (*thrd_join)(Thrd, int *) = need("_Thrd_join");
    unsigned (*hw)(void) = need("_Thrd_hardware_concurrency");
    if (!mtx_init || !mtx_destroy || !mtx_lock || !mtx_unlock || !cnd_init || !cnd_destroy || !cnd_signal ||
        !thrd_start || !thrd_join || !hw)
        return;

    void *m = (void *)1;
    check(mtx_init(&m, 0x100) == 0 && m != NULL, "th.mtx-init");
    if (m) {
        check(((int *)m)[0] == 0x100 && ((int *)m)[AT(18, 10)] == -1 && ((int *)m)[AT(19, 11)] == 0, "th.mtx-init.type-and-free");
        check(mtx_lock(m) == 0 && mtx_lock(m) == 0 && ((int *)m)[AT(19, 11)] == 2, "th.mtx-init.recursive-lock");
        mtx_unlock(m);
        mtx_unlock(m);
        mtx_destroy(m);
    }
    mtx_destroy(NULL);
    check(1, "th.mtx-destroy-null");

    void *c = (void *)1;
    check(cnd_init(&c) == 0 && c != NULL && ((word *)c)[1] == 0, "th.cnd-init");
    if (c) {
        check(cnd_signal(c) == 0, "th.cnd-init.signal");
        cnd_destroy(c);
    }
    cnd_destroy(NULL);
    check(1, "th.cnd-destroy-null");

    Thrd t = {0, 0};
    check(thrd_start(&t, (void *)thread_fn, (void *)(intptr_t)5) == 0 && t.h != NULL, "th.thrd-start");
    int res = 0;
    unsigned id = t.id;
    check(t.h && thrd_join(t, &res) == 0 && res == 33 && thread_ran == 5, "th.thrd-start.runs-and-joins");
    check(id != 0 && id == thread_seen, "th.thrd-start.id");

    unsigned n = hw();
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    check(n > 0, "th.hardware-concurrency.positive");
    printf("observe th.hardware-concurrency.matches-system-info %s\n", n == si.dwNumberOfProcessors ? "yes" : "no");
}

// ------------------------------------------------------------ thrown errors

static void (*x_overflow)(const char *);
static void job_overflow(void *msg) {
    x_overflow(msg);
}

static void thrown_errors(void) {
    x_overflow = need("?_Xoverflow_error@std@@YAXPEBD@Z");
    if (!x_overflow)
        return;
    check(throws(job_overflow, "too big") && strcmp(seen_type, ".?AVoverflow_error@std@@") == 0 &&
              strcmp(seen_what, "too big") == 0,
          "x.overflow-error");
}

int main(int argc, char **argv) {
    msvcp = LoadLibraryA("msvcp140.dll");
    ucrt = LoadLibraryA("ucrtbase.dll");
    if (argc > 1 && strcmp(argv[1], "unobserved") == 0) {
        void (*report)(void) = msvcp ? (void (*)(void))GetProcAddress(msvcp, "?_ReportUnobservedException@details@Concurrency@@YAXXZ") : NULL;
        if (report)
            report();
        return 3;
    }
    check(msvcp != NULL && ucrt != NULL, "msvcp140.load");
    c_errno = ucrt ? (int *(*)(void))GetProcAddress(ucrt, "_errno") : NULL;
    c_malloc = ucrt ? (void *(*)(size_t))GetProcAddress(ucrt, "malloc") : NULL;
    c_free = ucrt ? (void (*)(void *))GetProcAddress(ucrt, "free") : NULL;
    if (!c_errno || !c_malloc || !c_free) {
        printf("FAIL ucrtbase\n");
        return 1;
    }
    AddVectoredExceptionHandler(1, veh);
    classic = (Fn0)need("?classic@locale@std@@SAAEBV12@XZ");
    sb_ctor = need("??0" SB "IEAA@XZ");
    sb_dtor = need("??1" SB "UEAA@XZ");
    rdstate = need("?rdstate@ios_base@std@@QEBAHXZ");
    ppl();
    unobserved_child();
    math();
    ios();
    loc();
    threads();
    thrown_errors();
    failures += msvcp_bad_pops;
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
