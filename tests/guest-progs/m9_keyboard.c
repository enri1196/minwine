// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 27 (D405 to D420): keyboard layouts, translation, key state,
// accelerators, input contexts, DefWindowProc's keyboard and IME messages
// and the ANSI character messages, self-checking. It runs the native
// probe (m9_keyboard_probe.exe, beside it) and compares every line it
// prints with the line of the same name and occurrence native run r4
// printed on Windows Server 2025 (run 45070397530), embedded unedited from
// docs/m9-evidence/task27-keyboard-probe-r4-windows/m9_keyboard_probe-stdout.txt.
//
// Every value, and the trace it ends with, leaves out the runner's and
// Windows' text services' items
// (D420): the system thread timers (thr.0x113), registered thread
// messages (thr.0xc...), IMN_PRIVATE (imenotify:0xf) and WM_IME_REQUEST
// (imereq:); WM_CONTEXTMENU's wParam, a window handle, is compared as a
// handle. Lines follow a stated rule instead of an exact match where
// the value is not minwine's to match:
// - SKIP: the differences the decisions keep: GetThreadLocale (post-M9),
//   German's table (D407), DefWindowProc's last error for WM_SYSCHAR
//   without Alt (D415) and after Alt with a menu bar (D420), the default
//   IME window, ImmSetCompositionStringW's composition and the candidate
//   list's size (D410, D417), best fit (D48) and the double-byte code
//   pages of the ja-JP and zh-CN children (D314, D408);
// - KEYMAP: kl-activate-it and its trace, when the session's layout (the
//   previous layout it returns) is not r4's US (D407, D413);
// - ABSENT: a family the probe reports as "family-absent <family>
//   sendinput" (SendInput is post-M9, D405) is not compared; the only
//   "missing" line allowed is user32's SendInput.
//
// Output: "FAIL probe <line> | want <r4 line>", "probe <family>:
// ok|fail|absent", "keymap <layout>", "m9 keyboard: pass|fail"; the exit code
// is the failures (at most 255).
//
// `m9_keyboard.exe hands <seconds>` is the physical desktop's hands-on mode
// (see `hands`): real keys, layouts and the IME, logged, not checked.

#include "k32.h"

#define SKIP 1
#define KEYMAP 2

// A key ending in '-' is a prefix; any other is the whole key.
static const struct {
    const char *key;
    int rule;
} RULES[] = {
    {"thread-locale", SKIP},
    {"kl-load-de", SKIP},
    {"kl-list-with-de", SKIP},
    {"kl-list-after-unload-de", SKIP},
    {"kl-list-after-unload-null", SKIP},
    {"dp-syschar-noalt", SKIP},
    {"dp-menu-alt-tap-", SKIP},
    {"imm-default-wnd", SKIP},
    {"imm-default-wnd-", SKIP},
    {"imm-getcontext-imewnd", SKIP},
    {"imm-setcompstr", SKIP},
    {"imm-compstr-trace", SKIP},
    {"imm-open-set-0-trace", SKIP},
    {"imm-candlistcount", SKIP},
    {"cp-none-postw-to-a-0101", SKIP},
    {"cp-utf8-postw-to-a-0101", SKIP},
    {"cp-ja-postw-to-a-0101", SKIP},
    {"cp-zh-postw-to-a-0101", SKIP},
    {"cp-ja-acp", SKIP},
    {"cp-ja-acp-maxchar", SKIP},
    {"cp-zh-acp", SKIP},
    {"cp-zh-acp-maxchar", SKIP},
    {"kl-activate-it", KEYMAP},
    {"kl-activate-it-trace", KEYMAP},
    {0, 0},
};

/// Native run r4's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task27-keyboard-probe-r4-windows/m9_keyboard_probe-stdout.txt"
    , 0};

static int failures, family_failures, family_absent, keymap_other;
static char family_name[64];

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

