// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 30 (D459 to D463): DirectInput, self-checking. Windows APIs only:
// dinput8.dll, dinput.dll, xinput1_4.dll, user32.dll and ole32.dll are
// loaded at run time and their functions found with GetProcAddress.
//
// Default mode (cases m9_dinput and m9_dinput_nopads): it runs the native
// probe (m9_dinput_probe.exe, beside it) and compares every line it prints
// with the line of the same family, name and occurrence native probe run r3
// printed on Windows Server 2025 (run 45870533287, embedded unedited from
// docs/m9-evidence/task30-dinput-probe-r3-windows/m9_dinput_probe-stdout.txt).
// A line's family is the last `begin-<family>` line before it (the lines
// before the first have none): the families that run depend on SendInput,
// and `keys-down-at-end` repeats once per family that made windows.
// `export-<dll>` lines are matched by their ordinal. A probe line beyond
// r3's occurrences of its name fails; a missing line fails unless a rule
// allows it. Lines follow a stated rule instead of an exact match where
// minwine differs by design; each rule also accepts r3's own line, so the
// fixture passes on Windows too:
// - DIRECTORY (D460): `exports-dinput8`, `exports-dinput`: the module name
//   without case, r3's base, and r3's function and name counts, or those
//   less the post-M9 exports (three in dinput8, two in dinput);
// - POST-M9 (D459, D460): DllRegisterServer, DllUnregisterServer and
//   GetdfDIJoystick are not exported: their `export-*` lines (dinput8 4 to
//   6, dinput 6 and 7) may be absent; where the probe printed `missing
//   dinput8:GetdfDIJoystick`, r3's `dfjoy-*` lines and the two
//   `joy-on-*-windows-joystick-format` lines may be absent and the probe's
//   `dfjoy absent` line is allowed;
// - UNLOAD (D460): minwine leaks no object for DirectInput8Create with an
//   outer object, so dinput8's DllCanUnloadNow may read S_OK (0x0) where r3
//   read S_FALSE after the leak: `create8-canunload-after-creates`,
//   `create8-canunload-end`, `create8-canunload-final`,
//   `lt-canunload-end-dinput8`;
// - ACTION-MAPPING (D461): EnumDevicesBySemantics is out of scope:
//   `edbs-minimal` and `edbs-minimal-available` may be DIERR_UNSUPPORTED
//   (0x80004001), and then the `edbs-dev-0`/`edbs-dev-1` lines of that call
//   (their first or second occurrence) may be absent;
// - ABS-BASE (D463): a mouse's absolute axes are a running sum from 0,
//   where Windows' base is arbitrary and differs between runs (r1 23, r2
//   and r3 24 nonzero bytes; r2's and r3's `dm-abs-*` values): in
//   `joy-on-mouse-state-80` and `joy-on-mouse-state2-272` the nonzero byte
//   count may be 16 (the four absent POVs' 0xFFFFFFFF) to 24, and the
//   untouched (0xcc) count at most 16 fewer, since lX's and lY's bytes are
//   arbitrary (fixture run r1: 23 and 1), the rest exact; in `dm-abs-before` and `dm-abs-after` lX and lY may be any
//   integers (`dm-abs-delta` and `dm-abs-events-minus-before` stay exact);
//   a `dm-abs-events-<n>` record's data must equal the probe's own
//   `dm-abs-after` value of its axis, the rest exact;
// - NO-INJECTION (D428: SendInput is post-M9; D459 item 6): where user32
//   exports no SendInput (this fixture looks), the families that inject
//   input (si-check, data-keyboard, data-overflow, data-mouse,
//   data-notify, data-focus, data-exclusive, data-moved, legacy-data,
//   data-lost) may each be replaced by the probe's `family-absent-<family>
//   sendinput` line, and r3's lines of that family are then not compared.
//   Nothing else may be absent, and a `family-skipped` line fails;
// - FOCUS-LOCK (D367, D463): on a live Wayland desktop the compositor may
//   keep the focus from the window A that data-acquire makes once the
//   probe's earlier windows are gone, and then SetForegroundWindow is
//   refused (D367's foreground lock). Where `da-<device>-acquire-1` is
//   DIERR_OTHERAPPHASPRIO (0x80070005), that device's acquire-1,
//   acquire-2, poll, read-acquired, senddevicedata-acquired, peek-count0,
//   setformat-acquired, coop-acquired, buffer-acquired and unacquire-3
//   lines must give D463's answers for a foreground device that is not
//   acquired (0x80070005 twice, DIERR_NOTACQUIRED with the counts
//   untouched, S_OK for the three settings, S_FALSE), exactly; its other
//   lines are compared with r3's. Windows' probe owns the foreground, so
//   r3's lines never take this rule.
// No rule covers timing: every other value r2 and r3 share is the same in
// both runs (the `seq=+N` gaps and the `ts=in|out` relations included),
// so it is compared exactly.
//
// `m9_dinput.exe scripted` (case m9_dinput_scripted, minwine only): with
// MINWINE_TEST_GAMEPADS naming the case's gamepads.txt, minwine attaches
// SDL virtual pads and joysticks and applies one script step per
// XInputEnable(TRUE) (D454, D463); xinput1_4's XInputEnable is called only
// for that, so on Windows the calls only enable XInput. Each step's effect
// is checked through dinput8 (and dinput.dll) against D462 and D463,
// unobserved on Windows (the runner has no controller, D459 item 6). On
// Windows (ntdll is not at minwine's fixed base) it prints a skip line and
// exits 0.
//
// `m9_dinput.exe hands <seconds>` is the physical session's mode (D459
// item 7): one visible window; every device listed with its objects; the
// keyboard and the mouse acquired foreground non-exclusive and buffered
// (F2 toggles the mouse between non-exclusive and exclusive), every game
// controller background non-exclusive and buffered; every record printed,
// a state line per controller each second, acquisition changes and
// hotplug. It ends by itself after <seconds> (300 when none is given) or
// at Esc, with everything unacquired and the window destroyed. `hands 0`
// prints the usage.
//
// Output: "FAIL ..." lines, "probe <family>: ok|fail|absent" and
// "scripted <group>: ok|fail" lines, and a final "m9 dinput: pass|fail";
// the exit code is the failures (at most 255).

#define DIRECTINPUT_VERSION 0x0800
#include "k32.h"
#include <dinput.h>
#include <xinput.h>

#pragma clang diagnostic ignored "-Wunused-function"

#define N(a) (sizeof(a) / sizeof((a)[0]))
/// A method call through a COM vtable.
#define M(p, f, ...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
/// DIPROP_* values are small integers passed as GUID pointers.
#define PROP(n) ((const GUID *)(ULONG_PTR)(n))

typedef IDirectInput8W DI8;
typedef IDirectInputDevice8W DEV;

static int failures;
static HINSTANCE inst_;
static HMODULE user32_, ole32_, di8_, di_, xi_;

// ------------------------------------------------------------ text

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static int same_n(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// `a` (an, not terminated) equals the C string `b`.
static int is_s(const char *a, unsigned an, const char *b) {
    return same_n(a, an, b, slen(b));
}

static char lower(char c) {
    return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c;
}

static int same_nocase(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (lower(a[i]) != lower(b[i]))
            return 0;
    return 1;
}

static int starts(const char *s, unsigned n, const char *p) {
    unsigned k = slen(p);
    return n >= k && same_n(s, k, p, k);
}

/// The key of a line: the text after "observe " up to the next space.
static unsigned key_at(const char *s, unsigned n, unsigned *start) {
    if (!starts(s, n, "observe ")) {
        *start = 0;
        return 0;
    }
    unsigned k = 8;
    *start = 8;
    while (k < n && s[k] != ' ')
        k++;
    return k - 8;
}

static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

/// The `i`-th (from 0) space-separated word of `v`; length 0 past the end.
static const char *word(const char *v, unsigned vn, unsigned i, unsigned *wn) {
    unsigned a = 0;
    for (;;) {
        while (a < vn && v[a] == ' ')
            a++;
        unsigned b = a;
        while (b < vn && v[b] != ' ')
            b++;
        if (!i--) {
            *wn = b - a;
            return v + a;
        }
        if (b >= vn) {
            *wn = 0;
            return v + vn;
        }
        a = b;
    }
}

static long long number(const char *s, unsigned n) {
    long long v = 0;
    unsigned i = 0;
    int neg = n && s[0] == '-';
    if (neg)
        i = 1;
    for (; i < n && s[i] >= '0' && s[i] <= '9'; i++)
        v = v * 10 + (s[i] - '0');
    return neg ? -v : v;
}

/// A decimal integer, optionally negative.
static int is_int(const char *s, unsigned n) {
    unsigned i = n && s[0] == '-' ? 1 : 0;
    if (i >= n)
        return 0;
    for (; i < n; i++)
        if (s[i] < '0' || s[i] > '9')
            return 0;
    return 1;
}

static int next_line(const char *s, unsigned n, unsigned *at, const char **line, unsigned *ln) {
    if (*at >= n)
        return 0;
    unsigned i = *at, j = i;
    while (j < n && s[j] != '\n')
        j++;
    unsigned e = j;
    if (e > i && s[e - 1] == '\r')
        e--;
    *line = s + i;
    *ln = e - i;
    *at = j + 1;
    return 1;
}

static WCHAR *wcpy(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static void fill(void *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        ((unsigned char *)p)[i] = v;
}

static void copy(void *d, const void *s, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((unsigned char *)d)[i] = ((const unsigned char *)s)[i];
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// A wide string as ASCII (anything else as '?'), at most `max` units.
static void out_w(const WCHAR *s, unsigned max) {
    char b[80];
    unsigned n = 0;
    for (unsigned i = 0; i < max && s[i]; i++) {
        b[n++] = s[i] >= 0x20 && s[i] < 0x7f ? (char)s[i] : '?';
        if (n == sizeof b) {
            out_n(b, n);
            n = 0;
        }
    }
    out_n(b, n);
}

/// "a" (ASCII) into a wide buffer.
static void widen(WCHAR *d, const char *s) {
    while (*s)
        *d++ = (WCHAR)*s++;
    *d = 0;
}

/// Is `w` a word of the command line? Then the index after it, else 0.
static int word_at(const char *w) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && i && cl[i - 1] == ' ')
            return (int)(i + j);
    }
    return 0;
}

/// The seconds after `hands`: 300 when none is given.
static DWORD number_at(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    if (cl[at] < '0' || cl[at] > '9')
        return 300;
    DWORD v = 0;
    while (cl[at] >= '0' && cl[at] <= '9')
        v = v * 10 + (DWORD)(cl[at++] - '0');
    return v;
}

static FARPROC fn(HMODULE m, const char *name) {
    return m ? GetProcAddress(m, name) : 0;
}

static int on_minwine(void) {
    // ntdll is at minwine's fixed base (docs/abi.md); on Windows it never
    // is. A comparison, never printed.
    return GetModuleHandleW(L"ntdll.dll") == (HMODULE)(ULONG_PTR)(sizeof(void *) == 8 ? 0x3FF800000000ull : 0x70000000);
}

// ------------------------------------------------------------ the probe against r3

/// Native run r3's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task30-dinput-probe-r3-windows/m9_dinput_probe-stdout.txt"
    , 0};

static char got[1 << 19];
static unsigned got_n;

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    cmd[0] = '"';
    DWORD n = GetModuleFileNameW(0, cmd + 1, MAX_PATH);
    while (n && cmd[n] != '\\')
        n--;
    wcpy(cmd + 1 + n, L"m9_dinput_probe.exe\"");
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return 0xFFFFFFF0;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    fill(&si, sizeof si, 0);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        CloseHandle(rd);
        CloseHandle(wr);
        return 0xFFFFFFF1;
    }
    CloseHandle(wr);
    got_n = 0;
    for (;;) {
        DWORD r = 0;
        if (!ReadFile(rd, got + got_n, sizeof got - got_n - 1, &r, 0) || r == 0)
            break;
        got_n += r;
        if (got_n >= sizeof got - 1)
            break;
    }
    CloseHandle(rd);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

/// One `observe` line: its family (the last `begin-<family>`), key,
/// value and occurrence (an export line: 1000000 + its ordinal).
typedef struct {
    const char *fam;
    unsigned fn;
    const char *key;
    unsigned kn;
    const char *val;
    unsigned vn;
    const char *line;
    unsigned ln;
    unsigned occ;
    int used;
} Line;

#define MAX_LINES 6000
static Line nat_[MAX_LINES], pl_[MAX_LINES];
static unsigned nat_n_, pl_n_;

