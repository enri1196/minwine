// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 OS-mode twins, second probe (after run r1 of m11_os_twins_probe.c,
// D888, D889, D890): an observation-only probe of what r1 left open. No
// verdict and no golden: every line is "observe <family>-<name> <values>"
// and the program exits 0. ucrtbase is loaded by name and every function is
// resolved at run time ("observe missing <name>" where it is absent, and the
// lines that need it are skipped). Pointers, pids and paths are never
// printed, only compared ("same", "other", "yes", "no").
//
// Native safety: the first family replaces both invalid-parameter handlers
// with counting handlers that return, so no default handler (and no fast
// fail) runs in this process. Nothing in this process calls exit, abort,
// terminate or raise. Those run in child processes: the probe starts itself
// with "@<role> <pid>" and reports the child's exit code and the marker
// files it left. Each child sets SEM_NOGPFAULTERRORBOX; the abort children
// set both abort behaviours explicitly (the cases ask for a fast fail on
// purpose), every other child clears both.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   abort      _set_abort_behavior and _o__set_abort_behavior: initial
//              values, whether setting one changes the other
//   endthread  _beginthread, _o__beginthread, _beginthreadex and
//              CreateThread threads ended by _endthread, _o__endthread,
//              _endthreadex, _o__endthreadex or by returning: ended, exit
//              code, whether the CRT closed the thread handle, now and
//              after a pause
//   threadlocale  _configthreadlocale and _o__configthreadlocale on worker
//              threads; which locale an _o_setlocale (or setlocale) on a
//              worker leaves for the other thread
//   wcrtomb    a surrogate pair split across wcrtomb and _o_wcrtomb (and
//              the same for wcsrtombs) with the internal state, under
//              ".UTF8" in both states
//   child-<role>  one child each:
//              oabort-a0-o2, oabort-a2-o0: _o_abort with _CALL_REPORTFAULT
//              in the OS copy only / in the application's only;
//              abort-a2-o0, abort-a0-o2: plain abort likewise; each with an
//              application SIGABRT handler (and an OS one through _o_signal):
//              exit code (3 or 0xC0000409), handlers run, call returned.
//              fl-*: a fully buffered stream with unflushed bytes, then
//              exit, _exit, _o__exit, _Exit, _o__Exit, quick_exit,
//              _o_quick_exit, ExitProcess or TerminateProcess (controls):
//              exit code, bytes still buffered before the call, the exact
//              bytes in the file afterwards.
//
// The flush children measure exactly "the stream's buffered bytes reached
// the file": the child checks that the file is still empty after the write
// (held=yes), and the parent compares the file's whole content with the
// bytes written (flushed=yes only for an exact match; "no" for an empty
// file, "other" for anything else). r1's "flushed" was "the file is not
// empty" after the child ended, by whatever route; its control child
// (ExitProcess, no CRT call) also read yes.
//
// It works in a directory it makes beside itself and removes it.

#include "m11probe.h"

static HMODULE ucrt_;
static WCHAR dirw_[MAX_PATH];
static WCHAR selfw_[MAX_PATH];
static WCHAR pw_[MAX_PATH + 64];

#define U(type, name) OPT(type, ucrt_, name)

/// The work directory's file `name`.
static WCHAR *wpath(const WCHAR *name) {
    return join_w(pw_, dirw_, name);
}

