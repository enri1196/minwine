// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// An observation-only probe of four control behaviours the step 7 audit
// (docs/plans/guest-rust-idioms-step7-audit.md, §A "Possible separate
// fixes noticed" and §B's "Two program-visible defects") read from the SDK
// headers or Learn but never saw on Windows:
//
// 1. `tab`: the bytes of TCN_KEYDOWN's NMTCKEYDOWN from offset 24 to 32
//    (commctrl.h declares it under pshpack1.h, `flags` at 26) for a
//    WM_KEYDOWN of VK_RIGHT with lParam 0x014D0001;
// 2. `rebar`: NMREBAR's dwMask, uBand, fStyle, wID and lParam in
//    RBN_DELETINGBAND and RBN_DELETEDBAND (the SDK names RBNM_* bits);
// 3. `wb`: what an EM_SETWORDBREAKPROC procedure is called with (lpch,
//    ichCurrent, cch, code) by Ctrl+Left, Ctrl+Right (the Ctrl state set
//    with SetKeyboardState) and a double click, in a single-line and a
//    multiline edit, with an empty text and then a non-empty one;
// 4. `sh`: EM_SETHANDLE and the buffer it replaces: LocalFlags, LocalSize
//    and LocalFree of the old handle afterwards, for the control's own
//    buffer and for a program's handle set before; and whether the handle
//    the control holds is freed with the window.
//
// comctl32 is loaded twice, by LoadLibrary: version 5 (no activation
// context) and version 6 (an activation context from a Common-Controls 6.0
// manifest, as m9_focus_probe does); the tab and rebar families run on
// each (`cc5.`, `cc6.`). The edit families run on user32's Edit (no
// context, `user32.`) and on the Edit the version 6 context redirects to
// (`cc6.`). No verdict and no golden: one `key=value` line per observation,
// exit 0. Pointers print as NULL, small:<value> (below 64 KiB),
// unreadable, readable-nul, readable-nonnul or text+<offset>; handles as
// relations; never addresses.

#include "k32.h"
#include <commctrl.h>

// ------------------------------------------------------------ output

static void kv(const char *k, const char *v) {
    out(k);
    out("=");
    out(v);
    out("\n");
}

static void kvd(const char *k, long long v) {
    out(k);
    out("=");
    dec(v);
    out("\n");
}

static void kvx(const char *k, unsigned long long v) {
    out(k);
    out("=");
    hex(v);
    out("\n");
}

/// The key `a.b.c...` built from parts into a static buffer.
static char keybuf[160];

static const char *key(const char *a, const char *b, const char *c, const char *d) {
    const char *parts[4] = {a, b, c, d};
    int n = 0;
    for (int i = 0; i < 4; i++) {
        if (!parts[i])
            continue;
        if (n)
            keybuf[n++] = '.';
        for (const char *s = parts[i]; *s && n < (int)sizeof keybuf - 2; s++)
            keybuf[n++] = *s;
    }
    keybuf[n] = 0;
    return keybuf;
}

