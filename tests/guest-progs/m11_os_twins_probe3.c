// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 OS-mode twins, third probe (after D893, D894 and D896): an
// observation-only probe of the 17 `_o_` names minwine still lacks and of
// the questions those decisions left for a native run. No verdict and no
// golden: every line is "observe <family>-<name> <values>" and the program
// exits 0. ucrtbase is loaded by name and every function is resolved at run
// time ("observe missing <name>" where it is absent, and the lines that
// need it are skipped). Pointers, pids and paths are never printed, only
// compared ("same", "other", "yes", "no") or given as offsets inside a
// block the probe was handed.
//
// Native safety: the first family replaces both invalid-parameter handlers
// with counting handlers that return, so no default handler (and no fast
// fail) runs in this process. Nothing in this process calls exit, abort,
// terminate or raise. A call that may fault runs in a child process: the
// probe starts itself with "@<role> <pid>", the child writes its lines to
// a file in the work directory (its standard output is pointed there) and
// the parent prints the child's exit code and those lines. Each child sets
// SEM_NOGPFAULTERRORBOX, both counting handlers and clears both abort
// behaviours.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   setup      the counting handlers, the initial locales of both states
//   tmpnam     tmpnam_s and _o_tmpnam_s, then _wtmpnam_s and _o__wtmpnam_s,
//              in the order plain, plain, twin, twin, plain: each name's
//              directory (temp, cwd, root, other), its final component's
//              form (the pid in base 32, 10 or 16 shown as <pidNN>, other
//              characters literal; a class pattern if no pid is found), its
//              counter (the base-32 number after the last dot), and whether
//              the twin continues the plain sequence or restarts it
//   timenames  _Getdays, _Getmonths, _W_Getdays, _W_Getmonths (text in "C",
//              en-US, de-DE); _Gettnames and _W_Gettnames: the block's
//              _msize and, for "C" and en-US, every 8-byte word before the
//              strings (a pointer into the block as its target offset and
//              the string, "a" narrow or "w" wide; a small value in hex;
//              "outside" for a pointer elsewhere); _Strftime and _Wcsftime
//              of a fixed time with NULL and with each locale's block; the
//              eight twins against an application and an OS locale that
//              differ ("app", "os", "both" or "neither" per function). The
//              strings and blocks are freed with free, as the MSVC STL's
//              _Locinfo and _Timevec do (Learn says nothing).
//   typeinfo   __std_type_info_name and its twin over type_info objects
//              built here ({vftable, _UndecoratedName, decorated name};
//              the function takes the _Data part after the vftable, as
//              type_info::name passes it) and an SLIST_HEADER list head
//              (minwine's vcruntime140 __std_type_info_destroy_list flushes
//              it as one): the text for seven decorated names, whether
//              _UndecoratedName is filled and is the result, the list's
//              depth change and the result's offset in the list's first
//              node; then plain and twin on one list and one object
//   mbrtoc     mbrtoc16, mbrtoc32 and their twins with a NULL state under
//              ".UTF8" in both states: a character split across plain and
//              twin, a 4-byte character split across them, and mbrtoc16's
//              pending low surrogate (-3) collected by the other function
//   mbctombb   _mbbtombc, _mbctombb, their _l forms and twins: at page 0
//              (identity or the changed pairs) and the full 932 tables
//              (0x20-0x7e and 0xa1-0xdf through _mbbtombc, _mbctombb of
//              each result, _mbctombb over 0x8140-0x8197, 0x824f-0x829a and
//              0x8340-0x8396, one line per 16 inputs); the _l forms with
//              NULL and with "C" and ja-JP locales; the twins with the
//              states' pages equal and crossed ("932", "0", "both" or
//              "neither": which plain table they match)
//   mbcs       one-liners: _ismbc* classes of double-byte characters at
//              932, _ismbblead and _ismbbtrail ranges at 932, 936, 949, 950
//              and 1361, __p__mbctype (257 bytes) and __p__mbcasemap (256)
//              at pages 0, 932 and 1252, _mbcjmstojis(0x8130) and errno,
//              _mbsbtype at the terminator, _mbsnccnt with a lead byte
//              last, _getmbcp after _setmbcp(0)
//   misc       _utime64 to 2100 then _stat32i64 (result, errno, the 32-bit
//              times), and _create_locale with a bad category or a NULL
//              name (result, errno, handler calls)
//   child-<role>  mbsnbcnt-null0, mbsnbcnt-null1: _mbsnbcnt(NULL, 0) and
//              _mbsnbcnt(NULL, 1): exit code, result, errno, handler calls
//
// Every setting a family changes (both states' locales and multibyte code
// pages) is restored before it ends ("restored yes"). It works in a
// directory it makes beside itself and removes it.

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

/// "<a>-<b>" in one of eight buffers (a line name built from parts).
static const char *nm(const char *a, const char *b) {
    static char buf[8][128];
    static unsigned at;
    char *d = buf[at++ & 7];
    unsigned k = 0;
    while (*a && k < 63)
        d[k++] = *a++;
    d[k++] = '-';
    while (*b && k < 126)
        d[k++] = *b++;
    d[k] = 0;
    return d;
}

/// `v` in lowercase hex without "0x" (one of num's rotating buffers).
static const char *hxs(unsigned long long v) {
    return numx(v) + 2;
}

/// `v` in exactly `digits` hex digits.
static void put_hexn(unsigned long long v, unsigned digits) {
    static const char d[] = "0123456789abcdef";
    char t[16];
    for (unsigned i = 0; i < digits && i < 16; i++)
        t[i] = d[(v >> (4 * (digits - 1 - i))) & 15];
    out_n(t, digits < 16 ? digits : 16);
}

/// A table value: four hex digits, eight if it does not fit.
static void put_h4(unsigned v) {
    put_hexn(v, v > 0xFFFF ? 8 : 4);
}

static unsigned alen(const char *s, unsigned max) {
    unsigned n = 0;
    while (n < max && s[n])
        n++;
    return n;
}

static unsigned wlen_n(const WCHAR *s, unsigned max) {
    unsigned n = 0;
    while (n < max && s[n])
        n++;
    return n;
}

/// A wide string as put_a prints a narrow one: printable ASCII and spaces
/// as is, other units as \uXXXX; "(null)" for NULL.
static void put_wide(const WCHAR *s, unsigned max) {
    if (!s) {
        out("(null)");
        return;
    }
    for (unsigned i = 0; i < max && s[i]; i++) {
        WCHAR c = s[i];
        if (c >= 0x20 && c < 0x7f && c != '\\') {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            out("\\u");
            put_hexn(c, 4);
        }
    }
}

#define FNV0 0xcbf29ce484222325ull

static unsigned long long fnv_more(unsigned long long h, const void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++) {
        h ^= ((const unsigned char *)p)[i];
        h *= 0x100000001b3ull;
    }
    return h;
}

/// Items of one line: a space before every item but the first.
static int sep_;
static void line(const char *a, const char *b) {
    head(a, b);
    sep_ = 0;
}
static void item(const char *label) {
    if (sep_)
        out(" ");
    sep_ = 1;
    out(label);
}

typedef void(__cdecl *vfn)(void);
typedef char *(__cdecl *setlocale_fn)(int, const char *);
typedef int *(__cdecl *errno_fn)(void);
typedef void(__cdecl *free_fn)(void *);
typedef size_t(__cdecl *msize_fn)(void *);
typedef unsigned(__cdecl *abort_beh_fn)(unsigned, unsigned);
typedef int(__cdecl *i_i_fn)(int);
typedef int(__cdecl *i_v_fn)(void);
typedef int(__cdecl *i_u_fn)(unsigned);
typedef unsigned(__cdecl *u_u_fn)(unsigned);
typedef unsigned(__cdecl *u_ul_fn)(unsigned, void *);
typedef void *(__cdecl *create_locale_fn)(int, const char *);
typedef void(__cdecl *free_locale_fn)(void *);

typedef void(__cdecl *iph_t)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef iph_t(__cdecl *set_iph_fn)(iph_t);
static volatile LONG app_iph_, os_iph_;
static LONG mark_a_, mark_o_;

static void __cdecl app_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&app_iph_);
}

static void __cdecl os_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&os_iph_);
}

#define LC_ALL_ 0

static setlocale_fn sl_, osl_;
static errno_fn errno_;
static free_fn free_;
static msize_fn msize_;
static char app0_[256], os0_[256];