static int rule_of(const char *k, unsigned kn) {
    for (int r = 0; RULES[r].key; r++) {
        const char *p = RULES[r].key;
        unsigned pn = slen(p);
        if (p[pn - 1] == '-' ? starts(k, kn, p) : same_n(k, kn, p, pn))
            return RULES[r].rule;
    }
    return 0;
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

// ------------------------------------------------------------ traces

/// Trace `v` without the runner's and the text services' items, into `b`.
static unsigned norm(const char *v, unsigned vn, char *b, unsigned cap) {
    unsigned k = 0, at = 0;
    while (at < vn) {
        while (at < vn && v[at] == ' ')
            at++;
        unsigned i = at;
        while (at < vn && v[at] != ' ')
            at++;
        const char *w = v + i;
        unsigned wn = at - i;
        if (!wn || same_n(w, wn, "-", 1))
            continue;
        if (same_n(w, wn, "thr.0x113", 9) || starts(w, wn, "thr.0xc"))
            continue;
        unsigned d = 0;
        while (d < wn && w[d] != '.')
            d++;
        const char *m = w + d + 1;
        unsigned mn = d < wn ? wn - d - 1 : 0;
        if (starts(m, mn, "imenotify:0xf,") || starts(m, mn, "imereq:"))
            continue;
        if (k && k < cap)
            b[k++] = ' ';
        // WM_CONTEXTMENU's wParam is a window handle: compared as one.
        unsigned skip_from = wn, skip_to = wn;
        if (starts(m, mn, "ctxmenu:0x")) {
            skip_from = d + 1 + 8;
            skip_to = skip_from;
            while (skip_to < wn && w[skip_to] != ',')
                skip_to++;
        }
        for (unsigned j = 0; j < wn && k < cap; j++) {
            if (j == skip_from && k < cap)
                b[k++] = 'h';
            if (j < skip_from || j >= skip_to)
                b[k++] = w[j];
        }
    }
    return k;
}

static char ta[1 << 14], tb[1 << 14];

static int same_trace(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned a = norm(g, gn, ta, sizeof ta);
    unsigned b = norm(w, wn, tb, sizeof tb);
    return same_n(ta, a, tb, b);
}

// ------------------------------------------------------------ the probe

static char got[1 << 21];
static unsigned got_n;

static WCHAR *wcpy(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    cmd[0] = '"';
    DWORD n = GetModuleFileNameW(0, cmd + 1, MAX_PATH);
    while (n && cmd[n] != '\\')
        n--;
    wcpy(cmd + 1 + n, L"m9_keyboard_probe.exe\"");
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

/// The `occ`-th line (from 0) of `got` with key `k`, if any.
static const char *find_got(const char *k, unsigned kn, unsigned occ, unsigned *gl) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (lk == kn && same_n(l + ls, lk, k, kn)) {
            if (!occ--) {
                *gl = ln;
                return l;
            }
        }
    }
    return 0;
}

/// Did the probe report family `name` as not run (no SendInput)?
static int absent(const char *name) {
    char k[96];
    unsigned n = 0;
    for (const char *p = "family-absent-"; *p; p++)
        k[n++] = *p;
    for (const char *p = name; *p && n < sizeof k; p++)
        k[n++] = *p;
    unsigned gl;
    const char *g = find_got(k, n, 0, &gl);
    if (!g)
        return 0;
    unsigned vn;
    const char *v = value_of(g, gl, &vn);
    return same_n(v, vn, "sendinput", 9);
}

static void fail_line(const char *g, unsigned gl, const char *x, unsigned xn) {
    failures++;
    family_failures++;
    out("FAIL probe ");
    if (g)
        out_n(g, gl);
    else
        out("(missing)");
    out(" | want ");
    out_n(x, xn);
    out("\n");
}

static void end_family(void) {
    if (family_name[0]) {
        out("probe ");
        out(family_name);
        out(family_absent ? ": absent\n" : family_failures ? ": fail\n" : ": ok\n");
    }
    family_failures = 0;
    family_absent = 0;
    family_name[0] = 0;
}

/// The occurrences of each key seen so far in r4, for repeated keys.
#define MAX_KEYS 2048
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