static unsigned index_text(const char *t, unsigned tn, Line *ls) {
    unsigned at = 0, n = 0, ln;
    const char *l;
    const char *fam = "";
    unsigned fam_n = 0;
    while (next_line(t, tn, &at, &l, &ln)) {
        unsigned ks;
        unsigned kn = key_at(l, ln, &ks);
        if (!kn)
            continue;
        if (n >= MAX_LINES) {
            failures++;
            out("FAIL probe more than 6000 lines\n");
            break;
        }
        const char *k = l + ks;
        if (starts(k, kn, "begin-")) {
            fam = k + 6;
            fam_n = kn - 6;
        }
        Line *x = &ls[n];
        x->fam = fam;
        x->fn = fam_n;
        x->key = k;
        x->kn = kn;
        x->line = l;
        x->ln = ln;
        x->used = 0;
        x->val = value_of(l, ln, &x->vn);
        if (starts(k, kn, "export-")) {
            unsigned wn;
            const char *w = word(x->val, x->vn, 0, &wn);
            x->occ = 1000000 + (unsigned)number(w, wn);
        } else {
            unsigned c = 0;
            for (unsigned i = 0; i < n; i++)
                if (same_n(ls[i].key, ls[i].kn, k, kn) && same_n(ls[i].fam, ls[i].fn, fam, fam_n))
                    c++;
            x->occ = c;
        }
        n++;
    }
    return n;
}

/// The probe's line of `x`'s family, key and occurrence.
static Line *find_line(const Line *x) {
    for (unsigned i = 0; i < pl_n_; i++) {
        Line *g = &pl_[i];
        if (g->occ == x->occ && same_n(g->key, g->kn, x->key, x->kn) && same_n(g->fam, g->fn, x->fam, x->fn))
            return g;
    }
    return 0;
}

/// The probe's first line with key `k` (`kn` long), in any family.
static Line *find_key(const char *k, unsigned kn) {
    for (unsigned i = 0; i < pl_n_; i++)
        if (same_n(pl_[i].key, pl_[i].kn, k, kn))
            return &pl_[i];
    return 0;
}

static Line *find_key_s(const char *k) {
    return find_key(k, slen(k));
}

/// The probe's line `k` reads `v`.
static int probe_says_n(const char *k, unsigned kn, const char *v) {
    Line *g = find_key(k, kn);
    return g && is_s(g->val, g->vn, v);
}

static int probe_says(const char *k, const char *v) {
    return probe_says_n(k, slen(k), v);
}

// NO-INJECTION: the families the probe runs only with SendInput.
static const char *const INJECTING[] = {"si-check",    "data-keyboard",  "data-overflow", "data-mouse",
                                        "data-notify", "data-focus",     "data-exclusive", "data-moved",
                                        "legacy-data", "data-lost"};
static int sendinput_absent_;
static int getdf_missing_;

static int injecting(const char *f, unsigned n) {
    for (unsigned i = 0; i < N(INJECTING); i++)
        if (is_s(f, n, INJECTING[i]))
            return 1;
    return 0;
}

/// NO-INJECTION: user32 has no SendInput and the probe printed
/// `family-absent-<family> sendinput` for injecting family `f`.
static int family_absent(const char *f, unsigned n) {
    if (!sendinput_absent_ || !injecting(f, n))
        return 0;
    char k[64];
    unsigned m = 0;
    for (const char *p = "family-absent-"; *p; p++)
        k[m++] = *p;
    for (unsigned i = 0; i < n && m < sizeof k; i++)
        k[m++] = f[i];
    Line *g = find_key(k, m);
    return g && is_s(g->val, g->vn, "sendinput");
}

/// Equal word by word, except the words whose bit is set in `skip`.
static int words_equal_but(const char *a, unsigned an, const char *b, unsigned bn, unsigned skip) {
    for (unsigned i = 0; i < 32; i++) {
        unsigned x, y;
        const char *wa = word(a, an, i, &x), *wb = word(b, bn, i, &y);
        if (!x && !y)
            return 1;
        if (!x || !y)
            return 0;
        if (skip >> i & 1)
            continue;
        if (!same_n(wa, x, wb, y))
            return 0;
    }
    return 0;
}

/// DIRECTORY: `exports-<dll> <base> <functions> <names> <module>`.
static int directory_ok(const Line *g, const Line *x, int post) {
    unsigned a, b;
    long long base = number(word(g->val, g->vn, 0, &a), a), wbase = number(word(x->val, x->vn, 0, &b), b);
    long long count = number(word(g->val, g->vn, 1, &a), a), wcount = number(word(x->val, x->vn, 1, &b), b);
    long long names = number(word(g->val, g->vn, 2, &a), a), wnames = number(word(x->val, x->vn, 2, &b), b);
    const char *gm = word(g->val, g->vn, 3, &a), *wm = word(x->val, x->vn, 3, &b);
    return same_nocase(gm, a, wm, b) && base == wbase && count == names &&
           (count == wcount || count == wcount - post) && names <= wnames;
}

/// POST-M9: the registration exports and GetdfDIJoystick (D459, D460).
static int post_m9_export(const Line *x) {
    unsigned ord = x->occ - 1000000;
    if (is_s(x->key, x->kn, "export-dinput8"))
        return ord >= 4 && ord <= 6;
    if (is_s(x->key, x->kn, "export-dinput"))
        return ord >= 6 && ord <= 7;
    return 0;
}

static int unload_key(const Line *x) {
    static const char *const k[] = {"create8-canunload-after-creates", "create8-canunload-end",
                                    "create8-canunload-final", "lt-canunload-end-dinput8"};
    for (unsigned i = 0; i < N(k); i++)
        if (is_s(x->key, x->kn, k[i]))
            return 1;
    return 0;
}

/// ABS-BASE: `0x0 nonzero=N untouched=U tail=cccccccc` with N 16 to 24 and
/// U at most N - 16: only lX's and lY's 8 bytes are arbitrary, and one of
/// them may be 0 or happen to be 0xcc (fixture run r1, run 45888432017:
/// `nonzero=23 untouched=1`).
static int nonzero_ok(const Line *g, const Line *x) {
    unsigned a, b;
    const char *w = word(g->val, g->vn, 1, &a);
    const char *u = word(g->val, g->vn, 2, &b);
    if (!starts(w, a, "nonzero=") || !is_int(w + 8, a - 8) || !starts(u, b, "untouched=") || !is_int(u + 10, b - 10))
        return 0;
    long long n = number(w + 8, a - 8), un = number(u + 10, b - 10);
    return n >= 16 && n <= 24 && un >= 0 && un <= n - 16 &&
           words_equal_but(g->val, g->vn, x->val, x->vn, (1u << 1) | (1u << 2));
}

/// ABS-BASE: lX and lY of `dm-abs-before`/`dm-abs-after` any integers.
static int abs_state_ok(const Line *g, const Line *x) {
    unsigned a, b;
    const char *w1 = word(g->val, g->vn, 1, &a), *w2 = word(g->val, g->vn, 2, &b);
    return is_int(w1, a) && is_int(w2, b) && words_equal_but(g->val, g->vn, x->val, x->vn, 3u << 1);
}

/// ABS-BASE: a `dm-abs-events-<n>` record's data is the probe's own
/// `dm-abs-after` value of its axis.
static int abs_event_ok(const Line *g, const Line *x) {
    unsigned a, b;
    const char *o = word(g->val, g->vn, 0, &a);
    int axis = is_s(o, a, "ofs=X") ? 1 : is_s(o, a, "ofs=Y") ? 2 : 0;
    const char *d = word(g->val, g->vn, 1, &b);
    Line *after = find_key_s("dm-abs-after");
    if (!axis || !after || !starts(d, b, "data="))
        return 0;
    unsigned c;
    const char *v = word(after->val, after->vn, (unsigned)axis, &c);
    return same_n(d + 5, b - 5, v, c) && words_equal_but(g->val, g->vn, x->val, x->vn, 1u << 1);
}

/// FOCUS-LOCK: data-acquire's lines of a device whose window A did not
/// get the foreground, with D463's answers for a device not acquired.
static const struct {
    const char *suffix;
    const char *value;
} UNACQUIRED[] = {
    {"acquire-1", "0x80070005"},
    {"acquire-2", "0x80070005"},
    {"poll", "0x8007000c"},
    {"read-acquired", "0x8007000c 32"},
    {"senddevicedata-acquired", "0x8007000c 1"},
    {"peek-count0", "0x8007000c 0"},
    {"setformat-acquired", "0x0"},
    {"coop-acquired", "0x0"},
    {"buffer-acquired", "0x0"},
    {"unacquire-3", "0x1"},
};

static int focus_locked_;

static int focus_lock_ok(const Line *x, const Line *g) {
    const char *dev = starts(x->key, x->kn, "da-kbd-")     ? "da-kbd-"
                      : starts(x->key, x->kn, "da-mouse-") ? "da-mouse-"
                                                            : 0;
    if (!dev || !is_s(x->fam, x->fn, "data-acquire"))
        return 0;
    char k[32];
    unsigned n = 0;
    for (const char *p = dev; *p; p++)
        k[n++] = *p;
    for (const char *p = "acquire-1"; *p; p++)
        k[n++] = *p;
    if (!probe_says_n(k, n, "0x80070005"))
        return 0;
    unsigned d = slen(dev);
    for (unsigned i = 0; i < N(UNACQUIRED); i++)
        if (is_s(x->key + d, x->kn - d, UNACQUIRED[i].suffix))
            return is_s(g->val, g->vn, UNACQUIRED[i].value);
    return 0;
}

/// May r3's line `x` differ (`g` the probe's line, or 0 when it has none)?
static int allowed(const Line *x, const Line *g) {
    const char *k = x->key;
    unsigned kn = x->kn;
    // FOCUS-LOCK (D367, D463).
    if (g && focus_lock_ok(x, g)) {
        focus_locked_++;
        return 1;
    }
    // DIRECTORY (D460).
    if (g && is_s(k, kn, "exports-dinput8"))
        return directory_ok(g, x, 3);
    if (g && is_s(k, kn, "exports-dinput"))
        return directory_ok(g, x, 2);
    // POST-M9 (D459, D460).
    if (!g && post_m9_export(x))
        return 1;
    if (!g && getdf_missing_ &&
        (starts(k, kn, "dfjoy-") || is_s(k, kn, "joy-on-kbd-windows-joystick-format") ||
         is_s(k, kn, "joy-on-mouse-windows-joystick-format")))
        return 1;
    // UNLOAD (D460).
    if (g && unload_key(x) && is_s(g->val, g->vn, "0x0") && is_s(x->val, x->vn, "0x1"))
        return 1;
    // ACTION-MAPPING (D461).
    if (g && (is_s(k, kn, "edbs-minimal") || is_s(k, kn, "edbs-minimal-available")) &&
        is_s(g->val, g->vn, "0x80004001") && is_s(x->val, x->vn, "0x0"))
        return 1;
    if (!g && (is_s(k, kn, "edbs-dev-0") || is_s(k, kn, "edbs-dev-1")) && x->occ < 2)
        return probe_says(x->occ ? "edbs-minimal-available" : "edbs-minimal", "0x80004001");
    // ABS-BASE (D463).
    if (g && (is_s(k, kn, "joy-on-mouse-state-80") || is_s(k, kn, "joy-on-mouse-state2-272")))
        return nonzero_ok(g, x);
    if (g && (is_s(k, kn, "dm-abs-before") || is_s(k, kn, "dm-abs-after")))
        return abs_state_ok(g, x);
    if (g && starts(k, kn, "dm-abs-events-") && !is_s(k, kn, "dm-abs-events-minus-before"))
        return abs_event_ok(g, x);
    return 0;
}

static void fail_line(const Line *g, const Line *x) {
    failures++;
    out("FAIL probe ");
    if (g)
        out_n(g->line, g->ln);
    else
        out("(missing)");
    out(" | want ");
    out_n(x->line, x->ln);
    out("\n");
}

static void end_family(const char *f, unsigned n, int failed, int absent) {
    out("probe ");
    if (n)
        out_n(f, n);
    else
        out("(start)");
    out(absent ? ": absent\n" : failed ? ": fail\n" : ": ok\n");
}

static void compare(void) {
    const char *fam = "";
    unsigned fam_n = 0;
    int started = 0, fam_failed = 0, fam_absent = 0;
    for (unsigned i = 0; i < nat_n_; i++) {
        Line *x = &nat_[i];
        if (!started || !same_n(x->fam, x->fn, fam, fam_n)) {
            if (started)
                end_family(fam, fam_n, fam_failed, fam_absent);
            started = 1;
            fam = x->fam;
            fam_n = x->fn;
            fam_failed = 0;
            fam_absent = family_absent(fam, fam_n);
        }
        if (fam_absent)
            continue;
        Line *g = find_line(x);
        if (g)
            g->used = 1;
        if (g && same_n(g->val, g->vn, x->val, x->vn))
            continue;
        if (allowed(x, g))
            continue;
        fail_line(g, x);
        fam_failed++;
    }
    if (started)
        end_family(fam, fam_n, fam_failed, fam_absent);
}