/// Size of `name` in the work directory, -1 if it does not exist.
static long long fsize(const WCHAR *name) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(wpath(name), GetFileExInfoStandard, &d))
        return -1;
    return ((long long)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

static void touch(const WCHAR *name) {
    HANDLE h = CreateFileW(wpath(name), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
}

static void rm(const WCHAR *name) {
    DeleteFileW(wpath(name));
}

static int aeq(const char *a, const char *b) {
    if (!a || !b)
        return a == b;
    return same(a, b);
}

static void copy_a(char *d, const char *s, unsigned cap) {
    unsigned i = 0;
    if (s)
        for (; s[i] && i + 1 < cap; i++)
            d[i] = s[i];
    d[i] = 0;
}

/// "<a>-<b>" in one of two buffers (a line name built from a case name).
static const char *nm(const char *a, const char *b) {
    static char buf[2][96];
    static unsigned at;
    char *d = buf[at++ & 1];
    unsigned k = 0;
    while (*a && k < 47)
        d[k++] = *a++;
    d[k++] = '-';
    while (*b && k < 94)
        d[k++] = *b++;
    d[k] = 0;
    return d;
}

typedef void(__cdecl *vfn)(void);
typedef int(__cdecl *iint_fn)(int);
typedef char *(__cdecl *setlocale_fn)(int, const char *);
typedef unsigned(__cdecl *abort_beh_fn)(unsigned, unsigned);
typedef void *(__cdecl *signal_fn)(int, void *);
typedef void(__cdecl *exit_fn)(int);
typedef void *(__cdecl *wfopen_fn)(const wchar_t *, const wchar_t *);
typedef int(__cdecl *setvbuf_fn)(void *, char *, int, size_t);
typedef int(__cdecl *fputs_fn)(const char *, void *);

typedef void(__cdecl *iph_t)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef iph_t(__cdecl *set_iph_fn)(iph_t);
static volatile LONG app_iph_, os_iph_;

static void __cdecl app_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&app_iph_);
}

static void __cdecl os_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&os_iph_);
}

#define LC_ALL_ 0
#define SIGABRT_ 22
#define CALL_REPORTFAULT_ 2u
#define WRITE_ABORT_MSG_ 1u
#define ENABLE_PER_THREAD_ 1
#define IOFBF_ 0

// ------------------------------------------------------------ abort

static void fam_abort(void) {
    // Both invalid-parameter handlers are the probe's from here on.
    set_iph_fn si = U(set_iph_fn, "_set_invalid_parameter_handler"),
               osi = U(set_iph_fn, "_o__set_invalid_parameter_handler");
    if (si)
        si(app_iph);
    if (osi)
        osi(os_iph);
    abort_beh_fn ab = U(abort_beh_fn, "_set_abort_behavior"), oab = U(abort_beh_fn, "_o__set_abort_behavior");
    if (!ab)
        return;
    unsigned a0 = ab(0, 0);
    obs_hex("abort", "app-initial", a0);
    if (!oab)
        return;
    unsigned o0 = oab(0, 0);
    obs_hex("abort", "os-initial", o0);
    // The application clears _CALL_REPORTFAULT, then sets _WRITE_ABORT_MSG.
    obs_hex("abort", "app-clear-reportfault-returns", ab(0, CALL_REPORTFAULT_));
    obs_hex("abort", "app-after-app-clear", ab(0, 0));
    obs_hex("abort", "os-after-app-clear", oab(0, 0));
    ab(a0, ~0u);
    ab(WRITE_ABORT_MSG_, WRITE_ABORT_MSG_);
    obs_hex("abort", "app-after-app-set-msg", ab(0, 0));
    obs_hex("abort", "os-after-app-set-msg", oab(0, 0));
    ab(a0, ~0u);
    // The OS copy likewise.
    obs_hex("abort", "os-clear-reportfault-returns", oab(0, CALL_REPORTFAULT_));
    obs_hex("abort", "os-after-os-clear", oab(0, 0));
    obs_hex("abort", "app-after-os-clear", ab(0, 0));
    oab(o0, ~0u);
    oab(WRITE_ABORT_MSG_, WRITE_ABORT_MSG_);
    obs_hex("abort", "os-after-os-set-msg", oab(0, 0));
    obs_hex("abort", "app-after-os-set-msg", ab(0, 0));
    oab(o0, ~0u);
    obs_yn("abort", "restored", ab(0, 0) == a0 && oab(0, 0) == o0);
}

// ------------------------------------------------------------ endthread

typedef uintptr_t(__cdecl *beginthread_fn)(void(__cdecl *)(void *), unsigned, void *);
typedef uintptr_t(__cdecl *beginthreadex_fn)(void *, unsigned, unsigned(__stdcall *)(void *), void *, unsigned,
                                             unsigned *);
typedef void(__cdecl *endthreadex_fn)(unsigned);

