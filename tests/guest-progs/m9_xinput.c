// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 29 (D452 to D456): xinput1_4, self-checking. Windows APIs only;
// xinput1_4.dll is loaded at run time and its functions found with
// GetProcAddress (ordinals 100 and 108 by ordinal).
//
// Default mode (case m9_xinput): it runs the native probe
// (m9_xinput_probe.exe, beside it) and compares every line it prints with
// the line of the same name and occurrence native probe run r1 printed on
// Windows Server 2025 (run 45830642271, embedded unedited from
// docs/m9-evidence/task29-xinput-probe-r1-windows/m9_xinput_probe-stdout.txt).
// With no pad attached, that is the export table, every argument check and
// every disconnected answer (D453). Lines follow a stated rule instead of
// an exact match where minwine differs by design; each rule also accepts
// r1's own line, so the fixture passes on Windows too:
// - DIRECTORY: `exports-xinput1_4`: the module name without case, r1's
//   names but DllMain, and an ordinal table that holds every ordinal kept
//   (the lowest is the base, D453's 108 the highest); `exports-xinput9_1_0`
//   the same, its highest ordinal r1's 5 (D770);
// - DLLMAIN: DllMain is not exported (D11): `export-xinput1_4 1`,
//   `export-xinput9_1_0 1` and `byordinal-1` may be absent and
//   `byname-DllMain` may be "no";
// - UNEXPORTED: ordinals 101 to 104 and 109 are not exported (D453):
//   their `export-xinput1_4` and `byordinal-*` lines may be absent;
// - NOT-SHIPPED: xinputuap.dll is not shipped (D452 item 3; xinput9_1_0.dll
//   is since D770): `load-<dll>` may be "absent 126", and then that DLL has
//   no other line;
// - REDIST: xinput1_3.dll, xinput1_2.dll and xinput1_1.dll are minwine's
//   since D852, and r1's runner had no DirectX redistributable: their
//   `load-<dll>` may be "loaded 0" where r1 has "absent 126", and then
//   their `exports-`, `export-` and `location-` lines, which r1 has not,
//   are not compared here (case m11_xinput_redist checks them against the
//   real DLLs' export tables);
// - TIMING: `timing-*` describe the host's speed: present, in the form
//   "<=N", not compared.
// `export-<dll>` lines are matched by their ordinal (the first value), not
// by occurrence. A probe line r1 has not (beyond r1's occurrences of its
// name) fails.
//
// `m9_xinput.exe scripted` (case m9_xinput_scripted, minwine only): with
// MINWINE_TEST_GAMEPADS naming the case's gamepads.txt, minwine attaches
// SDL virtual pads and applies one script step per XInputEnable(TRUE)
// (D454). Each step's effect is checked against D453, D454 and D456's
// connected rules (unobserved on Windows): slot assignment, the state
// conversion, packet numbers, capabilities, battery and audio answers,
// keystrokes and their repeat, XInputEnable(FALSE), vibration reaching
// the virtual pad (the script's `rumble` lines; the case fails on any
// `gamepad-test FAIL` log line), disconnection, and a bad pointer on a
// connected slot. On Windows (ntdll is not at minwine's fixed base) it
// prints a skip line and exits 0.
//
// `m9_xinput.exe hands <seconds>` is the physical session's mode (D452
// item 1): it lists the slots, prints every connection, state change and
// keystroke, rumbles a slot's left motor while its A is held and its right
// motor while its B is held, and ends by itself after <seconds> (300 when
// none is given), with every motor stopped. `hands 0` prints the usage.
//
// Output: "FAIL ..." lines, "<group>: ok|fail" lines and a final
// "m9 xinput: pass|fail"; the exit code is the failures (at most 255).

#include "k32.h"
#include <xinput.h>

typedef DWORD(WINAPI *get_state_fn)(DWORD, XINPUT_STATE *);
typedef DWORD(WINAPI *set_state_fn)(DWORD, XINPUT_VIBRATION *);
typedef DWORD(WINAPI *get_caps_fn)(DWORD, DWORD, XINPUT_CAPABILITIES *);
typedef DWORD(WINAPI *get_caps_ex_fn)(DWORD, DWORD, DWORD, void *);
typedef DWORD(WINAPI *get_battery_fn)(DWORD, BYTE, XINPUT_BATTERY_INFORMATION *);
typedef DWORD(WINAPI *get_keystroke_fn)(DWORD, DWORD, XINPUT_KEYSTROKE *);
typedef DWORD(WINAPI *get_audio_fn)(DWORD, LPWSTR, UINT *, LPWSTR, UINT *);
typedef void(WINAPI *enable_fn)(BOOL);

static get_state_fn get_state_, get_state_ex_;
static set_state_fn set_state_;
static get_caps_fn get_caps_;
static get_caps_ex_fn get_caps_ex_;
static get_battery_fn get_battery_;
static get_keystroke_fn get_keystroke_;
static get_audio_fn get_audio_;
static enable_fn enable_;

static int failures;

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

static int ends(const char *s, unsigned n, const char *p) {
    unsigned k = slen(p);
    return n >= k && same_n(s + n - k, k, p, k);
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

/// The `i`-th (from 0) space-separated word of `v`.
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

// ------------------------------------------------------------ the probe against r1

/// Native run r1's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task29-xinput-probe-r1-windows/m9_xinput_probe-stdout.txt"
    , 0};

static char got[1 << 16];
static unsigned got_n;

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    cmd[0] = '"';
    DWORD n = GetModuleFileNameW(0, cmd + 1, MAX_PATH);
    while (n && cmd[n] != '\\')
        n--;
    wcpy(cmd + 1 + n, L"m9_xinput_probe.exe\"");
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return 0xFFFFFFF0;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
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