/// The probe's lines r3 has not: only the rules' own lines.
static void extra(void) {
    int bad = 0;
    for (unsigned i = 0; i < pl_n_; i++) {
        Line *g = &pl_[i];
        if (g->used)
            continue;
        // POST-M9.
        if (is_s(g->key, g->kn, "missing") && is_s(g->val, g->vn, "dinput8:GetdfDIJoystick"))
            continue;
        if (getdf_missing_ && is_s(g->key, g->kn, "dfjoy") && is_s(g->val, g->vn, "absent"))
            continue;
        // NO-INJECTION.
        if (sendinput_absent_ && starts(g->key, g->kn, "family-absent-") &&
            injecting(g->key + 14, g->kn - 14) && is_s(g->val, g->vn, "sendinput"))
            continue;
        failures++;
        bad++;
        out("FAIL probe extra ");
        out_n(g->line, g->ln);
        out("\n");
    }
    out(bad ? "probe extra lines: fail\n" : "probe extra lines: ok\n");
}

static void against_r3(void) {
    sendinput_absent_ = !fn(user32_, "SendInput");
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    int before = failures;
    nat_n_ = index_text(NATIVE, slen(NATIVE), nat_);
    pl_n_ = index_text(got, got_n, pl_);
    getdf_missing_ = probe_says("missing", "dinput8:GetdfDIJoystick");
    compare();
    extra();
    if (focus_locked_) {
        out("probe lines under FOCUS-LOCK: ");
        dec(focus_locked_);
        out("\n");
    }
    out(failures == before ? "probe against r3: ok\n" : "probe against r3: fail\n");
}

// ------------------------------------------------------------ GUIDs and constants
// Values from Microsoft's public headers and documentation.

#define DG(n, l, w1, w2, ...) static const GUID n = {l, w1, w2, {__VA_ARGS__}}
#define B_DI 0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00
#define B_D7 0x8E, 0x9D, 0x00, 0xC0, 0x4F, 0x68, 0x44, 0xAE
#define B_D8 0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00

DG(g_clsid_di8, 0x25E609E4, 0xB259, 0x11CF, B_DI);
DG(g_iid_di7w, 0x9A4CB685, 0x236D, 0x11D3, B_D7);
DG(g_iid_di8a, 0xBF798030, 0x483A, 0x4DA2, B_D8);
DG(g_iid_di8w, 0xBF798031, 0x483A, 0x4DA2, B_D8);
DG(g_xaxis, 0xA36D02E0, 0xC9F3, 0x11CF, B_DI);
DG(g_yaxis, 0xA36D02E1, 0xC9F3, 0x11CF, B_DI);
DG(g_zaxis, 0xA36D02E2, 0xC9F3, 0x11CF, B_DI);
DG(g_rxaxis, 0xA36D02F4, 0xC9F3, 0x11CF, B_DI);
DG(g_ryaxis, 0xA36D02F5, 0xC9F3, 0x11CF, B_DI);
DG(g_rzaxis, 0xA36D02E3, 0xC9F3, 0x11CF, B_DI);
DG(g_slider, 0xA36D02E4, 0xC9F3, 0x11CF, B_DI);
DG(g_button, 0xA36D02F0, 0xC9F3, 0x11CF, B_DI);
DG(g_pov, 0xA36D02F2, 0xC9F3, 0x11CF, B_DI);
DG(g_sysmouse, 0x6F1D2B60, 0xD5A0, 0x11CF, B_DI);
DG(g_syskbd, 0x6F1D2B61, 0xD5A0, 0x11CF, B_DI);
DG(g_hid_iface, 0x4D1E55B2, 0xF16F, 0x11CF, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30);
DG(g_class_hid, 0x745A17A0, 0x74D3, 0x11D0, 0xB6, 0xFE, 0x00, 0xA0, 0xC9, 0x0F, 0x57, 0xDA);
DG(g_random, 0x6D770000, 0x1234, 0x4D77, 0x80, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07);
static const GUID g_zero = {0, 0, 0, {0}};

#define HR_OK 0x0u
#define HR_FALSE 0x1u
#define HR_INVALIDARG 0x80070057u
#define HR_UNSUPPORTED 0x80004001u
#define HR_INPUTLOST 0x8007001Eu
#define HR_NOTACQUIRED 0x8007000Cu
#define HR_UNPLUGGED 0x80040209u
#define HR_DEVICENOTREG 0x80040154u
#define HR_OBJECTNOTFOUND 0x80070002u

#define TYPE_PAD 0x10215u
#define TYPE_PAD_LEGACY 0x10804u
#define TYPE_JOY 0x10214u
#define TYPE_JOY_LEGACY 0x10204u

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// D462's guidInstance: Data1 `vendor | product << 16`, Data2 the ordinal,
/// Data4 `00 00 'M' 'I' 'N' 'W' 'N' 'E'` (minwine's own form).
static GUID inst_guid(WORD vendor, WORD product, WORD ordinal) {
    GUID g = {(DWORD)vendor | (DWORD)product << 16, ordinal, 0, {0, 0, 'M', 'I', 'N', 'W', 'N', 'E'}};
    return g;
}

/// D462's guidProduct: DirectInput's documented HID form ("PIDVID").
static GUID prod_guid(WORD vendor, WORD product) {
    GUID g = {(DWORD)vendor | (DWORD)product << 16, 0, 0, {0, 0, 'P', 'I', 'D', 'V', 'I', 'D'}};
    return g;
}

// ------------------------------------------------------------ scripted: checks

static int step_no, group_failures;

static void fail(const char *what, long long g, long long w, int hexa) {
    failures++;
    group_failures++;
    out("FAIL step ");
    dec(step_no);
    out(" ");
    out(what);
    out(" got ");
    if (hexa)
        hex((unsigned long long)g);
    else
        dec(g);
    out(" want ");
    if (hexa)
        hex((unsigned long long)w);
    else
        dec(w);
    out("\n");
}

static void is(const char *what, long long g, long long w) {
    if (g != w)
        fail(what, g, w, 0);
}

static void ishr(const char *what, HRESULT g, unsigned w) {
    if ((unsigned)g != w)
        fail(what, (unsigned)g, w, 1);
}

static void yes(const char *what, int ok) {
    if (!ok)
        fail(what, 0, 1, 0);
}

static void group(const char *name) {
    out("scripted ");
    out(name);
    out(group_failures ? ": fail\n" : ": ok\n");
    group_failures = 0;
}

static void wis(const char *what, const WCHAR *g, const WCHAR *w) {
    if (wsame(g, w))
        return;
    failures++;
    group_failures++;
    out("FAIL step ");
    dec(step_no);
    out(" ");
    out(what);
    out(" got \"");
    out_w(g, 300);
    out("\" want \"");
    out_w(w, 300);
    out("\"\n");
}

static void gis(const char *what, const GUID *g, const GUID *w) {
    if (geq(g, w))
        return;
    failures++;
    group_failures++;
    out("FAIL step ");
    dec(step_no);
    out(" ");
    out(what);
    out(" guid differs (Data1 ");
    hex(g->Data1);
    out(" Data2 ");
    hex(g->Data2);
    out(" want ");
    hex(w->Data1);
    out(" ");
    hex(w->Data2);
    out(")\n");
}

// ------------------------------------------------------------ scripted: DLL entry points

typedef HRESULT(WINAPI *di8create_fn)(HINSTANCE, DWORD, REFIID, LPVOID *, LPUNKNOWN);
typedef void(WINAPI *xenable_fn)(BOOL);
typedef DWORD(WINAPI *xstate_fn)(DWORD, XINPUT_STATE *);
typedef HRESULT(WINAPI *coinit_fn)(LPVOID, DWORD);
typedef void(WINAPI *couninit_fn)(void);
typedef HRESULT(WINAPI *cocreate_fn)(REFCLSID, LPUNKNOWN, DWORD, REFIID, LPVOID *);
typedef HWND(WINAPI *desktop_fn)(void);

static di8create_fn di8create_, dicreateex_;
static xenable_fn xenable_;
static xstate_fn xstate_;

static DWORD t0_, t1_;

/// The next script step: XInputEnable(TRUE) (D454, D463). The tick count
/// around it bounds the records' time stamps.
static void step(int n) {
    t0_ = GetTickCount();
    xenable_(TRUE);
    t1_ = GetTickCount();
    step_no = n;
}

static ULONG urel(void *p) {
    IUnknown *u = (IUnknown *)p;
    return u->lpVtbl->Release(u);
}

static DI8 *make8(void) {
    DI8 *di = 0;
    HRESULT h = di8create_(inst_, 0x0800, &g_iid_di8w, (void **)&di, 0);
    ishr("DirectInput8Create", h, HR_OK);
    return SUCCEEDED(h) ? di : 0;
}

static DEV *make_dev(DI8 *di, const GUID *g, const char *what) {
    DEV *d = 0;
    HRESULT h = M(di, CreateDevice, g, &d, 0);
    ishr(what, h, HR_OK);
    return SUCCEEDED(h) ? d : 0;
}

// ------------------------------------------------------------ scripted: enumeration

#define MAX_LISTED 16
static DIDEVICEINSTANCEW ed_[MAX_LISTED];
static DIDEVICEINSTANCEA eda_[MAX_LISTED];
static unsigned edn_;

static BOOL CALLBACK enum_w(LPCDIDEVICEINSTANCEW d, LPVOID c) {
    (void)c;
    if (edn_ < MAX_LISTED)
        copy(&ed_[edn_], d, sizeof *d);
    edn_++;
    return DIENUM_CONTINUE;
}

static BOOL CALLBACK enum_a(LPCDIDEVICEINSTANCEA d, LPVOID c) {
    (void)c;
    if (edn_ < MAX_LISTED)
        copy(&eda_[edn_], d, sizeof *d);
    edn_++;
    return DIENUM_CONTINUE;
}

/// EnumDevices(type, flags); the instances in ed_.
static HRESULT enum8(DI8 *di, DWORD type, DWORD flags) {
    edn_ = 0;
    fill(ed_, sizeof ed_, 0xcc);
    return M(di, EnumDevices, type, enum_w, 0, flags);
}

/// The listed devices are exactly `want` (instance GUIDs), in order.
static void listed(const char *what, unsigned n, const GUID *const *want) {
    is(what, edn_, n);
    for (unsigned i = 0; i < n && i < edn_ && i < MAX_LISTED; i++)
        gis(what, &ed_[i].guidInstance, want[i]);
}

static void enum_listed(DI8 *di, const char *what, DWORD type, DWORD flags, unsigned n, const GUID *const *want) {
    ishr(what, enum8(di, type, flags), HR_OK);
    listed(what, n, want);
}

/// A game controller's instance as D462 gives it.
static void instance_is(const char *what, const DIDEVICEINSTANCEW *d, const GUID *inst, WORD vendor, WORD product,
                        DWORD type, const WCHAR *name, WORD usage) {
    GUID p = prod_guid(vendor, product);
    is(what, d->dwSize, sizeof(DIDEVICEINSTANCEW));
    gis(what, &d->guidInstance, inst);
    gis(what, &d->guidProduct, &p);
    is(what, d->dwDevType, type);
    wis(what, d->tszInstanceName, name);
    wis(what, d->tszProductName, name);
    gis(what, &d->guidFFDriver, &g_zero);
    is(what, d->wUsagePage, 1);
    is(what, d->wUsage, usage);
}

// ------------------------------------------------------------ scripted: objects

static DIDEVICEOBJECTINSTANCEW eo_[160];
static unsigned eon_;

static BOOL CALLBACK obj_w(LPCDIDEVICEOBJECTINSTANCEW o, LPVOID c) {
    (void)c;
    if (eon_ < N(eo_))
        copy(&eo_[eon_], o, sizeof *o);
    eon_++;
    return DIENUM_CONTINUE;
}

static HRESULT enum_objects(DEV *d, DWORD filter) {
    eon_ = 0;
    return M(d, EnumObjects, obj_w, 0, filter);
}

// The axes in DIJOYSTATE2's order, with Windows' HID names (D462).
static const GUID *const AXIS_GUID[8] = {&g_xaxis, &g_yaxis, &g_zaxis, &g_rxaxis, &g_ryaxis, &g_rzaxis, &g_slider,
                                         &g_slider};
static const char *const AXIS_NAME[8] = {"X Axis",     "Y Axis",     "Z Axis", "X Rotation",
                                         "Y Rotation", "Z Rotation", "Slider", "Slider"};