enum { START_BT, START_BTX, START_CT };
enum { END_RETURN, END_END, END_ENDX };

static HANDLE go_;
static int end_how_;
static vfn end_fn_;
static endthreadex_fn endx_fn_;
static volatile LONG end_returned_;

/// The thread's end: after the go event, the case's end call (or none).
static void end_now(void) {
    WaitForSingleObject(go_, 20000);
    if (end_how_ == END_END)
        end_fn_();
    else if (end_how_ == END_ENDX)
        endx_fn_(5);
    else
        return;
    InterlockedExchange(&end_returned_, 1);
}

static void __cdecl bt_body(void *p) {
    (void)p;
    end_now();
}

static unsigned __stdcall btx_body(void *p) {
    (void)p;
    end_now();
    return 9;
}

static DWORD WINAPI ct_body(void *p) {
    (void)p;
    end_now();
    return 9;
}

static void end_case(const char *name, int start, beginthread_fn bt, beginthreadex_fn btx, int how, vfn e,
                     endthreadex_fn ex) {
    end_how_ = how;
    end_fn_ = e;
    endx_fn_ = ex;
    end_returned_ = 0;
    ResetEvent(go_);
    HANDLE h = 0;
    if (start == START_BT)
        h = (HANDLE)bt(bt_body, 0, 0);
    else if (start == START_BTX)
        h = (HANDLE)btx(0, 0, btx_body, 0, 0, 0);
    else
        h = CreateThread(0, 0, ct_body, 0, 0, 0);
    if (!h || h == INVALID_HANDLE_VALUE) {
        obs_s("endthread", name, "begin-failed");
        return;
    }
    HANDLE dup = 0;
    DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS);
    SetEvent(go_);
    DWORD w = dup ? WaitForSingleObject(dup, 20000) : WAIT_FAILED;
    DWORD code = 0x7fff;
    if (dup)
        GetExitCodeThread(dup, &code);
    DWORD flags = 0;
    int open_now = GetHandleInformation(h, &flags) != 0;
    Sleep(500);
    int open_later = GetHandleInformation(h, &flags) != 0;
    int names = open_later && dup && GetThreadId(h) == GetThreadId(dup);
    head("endthread", name);
    out("ended="), out(yn(w == WAIT_OBJECT_0)), out(" exit-code="), dec(code);
    if (how != END_RETURN)
        out(" end-returned="), out(yn(end_returned_ != 0));
    out(" handle-closed="), out(yn(!open_now)), out(" handle-closed-later="), out(yn(!open_later));
    out(" handle-names-thread="), out(open_later ? (names ? "same" : "other") : "-"), out("\n");
    // The handle the CRT left open is the probe's to close.
    if (names)
        CloseHandle(h);
    if (dup)
        CloseHandle(dup);
}

static void fam_endthread(void) {
    beginthread_fn bt = U(beginthread_fn, "_beginthread"), obt = U(beginthread_fn, "_o__beginthread");
    beginthreadex_fn btx = U(beginthreadex_fn, "_beginthreadex");
    vfn e = U(vfn, "_endthread"), oe = U(vfn, "_o__endthread");
    endthreadex_fn ex = U(endthreadex_fn, "_endthreadex"), oex = U(endthreadex_fn, "_o__endthreadex");
    go_ = CreateEventW(0, TRUE, FALSE, 0);
    if (bt) {
        if (e)
            end_case("bt-plain-end", START_BT, bt, 0, END_END, e, 0);
        if (oe)
            end_case("bt-twin-end", START_BT, bt, 0, END_END, oe, 0);
        end_case("bt-return", START_BT, bt, 0, END_RETURN, 0, 0);
        if (ex)
            end_case("bt-plain-endx", START_BT, bt, 0, END_ENDX, 0, ex);
        if (oex)
            end_case("bt-twin-endx", START_BT, bt, 0, END_ENDX, 0, oex);
    }
    if (obt) {
        if (oe)
            end_case("obt-twin-end", START_BT, obt, 0, END_END, oe, 0);
        if (e)
            end_case("obt-plain-end", START_BT, obt, 0, END_END, e, 0);
        end_case("obt-return", START_BT, obt, 0, END_RETURN, 0, 0);
    }
    if (btx) {
        if (ex)
            end_case("btx-plain-endx", START_BTX, 0, btx, END_ENDX, 0, ex);
        if (oex)
            end_case("btx-twin-endx", START_BTX, 0, btx, END_ENDX, 0, oex);
        end_case("btx-return", START_BTX, 0, btx, END_RETURN, 0, 0);
    }
    if (e)
        end_case("ct-plain-end", START_CT, 0, 0, END_END, e, 0);
    if (oe)
        end_case("ct-twin-end", START_CT, 0, 0, END_END, oe, 0);
    if (oex)
        end_case("ct-twin-endx", START_CT, 0, 0, END_ENDX, 0, oex);
    end_case("ct-return", START_CT, 0, 0, END_RETURN, 0, 0);
    CloseHandle(go_);
}