/// The session's layout differs from r4's US: kl-activate-it returns the
/// layout the compositor's keymap gave the thread (D413).
static void session_keymap(void) {
    unsigned gl, wl;
    const char *g = find_got("kl-activate-it", 14, 0, &gl);
    unsigned wat = 0;
    const char *w = 0, *l;
    unsigned ln;
    while (next_line(NATIVE, slen(NATIVE), &wat, &l, &ln))
        if (starts(l, ln, "observe kl-activate-it ")) {
            w = l;
            wl = ln;
            break;
        }
    if (!g || !w)
        return;
    unsigned gv, wv;
    const char *ga = value_of(g, gl, &gv);
    const char *wa = value_of(w, wl, &wv);
    unsigned a = 0, b = 0;
    while (a < gv && ga[a] != ' ')
        a++;
    while (b < wv && wa[b] != ' ')
        b++;
    // Named, not printed as a value (m9-check: no absolute values).
    out("keymap ");
    out(same_n(ga, a, "0x4090409", 9)            ? "us"
        : same_n(ga, a, "0xfffffffff0010409", 18) ? "us-international"
        : same_n(ga, a, "0x4100410", 9)          ? "italian"
                                                 : "other");
    out("\n");
    keymap_other = !same_n(ga, a, wa, b);
}

/// Compare the probe's lines with the native ones.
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
        unsigned occ = occurrence(x + xs, xk);
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family();
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            family_absent = absent(family_name);
            continue;
        }
        if (family_absent)
            continue;
        int rule = rule_of(x + xs, xk);
        if (rule == SKIP || (rule == KEYMAP && keymap_other))
            continue;
        unsigned gl = 0;
        const char *g = find_got(x + xs, xk, occ, &gl);
        if (!g) {
            fail_line(0, 0, x, xn);
            continue;
        }
        unsigned gv, wv;
        const char *gval = value_of(g, gl, &gv);
        const char *wval = value_of(x, xn, &wv);
        // Values end with their trace too (dp-*, ta-*): every value is
        // compared as one.
        if (!same_trace(gval, gv, wval, wv))
            fail_line(g, gl, x, xn);
    }
    end_family();
}

/// Lines the probe printed that r4 has not: only SendInput's absence.
static void extra(void) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (!lk)
            continue;
        if (same_n(l + ls, lk, "missing", 7)) {
            unsigned vn;
            const char *v = value_of(l, ln, &vn);
            if (same_n(v, vn, "user32 SendInput", 16))
                continue;
        } else if (starts(l + ls, lk, "family-absent-")) {
            continue;
        } else {
            // Present in r4 under the same key: compared above.
            unsigned wat = 0;
            const char *w;
            unsigned wn;
            int found = 0;
            while (!found && next_line(NATIVE, slen(NATIVE), &wat, &w, &wn)) {
                unsigned ws;
                unsigned wk = key_at(w, wn, &ws);
                found = wk == lk && same_n(w + ws, wk, l + ls, lk);
            }
            if (found)
                continue;
        }
        failures++;
        out("FAIL probe extra ");
        out_n(l, ln);
        out("\n");
    }
}

// ------------------------------------------------------------ hands-on mode

// `m9_keyboard.exe hands <seconds>`: the physical desktop's hands-on mode
// (D405's physical runs). One window, A, with a menu bar, accelerators
// (Ctrl+O, F5), an Edit, a ListBox, a ComboBox and a button that opens D, a
// window IsDialogMessage drives (an Edit, a check box "&Go", buttons "&Beta",
// OK and Cancel). Every key, character and IME message is logged with the
// window it went to, then the commands, menu loops, layout changes and the
// Caps Lock and Num Lock state whenever it changes. Nothing is checked: the
// user follows the printed steps and the log is the evidence.

static HINSTANCE hinst_;
static HWND ha_, h_edit_, h_list_, h_combo_, h_button_, hd_, hd_edit_, hd_check_;
static WNDPROC sub_old_[16];
static HWND sub_h_[16];
static unsigned sub_paints_[16], sub_erases_[16], a_paints_;
static unsigned sub_n_;
static int caps_ = -1, num_ = -1;
/// A's control that last had the focus: A gives it back when it is
/// activated again (no mouse before Task 28, so no click can).
static HWND a_focus_;
static HMODULE imm_;