/// One object as D462 lays it out: kind 0 axis, 1 POV, 2 button; `n` its
/// instance.
static void object_is(const char *what, const DIDEVICEOBJECTINSTANCEW *o, int kind, unsigned n) {
    WCHAR name[32];
    is(what, o->dwSize, sizeof(DIDEVICEOBJECTINSTANCEW));
    if (kind == 0) {
        gis(what, &o->guidType, AXIS_GUID[n]);
        is(what, o->dwOfs, 4 * n);
        is(what, o->dwType, n << 8 | DIDFT_ABSAXIS);
        is(what, o->dwFlags, DIDOI_ASPECTPOSITION);
        widen(name, AXIS_NAME[n]);
        is(what, o->wUsagePage, 1);
        is(what, o->wUsage, 0x30 + (n < 7 ? n : 6));
    } else if (kind == 1) {
        gis(what, &o->guidType, &g_pov);
        is(what, o->dwOfs, 32 + 4 * n);
        is(what, o->dwType, n << 8 | DIDFT_POV);
        is(what, o->dwFlags, 0);
        widen(name, "Hat Switch");
        is(what, o->wUsagePage, 1);
        is(what, o->wUsage, 0x39);
    } else {
        gis(what, &o->guidType, &g_button);
        is(what, o->dwOfs, 48 + n);
        is(what, o->dwType, n << 8 | DIDFT_PSHBUTTON);
        is(what, o->dwFlags, 0);
        char b[16] = "Button ";
        unsigned k = 7;
        if (n >= 100)
            b[k++] = (char)('0' + n / 100);
        if (n >= 10)
            b[k++] = (char)('0' + n / 10 % 10);
        b[k++] = (char)('0' + n % 10);
        b[k] = 0;
        widen(name, b);
        is(what, o->wUsagePage, 9);
        is(what, o->wUsage, n + 1);
    }
    wis(what, o->tszName, name);
}

/// EnumObjects(DIDFT_ALL): `axes` axes, then `povs` POVs, then `buttons`
/// buttons, in D462's layout.
static void objects_are(const char *what, DEV *d, unsigned axes, unsigned povs, unsigned buttons) {
    ishr(what, enum_objects(d, DIDFT_ALL), HR_OK);
    is(what, eon_, axes + povs + buttons);
    if (eon_ != axes + povs + buttons)
        return;
    for (unsigned i = 0; i < eon_; i++) {
        if (i < axes)
            object_is(what, &eo_[i], 0, i);
        else if (i < axes + povs)
            object_is(what, &eo_[i], 1, i - axes);
        else
            object_is(what, &eo_[i], 2, i - axes - povs);
    }
}

static void caps_are(const char *what, DEV *d, DWORD flags, DWORD type, DWORD axes, DWORD buttons, DWORD povs) {
    DIDEVCAPS c;
    fill(&c, sizeof c, 0xcc);
    c.dwSize = sizeof c;
    ishr(what, M(d, GetCapabilities, &c), HR_OK);
    is(what, c.dwFlags, flags);
    is(what, c.dwDevType, type);
    is(what, c.dwAxes, axes);
    is(what, c.dwButtons, buttons);
    is(what, c.dwPOVs, povs);
    is(what, c.dwFFSamplePeriod, 0);
    is(what, c.dwFFMinTimeResolution, 0);
    is(what, c.dwFirmwareRevision, 0);
    is(what, c.dwHardwareRevision, 0);
    is(what, c.dwFFDriverVersion, 0);
}

// ------------------------------------------------------------ scripted: properties

static HRESULT getdw(DEV *d, int prop, DWORD how, DWORD obj, DWORD *v) {
    DIPROPDWORD p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.dwData = 0xcccccccc;
    HRESULT h = M(d, GetProperty, PROP(prop), &p.diph);
    *v = p.dwData;
    return h;
}

static HRESULT setdw(DEV *d, int prop, DWORD how, DWORD obj, DWORD v) {
    DIPROPDWORD p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.dwData = v;
    return M(d, SetProperty, PROP(prop), &p.diph);
}

static HRESULT getrange(DEV *d, int prop, DWORD how, DWORD obj, LONG *lo, LONG *hi) {
    DIPROPRANGE p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.lMin = p.lMax = (LONG)0xcccccccc;
    HRESULT h = M(d, GetProperty, PROP(prop), &p.diph);
    *lo = p.lMin;
    *hi = p.lMax;
    return h;
}

static HRESULT setrange(DEV *d, DWORD how, DWORD obj, LONG lo, LONG hi) {
    DIPROPRANGE p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.lMin = lo;
    p.lMax = hi;
    return M(d, SetProperty, PROP(4), &p.diph);
}

static HRESULT setapp(DEV *d, DWORD how, DWORD obj, UINT_PTR v) {
    DIPROPPOINTER p;
    p.diph.dwSize = sizeof p;
    p.diph.dwHeaderSize = sizeof p.diph;
    p.diph.dwObj = obj;
    p.diph.dwHow = how;
    p.uData = v;
    return M(d, SetProperty, PROP(22), &p.diph);
}

static DIPROPSTRING ps_;
static HRESULT getstr(DEV *d, int prop) {
    fill(&ps_, sizeof ps_, 0xcc);
    ps_.diph.dwSize = sizeof ps_;
    ps_.diph.dwHeaderSize = sizeof ps_.diph;
    ps_.diph.dwObj = 0;
    ps_.diph.dwHow = DIPH_DEVICE;
    return M(d, GetProperty, PROP(prop), &ps_.diph);
}

static DIPROPGUIDANDPATH pp_;
static HRESULT getpath(DEV *d) {
    fill(&pp_, sizeof pp_, 0xcc);
    pp_.diph.dwSize = sizeof pp_;
    pp_.diph.dwHeaderSize = sizeof pp_.diph;
    pp_.diph.dwObj = 0;
    pp_.diph.dwHow = DIPH_DEVICE;
    return M(d, GetProperty, PROP(12), &pp_.diph);
}

/// Does `p` hold "IG_", compared as SDL does (upper-cased first)?
static int has_ig(const WCHAR *p) {
    for (unsigned i = 0; p[i] && p[i + 1] && p[i + 2]; i++) {
        WCHAR a = p[i] >= 'a' && p[i] <= 'z' ? p[i] - 32 : p[i];
        WCHAR b = p[i + 1] >= 'a' && p[i + 1] <= 'z' ? p[i + 1] - 32 : p[i + 1];
        if (a == 'I' && b == 'G' && p[i + 2] == '_')
            return 1;
    }
    return 0;
}

/// D462's identity properties of a game controller.
static void identity_is(const char *what, DEV *d, const WCHAR *path, int ig, DWORD vidpid, const WCHAR *name,
                        DWORD joy_id) {
    ishr(what, getpath(d), HR_OK);
    gis(what, &pp_.guidClass, &g_class_hid);
    wis(what, pp_.wszPath, path);
    is(what, has_ig(pp_.wszPath), ig);
    DWORD v;
    ishr(what, getdw(d, 24, DIPH_DEVICE, 0, &v), HR_OK);
    is(what, v, vidpid);
    ishr(what, getstr(d, 14), HR_OK);
    wis(what, ps_.wsz, name);
    ishr(what, getstr(d, 13), HR_OK);
    wis(what, ps_.wsz, name);
    ishr(what, getdw(d, 15, DIPH_DEVICE, 0, &v), HR_OK);
    is(what, v, joy_id);
    ishr(what, getstr(d, 26), HR_UNSUPPORTED);
}

// ------------------------------------------------------------ scripted: data formats

#define ANYI DIDFT_ANYINSTANCE
#define OPT DIDFT_OPTIONAL

static DIOBJECTDATAFORMAT joy2_objs_[164], custom_objs_[5];
static DIDATAFORMAT df_joy2_, df_custom_;

static void set_obj(DIOBJECTDATAFORMAT *o, const GUID *g, DWORD ofs, DWORD type, DWORD flags) {
    o->pguid = g;
    o->dwOfs = ofs;
    o->dwType = type;
    o->dwFlags = flags;
}

static void set_df(DIDATAFORMAT *f, DWORD flags, DWORD size, DWORD n, DIOBJECTDATAFORMAT *o) {
    f->dwSize = sizeof(DIDATAFORMAT);
    f->dwObjSize = sizeof(DIOBJECTDATAFORMAT);
    f->dwFlags = flags;
    f->dwDataSize = size;
    f->dwNumObjs = n;
    f->rgodf = o;
}

static unsigned joy_axes(DIOBJECTDATAFORMAT *o, DWORD ofs, DWORD aspect) {
    for (unsigned i = 0; i < 8; i++)
        set_obj(&o[i], AXIS_GUID[i], ofs + 4 * i, OPT | DIDFT_AXIS | ANYI, aspect);
    return 8;
}

/// The custom format: Y at 0, X at 4, a POV at 8, buttons 0 and 5 at 12
/// and 13, 16 bytes.
typedef struct {
    LONG y;
    LONG x;
    DWORD pov;
    BYTE b0;
    BYTE b5;
    BYTE rest[2];
} Custom;

/// c_dfDIJoystick2, from Microsoft's documentation, and the custom format.
static void build_formats(void) {
    unsigned n = joy_axes(joy2_objs_, 0, DIDOI_ASPECTPOSITION);
    for (unsigned i = 0; i < 4; i++)
        set_obj(&joy2_objs_[n++], &g_pov, 32 + 4 * i, OPT | DIDFT_POV | ANYI, 0);
    for (unsigned i = 0; i < 128; i++)
        set_obj(&joy2_objs_[n++], 0, 48 + i, OPT | DIDFT_BUTTON | ANYI, 0);
    n += joy_axes(joy2_objs_ + n, 176, DIDOI_ASPECTVELOCITY);
    n += joy_axes(joy2_objs_ + n, 208, DIDOI_ASPECTACCEL);
    n += joy_axes(joy2_objs_ + n, 240, DIDOI_ASPECTFORCE);
    set_df(&df_joy2_, DIDF_ABSAXIS, sizeof(DIJOYSTATE2), n, joy2_objs_);

    set_obj(&custom_objs_[0], &g_yaxis, 0, DIDFT_AXIS | ANYI, 0);
    set_obj(&custom_objs_[1], &g_xaxis, 4, DIDFT_AXIS | ANYI, 0);
    set_obj(&custom_objs_[2], &g_pov, 8, DIDFT_POV | ANYI, 0);
    set_obj(&custom_objs_[3], 0, 12, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(0), 0);
    set_obj(&custom_objs_[4], 0, 13, DIDFT_BUTTON | DIDFT_MAKEINSTANCE(5), 0);
    set_df(&df_custom_, DIDF_ABSAXIS, sizeof(Custom), 5, custom_objs_);
}

// ------------------------------------------------------------ scripted: state and records

static DIJOYSTATE2 js_;
static Custom cs_;

static HRESULT joy_state(DEV *d) {
    fill(&js_, sizeof js_, 0xcc);
    return M(d, GetDeviceState, sizeof js_, &js_);
}

static HRESULT custom_state(DEV *d) {
    fill(&cs_, sizeof cs_, 0xcc);
    return M(d, GetDeviceState, sizeof cs_, &cs_);
}

/// The pad through c_dfDIJoystick2 (D462): X and Y the left stick, Z the
/// triggers, Rx and Ry the right stick (at rest: the centre of 0 to 65535),
/// POV 0 the D-pad, buttons 0 to 9 (`buttons` bits); the objects the pad
/// lacks read 0, its absent POVs 0xFFFFFFFF.
static void pad_state(const char *what, DEV *d, LONG x, LONG y, LONG z, DWORD pov, unsigned buttons) {
    ishr(what, joy_state(d), HR_OK);
    is(what, js_.lX, x);
    is(what, js_.lY, y);
    is(what, js_.lZ, z);
    is(what, js_.lRx, 32768);
    is(what, js_.lRy, 32768);
    is(what, js_.lRz, 0);
    is(what, js_.rglSlider[0], 0);
    is(what, js_.rglSlider[1], 0);
    is(what, js_.rgdwPOV[0], pov);
    for (unsigned i = 1; i < 4; i++)
        is(what, js_.rgdwPOV[i], 0xFFFFFFFF);
    for (unsigned i = 0; i < 128; i++)
        is(what, js_.rgbButtons[i], i < 10 && (buttons >> i & 1) ? 0x80 : 0);
    is(what, js_.lVX | js_.lVY | js_.lVZ | js_.lVRx | js_.lVRy | js_.lVRz, 0);
    is(what, js_.lFX | js_.lFY | js_.lFZ | js_.lFRx | js_.lFRy | js_.lFRz, 0);
}

static void custom_is(const char *what, DEV *d, LONG y, LONG x, DWORD pov, BYTE b0, BYTE b5) {
    ishr(what, custom_state(d), HR_OK);
    is(what, cs_.y, y);
    is(what, cs_.x, x);
    is(what, cs_.pov, pov);
    is(what, cs_.b0, b0);
    is(what, cs_.b5, b5);
    is(what, cs_.rest[0] | cs_.rest[1] << 8, 0);
}

static DIDEVICEOBJECTDATA rec_[64];
static DWORD recn_;

static HRESULT read_data(DEV *d) {
    recn_ = N(rec_);
    fill(rec_, sizeof rec_, 0xcc);
    return M(d, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), rec_, &recn_, 0);
}