// ------------------------------------------------------------ threadlocale

typedef struct {
    const char *name;
    int app;         // the worker sets _ENABLE_PER_THREAD_LOCALE for the application
    int os;          // ... and for the OS state
    int plain;       // the worker's setlocale is the plain one, not _o_setlocale
    const char *loc; // the locale it sets
} tl_case;

static const tl_case tl_cases_[] = {
    {"w-app", 1, 0, 0, "de-DE"},
    {"w-both", 1, 1, 0, "fr-FR"},
    {"w-os", 0, 1, 0, "de-DE"},
    {"w-app-plain", 1, 0, 1, "de-DE"},
};

static const tl_case *tlc_;
static HANDLE tl_ready_, tl_done_;
static setlocale_fn sl_, osl_;
static iint_fn ctl_, octl_;

static void tl_work(void) {
    const tl_case *c = tlc_;
    if (c->app)
        obs("threadlocale", nm(c->name, "app-enable-returns"), ctl_(ENABLE_PER_THREAD_));
    if (c->os)
        obs("threadlocale", nm(c->name, "os-enable-returns"), octl_(ENABLE_PER_THREAD_));
    if (ctl_)
        obs("threadlocale", nm(c->name, "worker-app-query"), ctl_(0));
    if (octl_)
        obs("threadlocale", nm(c->name, "worker-os-query"), octl_(0));
    setlocale_fn f = c->plain ? sl_ : osl_;
    obs_a("threadlocale", nm(c->name, c->plain ? "app-set" : "os-set"), f(LC_ALL_, c->loc));
    obs_a("threadlocale", nm(c->name, "worker-app-locale"), sl_(LC_ALL_, 0));
    obs_a("threadlocale", nm(c->name, "worker-os-locale"), osl_(LC_ALL_, 0));
}

static DWORD WINAPI tl_worker(void *p) {
    (void)p;
    __try {
        tl_work();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", nm("threadlocale", tlc_->name), GetExceptionCode());
    }
    SetEvent(tl_ready_);
    WaitForSingleObject(tl_done_, 20000);
    return 0;
}

static char app0_[128], os0_[128];