static const char *tag_of(HWND h) {
    if (h == ha_)
        return "A";
    if (h == h_edit_)
        return "edit";
    if (h == h_list_)
        return "list";
    if (h == h_combo_)
        return "combo";
    if (h == h_button_)
        return "button";
    if (h == hd_)
        return "D";
    if (h == hd_edit_)
        return "D.edit";
    if (h == hd_check_)
        return "D.check";
    if (h && GetParent(h) == h_combo_)
        return "combo.child";
    if (h && GetParent(h) == hd_)
        return "D.button";
    return h ? "other" : "0";
}

static const char *msg_name(UINT m) {
    switch (m) {
    case WM_KEYDOWN: return "keydown";
    case WM_KEYUP: return "keyup";
    case WM_CHAR: return "char";
    case WM_DEADCHAR: return "deadchar";
    case WM_SYSKEYDOWN: return "syskeydown";
    case WM_SYSKEYUP: return "syskeyup";
    case WM_SYSCHAR: return "syschar";
    case WM_SYSDEADCHAR: return "sysdeadchar";
    case WM_IME_STARTCOMPOSITION: return "ime-start";
    case WM_IME_ENDCOMPOSITION: return "ime-end";
    case WM_IME_COMPOSITION: return "ime-composition";
    case WM_IME_NOTIFY: return "ime-notify";
    case WM_IME_SETCONTEXT: return "ime-setcontext";
    case WM_IME_CHAR: return "ime-char";
    default: return 0;
    }
}

/// UTF-16 units as UTF-8.
static void out_units(const WCHAR *u, unsigned n) {
    char b[8];
    for (unsigned i = 0; i < n; i++) {
        unsigned c = u[i];
        if (c >= 0xD800 && c < 0xDC00 && i + 1 < n && u[i + 1] >= 0xDC00 && u[i + 1] < 0xE000) {
            c = 0x10000 + ((c - 0xD800) << 10) + (u[i + 1] - 0xDC00);
            i++;
        }
        unsigned k = 0;
        if (c < 0x80) {
            b[k++] = (char)c;
        } else if (c < 0x800) {
            b[k++] = (char)(0xC0 | c >> 6);
            b[k++] = (char)(0x80 | (c & 0x3F));
        } else if (c < 0x10000) {
            b[k++] = (char)(0xE0 | c >> 12);
            b[k++] = (char)(0x80 | ((c >> 6) & 0x3F));
            b[k++] = (char)(0x80 | (c & 0x3F));
        } else {
            b[k++] = (char)(0xF0 | c >> 18);
            b[k++] = (char)(0x80 | ((c >> 12) & 0x3F));
            b[k++] = (char)(0x80 | ((c >> 6) & 0x3F));
            b[k++] = (char)(0x80 | (c & 0x3F));
        }
        out_n(b, k);
    }
}

static void log_locks(void) {
    int caps = GetKeyState(VK_CAPITAL) & 1, num = GetKeyState(VK_NUMLOCK) & 1;
    if (caps == caps_ && num == num_)
        return;
    caps_ = caps;
    num_ = num;
    out("locks caps=");
    dec(caps);
    out(" num=");
    dec(num);
    out("\n");
}