static void zero(void *p, unsigned n) {
    volatile unsigned char *b = p;
    while (n--)
        *b++ = 0;
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int wlen(const WCHAR *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static void wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
}

/// Whether `n` bytes at `p` are committed, readable memory (VirtualQuery,
/// so an unmapped address is never touched).
static int readable(const void *p, SIZE_T n) {
    const char *a = p;
    while (n) {
        MEMORY_BASIC_INFORMATION mi;
        zero(&mi, sizeof mi);
        if (!VirtualQuery(a, &mi, sizeof mi) || mi.State != MEM_COMMIT)
            return 0;
        DWORD pr = mi.Protect & 0xFF;
        if (mi.Protect & PAGE_GUARD || pr == PAGE_NOACCESS || pr == PAGE_EXECUTE || pr == 0)
            return 0;
        SIZE_T left = (SIZE_T)((const char *)mi.BaseAddress + mi.RegionSize - a);
        if (left >= n)
            return 1;
        a += left;
        n -= left;
    }
    return 1;
}

// ------------------------------------------------------------ comctl32 5 and 6

static HMODULE cc5, cc6;
static HANDLE actctx = INVALID_HANDLE_VALUE;
static ULONG_PTR cookie;
static int ctx_on;

static void ctx_activate(void) {
    if (actctx != INVALID_HANDLE_VALUE && !ctx_on && ActivateActCtx(actctx, &cookie))
        ctx_on = 1;
}

static void ctx_deactivate(void) {
    if (ctx_on) {
        DeactivateActCtx(0, cookie);
        ctx_on = 0;
    }
}

typedef struct {
    DWORD cbSize, dwMajorVersion, dwMinorVersion, dwBuildNumber, dwPlatformID;
} DllVersion;

static void cc_version(const char *k, HMODULE m) {
    HRESULT(CALLBACK * get)(DllVersion *) =
        m ? (HRESULT(CALLBACK *)(DllVersion *))(void *)GetProcAddress(m, "DllGetVersion") : 0;
    DllVersion v;
    zero(&v, sizeof v);
    v.cbSize = sizeof v;
    if (!get || get(&v) != S_OK) {
        kv(k, "none");
        return;
    }
    out(k);
    out("=");
    dec(v.dwMajorVersion);
    out(".");
    dec(v.dwMinorVersion);
    out("\n");
}

static void cc_init(const char *k, HMODULE m) {
    BOOL(WINAPI * init)(const INITCOMMONCONTROLSEX *) =
        m ? (BOOL(WINAPI *)(const INITCOMMONCONTROLSEX *))(void *)GetProcAddress(m, "InitCommonControlsEx") : 0;
    INITCOMMONCONTROLSEX ic;
    ic.dwSize = sizeof ic;
    ic.dwICC = ICC_TAB_CLASSES | ICC_COOL_CLASSES;
    kv(k, !init ? "absent" : init(&ic) ? "yes" : "no");
}

static void cc_setup(void) {
    cc5 = LoadLibraryW(L"comctl32.dll");
    kv("cc5.module", cc5 ? "loaded" : "absent");
    cc_version("cc5.version", cc5);
    cc_init("cc5.init", cc5);
    static const char manifest[] =
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" "
        "name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" "
        "publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency>\r\n"
        "</assembly>\r\n";
    static WCHAR path[MAX_PATH + 40];
    DWORD n = GetTempPathW(MAX_PATH, path);
    wput(path + n, L"m9ctldefects-cc6.manifest");
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD wr = 0;
    if (f != INVALID_HANDLE_VALUE) {
        WriteFile(f, manifest, sizeof manifest - 1, &wr, 0);
        CloseHandle(f);
    }
    ACTCTXW ac;
    zero(&ac, sizeof ac);
    ac.cbSize = sizeof ac;
    ac.lpSource = path;
    actctx = CreateActCtxW(&ac);
    kv("cc6.actctx", actctx != INVALID_HANDLE_VALUE ? "created" : "failed");
    ctx_activate();
    kv("cc6.actctx-active", ctx_on ? "yes" : "no");
    cc6 = LoadLibraryW(L"comctl32.dll");
    kv("cc6.module", !cc6 ? "absent" : cc6 == cc5 ? "same-as-cc5" : "other");
    cc_version("cc6.version", cc6);
    cc_init("cc6.init", cc6);
    ctx_deactivate();
    DeleteFileW(path);
}

// ------------------------------------------------------------ the parent

static HWND parent;

/// TCN_KEYDOWN: the first 32 bytes of the notification.
static int tk_count;
static unsigned char tk_bytes[32];
static UINT_PTR tk_id;
static HWND tk_from;

/// RBN_DELETINGBAND (0) and RBN_DELETEDBAND (1), in arrival order.
static int rb_count[2], rb_order[2], rb_seq;
static NMREBAR rb_nm[2];

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_NOTIFY) {
        NMHDR *n = (NMHDR *)lp;
        int code = (int)n->code;
        if (code == TCN_KEYDOWN) {
            if (tk_count++ == 0) {
                const unsigned char *s = (const unsigned char *)lp;
                for (int i = 0; i < 32; i++)
                    tk_bytes[i] = s[i];
                tk_id = n->idFrom;
                tk_from = n->hwndFrom;
            }
            return 0;
        }
        if (code == RBN_DELETINGBAND || code == RBN_DELETEDBAND) {
            int i = code == RBN_DELETINGBAND ? 0 : 1;
            if (rb_count[i]++ == 0) {
                const unsigned char *s = (const unsigned char *)lp;
                unsigned char *d = (unsigned char *)&rb_nm[i];
                for (unsigned j = 0; j < sizeof(NMREBAR); j++)
                    d[j] = s[j];
                rb_order[i] = ++rb_seq;
            }
            return 0;
        }
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void pump(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

static void make_parent(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = parent_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m9_ctl_defects_parent";
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    wc.style = CS_DBLCLKS;
    RegisterClassExW(&wc);
    parent = CreateWindowExW(0, L"m9_ctl_defects_parent", L"m9_ctl_defects_probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             40, 40, 520, 360, 0, 0, GetModuleHandleW(0), 0);
    kv("parent.created", parent ? "yes" : "no");
    UpdateWindow(parent);
    pump();
}

/// A child of the parent, created with the version 6 context active or not.
static HWND child(int v6, DWORD ex, const WCHAR *cls, DWORD style, int x, int y, int w, int h, UINT id) {
    if (v6)
        ctx_activate();
    HWND c = CreateWindowExW(ex, cls, L"", WS_CHILD | WS_VISIBLE | style, x, y, w, h, parent, (HMENU)(UINT_PTR)id,
                             GetModuleHandleW(0), 0);
    if (v6)
        ctx_deactivate();
    return c;
}

// ------------------------------------------------------------ 1. NMTCKEYDOWN

static void bytes_hex(const char *k, const unsigned char *b, int from, int to) {
    out(k);
    out("=");
    for (int i = from; i < to; i++) {
        if (i > from)
            out("-");
        char t[3] = {"0123456789abcdef"[b[i] >> 4], "0123456789abcdef"[b[i] & 15], 0};
        out(t);
    }
    out("\n");
}

static unsigned u32_at(const unsigned char *b, int o) {
    return b[o] | b[o + 1] << 8 | b[o + 2] << 16 | (unsigned)b[o + 3] << 24;
}

static void tab_family(const char *v, int v6) {
    HWND t = child(v6, 0, WC_TABCONTROLW, 0, 10, 10, 400, 200, 7);
    kv(key(v, "tab", "created", 0), t ? "yes" : "no");
    if (!t)
        return;
    static const WCHAR *names[3] = {L"One", L"Two", L"Three"};
    for (int i = 0; i < 3; i++) {
        TCITEMW it;
        zero(&it, sizeof it);
        it.mask = TCIF_TEXT;
        it.pszText = (WCHAR *)names[i];
        SendMessageW(t, TCM_INSERTITEMW, i, (LPARAM)&it);
    }
    SendMessageW(t, TCM_SETCURSEL, 0, 0);
    pump();
    tk_count = 0;
    zero(tk_bytes, sizeof tk_bytes);
    LRESULT r = SendMessageW(t, WM_KEYDOWN, VK_RIGHT, 0x014D0001);
    kvd(key(v, "tab", "keydown", "result"), r);
    kvd(key(v, "tab", "keydown", "notifications"), tk_count);
    if (tk_count) {
        kv(key(v, "tab", "keydown", "hdr-from"), tk_from == t ? "tab" : "other");
        kvd(key(v, "tab", "keydown", "hdr-id"), (long long)tk_id);
        bytes_hex(key(v, "tab", "keydown", "bytes24-32"), tk_bytes, 24, 32);
        kvx(key(v, "tab", "keydown", "wvkey"), tk_bytes[24] | tk_bytes[25] << 8);
        kvx(key(v, "tab", "keydown", "u32-at-26"), u32_at(tk_bytes, 26));
        kvx(key(v, "tab", "keydown", "u32-at-28"), u32_at(tk_bytes, 28));
    }
    kvd(key(v, "tab", "keydown", "cursel-after"), (int)SendMessageW(t, TCM_GETCURSEL, 0, 0));
    DestroyWindow(t);
    pump();
}

// ------------------------------------------------------------ 2. NMREBAR on delete

static void add_band(HWND rb, HWND c, UINT id, UINT style, LPARAM lp) {
    REBARBANDINFOW b;
    zero(&b, sizeof b);
    b.cbSize = sizeof b;
    b.fMask = RBBIM_STYLE | RBBIM_CHILD | RBBIM_CHILDSIZE | RBBIM_SIZE | RBBIM_ID | RBBIM_LPARAM;
    b.fStyle = style;
    b.hwndChild = c;
    b.cxMinChild = 20;
    b.cyMinChild = 24;
    b.cx = 150;
    b.wID = id;
    b.lParam = lp;
    SendMessageW(rb, RB_INSERTBANDW, (WPARAM)-1, (LPARAM)&b);
}

static void rebar_family(const char *v, int v6) {
    HWND rb = child(v6, WS_EX_TOOLWINDOW, REBARCLASSNAMEW,
                    WS_CLIPCHILDREN | RBS_VARHEIGHT | RBS_BANDBORDERS | CCS_NODIVIDER, 0, 0, 0, 0, 31);
    kv(key(v, "rebar", "created", 0), rb ? "yes" : "no");
    if (!rb)
        return;
    REBARINFO ri;
    zero(&ri, sizeof ri);
    ri.cbSize = sizeof ri;
    SendMessageW(rb, RB_SETBARINFO, 0, (LPARAM)&ri);
    HWND b1 = child(0, 0, L"Button", 0, 0, 0, 60, 24, 41);
    HWND b2 = child(0, 0, L"Button", 0, 0, 0, 60, 24, 42);
    add_band(rb, b1, 7, RBBS_GRIPPERALWAYS, 70);
    add_band(rb, b2, 0x1234, RBBS_CHILDEDGE | RBBS_GRIPPERALWAYS, 0x5678ABCD);
    kvd(key(v, "rebar", "bands", 0), SendMessageW(rb, RB_GETBANDCOUNT, 0, 0));
    REBARBANDINFOW bi;
    zero(&bi, sizeof bi);
    bi.cbSize = sizeof bi;
    bi.fMask = RBBIM_STYLE;
    SendMessageW(rb, RB_GETBANDINFOW, 1, (LPARAM)&bi);
    kvx(key(v, "rebar", "band1-style", 0), bi.fStyle);
    pump();
    rb_count[0] = rb_count[1] = rb_order[0] = rb_order[1] = rb_seq = 0;
    zero(rb_nm, sizeof rb_nm);
    kvd(key(v, "rebar", "deleteband", "result"), SendMessageW(rb, RB_DELETEBAND, 1, 0));
    static const char *names[2] = {"deleting", "deleted"};
    for (int i = 0; i < 2; i++) {
        const char *n = names[i];
        kvd(key(v, "rebar", n, "notifications"), rb_count[i]);
        if (!rb_count[i])
            continue;
        kvd(key(v, "rebar", n, "order"), rb_order[i]);
        kv(key(v, "rebar", n, "hdr-from"), rb_nm[i].hdr.hwndFrom == rb ? "rebar" : "other");
        kvx(key(v, "rebar", n, "dwmask"), rb_nm[i].dwMask);
        kvd(key(v, "rebar", n, "uband"), rb_nm[i].uBand);
        kvx(key(v, "rebar", n, "fstyle"), rb_nm[i].fStyle);
        kvx(key(v, "rebar", n, "wid"), rb_nm[i].wID);
        kvx(key(v, "rebar", n, "lparam"), (unsigned long long)rb_nm[i].lParam);
    }
    DestroyWindow(rb);
    DestroyWindow(b1);
    DestroyWindow(b2);
    pump();
}

// ------------------------------------------------------------ 3. the word-break procedure

#define MAX_CALLS 24
static struct {
    int code, ich, cch;
    char lpch[32];
} calls[MAX_CALLS];
static int ncalls;
static const WCHAR *wb_text = L"";

static void describe(char *d, const WCHAR *p, int cch) {
    const char *s = 0;
    char tmp[32];
    if (!p) {
        s = "NULL";
    } else if ((ULONG_PTR)p < 0x10000) {
        // A small value is not an address: print it.
        int n = 0;
        const char *pre = "small:";
        while (*pre)
            tmp[n++] = *pre++;
        unsigned v = (unsigned)(ULONG_PTR)p;
        char dg[8];
        int k = 0;
        do {
            dg[k++] = '0' + v % 10;
            v /= 10;
        } while (v);
        while (k)
            tmp[n++] = dg[--k];
        tmp[n] = 0;
        s = tmp;
    } else if (!readable(p, (cch > 0 ? (SIZE_T)cch : 1) * sizeof(WCHAR))) {
        s = "unreadable";
    } else if (cch <= 0) {
        s = p[0] ? "readable-nonnul" : "readable-nul";
    } else {
        // Where in the window's text the units are.
        int len = wlen(wb_text), at = -1;
        for (int k = 0; k + cch <= len && at < 0; k++) {
            int i = 0;
            while (i < cch && p[i] == wb_text[k + i])
                i++;
            if (i == cch)
                at = k;
        }
        if (at < 0) {
            s = "readable-other";
        } else {
            int n = 0;
            const char *pre = "text+";
            while (*pre)
                tmp[n++] = *pre++;
            char dg[8];
            int k = 0;
            do {
                dg[k++] = '0' + at % 10;
                at /= 10;
            } while (at);
            while (k)
                tmp[n++] = dg[--k];
            tmp[n] = 0;
            s = tmp;
        }
    }
    int i = 0;
    while (s[i] && i < 31) {
        d[i] = s[i];
        i++;
    }
    d[i] = 0;
}

static int CALLBACK wb_proc(LPWSTR lpch, int ich, int cch, int code) {
    if (ncalls < MAX_CALLS) {
        calls[ncalls].code = code;
        calls[ncalls].ich = ich;
        calls[ncalls].cch = cch;
        describe(calls[ncalls].lpch, lpch, cch);
    }
    ncalls++;
    // A space-separated words rule, reading the units only when readable.
    int ok = lpch && (ULONG_PTR)lpch >= 0x10000 && cch > 0 && readable(lpch, (SIZE_T)cch * sizeof(WCHAR));
    int i = ich;
    switch (code) {
    case WB_ISDELIMITER:
        return ok && ich >= 0 && ich < cch && lpch[ich] == L' ';
    case WB_LEFT:
        if (!ok)
            return 0;
        if (i > cch)
            i = cch;
        while (i > 0 && lpch[i - 1] == L' ')
            i--;
        while (i > 0 && lpch[i - 1] != L' ')
            i--;
        return i;
    case WB_RIGHT:
        if (!ok)
            return 0;
        if (i < 0)
            i = 0;
        while (i < cch && lpch[i] != L' ')
            i++;
        while (i < cch && lpch[i] == L' ')
            i++;
        return i;
    default:
        return 0;
    }
}

static void print_calls(const char *v, const char *ctl, const char *text, const char *what) {
    char k[96];
    const char *b = key(v, ctl, text, what);
    int n = 0;
    while (b[n] && n < 80) {
        k[n] = b[n];
        n++;
    }
    k[n] = 0;
    out(k);
    out(".calls=");
    dec(ncalls);
    out("\n");
    for (int i = 0; i < ncalls && i < MAX_CALLS; i++) {
        out(k);
        out(".call");
        dec(i);
        out("=code:");
        dec(calls[i].code);
        out(",ich:");
        dec(calls[i].ich);
        out(",cch:");
        dec(calls[i].cch);
        out(",lpch:");
        out(calls[i].lpch);
        out("\n");
    }
}

static void print_sel(const char *v, const char *ctl, const char *text, const char *what, HWND e) {
    DWORD a = 0, b = 0;
    SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    out(key(v, ctl, text, what));
    out(".sel=");
    dec(a);
    out(",");
    dec(b);
    out("\n");
}

static void ctrl_key(HWND e, WPARAM vk, LPARAM lp) {
    BYTE ks[256];
    GetKeyboardState(ks);
    BYTE c = ks[VK_CONTROL], lc = ks[VK_LCONTROL];
    ks[VK_CONTROL] = 0x80;
    ks[VK_LCONTROL] = 0x80;
    SetKeyboardState(ks);
    SendMessageW(e, WM_KEYDOWN, vk, lp);
    ks[VK_CONTROL] = c;
    ks[VK_LCONTROL] = lc;
    SetKeyboardState(ks);
}

static void dblclk(HWND e, int pos) {
    LRESULT p = SendMessageW(e, EM_POSFROMCHAR, pos, 0);
    int x = 2, y = 2;
    if (p != -1) {
        x = (short)LOWORD(p) + 1;
        y = (short)HIWORD(p) + 2;
    }
    LPARAM xy = MAKELPARAM(x, y);
    SendMessageW(e, WM_LBUTTONDOWN, MK_LBUTTON, xy);
    SendMessageW(e, WM_LBUTTONUP, 0, xy);
    SendMessageW(e, WM_LBUTTONDBLCLK, MK_LBUTTON, xy);
    SendMessageW(e, WM_LBUTTONUP, 0, xy);
    if (GetCapture() == e)
        ReleaseCapture();
}

/// Ctrl+Left, Ctrl+Right and a double click from caret `pos`.
static void wb_moves(const char *v, const char *ctl, const char *text, HWND e, int pos) {
    SendMessageW(e, EM_SETSEL, pos, pos);
    ncalls = 0;
    ctrl_key(e, VK_LEFT, 0x014B0001);
    print_calls(v, ctl, text, "ctrl-left");
    print_sel(v, ctl, text, "ctrl-left", e);
    SendMessageW(e, EM_SETSEL, pos, pos);
    ncalls = 0;
    ctrl_key(e, VK_RIGHT, 0x014D0001);
    print_calls(v, ctl, text, "ctrl-right");
    print_sel(v, ctl, text, "ctrl-right", e);
    SendMessageW(e, EM_SETSEL, pos, pos);
    ncalls = 0;
    dblclk(e, pos);
    print_calls(v, ctl, text, "dblclk");
    print_sel(v, ctl, text, "dblclk", e);
}

static void wb_family(const char *v, int v6, const char *ctl, DWORD style, const WCHAR *text, int pos) {
    HWND e = child(v6, WS_EX_CLIENTEDGE, L"Edit", style, 10, 10, 220, 80, 51);
    kv(key(v, ctl, "created", 0), e ? "yes" : "no");
    if (!e)
        return;
    SetFocus(e);
    pump();
    wb_text = L"";
    ncalls = 0;
    SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)wb_proc);
    print_calls(v, ctl, "empty", "setproc");
    kv(key(v, ctl, "getproc", 0),
       (EDITWORDBREAKPROCW)SendMessageW(e, EM_GETWORDBREAKPROC, 0, 0) == wb_proc ? "same" : "other");
    wb_moves(v, ctl, "empty", e, 0);
    wb_text = text;
    ncalls = 0;
    SetWindowTextW(e, text);
    print_calls(v, ctl, "text", "settext");
    wb_moves(v, ctl, "text", e, pos);
    wb_text = L"";
    DestroyWindow(e);
    pump();
}

// ------------------------------------------------------------ 4. EM_SETHANDLE

static HLOCAL local_text(const WCHAR *s) {
    int n = wlen(s);
    HLOCAL h = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, (n + 16) * sizeof(WCHAR));
    WCHAR *p = h ? LocalLock(h) : 0;
    if (p) {
        wput(p, s);
        LocalUnlock(h);
    }
    return h;
}