/// Is `k` an export line (`export-<dll>`), matched by its ordinal?
static int is_export_key(const char *k, unsigned kn) {
    return starts(k, kn, "export-");
}

/// The line of `text` with key `k` and, for an export line, the same
/// ordinal as `ord`; otherwise the `occ`-th (from 0) line with key `k`.
static const char *find_in(const char *text, unsigned tn, const char *k, unsigned kn, unsigned occ, const char *ord,
                           unsigned on, unsigned *gl) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(text, tn, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (lk != kn || !same_n(l + ls, lk, k, kn))
            continue;
        if (ord) {
            unsigned vn, wn;
            const char *v = value_of(l, ln, &vn);
            const char *w = word(v, vn, 0, &wn);
            if (!same_n(w, wn, ord, on))
                continue;
        } else if (occ--) {
            continue;
        }
        *gl = ln;
        return l;
    }
    return 0;
}

/// The occurrences of each key seen so far, for repeated keys.
#define MAX_KEYS 512
static const char *seen_k[MAX_KEYS];
static unsigned seen_n[MAX_KEYS], seen_c[MAX_KEYS], seen_count;

static unsigned occurrence(const char *k, unsigned kn) {
    for (unsigned i = 0; i < seen_count; i++)
        if (same_n(seen_k[i], seen_n[i], k, kn))
            return seen_c[i]++;
    if (seen_count < MAX_KEYS) {
        seen_k[seen_count] = k;
        seen_n[seen_count] = kn;
        seen_c[seen_count] = 1;
        seen_count++;
    }
    return 0;
}

static void fail_line(const char *what, const char *g, unsigned gl, const char *x, unsigned xn) {
    failures++;
    out("FAIL probe ");
    out(what);
    out(" ");
    if (g)
        out_n(g, gl);
    else
        out("(missing)");
    out(" | want ");
    out_n(x, xn);
    out("\n");
}

/// NOT-SHIPPED: the DLLs minwine does not ship (D452 item 3).
static int not_shipped_dll(const char *k, unsigned kn) {
    return ends(k, kn, "-xinputuap");
}

/// Did the probe report `load-<dll>` absent with 126 for the DLL of key
/// `k` (NOT-SHIPPED)?
static int dll_absent(const char *k, unsigned kn) {
    char lk[64];
    unsigned n = 0;
    for (const char *p = "load"; *p; p++)
        lk[n++] = *p;
    unsigned d = 0;
    while (d < kn && k[d] != '-')
        d++;
    for (unsigned i = d; i < kn && n < sizeof lk; i++)
        lk[n++] = k[i];
    unsigned gl;
    const char *g = find_in(got, got_n, lk, n, 0, 0, 0, &gl);
    if (!g)
        return 0;
    unsigned vn;
    const char *v = value_of(g, gl, &vn);
    return same_n(v, vn, "absent 126", 10);
}

/// REDIST: a line of a redistributable XInput DLL minwine ships (D852).
static int redist_dll(const char *k, unsigned kn) {
    return ends(k, kn, "-xinput1_3") || ends(k, kn, "-xinput1_2") || ends(k, kn, "-xinput1_1");
}

/// UNEXPORTED: xinput1_4's ordinals minwine does not export (D453).
static int unexported(const char *k, unsigned kn, const char *ord, unsigned on) {
    static const char *const ords[] = {"101", "102", "103", "104", "109"};
    for (unsigned i = 0; i < 5; i++) {
        unsigned n = slen(ords[i]);
        if (same_n(k, kn, "export-xinput1_4", 16) && same_n(ord, on, ords[i], n))
            return 1;
        if (starts(k, kn, "byordinal-") && same_n(k + 10, kn - 10, ords[i], n))
            return 1;
    }
    return 0;
}

/// DLLMAIN: the lines of DllMain's export (D11).
static int dllmain(const char *k, unsigned kn, const char *ord, unsigned on) {
    return ((same_n(k, kn, "export-xinput1_4", 16) || same_n(k, kn, "export-xinput9_1_0", 18)) && same_n(ord, on, "1", 1)) ||
           same_n(k, kn, "byordinal-1", 11);
}

/// DIRECTORY: `exports-<dll> <base> <functions> <names> <name>`, the
/// table reaching at least ordinal `last`.
static int directory_ok(const char *g, unsigned gn, const char *w, unsigned wn, long long last) {
    unsigned a, b;
    const char *gb = word(g, gn, 0, &a);
    long long base = number(gb, a);
    long long count = number(word(g, gn, 1, &a), a);
    long long names = number(word(g, gn, 2, &a), a);
    const char *gname = word(g, gn, 3, &a);
    long long wnames = number(word(w, wn, 2, &b), b);
    const char *wname = word(w, wn, 3, &b);
    return same_nocase(gname, a, wname, b) && (names == wnames || names == wnames - 1) && base >= 1 && base <= 2 &&
           base + count - 1 >= last;
}