/// A composition's strings, read from the window's context.
static void log_composition(HWND h, LPARAM lp) {
    if (!imm_)
        return;
    typedef HANDLE(WINAPI * get_ctx_t)(HWND);
    typedef LONG(WINAPI * get_str_t)(HANDLE, DWORD, void *, DWORD);
    typedef BOOL(WINAPI * release_t)(HWND, HANDLE);
    get_ctx_t get_ctx = (get_ctx_t)(void *)GetProcAddress(imm_, "ImmGetContext");
    get_str_t get_str = (get_str_t)(void *)GetProcAddress(imm_, "ImmGetCompositionStringW");
    release_t release = (release_t)(void *)GetProcAddress(imm_, "ImmReleaseContext");
    if (!get_ctx || !get_str || !release)
        return;
    HANDLE c = get_ctx(h);
    static const struct {
        DWORD flag;
        const char *name;
    } parts[] = {{0x8, "comp"}, {0x800, "result"}};
    for (unsigned i = 0; i < 2; i++) {
        if (!(lp & parts[i].flag))
            continue;
        WCHAR b[128];
        LONG n = get_str(c, parts[i].flag, b, sizeof b);
        out("  ");
        out(parts[i].name);
        out("=\"");
        if (n > 0)
            out_units(b, (unsigned)n / 2);
        out("\"");
        if (parts[i].flag == 0x8) {
            out(" cursor=");
            dec(get_str(c, 0x80, 0, 0));
        }
        out("\n");
    }
    release(h, c);
}

static void log_msg(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    const char *name = msg_name(m);
    if (!name)
        return;
    out("msg ");
    out(tag_of(h));
    out(" ");
    out(name);
    out(" ");
    hex(wp);
    out(" ");
    hex((unsigned long long)lp);
    if (m == WM_CHAR || m == WM_SYSCHAR || m == WM_DEADCHAR || m == WM_SYSDEADCHAR || m == WM_IME_CHAR) {
        WCHAR u = (WCHAR)wp;
        if (u >= 0x20 && u != 0x7F && (u < 0xD800 || u >= 0xE000)) {
            out(" '");
            out_units(&u, 1);
            out("'");
        }
    }
    out("\n");
}

/// The controls' subclass: the IME's messages are sent, not posted, so
/// the loop never sees them; and the focus.
static LRESULT CALLBACK sub_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    WNDPROC old = 0;
    for (unsigned i = 0; i < sub_n_; i++)
        if (sub_h_[i] == h) {
            old = sub_old_[i];
            sub_paints_[i] += m == WM_PAINT;
            sub_erases_[i] += m == WM_ERASEBKGND;
        }
    if (m >= WM_IME_STARTCOMPOSITION && m <= WM_IME_COMPOSITION)
        log_msg(h, m, wp, lp);
    if (m == WM_IME_COMPOSITION)
        log_composition(h, lp);
    if (m == WM_INPUTLANGCHANGEREQUEST || m == WM_INPUTLANGCHANGE) {
        out(m == WM_INPUTLANGCHANGE ? "inputlangchange " : "inputlangchangerequest ");
        out(tag_of(h));
        out(" ");
        hex((unsigned long long)lp);
        out("\n");
        if (m == WM_INPUTLANGCHANGE) {
            unsigned long long k = (unsigned long long)lp;
            SetWindowTextW(ha_, k == 0x4100410                 ? L"m9_keyboard A - layout Italian"
                                : (k & 0xFFFFFFFF) == 0xF0010409 ? L"m9_keyboard A - layout US-International"
                                : k == 0x4090409                 ? L"m9_keyboard A - layout US"
                                                                 : L"m9_keyboard A - layout other");
        }
    }
    if (m == WM_SETFOCUS) {
        if (GetParent(h) == ha_)
            a_focus_ = h;
        out("focus ");
        out(tag_of(h));
        out("\n");
        log_locks();
    }
    return CallWindowProcW(old, h, m, wp, lp);
}

static void subclass(HWND h) {
    if (sub_n_ < 16) {
        sub_h_[sub_n_] = h;
        sub_old_[sub_n_] = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)sub_proc);
        sub_n_++;
    }
}

static void open_d(void);