static void fam_threadlocale(void) {
    sl_ = U(setlocale_fn, "setlocale");
    osl_ = U(setlocale_fn, "_o_setlocale");
    ctl_ = U(iint_fn, "_configthreadlocale");
    octl_ = U(iint_fn, "_o__configthreadlocale");
    if (!sl_ || !osl_)
        return;
    if (ctl_)
        obs("threadlocale", "main-app-query", ctl_(0));
    if (octl_)
        obs("threadlocale", "main-os-query", octl_(0));
    copy_a(app0_, sl_(LC_ALL_, 0), sizeof app0_);
    copy_a(os0_, osl_(LC_ALL_, 0), sizeof os0_);
    obs_a("threadlocale", "main-app-initial", app0_);
    obs_a("threadlocale", "main-os-initial", os0_);
    tl_ready_ = CreateEventW(0, TRUE, FALSE, 0);
    tl_done_ = CreateEventW(0, TRUE, FALSE, 0);
    for (unsigned i = 0; i < sizeof tl_cases_ / sizeof tl_cases_[0]; i++) {
        const tl_case *c = &tl_cases_[i];
        if ((c->app && !ctl_) || (c->os && !octl_))
            continue;
        tlc_ = c;
        ResetEvent(tl_ready_);
        ResetEvent(tl_done_);
        HANDLE th = CreateThread(0, 0, tl_worker, 0, 0, 0);
        if (!th) {
            obs("threadlocale", nm(c->name, "thread-error"), GetLastError());
            continue;
        }
        // The worker waits with its settings in force while this thread looks.
        if (WaitForSingleObject(tl_ready_, 20000) != WAIT_OBJECT_0)
            obs_s("threadlocale", nm(c->name, "worker"), "timeout");
        obs_a("threadlocale", nm(c->name, "main-app-locale"), sl_(LC_ALL_, 0));
        obs_a("threadlocale", nm(c->name, "main-os-locale"), osl_(LC_ALL_, 0));
        SetEvent(tl_done_);
        WaitForSingleObject(th, 20000);
        CloseHandle(th);
        obs_a("threadlocale", nm(c->name, "main-app-locale-after"), sl_(LC_ALL_, 0));
        obs_a("threadlocale", nm(c->name, "main-os-locale-after"), osl_(LC_ALL_, 0));
        if (ctl_)
            obs("threadlocale", nm(c->name, "main-app-query-after"), ctl_(0));
        if (octl_)
            obs("threadlocale", nm(c->name, "main-os-query-after"), octl_(0));
        // Back to the initial global locales for the next case.
        if (!aeq(sl_(LC_ALL_, 0), app0_))
            sl_(LC_ALL_, app0_[0] ? app0_ : "C");
        if (!aeq(osl_(LC_ALL_, 0), os0_))
            osl_(LC_ALL_, os0_[0] ? os0_ : "C");
    }
    obs_yn("threadlocale", "restored", aeq(sl_(LC_ALL_, 0), app0_) && aeq(osl_(LC_ALL_, 0), os0_));
    CloseHandle(tl_ready_);
    CloseHandle(tl_done_);
}

// ------------------------------------------------------------ wcrtomb

typedef size_t(__cdecl *wcrtomb_fn)(char *, unsigned short, void *);
typedef size_t(__cdecl *wcsrtombs_fn)(char *, const unsigned short **, size_t, void *);

static char rb_[16];

/// Ends any pending surrogate in `f`'s internal state: a low surrogate
/// completes a pending high one (and is refused alone), then a plain
/// character.
static void wc_reset(wcrtomb_fn f) {
    f(rb_, 0xDC00, 0);
    f(rb_, 'x', 0);
}

static void ws_reset(wcsrtombs_fn f) {
    static const unsigned short lo[] = {0xDC00, 0}, x[] = {'x', 0};
    const unsigned short *p = lo;
    f(rb_, &p, sizeof rb_, 0);
    p = x;
    f(rb_, &p, sizeof rb_, 0);
}

static void put_rb(const char *b, long long r) {
    if (r > 0 && r <= 8)
        put_hexbytes((const unsigned char *)b, (unsigned)r);
    else
        out("-");
}

static void clear16(char *b) {
    for (unsigned i = 0; i < 16; i++)
        b[i] = (char)0xcc;
}

/// The high surrogate of U+1F600 to `f1`, its low surrogate to `f2`, both
/// with the internal state.
static void wc_case(const char *name, wcrtomb_fn f1, wcrtomb_fn f2, wcrtomb_fn a, wcrtomb_fn b) {
    static char b1[16], b2[16];
    wc_reset(a);
    wc_reset(b);
    clear16(b1);
    clear16(b2);
    long long r1 = (long long)f1(b1, 0xD83D, 0);
    long long r2 = (long long)f2(b2, 0xDE00, 0);
    head("wcrtomb", name);
    out("first="), dec(r1), out(" bytes="), put_rb(b1, r1);
    out(" second="), dec(r2), out(" bytes="), put_rb(b2, r2), out("\n");
    wc_reset(a);
    wc_reset(b);
}

