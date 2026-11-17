// Shared by the M9 follow-up probes of 2026-11-17 (m9_wnd_state_probe.c,
// m9_timer_probe.c, m9_npipe_id_probe.c, m9_shell_idlist_probe.c,
// m9_apc_ex_probe.c): run-time imports, "<result> <error>" lines, a message
// trace and a family runner that catches a family's exception. Over
// regprobe.h's output helpers. Every program includes it once.

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

#include "regprobe.h"

// ------------------------------------------------------------ run-time imports

static unsigned long long missing_fn(void) {
    return 0;
}
static const char *missing_seen[64];
static unsigned missing_count;

/// `n` from module `m`, or a function returning 0 after one
/// "observe missing <name>" line: the probe also runs where it is missing.
static FARPROC resolve(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (p)
        return p;
    for (unsigned i = 0; i < missing_count; i++)
        if (missing_seen[i] == n)
            return (FARPROC)(void *)missing_fn;
    if (missing_count < 64)
        missing_seen[missing_count++] = n;
    out("observe missing ");
    out(n);
    out("\n");
    return (FARPROC)(void *)missing_fn;
}

/// Is `n` exported by `m`?
static int has_export(HMODULE m, const char *n) {
    return m && GetProcAddress(m, n) != 0;
}

// ------------------------------------------------------------ lines

static unsigned slen_(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void obs_s(const char *a, const char *b, const char *s) {
    head(a, b);
    out(s);
    out("\n");
}

/// "<result> <error>" after SetLastError(0) and the call.
#define RE(a, b, expr)                                                                                                 \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, b, r_, e_);                                                                                            \
    } while (0)

/// As RE with the result in hex.
#define REX(a, b, expr)                                                                                                \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        unsigned long long r_ = (unsigned long long)(expr);                                                            \
        DWORD e_ = GetLastError();                                                                                     \
        head(a, b);                                                                                                    \
        hex(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
        out("\n");                                                                                                     \
    } while (0)

/// As RE, with the last error set to 12345 before the call, so that an
/// error the call leaves alone prints as 12345.
#define RK(a, b, expr)                                                                                                 \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, b, r_, e_);                                                                                            \
    } while (0)

/// An NTSTATUS in hex.
#define NS(a, b, expr) obs_hex(a, b, (unsigned)(LONG)(expr))

static char nbuf_[8][24];
static unsigned nnext_;
static const char *num(long long v) {
    char *b = nbuf_[nnext_++ & 7];
    char t[24];
    int n = 0;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        t[n++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    int k = 0;
    if (v < 0)
        b[k++] = '-';
    while (n)
        b[k++] = t[--n];
    b[k] = 0;
    return b;
}

static const char *numx(unsigned long long v) {
    char *b = nbuf_[nnext_++ & 7];
    int n = 0;
    b[n++] = '0';
    b[n++] = 'x';
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        int d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            b[n++] = "0123456789abcdef"[d];
            started = 1;
        }
    }
    b[n] = 0;
    return b;
}

/// A relation of two values: "same", "zero" (a is 0) or "other".
static const char *rel(unsigned long long a, unsigned long long b) {
    return a == b ? "same" : a == 0 ? "zero" : "other";
}

static int weq(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void cp_(void *d, const void *s, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((volatile char *)d)[i] = ((const char *)s)[i];
}

// ------------------------------------------------------------ trace

static CRITICAL_SECTION tlock_;
static char tbuf_[8192];
static unsigned tlen_;
static int tlock_ready_;

static void tr_init(void) {
    if (!tlock_ready_) {
        InitializeCriticalSection(&tlock_);
        tlock_ready_ = 1;
    }
}

static void tr(const char *s) {
    EnterCriticalSection(&tlock_);
    if (tlen_)
        tbuf_[tlen_++] = ' ';
    while (*s && tlen_ < sizeof tbuf_ - 2)
        tbuf_[tlen_++] = *s++;
    LeaveCriticalSection(&tlock_);
}

/// "name:a,b,c" with up to three numbers.
static void trv(const char *name, int n, long long a, long long b, long long c) {
    char t[128];
    unsigned k = 0;
    while (*name && k < 60)
        t[k++] = *name++;
    long long v[3] = {a, b, c};
    for (int i = 0; i < n; i++) {
        t[k++] = i ? ',' : ':';
        const char *s = num(v[i]);
        while (*s)
            t[k++] = *s++;
    }
    t[k] = 0;
    tr(t);
}

/// "observe <a>-<b> <trace or ->", then the trace is empty.
static void obs_trace(const char *a, const char *b) {
    head(a, b);
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void tr_clear(void) {
    EnterCriticalSection(&tlock_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
}

// ------------------------------------------------------------ families

static const char *guard_name_;
static void (*guard_fn_)(void);
static void guarded_(void) {
    __try {
        guard_fn_();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", guard_name_, GetExceptionCode());
    }
}

/// regprobe.h's family (its own thread, at most 60 s) with a family's
/// exception caught and printed.
static int fam(const char *name, void (*f)(void)) {
    guard_name_ = name;
    guard_fn_ = f;
    return family(name, guarded_);
}

/// Is `w` a word of the command line? Then the index after it, else 0.
static int arg_at(const char *w) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && (i == 0 || cl[i - 1] == ' '))
            return (int)(i + j);
    }
    return 0;
}

/// The decimal number at `at` of the command line (after spaces).
static unsigned long long arg_num(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    unsigned long long v = 0;
    while (cl[at] >= '0' && cl[at] <= '9')
        v = v * 10 + (unsigned long long)(cl[at++] - '0');
    return v;
}

#pragma clang diagnostic pop