typedef struct {
    DWORD ofs;
    DWORD data;
} Rec;

#define NO_APP 0xFFFFFFFFu

/// GetDeviceData gives exactly `want`, oldest first, one sequence number
/// for the pump (D463), time-stamped within the step, uAppData all ones
/// but at format offset `app_ofs` (`app`). Returns the sequence number.
static DWORD records(const char *what, DEV *d, const Rec *want, unsigned n, DWORD app_ofs, UINT_PTR app) {
    ishr(what, read_data(d), HR_OK);
    is(what, recn_, n);
    if (recn_ != n)
        return 0;
    DWORD seq = n ? rec_[0].dwSequence : 0;
    for (unsigned i = 0; i < n; i++) {
        is(what, rec_[i].dwOfs, want[i].ofs);
        is(what, (LONG)rec_[i].dwData, (LONG)want[i].data);
        is(what, rec_[i].dwSequence, seq);
        // The pump's tick count (D463): within the step, give or take a
        // tick's granularity.
        yes(what, (int)(rec_[i].dwTimeStamp - (t0_ - 32)) >= 0 && (int)(t1_ + 32 - rec_[i].dwTimeStamp) >= 0);
        is(what, (long long)rec_[i].uAppData, (long long)(rec_[i].dwOfs == app_ofs ? app : (UINT_PTR)-1));
    }
    return seq;
}

static void no_records(const char *what, DEV *d) {
    records(what, d, 0, 0, NO_APP, 0);
}

// ------------------------------------------------------------ scripted

// The script's devices (gamepads.txt): their ids and names.
#define P1_V 0x045e
#define P1_P 0x028e
#define J1_V 0x1234
#define J1_P 0x5678
#define J2_V 0x1234
#define J2_P 0x0002
static const WCHAR P1_NAME[] = L"Scripted Pad One";
static const WCHAR J1_NAME[] = L"Scripted Stick";
static const WCHAR J2_NAME[] = L"Scripted Big Stick";
static const WCHAR J3_NAME[] = L"Scripted Stick Two";
// D462's paths: a pad's holds `&ig_<slot>`; the ordinal follows `minwine&`.
static const WCHAR P1_PATH[] =
    L"\\\\?\\hid#vid_045e&pid_028e&ig_00#minwine&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
static const WCHAR J1_PATH[] = L"\\\\?\\hid#vid_1234&pid_5678#minwine&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
static const WCHAR J2_PATH[] = L"\\\\?\\hid#vid_1234&pid_0002#minwine&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
static const WCHAR J3_PATH[] = L"\\\\?\\hid#vid_1234&pid_5678#minwine&1&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

static GUID p1_, j1_, j2_, j3_;

/// A pad's D-pad and a joystick's hat (D462): hundredths of a degree,
/// centred 0xFFFFFFFF.
#define CENTRED 0xFFFFFFFFu

static XINPUT_STATE xs_;

/// SDL's route (D459): CoCreateInstance and Initialize, then the attached
/// game controllers with their paths, an XInput pad told by `IG_`.
static void sdl_route(void) {
    coinit_fn coinit = (coinit_fn)(void *)fn(ole32_, "CoInitializeEx");
    couninit_fn couninit = (couninit_fn)(void *)fn(ole32_, "CoUninitialize");
    cocreate_fn cocreate = (cocreate_fn)(void *)fn(ole32_, "CoCreateInstance");
    if (!coinit || !couninit || !cocreate) {
        fail("ole32", 0, 1, 0);
        return;
    }
    HRESULT ci = coinit(0, COINIT_MULTITHREADED);
    DI8 *di = 0;
    ishr("sdl CoCreateInstance", cocreate(&g_clsid_di8, 0, CLSCTX_INPROC_SERVER, &g_iid_di8w, (void **)&di), HR_OK);
    if (di) {
        ishr("sdl Initialize", M(di, Initialize, inst_, 0x0800), HR_OK);
        const GUID *both[] = {&p1_, &j1_};
        enum_listed(di, "sdl gamectrl attached", DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY, 2, both);
        static const DWORD vidpid[2] = {P1_V | P1_P << 16, J1_V | J1_P << 16};
        unsigned n = edn_ < 2 ? edn_ : 2;
        for (unsigned i = 0; i < n; i++) {
            GUID g = ed_[i].guidInstance;
            DEV *d = make_dev(di, &g, "sdl CreateDevice");
            if (!d)
                continue;
            ishr("sdl path", getpath(d), HR_OK);
            // SDL upper-cases the path and skips a device with "IG_".
            is("sdl path IG_", has_ig(pp_.wszPath), i == 0);
            DWORD v;
            ishr("sdl vidpid", getdw(d, 24, DIPH_DEVICE, 0, &v), HR_OK);
            is("sdl vidpid", v, vidpid[i]);
            ishr("sdl productname", getstr(d, 14), HR_OK);
            wis("sdl productname", ps_.wsz, i ? J1_NAME : P1_NAME);
            urel(d);
        }
        urel(di);
    }
    if (SUCCEEDED(ci))
        couninit();
}