static void compare(void) {
    unsigned nn = slen(NATIVE);
    unsigned at = 0;
    const char *x;
    unsigned xn;
    while (next_line(NATIVE, nn, &at, &x, &xn)) {
        unsigned xs;
        unsigned xk = key_at(x, xn, &xs);
        if (!xk)
            continue;
        const char *k = x + xs;
        unsigned occ = occurrence(k, xk);
        unsigned wv;
        const char *wval = value_of(x, xn, &wv);
        unsigned on = 0;
        const char *ord = is_export_key(k, xk) ? word(wval, wv, 0, &on) : 0;
        unsigned gl = 0;
        const char *g = find_in(got, got_n, k, xk, occ, ord, on, &gl);
        unsigned gv = 0;
        const char *gval = g ? value_of(g, gl, &gv) : 0;
        // Exactly r1's line: always right.
        if (g && same_n(gval, gv, wval, wv))
            continue;
        if (not_shipped_dll(k, xk) && dll_absent(k, xk)) {
            // Only `load-<dll> absent 126`; checked by dll_absent.
            if (!g || starts(k, xk, "load-"))
                continue;
            fail_line("NOT-SHIPPED", g, gl, x, xn);
            continue;
        }
        if (g && redist_dll(k, xk) && starts(k, xk, "load-") && same_n(wval, wv, "absent 126", 10) &&
            same_n(gval, gv, "loaded 0", 8))
            continue;
        if (!g && (unexported(k, xk, ord, on) || dllmain(k, xk, ord, on)))
            continue;
        if (g && same_n(k, xk, "byname-DllMain", 14) && same_n(gval, gv, "no", 2))
            continue;
        if (g && same_n(k, xk, "exports-xinput1_4", 17)) {
            if (!directory_ok(gval, gv, wval, wv, 108))
                fail_line("DIRECTORY", g, gl, x, xn);
            continue;
        }
        if (g && same_n(k, xk, "exports-xinput9_1_0", 19)) {
            if (!directory_ok(gval, gv, wval, wv, 5))
                fail_line("DIRECTORY", g, gl, x, xn);
            continue;
        }
        if (g && starts(k, xk, "timing-")) {
            if (!starts(gval, gv, "<="))
                fail_line("TIMING", g, gl, x, xn);
            continue;
        }
        fail_line("", g, gl, x, xn);
    }
}

/// Lines the probe printed that r1 has not (beyond r1's occurrences of
/// their name; an export line by its ordinal).
static void extra(void) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    static const char *gk[MAX_KEYS];
    static unsigned gkn[MAX_KEYS], gc[MAX_KEYS], gcount;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (!lk)
            continue;
        const char *k = l + ls;
        unsigned occ = 0, i;
        for (i = 0; i < gcount; i++)
            if (same_n(gk[i], gkn[i], k, lk)) {
                occ = gc[i]++;
                break;
            }
        if (i == gcount && gcount < MAX_KEYS) {
            gk[gcount] = k;
            gkn[gcount] = lk;
            gc[gcount++] = 1;
        }
        unsigned vn, on = 0, xl;
        const char *v = value_of(l, ln, &vn);
        const char *ord = is_export_key(k, lk) ? word(v, vn, 0, &on) : 0;
        if (find_in(NATIVE, slen(NATIVE), k, lk, occ, ord, on, &xl))
            continue;
        if (redist_dll(k, lk) && !starts(k, lk, "load-"))
            continue;
        failures++;
        out("FAIL probe extra ");
        out_n(l, ln);
        out("\n");
    }
}

static void against_r1(void) {
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    int before = failures;
    compare();
    extra();
    out(failures == before ? "probe against r1: ok\n" : "probe against r1: fail\n");
}

// ------------------------------------------------------------ scripted

#define BAD ((void *)(ULONG_PTR)0x10)
#define KEEP 12345

static int group_failures;
static int step_no;
static unsigned char buf_[64];

static void fill(void *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        ((unsigned char *)p)[i] = v;
}

static void fail(const char *what, long long g, long long w) {
    failures++;
    group_failures++;
    out("FAIL step ");
    dec(step_no);
    out(" ");
    out(what);
    out(" got ");
    dec(g);
    out(" want ");
    dec(w);
    out("\n");
}

static void is(const char *what, long long g, long long w) {
    if (g != w)
        fail(what, g, w);
}

static void group(const char *name) {
    out("scripted ");
    out(name);
    out(group_failures ? ": fail\n" : ": ok\n");
    group_failures = 0;
}

/// The next script step: XInputEnable(TRUE) (D454).
static void step(int n) {
    enable_(TRUE);
    step_no = n;
}

/// A call's DWORD and the last error after it (12345 before).
static DWORD last_;
#define CALL(expr) (SetLastError(KEEP), last_ = (DWORD)(expr), last_)

static XINPUT_STATE st_;

/// XInputGetState (`ex` 0) or ordinal 100 of `slot`: the answer, the
/// state in st_.
static DWORD state(DWORD slot, int ex) {
    fill(&st_, sizeof st_, 0xcc);
    SetLastError(KEEP);
    return (ex ? get_state_ex_ : get_state_)(slot, &st_);
}

/// `slot` connected with these data (both reads), and the packet number.
static DWORD expect(DWORD slot, WORD buttons, BYTE lt, BYTE rt, SHORT lx, SHORT ly, SHORT rx, SHORT ry) {
    is("state", state(slot, 1), 0);
    DWORD packet = st_.dwPacketNumber;
    is("state-ex buttons", st_.Gamepad.wButtons, buttons);
    is("state lt", st_.Gamepad.bLeftTrigger, lt);
    is("state rt", st_.Gamepad.bRightTrigger, rt);
    is("state lx", st_.Gamepad.sThumbLX, lx);
    is("state ly", st_.Gamepad.sThumbLY, ly);
    is("state rx", st_.Gamepad.sThumbRX, rx);
    is("state ry", st_.Gamepad.sThumbRY, ry);
    is("state", state(slot, 0), 0);
    is("state packet", st_.dwPacketNumber, packet);
    is("state buttons (no guide)", st_.Gamepad.wButtons, buttons & ~0x0400);
    is("state last error", GetLastError(), KEEP);
    return packet;
}

static void disconnected(DWORD slot) {
    is("disconnected state", state(slot, 0), ERROR_DEVICE_NOT_CONNECTED);
    is("disconnected last error", GetLastError(), 0);
    is("disconnected untouched", st_.dwPacketNumber, 0xcccccccc);
}