static LRESULT CALLBACK hands_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_PAINT && h == ha_)
        a_paints_++;
    switch (m) {
    case WM_COMMAND:
        if (h == ha_ && lp == 0) {
            // Shown in the title too: a command with no window of its own
            // otherwise changes nothing on screen.
            static const struct {
                int id;
                const WCHAR *name;
            } names[] = {{201, L"Open"}, {202, L"Save"}, {211, L"Copy"}, {212, L"Paste"}, {221, L"Help"}, {231, L"F5"}};
            const WCHAR *name = L"?";
            for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++)
                if (names[i].id == LOWORD(wp))
                    name = names[i].name;
            static unsigned count;
            WCHAR title[96];
            unsigned k = 0;
            for (const WCHAR *t = L"m9_keyboard A - "; *t; t++)
                title[k++] = *t;
            for (const WCHAR *t = name; *t && k < 60; t++)
                title[k++] = *t;
            for (const WCHAR *t = HIWORD(wp) == 1 ? L" (shortcut) #" : L" (menu) #"; *t; t++)
                title[k++] = *t;
            count++;
            WCHAR d[8];
            unsigned dn = 0;
            for (unsigned v = count; v || !dn; v /= 10)
                d[dn++] = (WCHAR)('0' + v % 10);
            while (dn)
                title[k++] = d[--dn];
            title[k] = 0;
            SetWindowTextW(ha_, title);
        }
        if (lp == 0 || h == hd_) {
            out("command ");
            out(tag_of(h));
            out(" id=");
            dec(LOWORD(wp));
            out(HIWORD(wp) == 1 ? " accelerator\n" : lp ? " control\n" : " menu\n");
        } else if (HIWORD(wp) != EN_CHANGE && HIWORD(wp) != EN_UPDATE) {
            out("notify ");
            out(tag_of((HWND)lp));
            out(" code=");
            dec(HIWORD(wp));
            out("\n");
        }
        if (h == ha_ && LOWORD(wp) == 13 && HIWORD(wp) == BN_CLICKED)
            open_d();
        if (h == hd_ && (LOWORD(wp) == IDOK || LOWORD(wp) == IDCANCEL)) {
            WCHAR b[128];
            int n = GetWindowTextW(hd_edit_, b, 128);
            out("D closes with ");
            out(LOWORD(wp) == IDOK ? "IDOK" : "IDCANCEL");
            out(", its edit \"");
            out_units(b, (unsigned)n);
            out("\" check=");
            dec(SendMessageW(hd_check_, BM_GETCHECK, 0, 0));
            out("\n");
            DestroyWindow(hd_);
            hd_ = 0;
            SetFocus(h_edit_);
        }
        return 0;
    case WM_SYSCOMMAND:
        out("syscommand ");
        out(tag_of(h));
        out(" ");
        hex(wp & 0xFFF0);
        out(" ");
        hex((unsigned long long)lp);
        out("\n");
        break;
    case WM_ENTERMENULOOP:
    case WM_EXITMENULOOP:
        out(m == WM_ENTERMENULOOP ? "menuloop enter\n" : "menuloop exit\n");
        break;
    case WM_CONTEXTMENU:
        out("contextmenu ");
        hex((unsigned long long)lp);
        out("\n");
        break;
    case WM_INPUTLANGCHANGE:
        out("inputlangchange ");
        hex((unsigned long long)lp);
        out("\n");
        break;
    case WM_ACTIVATE:
        out(LOWORD(wp) ? "activate " : "deactivate ");
        out(tag_of(h));
        out("\n");
        log_locks();
        if (h == ha_ && LOWORD(wp) && a_focus_) {
            SetFocus(a_focus_);
            return 0;
        }
        break;
    case WM_CLOSE:
        if (h == hd_) {
            SendMessageW(h, WM_COMMAND, IDCANCEL, 0);
            return 0;
        }
        break;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static HWND child(HWND p, const WCHAR *cls, const WCHAR *text, DWORD style, int x, int y, int w, int hgt, int id) {
    HWND h = CreateWindowExW(WS_EX_CLIENTEDGE, cls, text, WS_CHILD | WS_VISIBLE | WS_TABSTOP | style, x, y, w, hgt, p,
                             (HMENU)(INT_PTR)id, hinst_, 0);
    subclass(h);
    return h;
}

