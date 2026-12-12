// Shared by the M11 three-games probes of 2026-12-12 (m11_sysinfo_probe.c,
// m11_nls_probe.c, m11_filemem_probe.c, m11_crt_probe.c,
// m11_msgbox_probe.c, m11_signature_probe.c, m11_large_image_probe.c):
// optional functions resolved at run time, a guarded call that prints an
// exception instead of dying, and wide-string output. Over m9probe.h.
//
// Lines are "observe <family>-<name> <values>"; a function the system
// lacks is one "observe missing <name>" line and the lines that need it
// are skipped, so a probe runs to its end under minwine too.

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

#include "m9probe.h"

/// `n` from `m` (a module handle or NULL), or NULL after one
/// "observe missing <n>" line.
static FARPROC opt(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p) {
        out("observe missing ");
        out(n);
        out("\n");
    }
    return p;
}

#define OPT(type, module, name) ((type)(void *)opt(module, name))

/// "observe <a>-<b> <result> <error>" with the last error preset to 12345
/// (an error the call leaves alone prints as 12345), or
/// "observe <a>-<b> exception <code>" when the call raised.
#define GRE(a, b, expr)                                                                                                \
    do {                                                                                                               \
        DWORD x_ = 0;                                                                                                  \
        long long r_ = 0;                                                                                              \
        SetLastError(12345);                                                                                           \
        __try {                                                                                                        \
            r_ = (long long)(expr);                                                                                    \
        } __except (x_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                              \
        }                                                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        head(a, b);                                                                                                    \
        if (x_) {                                                                                                      \
            out("exception ");                                                                                         \
            hex(x_);                                                                                                   \
        } else {                                                                                                       \
            dec(r_);                                                                                                   \
            out(" ");                                                                                                  \
            dec(e_);                                                                                                   \
        }                                                                                                              \
        out("\n");                                                                                                     \
    } while (0)

/// As GRE, the result in hex (an NTSTATUS, an HRESULT, a pointer's
/// nullness is printed by the caller instead).
#define GREX(a, b, expr)                                                                                               \
    do {                                                                                                               \
        DWORD x_ = 0;                                                                                                  \
        unsigned long long r_ = 0;                                                                                     \
        SetLastError(12345);                                                                                           \
        __try {                                                                                                        \
            r_ = (unsigned long long)(expr);                                                                           \
        } __except (x_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                              \
        }                                                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        head(a, b);                                                                                                    \
        if (x_) {                                                                                                      \
            out("exception ");                                                                                         \
            hex(x_);                                                                                                   \
        } else {                                                                                                       \
            hex(r_);                                                                                                   \
            out(" ");                                                                                                  \
            dec(e_);                                                                                                   \
        }                                                                                                              \
        out("\n");                                                                                                     \
    } while (0)

/// "yes" or "no".
static const char *yn(int v) {
    return v ? "yes" : "no";
}

/// "observe <a>-<b> yes|no".
static void obs_yn(const char *a, const char *b, int v) {
    obs_s(a, b, yn(v));
}

/// A wide string up to its terminator (at most `max` units), escaped as
/// regprobe.h's put_name does; "(null)" for NULL.
static void put_w(const WCHAR *s, unsigned max) {
    if (!s) {
        out("(null)");
        return;
    }
    unsigned n = 0;
    while (n < max && s[n])
        n++;
    put_name(s, n);
}

static void obs_w(const char *a, const char *b, const WCHAR *s) {
    head(a, b);
    put_w(s, 4096);
    out("\n");
}

/// An ASCII string with spaces kept, other bytes outside 0x20..0x7e as \xNN.
static void put_a(const char *s, unsigned max) {
    static const char d[] = "0123456789abcdef";
    if (!s) {
        out("(null)");
        return;
    }
    for (unsigned i = 0; i < max && s[i]; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c >= 0x20 && c < 0x7f && c != '\\') {
            out_n((const char *)&c, 1);
        } else {
            char t[4] = {'\\', 'x', d[c >> 4], d[c & 15]};
            out_n(t, 4);
        }
    }
}

static void obs_a(const char *a, const char *b, const char *s) {
    head(a, b);
    put_a(s, 4096);
    out("\n");
}

/// Case-insensitive ASCII equality of wide strings.
static int wieq(const WCHAR *a, const WCHAR *b) {
    for (;; a++, b++) {
        WCHAR x = *a >= 'A' && *a <= 'Z' ? (WCHAR)(*a + 32) : *a;
        WCHAR y = *b >= 'A' && *b <= 'Z' ? (WCHAR)(*b + 32) : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

/// The directory of this program with a trailing backslash, in `dir`.
static void own_dir(WCHAR *dir, unsigned cap) {
    DWORD n = GetModuleFileNameW(0, dir, cap);
    while (n && dir[n - 1] != '\\')
        n--;
    dir[n] = 0;
}

/// `dir` + `name` into `outp`.
static WCHAR *join_w(WCHAR *outp, const WCHAR *dir, const WCHAR *name) {
    WCHAR *e = wput(outp, dir);
    wput(e, name);
    return outp;
}

#pragma clang diagnostic pop