static const unsigned short pair_[] = {0xD83D, 0xDE00, 'x', 0};

/// wcsrtombs with room for one byte (the high surrogate fits, its pair
/// does not), then the rest of the string through `f2`. True when the
/// split shows a carried state: 0 bytes and one unit taken, then F0 9F 98
/// 80 78 from the rest.
static int ws_case(const char *name, wcsrtombs_fn f1, wcsrtombs_fn f2, wcsrtombs_fn a, wcsrtombs_fn b) {
    static char b1[16], b2[16];
    ws_reset(a);
    ws_reset(b);
    clear16(b1);
    clear16(b2);
    const unsigned short *p = pair_;
    long long r1 = (long long)f1(b1, &p, 1, 0);
    long long adv = p ? (long long)(p - pair_) : -1;
    head("wcrtomb", name);
    out("first="), dec(r1), out(" bytes="), put_rb(b1, r1), out(" taken=");
    if (p)
        dec(adv);
    else
        out("all");
    long long r2 = 0;
    int did = 0;
    if (p && r1 != -1 && adv >= 0 && adv < 3) {
        r2 = (long long)f2(b2, &p, sizeof b2, 0);
        did = 1;
    }
    out(" second=");
    if (did)
        dec(r2);
    else
        out("skipped");
    out(" bytes="), put_rb(b2, did ? r2 : 0), out("\n");
    static const unsigned char want[] = {0xf0, 0x9f, 0x98, 0x80, 'x'};
    int match = did && r2 == 5;
    for (unsigned i = 0; match && i < 5; i++)
        match = (unsigned char)b2[i] == want[i];
    ws_reset(a);
    ws_reset(b);
    return r1 == 0 && adv == 1 && match;
}

static void fam_wcrtomb(void) {
    setlocale_fn sl = U(setlocale_fn, "setlocale"), osl = U(setlocale_fn, "_o_setlocale");
    wcrtomb_fn w = U(wcrtomb_fn, "wcrtomb"), ow = U(wcrtomb_fn, "_o_wcrtomb");
    wcsrtombs_fn s = U(wcsrtombs_fn, "wcsrtombs"), os = U(wcsrtombs_fn, "_o_wcsrtombs");
    if (!sl || !osl)
        return;
    static char a0[128], o0[128];
    copy_a(a0, sl(LC_ALL_, 0), sizeof a0);
    copy_a(o0, osl(LC_ALL_, 0), sizeof o0);
    obs_a("wcrtomb", "app-set-utf8", sl(LC_ALL_, ".UTF8"));
    obs_a("wcrtomb", "os-set-utf8", osl(LC_ALL_, ".UTF8"));
    if (w && ow) {
        wc_case("plain-plain", w, w, w, ow);
        wc_case("plain-twin", w, ow, w, ow);
        wc_case("twin-plain", ow, w, w, ow);
        wc_case("twin-twin", ow, ow, w, ow);
    }
    if (s && os) {
        int c1 = ws_case("wcsrtombs-plain-plain", s, s, s, os);
        int c2 = ws_case("wcsrtombs-twin-twin", os, os, s, os);
        if (c1 && c2) {
            ws_case("wcsrtombs-plain-twin", s, os, s, os);
            ws_case("wcsrtombs-twin-plain", os, s, s, os);
        } else {
            obs_s("wcrtomb", "wcsrtombs-cross", "not-observable");
        }
    }
    sl(LC_ALL_, a0[0] ? a0 : "C");
    osl(LC_ALL_, o0[0] ? o0 : "C");
    obs_yn("wcrtomb", "restored", aeq(sl(LC_ALL_, 0), a0) && aeq(osl(LC_ALL_, 0), o0));
}

// ------------------------------------------------------------ child

enum { K_ABORT, K_FLUSH };