static void sh_flags(const char *k, HLOCAL h) {
    SetLastError(0);
    UINT f = LocalFlags(h);
    DWORD e = GetLastError();
    out(k);
    out("=");
    hex(f);
    out(",err=");
    dec(e);
    out("\n");
}

static void sh_size(const char *k, HLOCAL h) {
    SetLastError(0);
    SIZE_T s = LocalSize(h);
    DWORD e = GetLastError();
    out(k);
    out("=");
    dec((long long)s);
    out(",err=");
    dec(e);
    out("\n");
}

static WCHAR text_buf[64];

/// After EM_SETHANDLE replaced `old` with `now` in `e`: what `old` is.
static void sh_old(const char *v, const char *which, HWND e, HLOCAL old, HLOCAL now, const WCHAR *old_text) {
    kv(key(v, "sh", which, "gethandle-after"), (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0) == now ? "new" : "other");
    zero(text_buf, sizeof text_buf);
    GetWindowTextW(e, text_buf, 64);
    kv(key(v, "sh", which, "text-after"), wsame(text_buf, L"new text") ? "new" : "other");
    sh_flags(key(v, "sh", which, "old-localflags"), old);
    sh_size(key(v, "sh", which, "old-localsize"), old);
    SetLastError(0);
    UINT f = LocalFlags(old);
    if (f != LMEM_INVALID_HANDLE) {
        const WCHAR *p = LocalLock(old);
        kv(key(v, "sh", which, "old-text"), !p ? "lock-failed" : wsame(p, old_text) ? "kept" : "other");
        if (p)
            LocalUnlock(old);
    }
    SetLastError(0);
    HLOCAL r = LocalFree(old);
    DWORD err = GetLastError();
    out(key(v, "sh", which, "old-localfree"));
    out("=");
    out(!r ? "NULL" : r == old ? "same" : "other");
    out(",err=");
    dec(err);
    out("\n");
}