/// Both handlers set to the counting ones (the setup family and children).
static int set_handlers(void) {
    set_iph_fn si = U(set_iph_fn, "_set_invalid_parameter_handler"),
               osi = U(set_iph_fn, "_o__set_invalid_parameter_handler");
    if (si)
        si(app_iph);
    if (osi)
        osi(os_iph);
    return si && osi;
}

static void iph_mark(void) {
    mark_a_ = app_iph_;
    mark_o_ = os_iph_;
}

/// " iph=<application calls>/<OS calls>" since iph_mark.
static void put_iph(void) {
    out(" iph=");
    dec(app_iph_ - mark_a_);
    out("/");
    dec(os_iph_ - mark_o_);
}

static int errno_get(void) {
    return errno_ ? *errno_() : -9999;
}

static void errno_set(int v) {
    if (errno_)
        *errno_() = v;
}

static void put_errno(void) {
    out(" errno=");
    dec(errno_get());
}

/// Both states back at their initial locales; true if they are.
static int loc_restore(void) {
    if (!sl_ || !osl_)
        return 0;
    if (!aeq(sl_(LC_ALL_, 0), app0_))
        sl_(LC_ALL_, app0_[0] ? app0_ : "C");
    if (!aeq(osl_(LC_ALL_, 0), os0_))
        osl_(LC_ALL_, os0_[0] ? os0_ : "C");
    return aeq(sl_(LC_ALL_, 0), app0_) && aeq(osl_(LC_ALL_, 0), os0_);
}

// ------------------------------------------------------------ setup

static void fam_setup(void) {
    // Both invalid-parameter handlers are the probe's from here on.
    obs_yn("setup", "handlers-installed", set_handlers());
    sl_ = U(setlocale_fn, "setlocale");
    osl_ = U(setlocale_fn, "_o_setlocale");
    errno_ = U(errno_fn, "_errno");
    free_ = U(free_fn, "free");
    msize_ = U(msize_fn, "_msize");
    if (sl_)
        copy_a(app0_, sl_(LC_ALL_, 0), sizeof app0_);
    if (osl_)
        copy_a(os0_, osl_(LC_ALL_, 0), sizeof os0_);
    obs_a("setup", "app-locale", app0_);
    obs_a("setup", "os-locale", os0_);
}

// ------------------------------------------------------------ tmpnam

typedef int(__cdecl *tmpnam_s_fn)(char *, size_t);
typedef int(__cdecl *wtmpnam_s_fn)(WCHAR *, size_t);

static char tdir_[MAX_PATH + 2], cwd_[MAX_PATH + 2];

static char lower(char c) {
    return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c;
}

/// The final component of `s` (after its last backslash or slash).
static const char *last_comp(const char *s) {
    const char *p = s;
    for (const char *q = s; *q; q++)
        if (*q == '\\' || *q == '/')
            p = q + 1;
    return p;
}

/// Is s[0..n) exactly `d`, ignoring ASCII case?
static int prefix_is(const char *s, unsigned n, const char *d) {
    unsigned i = 0;
    for (; i < n; i++)
        if (!d[i] || lower(s[i]) != lower(d[i]))
            return 0;
    return d[i] == 0;
}

static const char *dir_kind(const char *name) {
    unsigned n = (unsigned)(last_comp(name) - name);
    if (n == 0)
        return "none";
    if (n == 1 && name[0] == '\\')
        return "root";
    if (prefix_is(name, n, tdir_))
        return "temp";
    if (prefix_is(name, n, cwd_))
        return "cwd";
    if (n == 3 && name[1] == ':' && name[2] == '\\')
        return "drive-root";
    return "other";
}

static int digit32(char c) {
    c = lower(c);
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'v')
        return c - 'a' + 10;
    return -1;
}

/// The part of the final component before its last dot.
static unsigned stem_len(const char *f) {
    unsigned n = 0, dot = 0, seen = 0;
    for (; f[n]; n++)
        if (f[n] == '.')
            dot = n, seen = 1;
    return seen ? dot : n;
}

/// The base-32 number after the final component's last dot, -1 if none.
static long long counter(const char *name) {
    const char *f = last_comp(name);
    unsigned s = stem_len(f);
    if (f[s] != '.' || !f[s + 1])
        return -1;
    long long v = 0;
    unsigned k = 0;
    for (const char *p = f + s + 1; *p; p++, k++) {
        int d = digit32(*p);
        if (d < 0 || k > 10)
            return -1;
        v = v * 32 + d;
    }
    return v;
}