static const struct {
    const char *role;
    int kind;
    const char *call;   // the function the child calls (a ucrtbase export, or a kernel32 control)
    unsigned app, os;   // abort children: the abort behaviours set first
} roles_[] = {
    {"oabort-a0-o2", K_ABORT, "_o_abort", 0, CALL_REPORTFAULT_},
    {"oabort-a2-o0", K_ABORT, "_o_abort", CALL_REPORTFAULT_, 0},
    {"abort-a2-o0", K_ABORT, "abort", CALL_REPORTFAULT_, 0},
    {"abort-a0-o2", K_ABORT, "abort", 0, CALL_REPORTFAULT_},
    {"fl-exit", K_FLUSH, "exit", 0, 0},
    {"fl-uexit", K_FLUSH, "_exit", 0, 0},
    {"fl-o-uexit", K_FLUSH, "_o__exit", 0, 0},
    {"fl-uExit", K_FLUSH, "_Exit", 0, 0},
    {"fl-o-uExit", K_FLUSH, "_o__Exit", 0, 0},
    {"fl-quick", K_FLUSH, "quick_exit", 0, 0},
    {"fl-o-quick", K_FLUSH, "_o_quick_exit", 0, 0},
    {"fl-exitproc", K_FLUSH, "ExitProcess", 0, 0},
    {"fl-termproc", K_FLUSH, "TerminateProcess", 0, 0},
};
#define NROLES (sizeof roles_ / sizeof roles_[0])

/// The bytes a flush child leaves in its stream's buffer (no newline: a
/// text stream would translate it).
static const char flush_data_[] = "m11-probe2-buffered";

static WCHAR mname_[64];

/// The marker file `what` of role `role`: "<role>-<what>".
static const WCHAR *marker(const char *role, const char *what) {
    WCHAR *d = mname_;
    while (*role)
        *d++ = (WCHAR)*role++;
    *d++ = '-';
    while (*what)
        *d++ = (WCHAR)*what++;
    *d = 0;
    return mname_;
}

static const char *role_;

static void __cdecl mark_sig(int s) {
    (void)s;
    touch(marker(role_, "handler"));
}
static void __cdecl mark_os_sig(int s) {
    (void)s;
    touch(marker(role_, "oshandler"));
}

static void child(unsigned i) {
    const char *role = roles_[i].role;
    role_ = role;
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    abort_beh_fn ab = U(abort_beh_fn, "_set_abort_behavior"), oab = U(abort_beh_fn, "_o__set_abort_behavior");
    if (roles_[i].kind == K_ABORT) {
        signal_fn s = U(signal_fn, "signal"), os = U(signal_fn, "_o_signal");
        vfn x = U(vfn, roles_[i].call);
        // Both copies set exactly (the message bit clear), or no call.
        if (ab && oab && s && x) {
            ab(roles_[i].app, 3);
            oab(roles_[i].os, 3);
            s(SIGABRT_, (void *)mark_sig);
            if (os)
                os(SIGABRT_, (void *)mark_os_sig);
            x();
        }
    } else {
        if (ab)
            ab(0, 3);
        if (oab)
            oab(0, 3);
        wfopen_fn wo = U(wfopen_fn, "_wfopen");
        setvbuf_fn sv = U(setvbuf_fn, "setvbuf");
        fputs_fn fp = U(fputs_fn, "fputs");
        if (wo && sv && fp) {
            void *f = wo(wpath(marker(role, "stream")), L"w");
            if (f) {
                sv(f, 0, IOFBF_, 4096);
                fp(flush_data_, f);
                if (fsize(marker(role, "stream")) == 0)
                    touch(marker(role, "held"));
            }
        }
        const char *c = roles_[i].call;
        if (same(c, "ExitProcess")) {
            ExitProcess(7);
        } else if (same(c, "TerminateProcess")) {
            TerminateProcess(GetCurrentProcess(), 7);
        } else {
            exit_fn x = U(exit_fn, c);
            if (x)
                x(7);
        }
    }
    touch(marker(role, "returned"));
    ExitProcess(0x77);
}