/// The vendor and product slot `slot`'s pad reports (ordinal 108).
static DWORD product_of(DWORD slot) {
    fill(buf_, sizeof buf_, 0xcc);
    if (get_caps_ex_(1, slot, 0, buf_) != 0)
        return 0;
    return (DWORD)(buf_[20] | buf_[21] << 8) << 16 | (DWORD)(buf_[22] | buf_[23] << 8);
}

static XINPUT_KEYSTROKE ks_;

static DWORD keystroke(DWORD slot) {
    fill(&ks_, sizeof ks_, 0xcc);
    SetLastError(KEEP);
    return get_keystroke_(slot, 0, &ks_);
}

static void key(DWORD slot, WORD vk, WORD flags, BYTE user) {
    DWORD r = keystroke(slot);
    is("keystroke", r, 0);
    if (r)
        return;
    is("keystroke vk", ks_.VirtualKey, vk);
    is("keystroke flags", ks_.Flags, flags);
    is("keystroke user", ks_.UserIndex, user);
    is("keystroke unicode", ks_.Unicode, 0);
    is("keystroke hid", ks_.HidCode, 0);
}

static void no_key(DWORD slot) {
    is("keystroke empty", keystroke(slot), ERROR_EMPTY);
    is("keystroke empty last error", GetLastError(), 0);
    is("keystroke empty untouched", ks_.VirtualKey, 0xcccc);
}

/// Throw away the queued keystrokes.
static void drain(void) {
    for (int i = 0; i < 200 && keystroke(XUSER_INDEX_ANY) == 0; i++)
        ;
}

/// `expr` under __try: its DWORD, or 0x80000000 | the exception code's low
/// bits marked (an access violation gives 0xC0000005).
static DWORD guarded_code;
#ifdef __i386__
// clang has no __try for i386-w64-mingw32: a vectored handler that jumps
// back, over the frames SEH registered in between.
static void *guard_jump[5];
static volatile LONG guard_armed;
static LONG CALLBACK guard_handler(EXCEPTION_POINTERS *x) {
    if (!guard_armed)
        return EXCEPTION_CONTINUE_SEARCH;
    guard_armed = 0;
    guarded_code = x->ExceptionRecord->ExceptionCode;
    __builtin_longjmp(guard_jump, 1);
}
#define GUARDED(expr)                                                                                                  \
    do {                                                                                                               \
        void *volatile chain_ = (void *)__readfsdword(0);                                                              \
        void *volatile veh_ = AddVectoredExceptionHandler(1, guard_handler);                                                    \
        if (__builtin_setjmp(guard_jump) == 0) {                                                                       \
            guard_armed = 1;                                                                                           \
            guarded_code = (DWORD)(expr);                                                                              \
            guard_armed = 0;                                                                                           \
        } else {                                                                                                       \
            __writefsdword(0, (DWORD)chain_);                                                                          \
        }                                                                                                              \
        RemoveVectoredExceptionHandler(veh_);                                                                          \
    } while (0)
#else
#define GUARDED(expr)                                                                                                  \
    do {                                                                                                               \
        __try {                                                                                                        \
            guarded_code = (DWORD)(expr);                                                                              \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            guarded_code = GetExceptionCode();                                                                         \
        }                                                                                                              \
    } while (0)
#endif

static int on_minwine(void) {
    // ntdll is at minwine's fixed base (docs/abi.md); on Windows it never
    // is. A comparison, never printed.
    return GetModuleHandleW(L"ntdll.dll") == (HMODULE)(ULONG_PTR)(sizeof(void *) == 8 ? 0x3FF800000000ull : 0x70000000);
}

// SDL's positional buttons in SDL_GamepadButton order (the script's steps
// 2 to 16), their XInput bits and VK_PAD keys (0: the Guide button has
// none, D456).
static const WORD SDL_BITS[15] = {0x1000, 0x2000, 0x4000, 0x8000, 0x0020, 0x0400, 0x0010, 0x0040,
                                  0x0080, 0x0100, 0x0200, 0x0001, 0x0002, 0x0004, 0x0008};
static const WORD SDL_KEYS[15] = {VK_PAD_A,         VK_PAD_B,          VK_PAD_X,          VK_PAD_Y,
                                  VK_PAD_BACK,      0,                 VK_PAD_START,      VK_PAD_LTHUMB_PRESS,
                                  VK_PAD_RTHUMB_PRESS, VK_PAD_LSHOULDER, VK_PAD_RSHOULDER, VK_PAD_DPAD_UP,
                                  VK_PAD_DPAD_DOWN, VK_PAD_DPAD_LEFT,  VK_PAD_DPAD_RIGHT};

static WCHAR render_[8], capture_[8];