/// `v` in base `base`, lowercase.
static void in_base(char *d, unsigned long long v, unsigned base) {
    char t[40];
    int n = 0;
    do {
        t[n++] = "0123456789abcdefghijklmnopqrstuv"[v % base];
        v /= base;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
}

/// Index of `needle` in `hay` (ASCII case ignored), -1 if absent.
static int find_ci(const char *hay, const char *needle) {
    for (int i = 0; hay[i]; i++) {
        int j = 0;
        while (needle[j] && hay[i + j] && lower(hay[i + j]) == lower(needle[j]))
            j++;
        if (!needle[j])
            return i;
    }
    return -1;
}

/// The final component's form: the pid in base 32, 10 or 16 as <pidNN>,
/// the rest literal; with no pid in it, letters as "a" and digits as "9".
static void put_form(const char *f) {
    static const unsigned bases[] = {32, 10, 16};
    char p[40];
    for (unsigned b = 0; b < 3; b++) {
        in_base(p, GetCurrentProcessId(), bases[b]);
        int at = find_ci(f, p);
        if (at < 0)
            continue;
        char t[2] = {0, 0};
        for (int i = 0; i < at; i++)
            t[0] = f[i], put_a(t, 1);
        out("<pid"), dec(bases[b]), out(">");
        put_a(f + at + alen(p, 40), 300);
        return;
    }
    out("class:");
    for (const char *s = f; *s; s++) {
        char c = *s;
        if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'))
            out("a");
        else if (c >= '0' && c <= '9')
            out("9");
        else {
            char t[2] = {c, 0};
            put_a(t, 1);
        }
    }
}

/// A wide name as ASCII ('?' for anything else).
static void w2a(char *d, const WCHAR *s, unsigned cap) {
    unsigned i = 0;
    for (; s[i] && i + 1 < cap; i++)
        d[i] = s[i] < 0x80 ? (char)s[i] : '?';
    d[i] = 0;
}

static char tnm_[5][320];
static int thave_[5];
static long long tcnt_[5];

static int stem_same(const char *a, const char *b) {
    const char *fa = last_comp(a), *fb = last_comp(b);
    unsigned na = stem_len(fa), nb = stem_len(fb);
    if ((unsigned)(fa - a) != (unsigned)(fb - b) || na != nb)
        return 0;
    for (unsigned i = 0; i < (unsigned)(fa - a) + na; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// tmpnam_s (or _wtmpnam_s) in the order plain, plain, twin, twin, plain.
static void tmp_seq(const char *tag, void *plain, void *twin, int wide) {
    static const int order[5] = {0, 0, 1, 1, 0};
    static const char *const names[5] = {"1-plain", "2-plain", "3-twin", "4-twin", "5-plain"};
    static WCHAR wb[320];
    int prev = -1;
    for (int i = 0; i < 5; i++) {
        void *f = order[i] ? twin : plain;
        thave_[i] = 0;
        tcnt_[i] = -1;
        if (!f)
            continue;
        zero(tnm_[i], sizeof tnm_[i]);
        zero(wb, sizeof wb);
        errno_set(0);
        iph_mark();
        int r;
        if (wide) {
            r = ((wtmpnam_s_fn)f)(wb, 300);
            w2a(tnm_[i], wb, 300);
        } else {
            r = ((tmpnam_s_fn)f)(tnm_[i], 300);
        }
        line("tmpnam", nm(tag, names[i]));
        item("ret="), dec(r), put_iph();
        if (r == 0) {
            const char *fc = last_comp(tnm_[i]);
            thave_[i] = 1;
            tcnt_[i] = counter(tnm_[i]);
            item("dir="), out(dir_kind(tnm_[i]));
            item("len="), dec(alen(fc, 300));
            item("form="), put_form(fc);
            item("counter=");
            if (tcnt_[i] >= 0)
                dec(tcnt_[i]);
            else
                out("-");
            if (prev >= 0) {
                item("stem-vs-previous="), out(stem_same(tnm_[prev], tnm_[i]) ? "same" : "other");
                item("step=");
                if (tcnt_[prev] >= 0 && tcnt_[i] >= 0)
                    dec(tcnt_[i] - tcnt_[prev]);
                else
                    out("-");
            }
            prev = i;
        }
        out("\n");
    }
    // Did a name repeat?
    int rep = 0;
    for (int i = 0; i < 5; i++)
        for (int j = i + 1; j < 5; j++)
            if (thave_[i] && thave_[j] && same(tnm_[i], tnm_[j]))
                rep = 1;
    obs_yn("tmpnam", nm(tag, "name-repeated"), rep);
    if (thave_[1] && thave_[2]) {
        const char *v = "other";
        if (!stem_same(tnm_[1], tnm_[2]))
            v = "own-stem";
        else if (tcnt_[1] >= 0 && tcnt_[2] == tcnt_[1] + 1)
            v = "continues";
        else if (tcnt_[0] >= 0 && tcnt_[2] == tcnt_[0])
            v = "restarts";
        obs_s("tmpnam", nm(tag, "twin-after-plain"), v);
    }
    if (thave_[3] && thave_[4]) {
        const char *v = "other";
        if (tcnt_[3] >= 0 && tcnt_[4] == tcnt_[3] + 1)
            v = "after-twin";
        else if (tcnt_[1] >= 0 && tcnt_[4] == tcnt_[1] + 1)
            v = "after-plain";
        obs_s("tmpnam", nm(tag, "plain-after-twin"), v);
    }
}

static void fam_tmpnam(void) {
    DWORD n = GetTempPathA(MAX_PATH, tdir_);
    if (n == 0 || n > MAX_PATH)
        tdir_[0] = 0;
    n = GetCurrentDirectoryA(MAX_PATH, cwd_);
    if (n && n < MAX_PATH && cwd_[n - 1] != '\\')
        cwd_[n] = '\\', cwd_[n + 1] = 0;
    tmpnam_s_fn p = U(tmpnam_s_fn, "tmpnam_s"), o = U(tmpnam_s_fn, "_o_tmpnam_s");
    wtmpnam_s_fn wp = U(wtmpnam_s_fn, "_wtmpnam_s"), wo = U(wtmpnam_s_fn, "_o__wtmpnam_s");
    if (p)
        tmp_seq("narrow", (void *)p, (void *)o, 0);
    static char last_narrow[320];
    copy_a(last_narrow, thave_[4] ? tnm_[4] : thave_[1] ? tnm_[1] : "", sizeof last_narrow);
    if (wp) {
        tmp_seq("wide", (void *)wp, (void *)wo, 1);
        int w0 = thave_[0];
        if (last_narrow[0] && w0) {
            obs_s("tmpnam", "wide-stem-vs-narrow", stem_same(last_narrow, tnm_[0]) ? "same" : "other");
            long long ln = counter(last_narrow);
            line("tmpnam", "wide-first-counter-minus-narrow-last");
            if (ln >= 0 && tcnt_[0] >= 0)
                dec(tcnt_[0] - ln);
            else
                out("-");
            out("\n");
        }
    }
}

// ------------------------------------------------------------ timenames

struct tm_ {
    int sec, min, hour, mday, mon, year, wday, yday, isdst;
};
// Tuesday 2024-03-05 14:07:09.
static const struct tm_ tm0_ = {9, 7, 14, 5, 2, 124, 2, 64, 0};
static const char fmt_a_[] = "%a|%A|%b|%B|%p|%x|%X|%c|%#x";
static const WCHAR fmt_w_[] = L"%a|%A|%b|%B|%p|%x|%X|%c|%#x";

typedef char *(__cdecl *sget_fn)(void);
typedef WCHAR *(__cdecl *wget_fn)(void);
typedef void *(__cdecl *tget_fn)(void);
typedef size_t(__cdecl *sftime_fn)(char *, size_t, const char *, const void *, void *);
typedef size_t(__cdecl *wftime_fn)(WCHAR *, size_t, const WCHAR *, const void *, void *);

typedef struct {
    sget_fn days, months;
    tget_fn tn;
    sftime_fn sf;
    wget_fn wdays, wmonths;
    tget_fn wtn;
    wftime_fn wsf;
} tnfns;
static tnfns tp_, to_;

static void tn_resolve(tnfns *f, int twin) {
    f->days = U(sget_fn, twin ? "_o__Getdays" : "_Getdays");
    f->months = U(sget_fn, twin ? "_o__Getmonths" : "_Getmonths");
    f->tn = U(tget_fn, twin ? "_o__Gettnames" : "_Gettnames");
    f->sf = U(sftime_fn, twin ? "_o__Strftime" : "_Strftime");
    f->wdays = U(wget_fn, twin ? "_o__W_Getdays" : "_W_Getdays");
    f->wmonths = U(wget_fn, twin ? "_o__W_Getmonths" : "_W_Getmonths");
    f->wtn = U(tget_fn, twin ? "_o__W_Gettnames" : "_W_Gettnames");
    f->wsf = U(wftime_fn, twin ? "_o__Wcsftime" : "_Wcsftime");
}

/// A string in a block at `s` with `room` bytes left: wide if its second
/// and fourth bytes are zero and its first is not.
static int wide_at(const unsigned char *s, size_t room) {
    return room >= 4 && s[0] && !s[1] && !s[3];
}

/// The _Gettnames block `b`: its _msize, then (with `print`) one line per
/// 8-byte word before the first string. Returns a hash of the block's
/// layout and strings (1 if its size is unusable), never of an address.
static unsigned long long tn_walk(const char *tag_in, const unsigned char *b, int print) {
    static char tag[96];
    copy_a(tag, tag_in, sizeof tag);
    size_t n = (size_t)-1;
    DWORD x = 0;
    __try {
        n = msize_ ? msize_((void *)b) : (size_t)-1;
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    if (print) {
        head("timenames", nm(tag, "size"));
        if (x)
            out("exception "), hex(x);
        else
            dec((long long)n);
        out("\n");
    }
    if (x || n < 8 || n > 0x10000)
        return 1;
    uintptr_t base = (uintptr_t)b;
    size_t lim = n;
    unsigned long long h = fnv_more(FNV0, &n, sizeof n);
    unsigned words = 0;
    for (size_t off = 0; off + 8 <= lim; off += 8) {
        unsigned long long w = *(const unsigned long long *)(b + off);
        words++;
        if (print)
            head("timenames", nm(tag, nm("p", num((long long)off))));
        if (w >= base && w < base + n) {
            size_t t = (size_t)(w - base);
            if (t > off && t < lim)
                lim = t;
            const unsigned char *s = b + t;
            size_t room = n - t;
            int wide = wide_at(s, room);
            unsigned bytes = wide ? 2 * wlen_n((const WCHAR *)s, (unsigned)(room / 2)) : alen((const char *)s, (unsigned)room);
            h = fnv_more(h, &t, sizeof t);
            h = fnv_more(h, &wide, sizeof wide);
            h = fnv_more(h, s, bytes);
            if (print) {
                dec((long long)t);
                out(wide ? " w " : " a ");
                if (!bytes)
                    out("(empty)");
                else if (wide)
                    put_wide((const WCHAR *)s, bytes / 2);
                else
                    put_a((const char *)s, bytes);
            }
        } else {
            unsigned lo = (unsigned)w, hi = (unsigned)(w >> 32);
            int small = lo < 0x10000 && hi < 0x10000;
            if (small)
                h = fnv_more(h, &w, sizeof w);
            else
                h = fnv_more(h, "o", 1);
            if (print) {
                if (small)
                    out("value "), hex(w);
                else
                    out("outside");
            }
        }
        if (print)
            out("\n");
    }
    if (print) {
        line("timenames", nm(tag, "table"));
        item("words="), dec(words);
        item("strings-from="), dec((long long)lim);
        out("\n");
    }
    return h;
}

static void sf_line(const char *name, sftime_fn f, void *tn) {
    static char b[512];
    if (!f)
        return;
    zero(b, sizeof b);
    DWORD x = 0;
    size_t r = 0;
    iph_mark();
    __try {
        r = f(b, sizeof b, fmt_a_, &tm0_, tn);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    head("timenames", name);
    if (x) {
        out("exception "), hex(x);
    } else {
        dec((long long)r);
        put_iph();
        out(" ");
        if (r && r < sizeof b)
            put_a(b, (unsigned)r);
        else
            out("-");
    }
    out("\n");
}

static void wsf_line(const char *name, wftime_fn f, void *tn) {
    static WCHAR b[512];
    if (!f)
        return;
    zero(b, sizeof b);
    DWORD x = 0;
    size_t r = 0;
    iph_mark();
    __try {
        r = f(b, 512, fmt_w_, &tm0_, tn);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    head("timenames", name);
    if (x) {
        out("exception "), hex(x);
    } else {
        dec((long long)r);
        put_iph();
        out(" ");
        if (r && r < 512)
            put_wide(b, (unsigned)r);
        else
            out("-");
    }
    out("\n");
}

/// A hash of what function `k` of `f` gives under the current locales (0
/// if it is missing, 2 for NULL).
static unsigned long long tn_sig(const tnfns *f, int k) {
    static char b[512];
    static WCHAR wb[512];
    unsigned long long h = FNV0;
    switch (k) {
    case 0:
    case 1: {
        sget_fn g = k ? f->months : f->days;
        if (!g)
            return 0;
        char *s = g();
        if (!s)
            return 2;
        h = fnv_more(h, s, alen(s, 8192));
        free_(s);
        return h;
    }
    case 2:
    case 6: {
        tget_fn g = k == 2 ? f->tn : f->wtn;
        if (!g)
            return 0;
        void *p = g();
        if (!p)
            return 2;
        h = tn_walk("sig", (const unsigned char *)p, 0);
        free_(p);
        return h;
    }
    case 3: {
        if (!f->sf)
            return 0;
        zero(b, sizeof b);
        size_t r = f->sf(b, sizeof b, fmt_a_, &tm0_, 0);
        h = fnv_more(h, &r, sizeof r);
        return fnv_more(h, b, r < sizeof b ? (unsigned)r : 0);
    }
    case 4:
    case 5: {
        wget_fn g = k == 5 ? f->wmonths : f->wdays;
        if (!g)
            return 0;
        WCHAR *s = g();
        if (!s)
            return 2;
        h = fnv_more(h, s, 2 * wlen_n(s, 8192));
        free_(s);
        return h;
    }
    default: {
        if (!f->wsf)
            return 0;
        zero(wb, sizeof wb);
        size_t r = f->wsf(wb, 512, fmt_w_, &tm0_, 0);
        h = fnv_more(h, &r, sizeof r);
        return fnv_more(h, wb, r < 512 ? 2 * (unsigned)r : 0);
    }
    }
}

static const char *const tn_kind_[8] = {"getdays",   "getmonths",   "gettnames",   "strftime",
                                        "w-getdays", "w-getmonths", "w-gettnames", "wcsftime"};

static const char *tn_rel(unsigned long long s, unsigned long long a, unsigned long long o) {
    if (!s)
        return "missing";
    if (a == o)
        return s == a ? "both" : "neither";
    if (s == a)
        return "app";
    if (s == o)
        return "os";
    return "neither";
}

/// The application at locale `x` and the OS state at `y`: which locale
/// each plain function and each twin follows.
static void tn_pair(const char *x, const char *y) {
    static unsigned long long sx[8], sy[8];
    sl_(LC_ALL_, x);
    for (int k = 0; k < 8; k++)
        sx[k] = tn_sig(&tp_, k);
    sl_(LC_ALL_, y);
    for (int k = 0; k < 8; k++)
        sy[k] = tn_sig(&tp_, k);
    sl_(LC_ALL_, x);
    osl_(LC_ALL_, y);
    for (int who = 0; who < 2; who++) {
        line("timenames", nm(who ? "twin" : "plain", nm(nm("app", x), nm("os", y))));
        for (int k = 0; k < 8; k++) {
            item(tn_kind_[k]);
            out("=");
            out(tn_rel(tn_sig(who ? &to_ : &tp_, k), sx[k], sy[k]));
        }
        out("\n");
    }
}

static const char *const tn_locs_[3] = {"C", "en-US", "de-DE"};
static void *tnb_[3], *wtnb_[3];

static void fam_timenames(void) {
    tn_resolve(&tp_, 0);
    tn_resolve(&to_, 1);
    if (!sl_ || !osl_ || !free_)
        return;
    for (unsigned i = 0; i < 3; i++) {
        const char *loc = tn_locs_[i];
        obs_a("timenames", nm(loc, "set"), sl_(LC_ALL_, loc));
        if (tp_.days) {
            char *s = tp_.days();
            obs_a("timenames", nm(loc, "getdays"), s);
            if (s)
                free_(s);
        }
        if (tp_.months) {
            char *s = tp_.months();
            obs_a("timenames", nm(loc, "getmonths"), s);
            if (s)
                free_(s);
        }
        if (tp_.wdays) {
            WCHAR *s = tp_.wdays();
            head("timenames", nm(loc, "w-getdays"));
            put_wide(s, 4096);
            out("\n");
            if (s)
                free_(s);
        }
        if (tp_.wmonths) {
            WCHAR *s = tp_.wmonths();
            head("timenames", nm(loc, "w-getmonths"));
            put_wide(s, 4096);
            out("\n");
            if (s)
                free_(s);
        }
        unsigned long long ha = 0, hw = 0;
        if (tp_.tn) {
            tnb_[i] = tp_.tn();
            obs_yn("timenames", nm(loc, "gettnames-non-null"), tnb_[i] != 0);
            if (tnb_[i])
                ha = tn_walk(nm(loc, "gettnames"), (const unsigned char *)tnb_[i], i < 2);
        }
        if (tp_.wtn) {
            wtnb_[i] = tp_.wtn();
            obs_yn("timenames", nm(loc, "w-gettnames-non-null"), wtnb_[i] != 0);
            if (wtnb_[i]) {
                hw = tn_walk(nm(loc, "w-gettnames"), (const unsigned char *)wtnb_[i], 0);
                obs_yn("timenames", nm(loc, "w-gettnames-same-as-gettnames"), ha && hw == ha);
                if (i < 2 && hw != ha)
                    tn_walk(nm(loc, "w-gettnames"), (const unsigned char *)wtnb_[i], 1);
            }
        }
    }
    // _Strftime and _Wcsftime under each locale, with NULL and each block.
    for (unsigned i = 0; i < 3; i++) {
        const char *loc = tn_locs_[i];
        sl_(LC_ALL_, loc);
        sf_line(nm(loc, "strftime-null"), tp_.sf, 0);
        for (unsigned j = 0; j < 3; j++)
            if (tnb_[j])
                sf_line(nm(loc, nm("strftime-block", tn_locs_[j])), tp_.sf, tnb_[j]);
        wsf_line(nm(loc, "wcsftime-null"), tp_.wsf, 0);
        for (unsigned j = 0; j < 3; j++)
            if (wtnb_[j])
                wsf_line(nm(loc, nm("wcsftime-block", tn_locs_[j])), tp_.wsf, wtnb_[j]);
    }
    // The twins with a block, both states at "C".
    sl_(LC_ALL_, "C");
    osl_(LC_ALL_, "C");
    if (tnb_[2])
        sf_line("twin-C-strftime-block-de-DE", to_.sf, tnb_[2]);
    if (wtnb_[2])
        wsf_line("twin-C-wcsftime-block-de-DE", to_.wsf, wtnb_[2]);
    for (unsigned j = 0; j < 3; j++) {
        if (tnb_[j])
            free_(tnb_[j]);
        if (wtnb_[j])
            free_(wtnb_[j]);
        tnb_[j] = wtnb_[j] = 0;
    }
    // Which state's locale each function reads (nothing to compare without
    // a plain function).
    if (!tp_.days && !tp_.months && !tp_.tn && !tp_.sf && !tp_.wdays && !tp_.wmonths && !tp_.wtn && !tp_.wsf) {
        obs_yn("timenames", "restored", loc_restore());
        return;
    }
    tn_pair("de-DE", "C");
    tn_pair("C", "de-DE");
    tn_pair("en-US", "C");
    tn_pair("C", "en-US");
    obs_yn("timenames", "restored", loc_restore());
}

// ------------------------------------------------------------ typeinfo

/// A type_info as the MSVC ABI lays it out: the vftable, then the
/// __std_type_info_data the name functions take.
typedef struct {
    void *vft;
    const char *undec;
    char dec[64];
} tinfo_;
typedef const char *(__cdecl *tiname_fn)(void *, SLIST_HEADER *);
typedef void(__cdecl *tidestroy_fn)(SLIST_HEADER *);

static SLIST_HEADER lista_, listb_;
static tinfo_ ti_[24];
static unsigned ti_next_;

static tinfo_ *ti_new(const char *dec) {
    tinfo_ *t = &ti_[ti_next_++ % 24];
    zero(t, sizeof *t);
    copy_a(t->dec, dec, sizeof t->dec);
    return t;
}

static const char *ti_call(tiname_fn f, tinfo_ *t, SLIST_HEADER *l, DWORD *x) {
    const char *r = 0;
    DWORD c = 0;
    __try {
        r = f(&t->undec, l);
    } __except (c = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    *x = c;
    return r;
}

/// The result's offset in the list's first node, or "other".
static void put_node_offset(const char *r, SLIST_HEADER *l) {
    PSLIST_ENTRY e = RtlFirstEntrySList(l);
    uintptr_t a = (uintptr_t)r, b = (uintptr_t)e;
    if (r && e && a >= b && a - b < 256)
        dec((long long)(a - b));
    else
        out(e ? "other" : "no-node");
}

static void ti_name(const char *who, const char *tag, tiname_fn f, const char *dec_name, SLIST_HEADER *l) {
    tinfo_ *t = ti_new(dec_name);
    int d0 = QueryDepthSList(l);
    DWORD x;
    iph_mark();
    const char *r = ti_call(f, t, l, &x);
    line("typeinfo", nm(who, tag));
    if (x) {
        item("exception "), hex(x), out("\n");
        return;
    }
    item("filled="), out(yn(t->undec != 0));
    item("field="), out(t->undec == r ? "same" : "other");
    item("depth-change="), dec(QueryDepthSList(l) - d0);
    item("node-offset="), put_node_offset(r, l);
    put_iph();
    item("text=");
    if (r)
        put_a(r, 300);
    else
        out("(null)");
    out("\n");
}

static const struct {
    const char *tag, *dec;
} ti_names_[] = {
    {"int", ".H"},
    {"class-foo", ".?AVfoo@@"},
    {"char-ptr", ".PEAD"},
    {"struct-ns-bar", ".?AUbar@ns@@"},
    {"enum-color", ".?AW4color@@"},
    {"fn-ptr", ".P6AXXZ"},
    {"vector-int", ".?AV?$vector@HV?$allocator@H@std@@@std@@"},
};

static void fam_typeinfo(void) {
    tiname_fn p = U(tiname_fn, "__std_type_info_name"), o = U(tiname_fn, "_o___std_type_info_name");
    tidestroy_fn dp = U(tidestroy_fn, "__std_type_info_destroy_list"),
                 dq = U(tidestroy_fn, "_o___std_type_info_destroy_list");
    InitializeSListHead(&lista_);
    InitializeSListHead(&listb_);
    for (unsigned i = 0; i < sizeof ti_names_ / sizeof ti_names_[0]; i++) {
        if (p)
            ti_name("plain", ti_names_[i].tag, p, ti_names_[i].dec, &lista_);
        if (o)
            ti_name("twin", ti_names_[i].tag, o, ti_names_[i].dec, &listb_);
    }
    if (p && o) {
        DWORD x1, x2;
        // One object, both functions, one list.
        tinfo_ *t = ti_new(".?AVfoo@@");
        int d0 = QueryDepthSList(&lista_);
        const char *r1 = ti_call(p, t, &lista_, &x1);
        int d1 = QueryDepthSList(&lista_);
        const char *r2 = ti_call(o, t, &lista_, &x2);
        line("typeinfo", "same-object-plain-then-twin");
        item("second="), out(x1 || x2 ? "exception" : r1 == r2 ? "same" : "other");
        item("plain-depth-change="), dec(d1 - d0);
        item("twin-depth-change="), dec(QueryDepthSList(&lista_) - d1);
        out("\n");
        t = ti_new(".?AUbar@ns@@");
        d0 = QueryDepthSList(&lista_);
        r1 = ti_call(o, t, &lista_, &x1);
        d1 = QueryDepthSList(&lista_);
        r2 = ti_call(p, t, &lista_, &x2);
        line("typeinfo", "same-object-twin-then-plain");
        item("second="), out(x1 || x2 ? "exception" : r1 == r2 ? "same" : "other");
        item("twin-depth-change="), dec(d1 - d0);
        item("plain-depth-change="), dec(QueryDepthSList(&lista_) - d1);
        out("\n");
        // Two objects of one type, plain then twin, one list.
        tinfo_ *ta = ti_new(".?AVfoo@@"), *tb = ti_new(".?AVfoo@@");
        d0 = QueryDepthSList(&lista_);
        r1 = ti_call(p, ta, &lista_, &x1);
        d1 = QueryDepthSList(&lista_);
        r2 = ti_call(o, tb, &lista_, &x2);
        line("typeinfo", "fresh-objects-plain-then-twin");
        item("second="), out(x1 || x2 ? "exception" : r1 == r2 ? "same" : "other");
        item("plain-depth-change="), dec(d1 - d0);
        item("twin-depth-change="), dec(QueryDepthSList(&lista_) - d1);
        item("twin-text-same="), out(yn(!x1 && !x2 && r1 && r2 && same(r1, r2)));
        out("\n");
    }
    // A _UndecoratedName already set is returned as it is.
    static const char preset[] = "preset-name";
    for (int who = 0; who < 2; who++) {
        tiname_fn f = who ? o : p;
        if (!f)
            continue;
        tinfo_ *t = ti_new(".H");
        t->undec = preset;
        int d0 = QueryDepthSList(&lista_);
        DWORD x;
        const char *r = ti_call(f, t, &lista_, &x);
        line("typeinfo", nm(who ? "twin" : "plain", "preset-field"));
        item("returned="), out(x ? "exception" : r == preset ? "field" : "other");
        item("depth-change="), dec(QueryDepthSList(&lista_) - d0);
        out("\n");
    }
    if (dp) {
        int d0 = QueryDepthSList(&lista_);
        dp(&lista_);
        line("typeinfo", "plain-destroy-list-a");
        item("depth-before="), dec(d0);
        item("depth-after="), dec(QueryDepthSList(&lista_));
        out("\n");
    }
    if (dq) {
        int d0 = QueryDepthSList(&listb_);
        dq(&listb_);
        line("typeinfo", "twin-destroy-list-b");
        item("depth-before="), dec(d0);
        item("depth-after="), dec(QueryDepthSList(&listb_));
        out("\n");
    } else if (dp) {
        dp(&listb_);
    }
}

// ------------------------------------------------------------ mbrtoc

typedef size_t(__cdecl *mbrtoc_fn)(void *, const char *, size_t, void *);
static mbrtoc_fn c16_[2], c32_[2];
static const char *const who_[2] = {"plain", "twin"};

/// Clears `f`'s internal state: the reset call, then single characters
/// that collect a pending low surrogate.
static void mc_reset(mbrtoc_fn f) {
    unsigned c;
    if (!f)
        return;
    for (int i = 0; i < 2; i++) {
        f(&c, 0, 0, 0);
        f(&c, "x", 1, 0);
        f(&c, "x", 1, 0);
    }
}

static void mc_reset_all(void) {
    for (int i = 0; i < 2; i++) {
        mc_reset(c16_[i]);
        mc_reset(c32_[i]);
    }
}

/// One call with the internal state: "<label>=<result>:<char>", errno
/// after -1.
static void mc_step(const char *label, mbrtoc_fn f, const char *s, size_t n, int w32) {
    unsigned c = 0xFFFFFFFFu;
    DWORD x = 0;
    long long r = 0;
    errno_set(0);
    __try {
        r = (long long)f(&c, s, n, 0);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    item(label);
    out("=");
    if (x) {
        out("exception:"), hex(x);
        return;
    }
    dec(r);
    out(":");
    if (w32 ? c == 0xFFFFFFFFu : (c & 0xFFFF) == 0xFFFF)
        out("-");
    else
        hex(w32 ? c : (c & 0xFFFF));
    if (r == -1)
        out(":e"), dec(errno_get());
}

/// "\xC3" to fs[a], then "\xA4" (completing U+00E4) to fs[b].
static void mc_2byte(const char *kind, mbrtoc_fn *fs, int w32, int a, int b) {
    if (!fs[a] || !fs[b])
        return;
    mc_reset_all();
    line("mbrtoc", nm(kind, nm(who_[a], who_[b])));
    mc_step("first", fs[a], "\xC3", 1, w32);
    mc_step("second", fs[b], "\xA4", 1, w32);
    out("\n");
    mc_reset_all();
}

/// U+1F600 split in halves across c16_[a] and c16_[b], then "x" to
/// c16_[c] (where a pending low surrogate comes out as -3).
static void mc_4byte16(int a, int b, int c) {
    if (!c16_[a] || !c16_[b] || !c16_[c])
        return;
    mc_reset_all();
    line("mbrtoc", nm("c16-4byte-split", nm(who_[a], nm(who_[b], who_[c]))));
    mc_step("first", c16_[a], "\xF0\x9F", 2, 0);
    mc_step("second", c16_[b], "\x98\x80", 2, 0);
    mc_step("third", c16_[c], "x", 1, 0);
    out("\n");
    mc_reset_all();
}

/// U+1F600 whole to c16_[a], then "x" to c16_[b].
static void mc_low16(int a, int b) {
    if (!c16_[a] || !c16_[b])
        return;
    mc_reset_all();
    line("mbrtoc", nm("c16-low", nm(who_[a], who_[b])));
    mc_step("first", c16_[a], "\xF0\x9F\x98\x80", 4, 0);
    mc_step("second", c16_[b], "x", 1, 0);
    out("\n");
    mc_reset_all();
}

/// U+1F600 split in halves across c32_[a] and c32_[b].
static void mc_4byte32(int a, int b) {
    if (!c32_[a] || !c32_[b])
        return;
    mc_reset_all();
    line("mbrtoc", nm("c32-4byte-split", nm(who_[a], who_[b])));
    mc_step("first", c32_[a], "\xF0\x9F", 2, 1);
    mc_step("second", c32_[b], "\x98\x80", 2, 1);
    out("\n");
    mc_reset_all();
}

/// "\xC3" to one function, "\xA4" to another of the other width.
static void mc_cross(const char *name, mbrtoc_fn f1, int w1, mbrtoc_fn f2, int w2) {
    if (!f1 || !f2)
        return;
    mc_reset_all();
    line("mbrtoc", name);
    mc_step("first", f1, "\xC3", 1, w1);
    mc_step("second", f2, "\xA4", 1, w2);
    out("\n");
    mc_reset_all();
}

static void fam_mbrtoc(void) {
    c16_[0] = U(mbrtoc_fn, "mbrtoc16");
    c16_[1] = U(mbrtoc_fn, "_o_mbrtoc16");
    c32_[0] = U(mbrtoc_fn, "mbrtoc32");
    c32_[1] = U(mbrtoc_fn, "_o_mbrtoc32");
    if (!sl_ || !osl_)
        return;
    // The application at "C": is the input UTF-8 anyway?
    sl_(LC_ALL_, "C");
    if (c16_[0]) {
        mc_reset_all();
        line("mbrtoc", "c16-app-C-whole-2byte");
        mc_step("first", c16_[0], "\xC3\xA4", 2, 0);
        out("\n");
    }
    obs_a("mbrtoc", "app-set-utf8", sl_(LC_ALL_, ".UTF8"));
    obs_a("mbrtoc", "os-set-utf8", osl_(LC_ALL_, ".UTF8"));
    for (int a = 0; a < 2; a++)
        for (int b = 0; b < 2; b++)
            mc_2byte("c16-2byte", c16_, 0, a, b);
    for (int a = 0; a < 2; a++)
        for (int b = 0; b < 2; b++)
            mc_2byte("c32-2byte", c32_, 1, a, b);
    static const int split[6][3] = {{0, 0, 0}, {0, 1, 1}, {1, 0, 0}, {0, 0, 1}, {1, 1, 0}, {1, 1, 1}};
    for (int i = 0; i < 6; i++)
        mc_4byte16(split[i][0], split[i][1], split[i][2]);
    for (int a = 0; a < 2; a++)
        for (int b = 0; b < 2; b++)
            mc_low16(a, b);
    for (int a = 0; a < 2; a++)
        for (int b = 0; b < 2; b++)
            mc_4byte32(a, b);
    // One internal state for both widths?
    mc_cross("c16-then-c32-plain", c16_[0], 0, c32_[0], 1);
    mc_cross("c32-then-c16-plain", c32_[0], 1, c16_[0], 0);
    mc_cross("c16-then-c32-twin", c16_[1], 0, c32_[1], 1);
    obs_yn("mbrtoc", "restored", loc_restore());
}

// ------------------------------------------------------------ mbctombb

#define NBB 158
#define NCR 251
static unsigned bb_in_[NBB], cr_in_[NCR];

typedef struct {
    unsigned bb[NBB], cb[NBB], cr[NCR];
} mtab;
static mtab t0_, t932_, tx_;

typedef struct {
    u_u_fn bb, cb;
    u_ul_fn bbl, cbl;
} mfns;
static mfns mp_, mo_;

static void mt_inputs(void) {
    unsigned k = 0;
    for (unsigned c = 0x20; c <= 0x7e; c++)
        bb_in_[k++] = c;
    for (unsigned c = 0xa1; c <= 0xdf; c++)
        bb_in_[k++] = c;
    k = 0;
    for (unsigned c = 0x8140; c <= 0x8197; c++)
        cr_in_[k++] = c;
    for (unsigned c = 0x824f; c <= 0x829a; c++)
        cr_in_[k++] = c;
    for (unsigned c = 0x8340; c <= 0x8396; c++)
        cr_in_[k++] = c;
}

/// The three tables through `f` (its _l forms with `loc` when `use_l`).
static int mt_fill(mtab *t, const mfns *f, int use_l, void *loc) {
    if (use_l ? (!f->bbl || !f->cbl) : (!f->bb || !f->cb))
        return 0;
    for (unsigned i = 0; i < NBB; i++)
        t->bb[i] = use_l ? f->bbl(bb_in_[i], loc) : f->bb(bb_in_[i]);
    for (unsigned i = 0; i < NBB; i++)
        t->cb[i] = use_l ? f->cbl(t->bb[i], loc) : f->cb(t->bb[i]);
    for (unsigned i = 0; i < NCR; i++)
        t->cr[i] = use_l ? f->cbl(cr_in_[i], loc) : f->cb(cr_in_[i]);
    return 1;
}

static int mt_eq(const mtab *a, const mtab *b) {
    for (unsigned i = 0; i < NBB; i++)
        if (a->bb[i] != b->bb[i] || a->cb[i] != b->cb[i])
            return 0;
    for (unsigned i = 0; i < NCR; i++)
        if (a->cr[i] != b->cr[i])
            return 0;
    return 1;
}

static int have0_, have932_;

/// Which plain table `t` is: "932", "0", "both" or "neither".
static const char *mt_rel(const mtab *t) {
    int a = have932_ && mt_eq(t, &t932_), b = have0_ && mt_eq(t, &t0_);
    return a && b ? "both" : a ? "932" : b ? "0" : "neither";
}

/// `v[from..to)` in lines of 16, each named after its first input.
static void mt_rows(const char *name, const unsigned *in, const unsigned *v, unsigned from, unsigned to) {
    for (unsigned i = from; i < to; i += 16) {
        head("mbctombb", nm(name, hxs(in[i])));
        for (unsigned j = i; j < to && j < i + 16; j++) {
            if (j > i)
                out(" ");
            put_h4(v[j]);
        }
        out("\n");
    }
}

/// Identity or not, with the first changed pairs "<in>:<out>".
static void mt_ident(const char *name, const unsigned *in, const unsigned *v, unsigned n) {
    unsigned changed = 0;
    for (unsigned i = 0; i < n; i++)
        changed += in[i] != v[i];
    line("mbctombb", name);
    item("identity="), out(yn(changed == 0));
    item("changed="), dec(changed);
    unsigned shown = 0;
    for (unsigned i = 0; i < n && shown < 24; i++)
        if (in[i] != v[i]) {
            item(hxs(in[i])), out(":"), put_h4(v[i]);
            shown++;
        }
    out("\n");
}

static void fam_mbctombb(void) {
    mp_.bb = U(u_u_fn, "_mbbtombc");
    mp_.cb = U(u_u_fn, "_mbctombb");
    mp_.bbl = U(u_ul_fn, "_mbbtombc_l");
    mp_.cbl = U(u_ul_fn, "_mbctombb_l");
    mo_.bb = U(u_u_fn, "_o__mbbtombc");
    mo_.cb = U(u_u_fn, "_o__mbctombb");
    mo_.bbl = U(u_ul_fn, "_o__mbbtombc_l");
    mo_.cbl = U(u_ul_fn, "_o__mbctombb_l");
    i_i_fn sp = U(i_i_fn, "_setmbcp"), osp = U(i_i_fn, "_o__setmbcp");
    i_v_fn gp = U(i_v_fn, "_getmbcp"), ogp = U(i_v_fn, "_o__getmbcp");
    create_locale_fn cl = U(create_locale_fn, "_create_locale");
    free_locale_fn fl = U(free_locale_fn, "_free_locale");
    if (!sp || !gp || !osp || !ogp)
        return;
    mt_inputs();
    int a0 = gp(), o0 = ogp();
    obs("mbctombb", "app-initial-page", a0);
    obs("mbctombb", "os-initial-page", o0);
    obs("mbctombb", "app-set-0", sp(0));
    obs("mbctombb", "os-set-0", osp(0));
    have0_ = mt_fill(&t0_, &mp_, 0, 0);
    if (have0_) {
        mt_ident("0-bbtombc", bb_in_, t0_.bb, NBB);
        mt_ident("0-ctombb-of-bbtombc", t0_.bb, t0_.cb, NBB);
        mt_ident("0-ctombb", cr_in_, t0_.cr, NCR);
    }
    obs("mbctombb", "app-set-932", sp(932));
    obs("mbctombb", "os-set-932", osp(932));
    have932_ = mt_fill(&t932_, &mp_, 0, 0);
    if (have932_) {
        mt_rows("932-bbtombc", bb_in_, t932_.bb, 0, 95);
        mt_rows("932-bbtombc", bb_in_, t932_.bb, 95, NBB);
        mt_rows("932-ctombb-of-bbtombc", bb_in_, t932_.cb, 0, 95);
        mt_rows("932-ctombb-of-bbtombc", bb_in_, t932_.cb, 95, NBB);
        mt_rows("932-ctombb", cr_in_, t932_.cr, 0, 88);
        mt_rows("932-ctombb", cr_in_, t932_.cr, 88, 164);
        mt_rows("932-ctombb", cr_in_, t932_.cr, 164, NCR);
    }
    // Both states at 932.
    if (mt_fill(&tx_, &mp_, 1, 0))
        obs_s("mbctombb", "plain-l-null-both-932", mt_rel(&tx_));
    if (mt_fill(&tx_, &mo_, 0, 0))
        obs_s("mbctombb", "twin-both-932", mt_rel(&tx_));
    if (mt_fill(&tx_, &mo_, 1, 0))
        obs_s("mbctombb", "twin-l-null-both-932", mt_rel(&tx_));
    // A passed locale's page.
    static const char *const locs[] = {"C", "ja-JP"};
    for (unsigned i = 0; i < 2; i++) {
        if (!cl || !mp_.bbl || !mp_.cbl)
            break;
        void *L = cl(LC_ALL_, locs[i]);
        line("mbctombb", nm("plain-l-locale", locs[i]));
        if (!L)
            item("no-locale");
        else if (mt_fill(&tx_, &mp_, 1, L))
            item(mt_rel(&tx_));
        else
            item("-");
        if (L && mt_fill(&tx_, &mo_, 1, L))
            item("twin="), out(mt_rel(&tx_));
        out("\n");
        if (L && fl)
            fl(L);
    }
    // The states' pages crossed.
    for (int k = 0; k < 2; k++) {
        const char *tag = k ? "app-932-os-0" : "app-0-os-932";
        sp(k ? 932 : 0);
        osp(k ? 0 : 932);
        if (mt_fill(&tx_, &mp_, 0, 0))
            obs_s("mbctombb", nm("plain", tag), mt_rel(&tx_));
        if (mt_fill(&tx_, &mp_, 1, 0))
            obs_s("mbctombb", nm("plain-l-null", tag), mt_rel(&tx_));
        if (mt_fill(&tx_, &mo_, 0, 0))
            obs_s("mbctombb", nm("twin", tag), mt_rel(&tx_));
        if (mt_fill(&tx_, &mo_, 1, 0))
            obs_s("mbctombb", nm("twin-l-null", tag), mt_rel(&tx_));
    }
    sp(a0);
    osp(o0);
    obs_yn("mbctombb", "restored", gp() == a0 && ogp() == o0);
}

// ------------------------------------------------------------ mbcs

typedef unsigned char *(__cdecl *pb_fn)(void);
typedef int(__cdecl *mbsbtype_fn)(const unsigned char *, size_t);
typedef size_t(__cdecl *mbsncnt_fn)(const unsigned char *, size_t);

/// The bytes 0x00..0xff `f` accepts, as ranges "lo-hi,...".
static void put_ranges(i_u_fn f) {
    int first = 1, start = -1;
    for (int c = 0; c <= 256; c++) {
        int in = c < 256 && f((unsigned)c);
        if (in && start < 0)
            start = c;
        if (!in && start >= 0) {
            if (!first)
                out(",");
            first = 0;
            put_hexn((unsigned)start, 2);
            if (c - 1 != start)
                out("-"), put_hexn((unsigned)(c - 1), 2);
            start = -1;
        }
    }
    if (first)
        out("none");
}

static void fam_mbcs(void) {
    i_i_fn sp = U(i_i_fn, "_setmbcp");
    i_v_fn gp = U(i_v_fn, "_getmbcp");
    if (!sp || !gp)
        return;
    int a0 = gp();
    obs("mbcs", "set-932", sp(932));
    static const struct {
        const char *name;
        unsigned c;
    } cls[] = {
        {"_ismbcalpha", 0x8260}, {"_ismbclower", 0x8281}, {"_ismbcupper", 0x8260},
        {"_ismbcdigit", 0x824F}, {"_ismbcspace", 0x8140}, {"_ismbcpunct", 0x8141},
        {"_ismbcprint", 0x8140}, {"_ismbcgraph", 0x8140}, {"_ismbcsymbol", 0x8141},
    };
    for (unsigned i = 0; i < sizeof cls / sizeof cls[0]; i++) {
        i_u_fn f = U(i_u_fn, cls[i].name);
        if (f)
            obs("mbcs", nm(nm("932", cls[i].name + 1), hxs(cls[i].c)), f(cls[i].c));
    }
    u_u_fn jis = U(u_u_fn, "_mbcjmstojis");
    if (jis) {
        errno_set(0);
        iph_mark();
        unsigned r = jis(0x8130);
        line("mbcs", "932-mbcjmstojis-8130");
        item("result="), hex(r), put_errno(), put_iph(), out("\n");
    }
    mbsncnt_fn ncc = U(mbsncnt_fn, "_mbsnccnt");
    if (ncc) {
        errno_set(0);
        iph_mark();
        size_t r = ncc((const unsigned char *)"a\x82\x60", 2);
        line("mbcs", "932-mbsnccnt-lead-last");
        item("result="), dec((long long)r), put_errno(), put_iph(), out("\n");
    }
    mbsbtype_fn bt = U(mbsbtype_fn, "_mbsbtype");
    static const int bt_pages[2] = {932, 0};
    static const struct {
        const char *tag, *s;
        size_t at;
    } bts[] = {
        {"ascii-at-nul", "ab", 2},
        {"lead-then-nul-at-nul", "\x82", 1},
        {"pair-at-nul", "\x82\x60", 2},
        {"pair-trail", "\x82\x60", 1},
    };
    for (unsigned p = 0; bt && p < 2; p++) {
        sp(bt_pages[p]);
        for (unsigned i = 0; i < sizeof bts / sizeof bts[0]; i++) {
            errno_set(0);
            iph_mark();
            int r = bt((const unsigned char *)bts[i].s, bts[i].at);
            line("mbcs", nm(nm(num(bt_pages[p]), "mbsbtype"), bts[i].tag));
            item("result="), dec(r), put_errno(), put_iph(), out("\n");
        }
    }
    i_u_fn tr = U(i_u_fn, "_ismbbtrail"), ld = U(i_u_fn, "_ismbblead");
    static const int pages[5] = {932, 936, 949, 950, 1361};
    for (unsigned i = 0; i < 5; i++) {
        int r = sp(pages[i]);
        obs("mbcs", nm("set", num(pages[i])), r);
        if (r != 0)
            continue;
        if (ld) {
            head("mbcs", nm(num(pages[i]), "lead"));
            put_ranges(ld);
            out("\n");
        }
        if (tr) {
            head("mbcs", nm(num(pages[i]), "trail"));
            put_ranges(tr);
            out("\n");
        }
    }
    pb_fn mt = U(pb_fn, "__p__mbctype"), mc = U(pb_fn, "__p__mbcasemap");
    static const int dump_pages[3] = {0, 932, 1252};
    for (unsigned i = 0; i < 3; i++) {
        int r = sp(dump_pages[i]);
        obs("mbcs", nm("set", num(dump_pages[i])), r);
        if (mt) {
            unsigned char *b = mt();
            head("mbcs", nm(num(dump_pages[i]), "mbctype"));
            if (b)
                put_hexbytes(b, 257);
            else
                out("(null)");
            out("\n");
        }
        if (mc) {
            unsigned char *b = mc();
            head("mbcs", nm(num(dump_pages[i]), "mbcasemap"));
            if (b)
                put_hexbytes(b, 256);
            else
                out("(null)");
            out("\n");
        }
    }
    sp(932);
    int r = sp(0);
    line("mbcs", "getmbcp-after-set-0");
    item("set="), dec(r), item("getmbcp="), dec(gp()), out("\n");
    sp(a0);
    obs_yn("mbcs", "restored", gp() == a0);
}

// ------------------------------------------------------------ misc

typedef int(__cdecl *utime64_fn)(const char *, void *);
typedef int(__cdecl *stat_fn)(const char *, void *);

static void fam_misc(void) {
    static const WCHAR fname[] = L"m11p3-time.txt";
    static char pa[2 * MAX_PATH + 64];
    utime64_fn ut = U(utime64_fn, "_utime64");
    stat_fn st = U(stat_fn, "_stat32i64");
    touch(fname);
    int ok = WideCharToMultiByte(CP_ACP, 0, wpath(fname), -1, pa, sizeof pa, 0, 0) != 0;
    obs_yn("misc", "file", ok && fsize(fname) == 0);
    if (ok && ut) {
        // 2100-01-01 00:00:00 UTC for both times.
        static long long tb[2] = {4102444800LL, 4102444800LL};
        errno_set(0);
        iph_mark();
        int r = ut(pa, tb);
        line("misc", "utime64-2100");
        item("result="), dec(r), put_errno(), put_iph(), out("\n");
        WIN32_FILE_ATTRIBUTE_DATA d;
        SYSTEMTIME s;
        if (GetFileAttributesExW(wpath(fname), GetFileExInfoStandard, &d) &&
            FileTimeToSystemTime(&d.ftLastWriteTime, &s)) {
            line("misc", "stored-mtime");
            item("year="), dec(s.wYear), item("month="), dec(s.wMonth), item("day="), dec(s.wDay);
            item("hour="), dec(s.wHour), item("minute="), dec(s.wMinute), out("\n");
        }
    }
    if (ok && st) {
        // struct _stat32i64: st_mode at 6, st_size at 24, st_atime at 32,
        // st_mtime at 36, st_ctime at 40.
        static unsigned char sb[64];
        fill(sb, sizeof sb, 0xcc);
        errno_set(0);
        iph_mark();
        int r = st(pa, sb);
        line("misc", "stat32i64");
        item("result="), dec(r), put_errno(), put_iph();
        item("mode="), hex(*(unsigned short *)(sb + 6));
        item("size="), dec(*(long long *)(sb + 24));
        item("atime="), hex(*(unsigned *)(sb + 32));
        item("mtime="), hex(*(unsigned *)(sb + 36));
        item("ctime-written="), out(yn(*(unsigned *)(sb + 40) != 0xccccccccu));
        out("\n");
    }
    rm(fname);
    create_locale_fn cl = U(create_locale_fn, "_create_locale");
    free_locale_fn fl = U(free_locale_fn, "_free_locale");
    static const struct {
        const char *tag;
        int cat;
        const char *loc;
    } cases[] = {
        {"create-locale-cat-99-C", 99, "C"},
        {"create-locale-cat-minus1-C", -1, "C"},
        {"create-locale-all-null", LC_ALL_, 0},
    };
    for (unsigned i = 0; cl && i < sizeof cases / sizeof cases[0]; i++) {
        void *L = 0;
        DWORD x = 0;
        errno_set(0);
        iph_mark();
        __try {
            L = cl(cases[i].cat, cases[i].loc);
        } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        line("misc", cases[i].tag);
        if (x)
            item("exception "), hex(x);
        else
            item(L ? "non-null" : "null"), put_errno(), put_iph();
        out("\n");
        if (L && fl)
            fl(L);
    }
}

// ------------------------------------------------------------ child

typedef size_t(__cdecl *mbsnbcnt_fn)(const unsigned char *, size_t);

static const struct {
    const char *role;
    size_t n;
} roles_[] = {
    {"mbsnbcnt-null0", 0},
    {"mbsnbcnt-null1", 1},
};
#define NROLES (sizeof roles_ / sizeof roles_[0])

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

static void child(unsigned i) {
    const char *role = roles_[i].role;
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    // The child's lines go to a file the parent prints.
    HANDLE h = CreateFileW(wpath(marker(role, "out")), GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, 0, 0);
    if (h != INVALID_HANDLE_VALUE)
        SetStdHandle(STD_OUTPUT_HANDLE, h);
    set_handlers();
    abort_beh_fn ab = U(abort_beh_fn, "_set_abort_behavior"), oab = U(abort_beh_fn, "_o__set_abort_behavior");
    if (ab)
        ab(0, 3);
    if (oab)
        oab(0, 3);
    errno_ = U(errno_fn, "_errno");
    mbsnbcnt_fn f = U(mbsnbcnt_fn, "_mbsnbcnt");
    if (f) {
        DWORD x = 0;
        size_t r = 0;
        errno_set(0);
        iph_mark();
        __try {
            r = f(0, roles_[i].n);
        } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        line("child", nm(role, "call"));
        if (x)
            item("exception "), hex(x);
        else
            item("result="), dec((long long)r), put_errno(), put_iph();
        out("\n");
    }
    touch(marker(role, "returned"));
    ExitProcess(0x77);
}

/// The child's output file, as it is.
static void echo_file(const WCHAR *name) {
    HANDLE h = CreateFileW(wpath(name), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return;
    static char b[4096];
    DWORD n = 0;
    ReadFile(h, b, sizeof b, &n, 0);
    CloseHandle(h);
    out_n(b, n);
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
    if (!CreateProcessW(selfw_, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi)) {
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
    out(" returned="), out(yn(fsize(marker(role, "returned")) >= 0)), out("\n");
    echo_file(marker(role, "out"));
    rm(marker(role, "out"));
    rm(marker(role, "returned"));
}

static unsigned child_at_;
static char child_name_[48];

static void fam_child(void) {
    run_child(child_at_);
}

// ------------------------------------------------------------ entry

static void work_dir(DWORD pid) {
    own_dir(dirw_, MAX_PATH);
    WCHAR *e = dirw_ + wlen(dirw_);
    wput(e, L"m11ostw3-");
    wnum(e + 9, pid);
    wput(dirw_ + wlen(dirw_), L"\\");
}

void entry(void) {
    ucrt_ = LoadLibraryA("ucrtbase.dll");
    GetModuleFileNameW(0, selfw_, MAX_PATH);
    // A child: "@<role> <parent pid>".
    for (unsigned i = 0; i < NROLES; i++) {
        char w[40];
        w[0] = '@';
        unsigned k = 0;
        while (roles_[i].role[k] && k < 38) {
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
        {"setup", fam_setup},       {"tmpnam", fam_tmpnam},     {"timenames", fam_timenames},
        {"typeinfo", fam_typeinfo}, {"mbrtoc", fam_mbrtoc},     {"mbctombb", fam_mbctombb},
        {"mbcs", fam_mbcs},         {"misc", fam_misc},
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
    line("probe", "invalid-parameter-calls");
    item("app="), dec(app_iph_), item("os="), dec(os_iph_), out("\n");
end:
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(dirw_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