static void scripted(void) {
    if (!on_minwine()) {
        out("scripted: skip (not minwine: no scripted pads)\n");
        ExitProcess(0);
    }
    di8create_ = (di8create_fn)(void *)fn(di8_, "DirectInput8Create");
    dicreateex_ = (di8create_fn)(void *)fn(di_, "DirectInputCreateEx");
    xenable_ = (xenable_fn)(void *)fn(xi_, "XInputEnable");
    xstate_ = (xstate_fn)(void *)fn(xi_, "XInputGetState");
    desktop_fn desktop = (desktop_fn)(void *)fn(user32_, "GetDesktopWindow");
    if (!di8create_ || !dicreateex_ || !xenable_ || !xstate_ || !desktop) {
        failures++;
        out("FAIL scripted: a DLL or export is missing\n");
        return;
    }
    build_formats();
    p1_ = inst_guid(P1_V, P1_P, 0);
    j1_ = inst_guid(J1_V, J1_P, 0);
    j2_ = inst_guid(J2_V, J2_P, 0);
    j3_ = inst_guid(J1_V, J1_P, 1);
    HWND desk = desktop();

    // ---- step 0 (the gamepad part's start, at the first EnumDevices): a
    // pad (an XInput pad, slot 0) and a joystick with 3 axes, 12 buttons
    // and a hat.
    step_no = 0;
    DI8 *di = make8();
    if (!di)
        return;
    const GUID *all4[] = {&g_sysmouse, &g_syskbd, &p1_, &j1_};
    enum_listed(di, "enum all", 0, 0, 4, all4);
    if (edn_ == 4) {
        is("enum mouse type", ed_[0].dwDevType, 0x112);
        is("enum keyboard type", ed_[1].dwDevType, 0x413);
        instance_is("enum pad", &ed_[2], &p1_, P1_V, P1_P, TYPE_PAD, P1_NAME, 5);
        instance_is("enum joystick", &ed_[3], &j1_, J1_V, J1_P, TYPE_JOY, J1_NAME, 4);
    }
    const GUID *both[] = {&p1_, &j1_};
    const GUID *pad_only[] = {&p1_};
    const GUID *joy_only[] = {&j1_};
    enum_listed(di, "enum gamectrl attached", DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY, 2, both);
    enum_listed(di, "enum gamectrl", DI8DEVCLASS_GAMECTRL, 0, 2, both);
    enum_listed(di, "enum gamepad type", DI8DEVTYPE_GAMEPAD, 0, 1, pad_only);
    enum_listed(di, "enum joystick type", DI8DEVTYPE_JOYSTICK, DIEDFL_ATTACHEDONLY, 1, joy_only);
    enum_listed(di, "enum gamectrl forcefeedback", DI8DEVCLASS_GAMECTRL, DIEDFL_FORCEFEEDBACK, 0, 0);
    enum_listed(di, "enum all forcefeedback", 0, DIEDFL_FORCEFEEDBACK, 0, 0);
    enum_listed(di, "enum device class", DI8DEVCLASS_DEVICE, 0, 0, 0);
    // The A interface: the full DIDEVICEINSTANCEA, ASCII names.
    {
        IDirectInput8A *a = 0;
        ishr("qi 8A", M(di, QueryInterface, &g_iid_di8a, (void **)&a), HR_OK);
        if (a) {
            edn_ = 0;
            fill(eda_, sizeof eda_, 0xcc);
            ishr("enum A gamectrl", M(a, EnumDevices, DI8DEVCLASS_GAMECTRL, enum_a, 0, 0), HR_OK);
            is("enum A gamectrl", edn_, 2);
            if (edn_ == 2) {
                is("enum A size", eda_[0].dwSize, sizeof(DIDEVICEINSTANCEA));
                gis("enum A pad", &eda_[0].guidInstance, &p1_);
                is("enum A pad type", eda_[0].dwDevType, TYPE_PAD);
                yes("enum A pad name", same_n(eda_[0].tszInstanceName, slen(eda_[0].tszInstanceName),
                                              "Scripted Pad One", 16));
                yes("enum A joystick name",
                    same_n(eda_[1].tszProductName, slen(eda_[1].tszProductName), "Scripted Stick", 14));
            }
            urel(a);
        }
    }
    group("enumeration");

    // Legacy objects through dinput.dll (D462's legacy types).
    {
        IDirectInput7W *d7 = 0;
        ishr("DirectInputCreateEx", dicreateex_(inst_, 0x0700, &g_iid_di7w, (void **)&d7, 0), HR_OK);
        if (d7) {
            edn_ = 0;
            fill(ed_, sizeof ed_, 0xcc);
            ishr("legacy enum joystick", M(d7, EnumDevices, DIDEVTYPE_JOYSTICK, enum_w, 0, DIEDFL_ATTACHEDONLY),
                 HR_OK);
            listed("legacy enum joystick", 2, both);
            if (edn_ == 2) {
                instance_is("legacy pad", &ed_[0], &p1_, P1_V, P1_P, TYPE_PAD_LEGACY, P1_NAME, 5);
                instance_is("legacy joystick", &ed_[1], &j1_, J1_V, J1_P, TYPE_JOY_LEGACY, J1_NAME, 4);
            }
            edn_ = 0;
            ishr("legacy enum hid joystick", M(d7, EnumDevices, DIDEVTYPE_JOYSTICK | DIDEVTYPE_HID, enum_w, 0, 0),
                 HR_OK);
            listed("legacy enum hid joystick", 2, both);
            edn_ = 0;
            ishr("legacy enum hid mouse", M(d7, EnumDevices, DIDEVTYPE_MOUSE | DIDEVTYPE_HID, enum_w, 0, 0), HR_OK);
            is("legacy enum hid mouse", edn_, 0);
            edn_ = 0;
            ishr("legacy enum all", M(d7, EnumDevices, 0, enum_w, 0, 0), HR_OK);
            listed("legacy enum all", 4, all4);
            IDirectInputDeviceW *ld = 0;
            ishr("legacy CreateDevice pad", M(d7, CreateDevice, &p1_, &ld, 0), HR_OK);
            if (ld) {
                DIDEVCAPS c;
                fill(&c, sizeof c, 0xcc);
                c.dwSize = sizeof c;
                ishr("legacy pad caps", M(ld, GetCapabilities, &c), HR_OK);
                is("legacy pad caps type", c.dwDevType, TYPE_PAD_LEGACY);
                is("legacy pad caps axes", c.dwAxes, 5);
                urel(ld);
            }
            urel(d7);
        }
    }
    group("legacy");

    // Status and FindDevice (D462).
    ishr("status pad", M(di, GetDeviceStatus, &p1_), HR_OK);
    ishr("status joystick", M(di, GetDeviceStatus, &j1_), HR_OK);
    ishr("status random", M(di, GetDeviceStatus, &g_random), HR_DEVICENOTREG);
    {
        GUID g;
        fill(&g, sizeof g, 0xcc);
        ishr("find pad", M(di, FindDevice, &g_class_hid, P1_PATH, &g), HR_OK);
        gis("find pad", &g, &p1_);
        static WCHAR upper[300];
        wcpy(upper, P1_PATH);
        for (unsigned i = 0; upper[i]; i++)
            if (upper[i] >= 'a' && upper[i] <= 'z')
                upper[i] -= 32;
        fill(&g, sizeof g, 0xcc);
        ishr("find pad upper case", M(di, FindDevice, &g_hid_iface, upper, &g), HR_OK);
        gis("find pad upper case", &g, &p1_);
        fill(&g, sizeof g, 0xcc);
        ishr("find joystick", M(di, FindDevice, &g_class_hid, J1_PATH, &g), HR_OK);
        gis("find joystick", &g, &j1_);
        ishr("find other path", M(di, FindDevice, &g_class_hid, J3_PATH, &g), HR_DEVICENOTREG);
    }
    group("status-find");

    // The devices: the pad twice through c_dfDIJoystick2, the joystick
    // through the custom format.
    DEV *pa = make_dev(di, &p1_, "create pad A");
    DEV *pb = make_dev(di, &p1_, "create pad B");
    DEV *jd = make_dev(di, &j1_, "create joystick");
    if (!pa || !pb || !jd)
        return;
    identity_is("pad identity", pa, P1_PATH, 1, P1_V | P1_P << 16, P1_NAME, 0);
    identity_is("joystick identity", jd, J1_PATH, 0, J1_V | J1_P << 16, J1_NAME, 1);
    {
        static DIDEVICEINSTANCEW info;
        fill(&info, sizeof info, 0xcc);
        info.dwSize = sizeof info;
        ishr("pad info", M(pa, GetDeviceInfo, &info), HR_OK);
        instance_is("pad info", &info, &p1_, P1_V, P1_P, TYPE_PAD, P1_NAME, 5);
    }
    group("identity");

    caps_are("pad caps", pa, DIDC_ATTACHED, TYPE_PAD, 5, 10, 1);
    caps_are("joystick caps", jd, DIDC_ATTACHED, TYPE_JOY, 3, 12, 1);
    objects_are("pad objects", pa, 5, 1, 10);
    objects_are("joystick objects", jd, 3, 1, 12);
    ishr("pad axes", enum_objects(pa, DIDFT_AXIS), HR_OK);
    is("pad axes", eon_, 5);
    ishr("pad povs", enum_objects(pa, DIDFT_POV), HR_OK);
    is("pad povs", eon_, 1);
    ishr("pad buttons", enum_objects(pa, DIDFT_BUTTON), HR_OK);
    is("pad buttons", eon_, 10);
    {
        static DIDEVICEOBJECTINSTANCEW o;
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("pad usage z", M(pa, GetObjectInfo, &o, DIMAKEUSAGEDWORD(1, 0x32), DIPH_BYUSAGE), HR_OK);
        object_is("pad usage z", &o, 0, 2);
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("pad usage hat", M(pa, GetObjectInfo, &o, DIMAKEUSAGEDWORD(1, 0x39), DIPH_BYUSAGE), HR_OK);
        object_is("pad usage hat", &o, 1, 0);
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("pad usage button 3", M(pa, GetObjectInfo, &o, DIMAKEUSAGEDWORD(9, 3), DIPH_BYUSAGE), HR_OK);
        object_is("pad usage button 3", &o, 2, 2);
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("pad usage button 11", M(pa, GetObjectInfo, &o, DIMAKEUSAGEDWORD(9, 11), DIPH_BYUSAGE),
             HR_OBJECTNOTFOUND);
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("pad id button 7", M(pa, GetObjectInfo, &o, DIDFT_PSHBUTTON | DIDFT_MAKEINSTANCE(7), DIPH_BYID),
             HR_OK);
        object_is("pad id button 7", &o, 2, 7);
        fill(&o, sizeof o, 0xcc);
        o.dwSize = sizeof o;
        ishr("joystick usage y", M(jd, GetObjectInfo, &o, DIMAKEUSAGEDWORD(1, 0x31), DIPH_BYUSAGE), HR_OK);
        object_is("joystick usage y", &o, 0, 1);
    }
    group("objects");

    // Formats, levels and properties. Background exclusive is accepted on
    // a game controller (D462), not on the keyboard (D461); two exclusive
    // pad objects acquire together.
    {
        DEV *kb = make_dev(di, &g_syskbd, "create keyboard");
        if (kb) {
            ishr("keyboard background exclusive", M(kb, SetCooperativeLevel, desk, DISCL_BACKGROUND | DISCL_EXCLUSIVE),
                 HR_UNSUPPORTED);
            urel(kb);
        }
    }
    ishr("pad A poll unacquired", M(pa, Poll), HR_NOTACQUIRED);
    ishr("pad A format", M(pa, SetDataFormat, &df_joy2_), HR_OK);
    ishr("pad B format", M(pb, SetDataFormat, &df_joy2_), HR_OK);
    ishr("pad A level", M(pa, SetCooperativeLevel, desk, DISCL_BACKGROUND | DISCL_EXCLUSIVE), HR_OK);
    ishr("pad B level", M(pb, SetCooperativeLevel, desk, DISCL_BACKGROUND | DISCL_EXCLUSIVE), HR_OK);
    ishr("pad A buffer", setdw(pa, 1, DIPH_DEVICE, 0, 32), HR_OK);
    ishr("pad B buffer", setdw(pb, 1, DIPH_DEVICE, 0, 32), HR_OK);
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    ishr("pad A notification", M(pa, SetEventNotification, ev), HR_OK);
    {
        LONG lo, hi;
        DWORD v;
        ishr("pad range x", getrange(pa, 4, DIPH_BYOFFSET, 0, &lo, &hi), HR_OK);
        is("pad range x min", lo, 0);
        is("pad range x max", hi, 65535);
        ishr("pad logical range z", getrange(pa, 19, DIPH_BYOFFSET, 8, &lo, &hi), HR_OK);
        is("pad logical range min", lo, -32768);
        is("pad logical range max", hi, 32767);
        ishr("pad physical range rx", getrange(pa, 18, DIPH_BYOFFSET, 12, &lo, &hi), HR_OK);
        is("pad physical range min", lo, -32768);
        is("pad physical range max", hi, 32767);
        ishr("pad deadzone x", getdw(pa, 5, DIPH_BYOFFSET, 0, &v), HR_OK);
        is("pad deadzone x", v, 0);
        ishr("pad saturation x", getdw(pa, 6, DIPH_BYOFFSET, 0, &v), HR_OK);
        is("pad saturation x", v, 10000);
        ishr("pad granularity y", getdw(pa, 3, DIPH_BYOFFSET, 4, &v), HR_OK);
        is("pad granularity y", v, 1);
        ishr("pad axismode", getdw(pa, 2, DIPH_DEVICE, 0, &v), HR_OK);
        is("pad axismode", v, DIPROPAXISMODE_ABS);
        ishr("pad axismode relative", setdw(pa, 2, DIPH_DEVICE, 0, DIPROPAXISMODE_REL), HR_FALSE);
        ishr("pad autocenter", getdw(pa, 9, DIPH_DEVICE, 0, &v), HR_UNSUPPORTED);
        ishr("pad ffload", getdw(pa, 8, DIPH_DEVICE, 0, &v), HR_UNSUPPORTED);
        ishr("pad ffgain", getdw(pa, 7, DIPH_DEVICE, 0, &v), HR_OK);
        is("pad ffgain", v, 10000);
    }
    ishr("pad A acquire", M(pa, Acquire), HR_OK);
    ishr("pad A poll", M(pa, Poll), HR_FALSE);
    pad_state("pad A at rest", pa, 32768, 32768, 32768, CENTRED, 0);
    no_records("pad A at rest", pa);

    ishr("joystick format", M(jd, SetDataFormat, &df_custom_), HR_OK);
    ishr("joystick level", M(jd, SetCooperativeLevel, 0, DISCL_BACKGROUND | DISCL_NONEXCLUSIVE), HR_OK);
    ishr("joystick buffer", setdw(jd, 1, DIPH_DEVICE, 0, 16), HR_OK);
    ishr("joystick range", setrange(jd, DIPH_DEVICE, 0, -1000, 1000), HR_OK);
    ishr("joystick range empty", setrange(jd, DIPH_BYOFFSET, 0, 5, 5), HR_INVALIDARG);
    ishr("joystick deadzone x", setdw(jd, 5, DIPH_BYOFFSET, 4, 5000), HR_OK);
    ishr("joystick saturation x", setdw(jd, 6, DIPH_BYOFFSET, 4, 9000), HR_OK);
    ishr("joystick appdata button 5", setapp(jd, DIPH_BYOFFSET, 13, 0x1234), HR_OK);
    {
        LONG lo, hi;
        DWORD v;
        ishr("joystick range y", getrange(jd, 4, DIPH_BYOFFSET, 0, &lo, &hi), HR_OK);
        is("joystick range y min", lo, -1000);
        is("joystick range y max", hi, 1000);
        ishr("joystick range z by id", getrange(jd, 4, DIPH_BYID, DIDFT_ABSAXIS | DIDFT_MAKEINSTANCE(2), &lo, &hi),
             HR_OK);
        is("joystick range z min", lo, -1000);
        is("joystick range z max", hi, 1000);
        ishr("joystick deadzone x", getdw(jd, 5, DIPH_BYOFFSET, 4, &v), HR_OK);
        is("joystick deadzone x", v, 5000);
        ishr("joystick deadzone y", getdw(jd, 5, DIPH_BYOFFSET, 0, &v), HR_OK);
        is("joystick deadzone y", v, 0);
        ishr("joystick saturation x", getdw(jd, 6, DIPH_BYOFFSET, 4, &v), HR_OK);
        is("joystick saturation x", v, 9000);
    }
    ishr("joystick acquire", M(jd, Acquire), HR_OK);
    custom_is("joystick at rest", jd, 0, 0, CENTRED, 0, 0);
    no_records("joystick at rest", jd);
    group("format-level-properties");

    sdl_route();
    group("sdl-route");

    // ---- step 1: the pad's A, left stick right and up, left trigger; the
    // joystick's hat right, button 5, X and Y. B is not acquired yet.
    WaitForSingleObject(ev, 0);
    step(1);
    yes("pad A notified", WaitForSingleObject(ev, 0) == WAIT_OBJECT_0);
    pad_state("pad A", pa, 65535, 0, 65535, CENTRED, 1 << 0);
    static const Rec pad1[] = {{0, 65535}, {4, 0}, {8, 65535}, {48, 0x80}};
    DWORD s1 = records("pad A records", pa, pad1, 4, NO_APP, 0);
    ishr("pad B state unacquired", joy_state(pb), HR_NOTACQUIRED);
    ishr("pad B acquire", M(pb, Acquire), HR_OK);
    pad_state("pad B at acquire", pb, 65535, 0, 65535, CENTRED, 1 << 0);
    no_records("pad B at acquire", pb);
    // Y with no dead zone, -24576 onto -1000..1000: -750; X 32000 beyond
    // the saturation (9000 of 10000): 1000.
    custom_is("joystick", jd, -750, 1000, 9000, 0, 0x80);
    static const Rec joy1[] = {{4, 1000}, {0, (DWORD)-750}, {8, 9000}, {13, 0x80}};
    DWORD sj1 = records("joystick records", jd, joy1, 4, 13, 0x1234);
    yes("one number per controller and pump", s1 != sj1);
    is("xinput state", xstate_(0, &xs_), ERROR_SUCCESS);
    is("xinput buttons", xs_.Gamepad.wButtons, XINPUT_GAMEPAD_A);
    is("xinput lx", xs_.Gamepad.sThumbLX, 32767);
    is("xinput lt", xs_.Gamepad.bLeftTrigger, 255);
    group("input");

    // ---- step 2: B instead of A, the D-pad up and right, the sticks back,
    // the right trigger (Z toward the minimum); the joystick's X inside the
    // dead zone, Y at its end, the hat down-left, button 0 for button 5.
    step(2);
    pad_state("pad A", pa, 32768, 32768, 1, 4500, 1 << 1);
    static const Rec pad2[] = {{0, 32768}, {4, 32768}, {8, 1}, {32, 4500}, {48, 0}, {49, 0x80}};
    DWORD s2 = records("pad A records", pa, pad2, 6, NO_APP, 0);
    DWORD s2b = records("pad B records", pb, pad2, 6, NO_APP, 0);
    yes("pad A numbers grow", s2 - s1 > 0 && s2 - s1 < 0x80000000u);
    is("pad B shares the number", s2b, s2);
    custom_is("joystick", jd, 1000, 0, 22500, 0x80, 0);
    static const Rec joy2[] = {{4, 0}, {0, 1000}, {8, 22500}, {12, 0x80}, {13, 0}};
    records("joystick records", jd, joy2, 5, 13, 0x1234);
    group("dead-zone-pov");

    // ---- step 3: both triggers (they cancel), the D-pad centred, B up;
    // the joystick's X between dead zone and saturation (-625), and its Z
    // and button 11, which the custom format leaves out.
    step(3);
    pad_state("pad A", pa, 32768, 32768, 32768, CENTRED, 0);
    static const Rec pad3[] = {{8, 32768}, {32, CENTRED}, {49, 0}};
    records("pad A records", pa, pad3, 3, NO_APP, 0);
    records("pad B records", pb, pad3, 3, NO_APP, 0);
    custom_is("joystick", jd, 1000, -625, 22500, 0x80, 0);
    static const Rec joy3[] = {{4, (DWORD)-625}};
    records("joystick records", jd, joy3, 1, 13, 0x1234);
    ishr("joystick poll", M(jd, Poll), HR_FALSE);
    group("changed-objects-only");

    // ---- steps 4 and 5: Y and the left stick held; XInputEnable(FALSE)
    // gives XInput neutral data and leaves DirectInput alone (D462).
    step(4);
    static const Rec pad4[] = {{0, 0}, {51, 0x80}};
    records("pad A records", pa, pad4, 2, NO_APP, 0);
    records("pad B records", pb, pad4, 2, NO_APP, 0);
    xenable_(FALSE);
    is("disabled xinput state", xstate_(0, &xs_), ERROR_SUCCESS);
    is("disabled xinput buttons", xs_.Gamepad.wButtons, 0);
    is("disabled xinput lx", xs_.Gamepad.sThumbLX, 0);
    pad_state("disabled pad A", pa, 0, 32768, 32768, CENTRED, 1 << 3);
    no_records("disabled pad A", pa);
    step(5);
    static const Rec pad5[] = {{0, 32768}, {51, 0}};
    records("pad A records", pa, pad5, 2, NO_APP, 0);
    is("enabled xinput state", xstate_(0, &xs_), ERROR_SUCCESS);
    is("enabled xinput buttons", xs_.Gamepad.wButtons, 0);
    group("xinput-enable");

    // ---- step 6: the pad goes (D462's hotplug).
    WaitForSingleObject(ev, 0);
    step(6);
    ishr("gone pad A state", joy_state(pa), HR_INPUTLOST);
    ishr("gone pad A data", read_data(pa), HR_INPUTLOST);
    ishr("gone pad A acquire", M(pa, Acquire), HR_UNPLUGGED);
    // A failed Acquire leaves a lost device not acquired (D463).
    ishr("gone pad A state after acquire", joy_state(pa), HR_NOTACQUIRED);
    ishr("gone pad B state", joy_state(pb), HR_INPUTLOST);
    ishr("gone pad status", M(di, GetDeviceStatus, &p1_), HR_FALSE);
    caps_are("gone pad caps", pa, 0, TYPE_PAD, 5, 10, 1);
    enum_listed(di, "gone enum gamectrl attached", DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY, 1, joy_only);
    enum_listed(di, "gone enum gamectrl", DI8DEVCLASS_GAMECTRL, 0, 1, joy_only);
    {
        DEV *x = (DEV *)(ULONG_PTR)1;
        ishr("gone pad create", M(di, CreateDevice, &p1_, &x, 0), HR_DEVICENOTREG);
        is("gone pad create null", x == 0, 1);
        DWORD v;
        ishr("gone joystick id", getdw(jd, 15, DIPH_DEVICE, 0, &v), HR_OK);
        is("joystick id after the pad went", v, 0);
    }
    is("gone xinput", xstate_(0, &xs_), ERROR_DEVICE_NOT_CONNECTED);
    group("unplugged");

    // ---- step 7: the same pad comes back: its GUID, its slot, its old
    // objects acquire again with empty buffers.
    step(7);
    enum_listed(di, "back enum gamectrl", DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY, 2, both);
    ishr("back pad status", M(di, GetDeviceStatus, &p1_), HR_OK);
    ishr("back pad A state before acquire", joy_state(pa), HR_NOTACQUIRED);
    ishr("back pad B state before acquire", joy_state(pb), HR_INPUTLOST);
    ishr("back pad A acquire", M(pa, Acquire), HR_OK);
    ishr("back pad B acquire", M(pb, Acquire), HR_OK);
    no_records("back pad A", pa);
    no_records("back pad B", pb);
    pad_state("back pad A", pa, 32768, 32768, 32768, CENTRED, 0);
    identity_is("back pad identity", pa, P1_PATH, 1, P1_V | P1_P << 16, P1_NAME, 0);
    caps_are("back pad caps", pa, DIDC_ATTACHED, TYPE_PAD, 5, 10, 1);

    // ---- step 8: its A reaches the old objects.
    WaitForSingleObject(ev, 0);
    step(8);
    static const Rec pad8[] = {{48, 0x80}};
    records("back pad A records", pa, pad8, 1, NO_APP, 0);
    records("back pad B records", pb, pad8, 1, NO_APP, 0);
    yes("back pad A notified", WaitForSingleObject(ev, 0) == WAIT_OBJECT_0);
    group("replugged");

    // ---- step 9: a joystick beyond DIJOYSTATE2 (10 axes, 130 buttons, 5
    // hats: truncated to 8, 128 and 4, with a restriction line), and a
    // second joystick with the first one's ids (ordinal 1).
    step(9);
    yes("no pad change, no notification", WaitForSingleObject(ev, 0) == WAIT_TIMEOUT);
    const GUID *four[] = {&p1_, &j1_, &j2_, &j3_};
    enum_listed(di, "more enum gamectrl", DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY, 4, four);
    if (edn_ == 4) {
        instance_is("big joystick", &ed_[2], &j2_, J2_V, J2_P, TYPE_JOY, J2_NAME, 4);
        instance_is("second joystick", &ed_[3], &j3_, J1_V, J1_P, TYPE_JOY, J3_NAME, 4);
    }
    {
        DEV *big = make_dev(di, &j2_, "create big joystick");
        if (big) {
            caps_are("big caps", big, DIDC_ATTACHED, TYPE_JOY, 8, 128, 4);
            objects_are("big objects", big, 8, 4, 128);
            identity_is("big identity", big, J2_PATH, 0, J2_V | J2_P << 16, J2_NAME, 2);
            urel(big);
        }
        DEV *j3d = make_dev(di, &j3_, "create second joystick");
        if (j3d) {
            caps_are("second caps", j3d, DIDC_ATTACHED, TYPE_JOY, 2, 2, 0);
            identity_is("second identity", j3d, J3_PATH, 0, J1_V | J1_P << 16, J3_NAME, 3);
            urel(j3d);
        }
    }
    group("joysticks");

    // ---- step 10: the first joystick goes; 11: it comes back (the lowest
    // free ordinal: its GUID), listed after the others (connection order);
    // 12: its button 5 reaches the old object.
    step(10);
    const GUID *after_go[] = {&p1_, &j2_, &j3_};
    enum_listed(di, "joystick gone enum", DI8DEVCLASS_GAMECTRL, 0, 3, after_go);
    ishr("joystick gone state", custom_state(jd), HR_INPUTLOST);
    ishr("joystick gone status", M(di, GetDeviceStatus, &j1_), HR_FALSE);
    step(11);
    const GUID *after_back[] = {&p1_, &j2_, &j3_, &j1_};
    enum_listed(di, "joystick back enum", DI8DEVCLASS_GAMECTRL, 0, 4, after_back);
    ishr("joystick back acquire", M(jd, Acquire), HR_OK);
    no_records("joystick back", jd);
    custom_is("joystick back", jd, 0, 0, CENTRED, 0, 0);
    identity_is("joystick back identity", jd, J1_PATH, 0, J1_V | J1_P << 16, J1_NAME, 3);
    step(12);
    static const Rec joy12[] = {{13, 0x80}};
    records("joystick back records", jd, joy12, 1, 13, 0x1234);
    group("joystick-hotplug");

    // ---- step 13: every device goes.
    step(13);
    enum_listed(di, "none enum gamectrl", DI8DEVCLASS_GAMECTRL, 0, 0, 0);
    const GUID *sys2[] = {&g_sysmouse, &g_syskbd};
    enum_listed(di, "none enum all", 0, 0, 2, sys2);
    ishr("none pad status", M(di, GetDeviceStatus, &p1_), HR_FALSE);
    ishr("none pad A unacquire", M(pa, Unacquire), HR_FALSE);
    is("pad A release", urel(pa), 0);
    is("pad B release", urel(pb), 0);
    is("joystick release", urel(jd), 0);
    is("release", urel(di), 0);
    CloseHandle(ev);
    group("end");
}