static void scripted(void) {
    if (!on_minwine()) {
        out("scripted: skip (not minwine: no scripted pads)\n");
        ExitProcess(0);
    }
    // ---- step 0 (the part's start): p1 alone in slot 0, real pads ignored.
    step_no = 0;
    DWORD p = expect(0, 0, 0, 0, 0, 0, 0, 0);
    is("first packet", p, 1);
    for (DWORD s = 1; s < 4; s++)
        disconnected(s);
    is("product 0", product_of(0), 0x045e028e);
    group("slots-start");

    // Capabilities of a wired pad with rumble (D453).
    XINPUT_CAPABILITIES c;
    for (DWORD flags = 0; flags < 2; flags++) {
        fill(buf_, sizeof buf_, 0xcc);
        is("caps", CALL(get_caps_(0, flags, (XINPUT_CAPABILITIES *)buf_)), 0);
        for (unsigned i = 0; i < sizeof c; i++)
            ((unsigned char *)&c)[i] = buf_[i];
        is("caps type", c.Type, XINPUT_DEVTYPE_GAMEPAD);
        is("caps subtype", c.SubType, XINPUT_DEVSUBTYPE_GAMEPAD);
        is("caps flags", c.Flags, XINPUT_CAPS_FFB_SUPPORTED);
        is("caps buttons", c.Gamepad.wButtons, 0xF3FF);
        is("caps lt", c.Gamepad.bLeftTrigger, 0xFF);
        is("caps rt", c.Gamepad.bRightTrigger, 0xFF);
        is("caps lx", (WORD)c.Gamepad.sThumbLX, 0xFFC0);
        is("caps ly", (WORD)c.Gamepad.sThumbLY, 0xFFC0);
        is("caps rx", (WORD)c.Gamepad.sThumbRX, 0xFFC0);
        is("caps ry", (WORD)c.Gamepad.sThumbRY, 0xFFC0);
        is("caps left motor", c.Vibration.wLeftMotorSpeed, 0xFFFF);
        is("caps right motor", c.Vibration.wRightMotorSpeed, 0xFFFF);
        is("caps size", buf_[20], 0xcc);
        is("caps last error", GetLastError(), KEEP);
    }
    fill(buf_, sizeof buf_, 0xcc);
    is("capsex", CALL(get_caps_ex_(1, 0, XINPUT_FLAG_GAMEPAD, buf_)), 0);
    is("capsex type", buf_[0], 1);
    is("capsex flags", buf_[2] | buf_[3] << 8, XINPUT_CAPS_FFB_SUPPORTED);
    is("capsex vendor", buf_[20] | buf_[21] << 8, 0x045e);
    is("capsex product", buf_[22] | buf_[23] << 8, 0x028e);
    is("capsex version", buf_[24] | buf_[25] << 8, 0);
    for (unsigned i = 26; i < 32; i++)
        is("capsex reserved", buf_[i], 0);
    is("capsex size", buf_[32], 0xcc);
    group("caps");

    // Battery and audio of a connected wired pad.
    fill(buf_, sizeof buf_, 0xcc);
    is("battery", CALL(get_battery_(0, BATTERY_DEVTYPE_GAMEPAD, (XINPUT_BATTERY_INFORMATION *)buf_)), 0);
    is("battery type", buf_[0], BATTERY_TYPE_WIRED);
    is("battery level", buf_[1], BATTERY_LEVEL_FULL);
    is("battery size", buf_[2], 0xcc);
    fill(buf_, sizeof buf_, 0xcc);
    is("battery headset", CALL(get_battery_(0, BATTERY_DEVTYPE_HEADSET, (XINPUT_BATTERY_INFORMATION *)buf_)), 0);
    is("battery headset type", buf_[0], BATTERY_TYPE_DISCONNECTED);
    is("battery headset level", buf_[1], BATTERY_LEVEL_EMPTY);
    UINT rc = 300, cc = 300;
    fill(render_, sizeof render_, 0xcc);
    fill(capture_, sizeof capture_, 0xcc);
    is("audio", CALL(get_audio_(0, render_, &rc, capture_, &cc)), 0);
    is("audio render count", rc, 0);
    is("audio capture count", cc, 0);
    is("audio render", render_[0], 0);
    is("audio capture", capture_[0], 0);
    is("audio render after", render_[1], 0xcccc);
    rc = 0;
    cc = 0;
    fill(render_, sizeof render_, 0xcc);
    is("audio zero", CALL(get_audio_(0, render_, &rc, 0, &cc)), 0);
    is("audio zero render", render_[0], 0xcccc);
    is("audio last error", GetLastError(), KEEP);
    group("battery-audio");

    // Keystrokes of a connected pad with none queued; a bad pointer on a
    // connected slot faults in the caller (D453; unobserved).
    no_key(0);
    is("keystroke 1", keystroke(1), ERROR_DEVICE_NOT_CONNECTED);
    no_key(XUSER_INDEX_ANY);
    GUARDED(get_state_(0, (XINPUT_STATE *)BAD));
    is("getstate bad", guarded_code, 0xC0000005);
    GUARDED(get_state_ex_(0, (XINPUT_STATE *)BAD));
    is("getstateex bad", guarded_code, 0xC0000005);
    GUARDED(get_caps_(0, 0, (XINPUT_CAPABILITIES *)BAD));
    is("caps bad", guarded_code, 0xC0000005);
    GUARDED(get_caps_ex_(1, 0, 0, BAD));
    is("capsex bad", guarded_code, 0xC0000005);
    GUARDED(set_state_(0, (XINPUT_VIBRATION *)BAD));
    is("setstate bad", guarded_code, 0xC0000005);
    GUARDED(get_battery_(0, 0, (XINPUT_BATTERY_INFORMATION *)BAD));
    is("battery bad", guarded_code, 0xC0000005);
    GUARDED(get_battery_(2, 0, (XINPUT_BATTERY_INFORMATION *)BAD));
    is("battery bad empty slot (written)", guarded_code, 0xC0000005);
    GUARDED(get_state_(2, (XINPUT_STATE *)BAD));
    is("getstate bad empty slot", guarded_code, ERROR_DEVICE_NOT_CONNECTED);
    rc = 300;
    GUARDED(get_audio_(0, (LPWSTR)BAD, &rc, 0, 0));
    is("audio bad", guarded_code, 0xC0000005);
    group("pointers");

    XINPUT_VIBRATION v = {0x1234, 0xABCD};
    is("setstate", CALL(set_state_(0, &v)), 0);
    is("setstate kept", v.wLeftMotorSpeed, 0x1234);

    // ---- step 1: the rumble reached p1 (the script checks it); p2 in slot 1.
    step(1);
    p = expect(1, 0, 0, 0, 0, 0, 0, 0);
    is("p2 first packet", p, 1);
    is("product 1", product_of(1), 0x054c0ce6);
    fill(buf_, sizeof buf_, 0xcc);
    is("caps 1", get_caps_(1, 0, (XINPUT_CAPABILITIES *)buf_), 0);
    is("caps 1 flags", buf_[2] | buf_[3] << 8, XINPUT_CAPS_WIRELESS);
    is("caps 1 left motor", buf_[16] | buf_[17] << 8, 0);
    is("caps 1 right motor", buf_[18] | buf_[19] << 8, 0);
    fill(buf_, sizeof buf_, 0xcc);
    is("battery 1", get_battery_(1, 0, (XINPUT_BATTERY_INFORMATION *)buf_), 0);
    is("battery 1 type", buf_[0], BATTERY_TYPE_UNKNOWN);
    is("battery 1 level", buf_[1], BATTERY_LEVEL_FULL);
    v.wLeftMotorSpeed = 100;
    v.wRightMotorSpeed = 200;
    is("setstate 1 (no rumble: stored)", set_state_(1, &v), 0);
    disconnected(2);
    group("second-pad");

    // ---- steps 2 to 17: every button, its bit and its keystroke.
    DWORD last = expect(0, 0, 0, 0, 0, 0, 0, 0);
    drain();
    for (int b = 0; b < 15; b++) {
        step(2 + b);
        DWORD pk = expect(0, SDL_BITS[b], 0, 0, 0, 0, 0, 0);
        if (pk == last)
            fail("packet moved", pk, last + 1);
        last = pk;
        if (b > 0 && SDL_KEYS[b - 1])
            key(0, SDL_KEYS[b - 1], XINPUT_KEYSTROKE_KEYUP, 0);
        if (SDL_KEYS[b])
            key(0, SDL_KEYS[b], XINPUT_KEYSTROKE_KEYDOWN, 0);
        no_key(0);
    }
    step(17);
    DWORD pk = expect(0, 0, 0, 0, 0, 0, 0, 0);
    if (pk == last)
        fail("packet moved", pk, last + 1);
    key(0, VK_PAD_DPAD_RIGHT, XINPUT_KEYSTROKE_KEYUP, 0);
    no_key(0);
    // No change, no new packet number.
    Sleep(30);
    is("packet kept", expect(0, 0, 0, 0, 0, 0, 0, 0), pk);
    last = pk;
    group("buttons");

    // ---- steps 18 and 19: the Guide button alone moves the packet number,
    // is seen by ordinal 100 only and makes no keystroke. SDL holds back a
    // Guide release that comes within 250 ms of its press, and ignores a
    // press while one is held back (SDL_MINIMUM_GUIDE_BUTTON_DELAY_MS,
    // SDL_gamepad.c): wait for step 7's to pass, and for step 19's.
    Sleep(300);
    step(18);
    pk = expect(0, 0x0400, 0, 0, 0, 0, 0, 0);
    if (pk == last)
        fail("guide packet moved", pk, last + 1);
    no_key(0);
    last = pk;
    step(19);
    Sleep(300);
    pk = expect(0, 0, 0, 0, 0, 0, 0, 0);
    if (pk == last)
        fail("guide up packet moved", pk, last + 1);
    no_key(0);
    group("guide");

    // ---- steps 20 to 25: the sticks' endpoints (Y inverted, D453) and
    // the triggers, with their keystrokes.
    step(20);
    expect(0, 0, 0, 0, -32768, 32767, 0, 0);
    key(0, VK_PAD_LTHUMB_UPLEFT, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    step(21);
    expect(0, 0, 0, 0, 32767, -32768, 0, 0);
    key(0, VK_PAD_LTHUMB_UPLEFT, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_LTHUMB_DOWNRIGHT, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    step(22);
    expect(0, 0, 0, 0, 0, 0, 32767, 32767);
    key(0, VK_PAD_LTHUMB_DOWNRIGHT, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_RTHUMB_UPRIGHT, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    step(23);
    expect(0, 0, 0, 0, 0, 0, -32768, -32768);
    key(0, VK_PAD_RTHUMB_UPRIGHT, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_RTHUMB_DOWNLEFT, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    step(24);
    expect(0, 0, 255, 255, 0, 0, 0, 0);
    key(0, VK_PAD_RTHUMB_DOWNLEFT, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_LTRIGGER, XINPUT_KEYSTROKE_KEYDOWN, 0);
    key(0, VK_PAD_RTRIGGER, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    step(25);
    last = expect(0, 0, 0, 0, 0, 0, 0, 0);
    key(0, VK_PAD_LTRIGGER, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_RTRIGGER, XINPUT_KEYSTROKE_KEYUP, 0);
    no_key(0);
    group("sticks-triggers");

    // ---- steps 26 to 30: the repeat after 400 ms (minwine's timing, D453),
    // and XUSER_INDEX_ANY's oldest first.
    step(26);
    key(0, VK_PAD_A, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    Sleep(450);
    key(0, VK_PAD_A, XINPUT_KEYSTROKE_KEYDOWN | XINPUT_KEYSTROKE_REPEAT, 0);
    no_key(0);
    step(27);
    key(0, VK_PAD_A, XINPUT_KEYSTROKE_KEYUP, 0);
    no_key(0);
    step(28);
    step(29);
    key(XUSER_INDEX_ANY, VK_PAD_B, XINPUT_KEYSTROKE_KEYDOWN, 1);
    key(XUSER_INDEX_ANY, VK_PAD_X, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(XUSER_INDEX_ANY);
    step(30);
    key(1, VK_PAD_B, XINPUT_KEYSTROKE_KEYUP, 1);
    key(0, VK_PAD_X, XINPUT_KEYSTROKE_KEYUP, 0);
    no_key(XUSER_INDEX_ANY);
    group("keystrokes");

    // ---- steps 31 to 35: XInputEnable(FALSE) gives neutral data with the
    // packet number kept and stops the motors; the vibration set meanwhile
    // is sent at enable (D453).
    step(31);
    last = expect(0, 0x8000, 0, 0, 32767, 0, 0, 0);
    drain();
    enable_(FALSE);
    is("disabled", state(0, 1), 0);
    is("disabled buttons", st_.Gamepad.wButtons, 0);
    is("disabled lx", st_.Gamepad.sThumbLX, 0);
    is("disabled packet", st_.dwPacketNumber, last);
    is("disabled keystroke", keystroke(0), ERROR_EMPTY);
    is("disabled keystroke last error", GetLastError(), KEEP);
    is("disabled caps", get_caps_(0, 0, (XINPUT_CAPABILITIES *)buf_), 0);
    v.wLeftMotorSpeed = 0;
    v.wRightMotorSpeed = 0;
    is("disabled setstate", set_state_(0, &v), 0);
    step(32);
    is("enabled packet", expect(0, 0x8000, 0, 0, 32767, 0, 0, 0), last);
    key(0, VK_PAD_Y, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_LTHUMB_RIGHT, XINPUT_KEYSTROKE_KEYUP, 0);
    key(0, VK_PAD_Y, XINPUT_KEYSTROKE_KEYDOWN, 0);
    key(0, VK_PAD_LTHUMB_RIGHT, XINPUT_KEYSTROKE_KEYDOWN, 0);
    no_key(0);
    v.wLeftMotorSpeed = 4369;
    v.wRightMotorSpeed = 8738;
    is("setstate 2", set_state_(0, &v), 0);
    step(33);
    expect(0, 0, 0, 0, 0, 0, 0, 0);
    enable_(FALSE);
    v.wLeftMotorSpeed = 5;
    v.wRightMotorSpeed = 6;
    is("disabled setstate 2", set_state_(0, &v), 0);
    step(34);
    v.wLeftMotorSpeed = 0;
    v.wRightMotorSpeed = 0;
    is("setstate zero", set_state_(0, &v), 0);
    step(35);
    drain();
    group("enable-rumble");

    // ---- steps 36 to 42: slots 2 and 3, a fifth pad waiting, removal, a
    // waiting pad and a returning one as new connections (D454).
    step(36);
    is("product 2", product_of(2), 0x12340001);
    step(37);
    is("product 3", product_of(3), 0x12340002);
    step(38);
    is("product 0 kept", product_of(0), 0x045e028e);
    is("product 1 kept", product_of(1), 0x054c0ce6);
    is("product 2 kept", product_of(2), 0x12340001);
    is("product 3 kept", product_of(3), 0x12340002);
    step(39);
    is("waiting pad in slot 1", product_of(1), 0x12340005);
    is("waiting pad packet", expect(1, 0, 0, 0, 0, 0, 0, 0), 1);
    step(40);
    disconnected(0);
    fill(buf_, sizeof buf_, 0xcc);
    is("gone caps", CALL(get_caps_(0, 0, (XINPUT_CAPABILITIES *)buf_)), ERROR_DEVICE_NOT_CONNECTED);
    is("gone caps untouched", buf_[0], 0xcc);
    is("gone keystroke", keystroke(0), ERROR_DEVICE_NOT_CONNECTED);
    is("gone keystroke last error", GetLastError(), 0);
    fill(buf_, sizeof buf_, 0xcc);
    is("gone battery", CALL(get_battery_(0, 0, (XINPUT_BATTERY_INFORMATION *)buf_)), ERROR_DEVICE_NOT_CONNECTED);
    is("gone battery written", buf_[0] | buf_[1] << 8 | buf_[2] << 16, 0xcc0000);
    v.wLeftMotorSpeed = 1;
    is("gone setstate", CALL(set_state_(0, &v)), ERROR_DEVICE_NOT_CONNECTED);
    rc = 300;
    is("gone audio", CALL(get_audio_(0, 0, &rc, 0, 0)), ERROR_DEVICE_NOT_CONNECTED);
    is("gone audio count", rc, 300);
    is("still slot 1", product_of(1), 0x12340005);
    step(41);
    is("returning pad slot 0", product_of(0), 0x045e028e);
    is("returning pad packet", expect(0, 0, 0, 0, 0, 0, 0, 0), 1);
    step(42);
    for (DWORD s = 0; s < 4; s++)
        disconnected(s);
    drain();
    is("no pad keystroke", keystroke(XUSER_INDEX_ANY), ERROR_EMPTY);
    is("no pad keystroke last error", GetLastError(), 0);
    group("hotplug");
}

// ------------------------------------------------------------ hands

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

static void usage(void) {
    out("usage: m9_xinput.exe [scripted | hands <seconds>]\n"
        "  (none)            run m9_xinput_probe.exe and compare it with native run r1\n"
        "  scripted          check the scripted virtual pads (minwine, MINWINE_TEST_GAMEPADS)\n"
        "  hands <seconds>   the physical session: print every connection, state change and\n"
        "                    keystroke; hold A or B to rumble the left or right motor;\n"
        "                    ends after <seconds> (300 by default) with every motor stopped\n");
}

static void show_caps(DWORD s) {
    fill(buf_, sizeof buf_, 0);
    DWORD r = get_caps_ex_(1, s, 0, buf_);
    out("slot ");
    dec(s);
    if (r) {
        out(" capsex ");
        dec(r);
        out("\n");
        return;
    }
    out(" type ");
    dec(buf_[0]);
    out(" subtype ");
    dec(buf_[1]);
    out(" flags ");
    hex(buf_[2] | buf_[3] << 8);
    out(" motors ");
    hex(buf_[16] | buf_[17] << 8);
    out(" ");
    hex(buf_[18] | buf_[19] << 8);
    out(" vendor ");
    hex(buf_[20] | buf_[21] << 8);
    out(" product ");
    hex(buf_[22] | buf_[23] << 8);
    out(" version ");
    hex(buf_[24] | buf_[25] << 8);
    fill(buf_, 4, 0);
    get_battery_(s, BATTERY_DEVTYPE_GAMEPAD, (XINPUT_BATTERY_INFORMATION *)buf_);
    out(" battery ");
    hex(buf_[0]);
    out(" level ");
    dec(buf_[1]);
    out("\n");
}

static void hands(DWORD seconds) {
    if (!seconds) {
        usage();
        return;
    }
    out("hands: ");
    dec(seconds);
    out(" s; hold A or B to rumble\n");
    DWORD connected[4] = {0}, packet[4] = {0}, motors[4] = {0};
    DWORD start = GetTickCount();
    while (GetTickCount() - start < seconds * 1000) {
        for (DWORD s = 0; s < 4; s++) {
            XINPUT_STATE x;
            fill(&x, sizeof x, 0);
            DWORD r = get_state_ex_(s, &x);
            if ((r == 0) != (connected[s] != 0)) {
                connected[s] = r == 0;
                out("slot ");
                dec(s);
                out(r == 0 ? " connected\n" : " disconnected\n");
                if (r == 0)
                    show_caps(s);
                packet[s] = 0;
                motors[s] = 0;
            }
            if (r)
                continue;
            if (x.dwPacketNumber != packet[s]) {
                packet[s] = x.dwPacketNumber;
                out("slot ");
                dec(s);
                out(" packet ");
                dec(x.dwPacketNumber);
                out(" buttons ");
                hex(x.Gamepad.wButtons);
                out(" lt ");
                dec(x.Gamepad.bLeftTrigger);
                out(" rt ");
                dec(x.Gamepad.bRightTrigger);
                out(" lx ");
                dec(x.Gamepad.sThumbLX);
                out(" ly ");
                dec(x.Gamepad.sThumbLY);
                out(" rx ");
                dec(x.Gamepad.sThumbRX);
                out(" ry ");
                dec(x.Gamepad.sThumbRY);
                out("\n");
            }
            DWORD want = (x.Gamepad.wButtons & XINPUT_GAMEPAD_A ? 0xFFFF0000 : 0) |
                         (x.Gamepad.wButtons & XINPUT_GAMEPAD_B ? 0xFFFF : 0);
            if (want != motors[s]) {
                XINPUT_VIBRATION v = {(WORD)(want >> 16), (WORD)want};
                DWORD sr = set_state_(s, &v);
                motors[s] = want;
                out("slot ");
                dec(s);
                out(" rumble ");
                dec(v.wLeftMotorSpeed);
                out(" ");
                dec(v.wRightMotorSpeed);
                out(" -> ");
                dec(sr);
                out("\n");
            }
        }
        XINPUT_KEYSTROKE k;
        while (get_keystroke_(XUSER_INDEX_ANY, 0, &k) == 0) {
            out("key slot ");
            dec(k.UserIndex);
            out(" vk ");
            hex(k.VirtualKey);
            out(" flags ");
            hex(k.Flags);
            out("\n");
        }
        Sleep(8);
    }
    for (DWORD s = 0; s < 4; s++) {
        XINPUT_VIBRATION v = {0, 0};
        set_state_(s, &v);
    }
    out("hands: done, motors stopped\n");
}

// ------------------------------------------------------------ entry

static FARPROC need(HMODULE m, LPCSTR name, const char *label) {
    FARPROC f = m ? GetProcAddress(m, name) : 0;
    if (!f) {
        failures++;
        out("FAIL missing ");
        out(label);
        out("\n");
    }
    return f;
}

void entry(void) {
    HMODULE x = LoadLibraryW(L"xinput1_4.dll");
    get_state_ = (get_state_fn)(void *)need(x, "XInputGetState", "XInputGetState");
    set_state_ = (set_state_fn)(void *)need(x, "XInputSetState", "XInputSetState");
    get_caps_ = (get_caps_fn)(void *)need(x, "XInputGetCapabilities", "XInputGetCapabilities");
    get_battery_ = (get_battery_fn)(void *)need(x, "XInputGetBatteryInformation", "XInputGetBatteryInformation");
    get_keystroke_ = (get_keystroke_fn)(void *)need(x, "XInputGetKeystroke", "XInputGetKeystroke");
    get_audio_ = (get_audio_fn)(void *)need(x, "XInputGetAudioDeviceIds", "XInputGetAudioDeviceIds");
    enable_ = (enable_fn)(void *)need(x, "XInputEnable", "XInputEnable");
    get_state_ex_ = (get_state_fn)(void *)need(x, (LPCSTR)(ULONG_PTR)100, "ordinal-100");
    get_caps_ex_ = (get_caps_ex_fn)(void *)need(x, (LPCSTR)(ULONG_PTR)108, "ordinal-108");
    if (failures) {
        out("m9 xinput: fail\n");
        ExitProcess((UINT)failures);
    }
    int at = word_at("hands");
    if (at) {
        hands(number_at(at));
        ExitProcess(0);
    }
    if (word_at("scripted"))
        scripted();
    else
        against_r1();
    out(failures ? "m9 xinput: fail\n" : "m9 xinput: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