/// Whether the handle a window holds is freed with it.
static void sh_destroy(const char *v, int v6) {
    HWND e = child(v6, 0, L"Edit", ES_MULTILINE, 10, 10, 200, 60, 61);
    kv(key(v, "sh", "destroy", "created"), e ? "yes" : "no");
    if (!e)
        return;
    HLOCAL mine = local_text(L"new text");
    SendMessageW(e, EM_SETHANDLE, (WPARAM)mine, 0);
    kv(key(v, "sh", "destroy", "gethandle"), (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0) == mine ? "mine" : "other");
    DestroyWindow(e);
    pump();
    sh_flags(key(v, "sh", "destroy", "mine-localflags-after"), mine);
    sh_size(key(v, "sh", "destroy", "mine-localsize-after"), mine);
}

/// The control's own buffer replaced. The window is left alive: if the
/// control freed the old handle, the program's LocalFree is a second free.
static void sh_own(const char *v, int v6) {
    HWND e = child(v6, 0, L"Edit", ES_MULTILINE, 10, 10, 200, 60, 62);
    kv(key(v, "sh", "own", "created"), e ? "yes" : "no");
    if (!e)
        return;
    SetWindowTextW(e, L"old text");
    HLOCAL old = (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0);
    kv(key(v, "sh", "own", "old"), old ? "non-NULL" : "NULL");
    if (!old)
        return;
    sh_flags(key(v, "sh", "own", "old-localflags-before"), old);
    HLOCAL now = local_text(L"new text");
    kvd(key(v, "sh", "own", "sethandle-result"), SendMessageW(e, EM_SETHANDLE, (WPARAM)now, 0));
    sh_old(v, "own", e, old, now, L"old text");
}