static void open_d(void) {
    if (hd_)
        return;
    hd_ = CreateWindowExW(0, L"m9_keyboard_hands", L"m9_keyboard D", WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, 160, 160,
                          320, 200, ha_, 0, hinst_, 0);
    hd_edit_ = child(hd_, L"Edit", L"", ES_AUTOHSCROLL | WS_GROUP, 10, 10, 280, 24, 20);
    hd_check_ = child(hd_, L"Button", L"&Go", BS_AUTOCHECKBOX | WS_GROUP, 10, 44, 120, 24, 21);
    child(hd_, L"Button", L"&Beta", BS_PUSHBUTTON | WS_GROUP, 10, 80, 90, 28, 22);
    child(hd_, L"Button", L"OK", BS_DEFPUSHBUTTON | WS_GROUP, 110, 80, 80, 28, IDOK);
    child(hd_, L"Button", L"Cancel", BS_PUSHBUTTON, 200, 80, 80, 28, IDCANCEL);
    ShowWindow(hd_, SW_SHOW);
    SetFocus(hd_edit_);
    out("D opens\n");
}

static void hands(DWORD seconds) {
    hinst_ = GetModuleHandleW(0);
    imm_ = LoadLibraryW(L"imm32.dll");
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.lpfnWndProc = hands_proc;
    wc.hInstance = hinst_;
    wc.lpszClassName = L"m9_keyboard_hands";
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    RegisterClassW(&wc);
    HMENU bar = CreateMenu(), file = CreatePopupMenu(), edit = CreatePopupMenu();
    AppendMenuW(file, MF_STRING, 201, L"&Open\tCtrl+O");
    AppendMenuW(file, MF_STRING, 202, L"&Save");
    AppendMenuW(file, MF_SEPARATOR, 0, 0);
    AppendMenuW(file, MF_STRING | MF_GRAYED, 203, L"&Disabled");
    AppendMenuW(edit, MF_STRING, 211, L"&Copy");
    AppendMenuW(edit, MF_STRING, 212, L"&Paste");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)file, L"&File");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)edit, L"&Edit");
    AppendMenuW(bar, MF_STRING, 221, L"&Help");
    ACCEL acc[] = {{FVIRTKEY | FCONTROL, 'O', 201}, {FVIRTKEY, VK_F5, 231}};
    HACCEL accel = CreateAcceleratorTableW(acc, 2);
    ha_ = CreateWindowExW(0, L"m9_keyboard_hands", L"m9_keyboard A", WS_OVERLAPPEDWINDOW, 80, 80, 460, 360, 0, bar,
                          hinst_, 0);
    h_edit_ = child(ha_, L"Edit", L"", ES_AUTOHSCROLL | WS_GROUP, 10, 10, 420, 24, 10);
    h_list_ = child(ha_, L"ListBox", 0, LBS_EXTENDEDSEL | LBS_NOTIFY | WS_VSCROLL | WS_GROUP, 10, 44, 200, 120, 11);
    h_combo_ = child(ha_, L"ComboBox", 0, CBS_DROPDOWNLIST | WS_VSCROLL | WS_GROUP, 230, 44, 200, 160, 12);
    h_button_ = child(ha_, L"Button", L"&Dialog...", BS_PUSHBUTTON | WS_GROUP, 230, 90, 120, 28, 13);
    static const WCHAR *items[] = {L"alpha", L"beta", L"gamma", L"delta", L"epsilon", L"zeta", L"eta"};
    for (unsigned i = 0; i < 7; i++) {
        SendMessageW(h_list_, LB_ADDSTRING, 0, (LPARAM)items[i]);
        SendMessageW(h_combo_, CB_ADDSTRING, 0, (LPARAM)items[i]);
    }
    ShowWindow(ha_, SW_SHOW);
    SetFocus(h_edit_);
    out("hands: layout ");
    hex((unsigned long long)GetKeyboardLayout(0));
    out(", imm32 ");
    out(imm_ ? "loaded" : "absent");
    out(", ");
    dec(seconds);
    out(" s\n");
    out("steps: (1) menu: F10 then arrows and Enter; Alt alone; Alt+F then O; Alt+E, Escape twice; Alt+H; "
        "Alt+Space; Shift+F10; Ctrl+O; F5. (2) edit: letters, Shift, Caps Lock, digits and punctuation, AltGr and "
        "dead keys if the layout has them, Backspace, Ctrl+Backspace, Shift+arrows, Ctrl+C and Ctrl+V. (3) Tab to "
        "the list: arrows, Shift+Down, Ctrl+Down, Ctrl+Space; Tab to the combo: Alt+Down, arrows, Enter, F4, "
        "Escape. (4) Alt+D: in D, Tab and Shift+Tab, Alt+G, Alt+B, type, Enter; again, then Escape. (5) Caps Lock "
        "in another application, come back, type. (6) Switch the keyboard layout and type. (7) With fcitx5 "
        "Pinyin: type nihao in the edit, pick a candidate; again and Escape.\n");
    log_locks();
    DWORD end = GetTickCount() + seconds * 1000;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            log_msg(m.hwnd, m.message, m.wParam, m.lParam);
            if (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST) {
                out("  delay ");
                dec((long long)(GetTickCount() - m.time));
                out(" ms\n");
                log_locks();
            }
            HWND root = GetAncestor(m.hwnd, GA_ROOT);
            if (root == ha_ && TranslateAcceleratorW(ha_, accel, &m))
                continue;
            // Alt+D clicks A's "&Dialog..." button: a plain window gives
            // Alt+letter to its menu bar, so the program does it itself.
            if (root == ha_ && m.message == WM_SYSCHAR && (m.wParam | 0x20) == 'd') {
                open_d();
                continue;
            }
            // Tab and Shift+Tab between A's controls (a plain window has no
            // dialog manager; the combo box's edit counts as the combo box).
            if (root == ha_ && m.message == WM_KEYDOWN && m.wParam == VK_TAB) {
                HWND ring[] = {h_edit_, h_list_, h_combo_, h_button_};
                HWND f = GetFocus();
                int at = 0;
                for (int i = 0; i < 4; i++)
                    if (f == ring[i] || (f && GetParent(f) == ring[i]))
                        at = i;
                int back = GetKeyState(VK_SHIFT) < 0;
                SetFocus(ring[(at + (back ? 3 : 1)) % 4]);
                continue;
            }
            if (hd_ && root == hd_ && IsDialogMessageW(hd_, &m))
                continue;
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 100, QS_ALLINPUT);
    }
    WCHAR b[256];
    int n = GetWindowTextW(h_edit_, b, 256);
    out("end: edit \"");
    out_units(b, (unsigned)n);
    out("\" list-selected ");
    dec(SendMessageW(h_list_, LB_GETSELCOUNT, 0, 0));
    out(" combo ");
    dec(SendMessageW(h_combo_, CB_GETCURSEL, 0, 0));
    out("\n");
    out("paints A ");
    dec(a_paints_);
    for (unsigned i = 0; i < sub_n_; i++) {
        out(", ");
        out(tag_of(sub_h_[i]));
        out(" ");
        dec(sub_paints_[i]);
        out("/");
        dec(sub_erases_[i]);
    }
    out(" (paint/erase)\n");
    if (hd_)
        DestroyWindow(hd_);
    DestroyWindow(ha_);
    DestroyAcceleratorTable(accel);
}

/// Is `w` a word of the command line? Then the index after it, else 0.
static int word_at(const char *w) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && cl[i + j] == ' ' && i && cl[i - 1] == ' ')
            return (int)(i + j);
    }
    return 0;
}

static DWORD number_at(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    DWORD v = 0;
    while (cl[at] >= '0' && cl[at] <= '9')
        v = v * 10 + (DWORD)(cl[at++] - '0');
    return v ? v : 300;
}

void entry(void) {
    int at = word_at("hands");
    if (at) {
        hands(number_at(at));
        ExitProcess(0);
    }
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    session_keymap();
    compare();
    extra();
    out(failures ? "m9 keyboard: fail\n" : "m9 keyboard: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