/// "yes" for exactly the bytes written, "no" for an empty file, "no-file",
/// or "other".
static const char *stream_state(const char *role) {
    HANDLE h = CreateFileW(wpath(marker(role, "stream")), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                           OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return "no-file";
    static char b[64];
    DWORD n = 0;
    ReadFile(h, b, sizeof b, &n, 0);
    CloseHandle(h);
    if (n == 0)
        return "no";
    if (n != sizeof flush_data_ - 1)
        return "other";
    for (DWORD k = 0; k < n; k++)
        if (b[k] != flush_data_[k])
            return "other";
    return "yes";
}

static void run_child(unsigned i) {
    const char *role = roles_[i].role;
    static WCHAR cmd[MAX_PATH + 128];
    WCHAR *e = wput(cmd, L"\"");
    e = wput(e, selfw_);
    e = wput(e, L"\" @");
    for (const char *r = role; *r; r++)
        *e++ = (WCHAR)*r;
    *e++ = ' ';
    wnum(e, GetCurrentProcessId());
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(selfw_, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        head("child", role);
        out("create-failed "), dec(GetLastError()), out("\n");
        return;
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 20000);
    DWORD code = 0;
    head("child", role);
    if (w != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 0x7ffd);
        WaitForSingleObject(pi.hProcess, 5000);
        out("timeout");
    } else {
        GetExitCodeProcess(pi.hProcess, &code);
        out("code="), hex(code);
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    if (roles_[i].kind == K_ABORT) {
        out(" handler="), out(yn(fsize(marker(role, "handler")) >= 0));
        out(" oshandler="), out(yn(fsize(marker(role, "oshandler")) >= 0));
    } else {
        out(" held="), out(yn(fsize(marker(role, "held")) >= 0));
        out(" flushed="), out(stream_state(role));
    }
    out(" returned="), out(yn(fsize(marker(role, "returned")) >= 0)), out("\n");
    static const char *const all[] = {"handler", "oshandler", "held", "stream", "returned"};
    for (unsigned k = 0; k < sizeof all / sizeof all[0]; k++)
        rm(marker(role, all[k]));
}

static unsigned child_at_;
static char child_name_[32];

static void fam_child(void) {
    run_child(child_at_);
}

// ------------------------------------------------------------ entry

static void work_dir(DWORD pid) {
    own_dir(dirw_, MAX_PATH);
    WCHAR *e = dirw_ + wlen(dirw_);
    wput(e, L"m11ostw2-");
    wnum(e + 9, pid);
    wput(dirw_ + wlen(dirw_), L"\\");
}

void entry(void) {
    ucrt_ = LoadLibraryA("ucrtbase.dll");
    GetModuleFileNameW(0, selfw_, MAX_PATH);
    // A child: "@<role> <parent pid>".
    for (unsigned i = 0; i < NROLES; i++) {
        char w[20];
        w[0] = '@';
        unsigned k = 0;
        while (roles_[i].role[k] && k < 18) {
            w[k + 1] = roles_[i].role[k];
            k++;
        }
        w[k + 1] = 0;
        int at = arg_at(w);
        if (at) {
            work_dir((DWORD)arg_num(at));
            child(i);
        }
    }
    obs_yn("probe", "ucrtbase-loaded", ucrt_ != 0);
    work_dir(GetCurrentProcessId());
    obs_yn("probe", "work-directory", CreateDirectoryW(dirw_, 0) != 0);
    static const struct {
        const char *name;
        void (*f)(void);
    } fams[] = {
        {"abort", fam_abort},
        {"endthread", fam_endthread},
        {"threadlocale", fam_threadlocale},
        {"wcrtomb", fam_wcrtomb},
    };
    if (!ucrt_)
        goto end;
    for (unsigned i = 0; i < sizeof fams / sizeof fams[0]; i++)
        if (!fam(fams[i].name, fams[i].f))
            goto end;
    // One child per family run: a child waits at most 20 s.
    for (child_at_ = 0; child_at_ < NROLES; child_at_++) {
        char *d = child_name_;
        for (const char *t = "child-"; *t;)
            *d++ = *t++;
        for (const char *t = roles_[child_at_].role; *t;)
            *d++ = *t++;
        *d = 0;
        if (!fam(child_name_, fam_child))
            goto end;
    }
    obs("probe", "invalid-parameter-calls", app_iph_ + os_iph_);
end:
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(dirw_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