/// A program's handle replaced by another.
static void sh_program(const char *v, int v6) {
    HWND e = child(v6, 0, L"Edit", ES_MULTILINE, 10, 10, 200, 60, 63);
    kv(key(v, "sh", "program", "created"), e ? "yes" : "no");
    if (!e)
        return;
    HLOCAL first = local_text(L"first text");
    SendMessageW(e, EM_SETHANDLE, (WPARAM)first, 0);
    kv(key(v, "sh", "program", "first-held"),
       (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0) == first ? "yes" : "no");
    HLOCAL now = local_text(L"new text");
    kvd(key(v, "sh", "program", "sethandle-result"), SendMessageW(e, EM_SETHANDLE, (WPARAM)now, 0));
    sh_old(v, "program", e, first, now, L"first text");
}

// ------------------------------------------------------------ main

void entry(void) {
    kv("probe", "m9_ctl_defects_probe");
    kvd("sdk.nmtckeydown.flags-offset", __builtin_offsetof(NMTCKEYDOWN, flags));
    kvd("sdk.nmtckeydown.size", sizeof(NMTCKEYDOWN));
    kvd("sdk.nmrebar.size", sizeof(NMREBAR));
    cc_setup();
    make_parent();
    if (!parent)
        ExitProcess(0);

    tab_family("cc5", 0);
    tab_family("cc6", 1);
    rebar_family("cc5", 0);
    rebar_family("cc6", 1);

    static const WCHAR single_text[] = L"alpha beta gamma";
    static const WCHAR multi_text[] = L"alpha beta\r\ngamma delta";
    wb_family("user32", 0, "wb-single", ES_AUTOHSCROLL, single_text, 8);
    wb_family("user32", 0, "wb-multi", ES_MULTILINE | ES_AUTOVSCROLL, multi_text, 14);
    wb_family("cc6", 1, "wb-single", ES_AUTOHSCROLL, single_text, 8);
    wb_family("cc6", 1, "wb-multi", ES_MULTILINE | ES_AUTOVSCROLL, multi_text, 14);

    // Last: the old handles may be freed twice here.
    sh_destroy("user32", 0);
    sh_destroy("cc6", 1);
    sh_own("user32", 0);
    sh_own("cc6", 1);
    sh_program("user32", 0);
    sh_program("cc6", 1);

    kv("done", "yes");
    ExitProcess(0);
}