// ------------------------------------------------------------ hands

#define UF(name) ((__typeof__(&name))(void *)fn(user32_, #name))

static HWND hw_;
static int quit_;

static LRESULT CALLBACK hands_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_CLOSE:
        quit_ = 1;
        return 0;
    case WM_PAINT:
        UF(ValidateRect)(h, 0);
        return 0;
    case WM_SYSCOMMAND:
        if ((wp & 0xFFF0) == SC_KEYMENU)
            return 0;
        break;
    }
    return UF(DefWindowProcW)(h, m, wp, lp);
}

static void pump_ms(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (UF(PeekMessageW)(&m, 0, 0, 0, PM_REMOVE)) {
            UF(TranslateMessage)(&m);
            UF(DispatchMessageW)(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0)
            break;
        UF(MsgWaitForMultipleObjects)(0, 0, FALSE, end - now, QS_ALLINPUT);
    }
}

static void out_guid(const GUID *g) {
    static const char d[] = "0123456789abcdef";
    char b[40];
    unsigned n = 0;
    b[n++] = '{';
    for (int i = 7; i >= 0; i--)
        b[n++] = d[g->Data1 >> (4 * i) & 15];
    b[n++] = '-';
    for (int i = 3; i >= 0; i--)
        b[n++] = d[g->Data2 >> (4 * i) & 15];
    b[n++] = '-';
    for (int i = 3; i >= 0; i--)
        b[n++] = d[g->Data3 >> (4 * i) & 15];
    b[n++] = '-';
    for (int i = 0; i < 8; i++) {
        if (i == 2)
            b[n++] = '-';
        b[n++] = d[g->Data4[i] >> 4];
        b[n++] = d[g->Data4[i] & 15];
    }
    b[n++] = '}';
    out_n(b, n);
}

/// A device path: in full for a game controller; for the keyboard and the
/// mouse its shape only (the part before the first '#', the parts, IG_).
static void out_path(const WCHAR *p, int system) {
    if (!system) {
        out_w(p, MAX_PATH);
        return;
    }
    unsigned i = 0, parts = p[0] ? 1 : 0;
    while (p[i] && p[i] != '#')
        i++;
    out_w(p, i);
    for (unsigned k = 0; p[k]; k++)
        if (p[k] == '#')
            parts++;
    out(" parts=");
    dec(parts);
    out(has_ig(p) ? " ig=yes" : " ig=no");
}

typedef struct {
    DEV *d;
    GUID inst;
    int kind; // 0 keyboard, 1 mouse, 2 game controller
    int acquired;
    int gone;
    HRESULT last_acquire;
    char name[48];
} HDev;

#define MAX_HDEV 16
static HDev hd_[MAX_HDEV];
static unsigned hdn_;
static DWORD last_seq_;
static int seq_seen_;
static int mouse_exclusive_;
static DIDATAFORMAT df_kbd_, df_mouse2_;
static DIOBJECTDATAFORMAT kbd_objs_[256], mouse2_objs_[11];

static void build_system_formats(void) {
    for (unsigned i = 0; i < 256; i++)
        set_obj(&kbd_objs_[i], 0, i, OPT | DIDFT_BUTTON | DIDFT_MAKEINSTANCE(i), 0);
    set_df(&df_kbd_, DIDF_RELAXIS, 256, 256, kbd_objs_);
    set_obj(&mouse2_objs_[0], &g_xaxis, 0, DIDFT_AXIS | ANYI, 0);
    set_obj(&mouse2_objs_[1], &g_yaxis, 4, DIDFT_AXIS | ANYI, 0);
    set_obj(&mouse2_objs_[2], &g_zaxis, 8, OPT | DIDFT_AXIS | ANYI, 0);
    for (unsigned i = 0; i < 8; i++)
        set_obj(&mouse2_objs_[3 + i], 0, 12 + i, (i < 2 ? 0 : OPT) | DIDFT_BUTTON | ANYI, 0);
    set_df(&df_mouse2_, DIDF_RELAXIS, sizeof(DIMOUSESTATE2), 11, mouse2_objs_);
}

static void hd_name(HDev *h, const WCHAR *n) {
    unsigned k = 0;
    for (; n[k] && k < sizeof h->name - 1; k++)
        h->name[k] = n[k] >= 0x20 && n[k] < 0x7f ? (char)n[k] : '?';
    h->name[k] = 0;
}

/// Print a device: its instance, path, capabilities and objects.
static void hands_list(DEV *d, const DIDEVICEINSTANCEW *i, unsigned n) {
    out("device ");
    dec(n);
    out(" type ");
    hex(i->dwDevType);
    out(" name \"");
    out_w(i->tszInstanceName, MAX_PATH);
    out("\" product \"");
    out_w(i->tszProductName, MAX_PATH);
    out("\" instance ");
    out_guid(&i->guidInstance);
    out(" product-guid ");
    out_guid(&i->guidProduct);
    out(" usage ");
    hex(i->wUsagePage);
    out("/");
    hex(i->wUsage);
    out("\n");
    int system = geq(&i->guidInstance, &g_syskbd) || geq(&i->guidInstance, &g_sysmouse);
    HRESULT h = getpath(d);
    out("  path ");
    if (h == DI_OK)
        out_path(pp_.wszPath, system);
    else {
        out("hr=");
        hex((unsigned)h);
    }
    DWORD v;
    h = getdw(d, 24, DIPH_DEVICE, 0, &v);
    out(" vidpid ");
    if (h == DI_OK)
        hex(v);
    else
        out("-");
    h = getdw(d, 15, DIPH_DEVICE, 0, &v);
    out(" joystick-id ");
    if (h == DI_OK)
        dec(v);
    else
        out("-");
    DIDEVCAPS c;
    fill(&c, sizeof c, 0);
    c.dwSize = sizeof c;
    M(d, GetCapabilities, &c);
    out(" caps flags ");
    hex(c.dwFlags);
    out(" axes ");
    dec(c.dwAxes);
    out(" buttons ");
    dec(c.dwButtons);
    out(" povs ");
    dec(c.dwPOVs);
    out("\n");
    enum_objects(d, DIDFT_ALL);
    for (unsigned k = 0; k < eon_ && k < N(eo_); k++) {
        out("  object ofs ");
        dec(eo_[k].dwOfs);
        out(" type ");
        hex(eo_[k].dwType);
        out(" flags ");
        hex(eo_[k].dwFlags);
        out(" usage ");
        hex(eo_[k].wUsagePage);
        out("/");
        hex(eo_[k].wUsage);
        out(" \"");
        out_w(eo_[k].tszName, MAX_PATH);
        out("\"\n");
    }
    if (eon_ > N(eo_)) {
        out("  objects not shown: ");
        dec(eon_ - N(eo_));
        out("\n");
    }
}

static void hands_acquire(HDev *h) {
    HRESULT r = M(h->d, Acquire);
    h->acquired = SUCCEEDED(r);
    if (r != h->last_acquire) {
        out(h->name);
        out(": acquire ");
        hex((unsigned)r);
        out("\n");
    }
    h->last_acquire = r;
}

/// Add a device: listed, formatted, its level set, buffered, acquired.
static void hands_add(DI8 *di, const DIDEVICEINSTANCEW *i) {
    if (hdn_ >= MAX_HDEV)
        return;
    DEV *d = 0;
    GUID g = i->guidInstance;
    if (FAILED(M(di, CreateDevice, &g, &d, 0)) || !d)
        return;
    HDev *h = &hd_[hdn_];
    fill(h, sizeof *h, 0);
    h->d = d;
    h->inst = g;
    h->last_acquire = (HRESULT)0xDEAD0000;
    h->kind = geq(&g, &g_syskbd) ? 0 : geq(&g, &g_sysmouse) ? 1 : 2;
    hd_name(h, i->tszInstanceName);
    hands_list(d, i, hdn_);
    hdn_++;
    M(d, SetDataFormat, h->kind == 0 ? &df_kbd_ : h->kind == 1 ? &df_mouse2_ : &df_joy2_);
    DWORD level = h->kind == 2 ? DISCL_BACKGROUND | DISCL_NONEXCLUSIVE : DISCL_FOREGROUND | DISCL_NONEXCLUSIVE;
    HRESULT r = M(d, SetCooperativeLevel, hw_, level);
    if (FAILED(r)) {
        out(h->name);
        out(": level ");
        hex((unsigned)r);
        out("\n");
    }
    setdw(d, 1, DIPH_DEVICE, 0, 64);
    hands_acquire(h);
}

/// F2: the mouse between foreground non-exclusive and exclusive.
static void toggle_mouse(void) {
    for (unsigned i = 0; i < hdn_; i++) {
        HDev *h = &hd_[i];
        if (h->kind != 1)
            continue;
        mouse_exclusive_ = !mouse_exclusive_;
        M(h->d, Unacquire);
        HRESULT r = M(h->d, SetCooperativeLevel, hw_,
                      DISCL_FOREGROUND | (mouse_exclusive_ ? DISCL_EXCLUSIVE : DISCL_NONEXCLUSIVE));
        out("mouse: ");
        out(mouse_exclusive_ ? "exclusive" : "non-exclusive");
        out(" level ");
        hex((unsigned)r);
        out("\n");
        h->last_acquire = (HRESULT)0xDEAD0000;
        hands_acquire(h);
    }
}

static void out_seq(DWORD s) {
    out(" seq=");
    if (!seq_seen_)
        out("first");
    else if (s == last_seq_)
        out("same");
    else {
        out("+");
        dec((long long)(DWORD)(s - last_seq_));
    }
    seq_seen_ = 1;
    last_seq_ = s;
}

static void hands_record(HDev *h, const DIDEVICEOBJECTDATA *r) {
    static DIDEVICEOBJECTINSTANCEW o;
    fill(&o, sizeof o, 0);
    o.dwSize = sizeof o;
    int found = SUCCEEDED(M(h->d, GetObjectInfo, &o, r->dwOfs, DIPH_BYOFFSET));
    out("rec ");
    out(h->name);
    out(" ");
    if (found)
        out_w(o.tszName, MAX_PATH);
    else {
        out("ofs ");
        dec(r->dwOfs);
    }
    out(" ");
    DWORD t = found ? o.dwType : 0;
    if (t & DIDFT_BUTTON)
        out(r->dwData & 0x80 ? "down" : "up");
    else if ((t & DIDFT_POV) && r->dwData == 0xFFFFFFFF)
        out("centred");
    else
        dec((LONG)r->dwData);
    out_seq(r->dwSequence);
    out("\n");
    if (h->kind == 0 && r->dwOfs == DIK_F2 && (r->dwData & 0x80))
        toggle_mouse();
    if (h->kind == 0 && r->dwOfs == DIK_ESCAPE && (r->dwData & 0x80))
        quit_ = 1;
}

static void hands_drain(HDev *h) {
    for (int round = 0; round < 8; round++) {
        recn_ = N(rec_);
        HRESULT r = M(h->d, GetDeviceData, sizeof(DIDEVICEOBJECTDATA), rec_, &recn_, 0);
        if (r == DIERR_INPUTLOST || r == DIERR_NOTACQUIRED) {
            if (h->acquired) {
                out(h->name);
                out(r == DIERR_INPUTLOST ? ": input lost\n" : ": not acquired\n");
            }
            h->acquired = 0;
            return;
        }
        if (FAILED(r))
            return;
        if (r == DI_BUFFEROVERFLOW) {
            out(h->name);
            out(": buffer overflow\n");
        }
        for (DWORD i = 0; i < recn_; i++)
            hands_record(h, &rec_[i]);
        if (recn_ < N(rec_))
            return;
    }
}

static void hands_states(void) {
    for (unsigned i = 0; i < hdn_; i++) {
        HDev *h = &hd_[i];
        if (h->kind != 2 || !h->acquired)
            continue;
        if (FAILED(joy_state(h->d)))
            continue;
        out("state ");
        out(h->name);
        out(" x ");
        dec(js_.lX);
        out(" y ");
        dec(js_.lY);
        out(" z ");
        dec(js_.lZ);
        out(" rx ");
        dec(js_.lRx);
        out(" ry ");
        dec(js_.lRy);
        out(" rz ");
        dec(js_.lRz);
        out(" sliders ");
        dec(js_.rglSlider[0]);
        out(" ");
        dec(js_.rglSlider[1]);
        out(" pov ");
        if (js_.rgdwPOV[0] == 0xFFFFFFFF)
            out("centred");
        else
            dec(js_.rgdwPOV[0]);
        unsigned long long b = 0;
        for (unsigned k = 0; k < 64; k++)
            if (js_.rgbButtons[k] & 0x80)
                b |= 1ull << k;
        out(" buttons ");
        hex(b);
        out("\n");
    }
}

/// Hotplug: the attached game controllers against the known ones.
static void hands_scan(DI8 *di) {
    if (FAILED(enum8(di, DI8DEVCLASS_GAMECTRL, DIEDFL_ATTACHEDONLY)))
        return;
    unsigned n = edn_ < MAX_LISTED ? edn_ : MAX_LISTED;
    static DIDEVICEINSTANCEW now[MAX_LISTED];
    copy(now, ed_, n * sizeof now[0]);
    for (unsigned i = 0; i < hdn_; i++) {
        HDev *h = &hd_[i];
        if (h->kind != 2)
            continue;
        int there = 0;
        for (unsigned k = 0; k < n; k++)
            there |= geq(&now[k].guidInstance, &h->inst);
        if (!there && !h->gone) {
            h->gone = 1;
            out("hotplug gone ");
            out(h->name);
            out("\n");
        } else if (there && h->gone) {
            h->gone = 0;
            out("hotplug back ");
            out(h->name);
            out("\n");
        }
    }
    for (unsigned k = 0; k < n; k++) {
        int known = 0;
        for (unsigned i = 0; i < hdn_; i++)
            known |= geq(&now[k].guidInstance, &hd_[i].inst);
        if (!known) {
            out("hotplug added\n");
            hands_add(di, &now[k]);
        }
    }
}

static void usage(void) {
    out("usage: m9_dinput.exe [scripted | hands <seconds>]\n"
        "  (none)            run m9_dinput_probe.exe and compare it with native run r3\n"
        "  scripted          check the scripted virtual pads and joysticks (minwine, MINWINE_TEST_GAMEPADS)\n"
        "  hands <seconds>   the physical session: list every DirectInput device, print every\n"
        "                    buffered record and a state line per controller each second;\n"
        "                    F2 toggles the mouse between non-exclusive and exclusive, Esc ends;\n"
        "                    ends after <seconds> (300 by default), everything unacquired\n");
}

static void hands(DWORD seconds) {
    if (!seconds) {
        usage();
        return;
    }
    di8create_ = (di8create_fn)(void *)fn(di8_, "DirectInput8Create");
    if (!di8create_ || !user32_) {
        failures++;
        out("FAIL hands: no dinput8 or user32\n");
        return;
    }
    build_formats();
    build_system_formats();
    WNDCLASSEXW wc;
    fill(&wc, sizeof wc, 0);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = hands_proc;
    wc.hInstance = inst_;
    wc.hCursor = UF(LoadCursorW)(0, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"M9DinputHands";
    UF(RegisterClassExW)(&wc);
    hw_ = UF(CreateWindowExW)(0, L"M9DinputHands", L"m9 dinput hands: F2 mouse exclusive, Esc ends",
                              WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 640, 400, 0, 0, inst_, 0);
    out("hands: ");
    dec(seconds);
    out(" s; F2 toggles the mouse's exclusive mode, Esc ends\n");
    if (!hw_)
        out("hands: no window (no display?); the keyboard and the mouse will not acquire\n");
    else {
        UF(ShowWindow)(hw_, SW_SHOW);
        UF(UpdateWindow)(hw_);
        UF(SetForegroundWindow)(hw_);
    }
    pump_ms(200);
    DI8 *di = 0;
    HRESULT r = di8create_(inst_, 0x0800, &g_iid_di8w, (void **)&di, 0);
    if (FAILED(r) || !di) {
        failures++;
        out("FAIL hands: DirectInput8Create ");
        hex((unsigned)r);
        out("\n");
    } else {
        ishr("hands enum", enum8(di, 0, DIEDFL_ATTACHEDONLY), HR_OK);
        unsigned n = edn_ < MAX_LISTED ? edn_ : MAX_LISTED;
        static DIDEVICEINSTANCEW first[MAX_LISTED];
        copy(first, ed_, n * sizeof first[0]);
        for (unsigned i = 0; i < n; i++)
            hands_add(di, &first[i]);
        DWORD start = GetTickCount(), last = start;
        while (!quit_ && GetTickCount() - start < seconds * 1000) {
            pump_ms(10);
            for (unsigned i = 0; i < hdn_; i++)
                if (hd_[i].acquired)
                    hands_drain(&hd_[i]);
            if (GetTickCount() - last >= 1000) {
                last = GetTickCount();
                hands_states();
                hands_scan(di);
                for (unsigned i = 0; i < hdn_; i++)
                    if (!hd_[i].acquired && !hd_[i].gone)
                        hands_acquire(&hd_[i]);
            }
        }
        for (unsigned i = 0; i < hdn_; i++) {
            M(hd_[i].d, Unacquire);
            urel(hd_[i].d);
        }
        urel(di);
    }
    if (hw_)
        UF(DestroyWindow)(hw_);
    pump_ms(50);
    out("hands: done, everything unacquired\n");
}

// ------------------------------------------------------------ entry

void entry(void) {
    inst_ = GetModuleHandleW(0);
    user32_ = LoadLibraryW(L"user32.dll");
    ole32_ = LoadLibraryW(L"ole32.dll");
    di8_ = LoadLibraryW(L"dinput8.dll");
    di_ = LoadLibraryW(L"dinput.dll");
    xi_ = LoadLibraryW(L"xinput1_4.dll");
    int at = word_at("hands");
    if (at)
        hands(number_at(at));
    else if (word_at("scripted"))
        scripted();
    else
        against_r3();
    out(failures ? "m9 dinput: fail\n" : "m9 dinput: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
