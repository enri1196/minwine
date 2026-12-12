// level: kernel32-only
// link: ntdll advapi32 user32 gdi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 11; proposed
// decision P5): an observation-only probe of how Windows sizes and places
// a MessageBoxW, owned by no window and by one, for short, long one-line,
// unbreakable, multi-line and very long texts. No verdict and no golden:
// every line is "observe <family>-<name> <values>" and the program exits
// 0.
//
// Each box runs in its own thread; this thread finds it by that thread's
// windows (class #32770), measures it, then closes it with WM_CLOSE (and,
// if it is still there, IDOK), so no box waits for input. A box not found
// within 5 s is reported and its thread ended.
//
// Per box ("box-<case>"): the window and client sizes; the text control's
// size, in pixels and in the message font's average character widths and
// line heights; the text's one-line extent in that font and the static's
// width against it; DrawTextW(DT_CALCRECT | DT_WORDBREAK)'s height at the
// static's width against the static's height; the box's centre against the
// work area's and the owner's; whether it fits the work area; the static's
// font against SPI_GETNONCLIENTMETRICS' message font; style bits; the
// result MessageBoxW returned. The work area's and the font's own sizes
// are printed once ("display" lines): the runner's display, needed to
// read the ratios, not hardware identity.

#include "m11probe.h"

static NONCLIENTMETRICSW ncm_;
static RECT work_;
static HWND owner_;

typedef struct {
    const char *name;
    const WCHAR *text;
    const WCHAR *caption;
    UINT type;
    int with_owner;
} box_case;

static WCHAR long_[4096], unbreak_[512], huge_[8192], lines_[2048], medium_[256], longcap_[512];
static volatile LONG box_result_;
static volatile DWORD box_tid_;
static box_case *cur_;

static LRESULT CALLBACK owner_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI box_thread(void *a) {
    (void)a;
    HWND owner = 0;
    if (cur_->with_owner) {
        // The owner: 400x300 at the work area's top-left corner plus 40.
        owner = CreateWindowExW(0, L"m11probeowner", L"owner", WS_OVERLAPPEDWINDOW | WS_VISIBLE, work_.left + 40,
                                work_.top + 40, 400, 300, 0, 0, GetModuleHandleW(0), 0);
        owner_ = owner;
    }
    box_result_ = MessageBoxW(owner, cur_->text, cur_->caption, cur_->type);
    if (owner)
        DestroyWindow(owner);
    owner_ = 0;
    return 0;
}

static HWND found_;
static BOOL CALLBACK find_box(HWND h, LPARAM l) {
    (void)l;
    WCHAR cls[64];
    GetClassNameW(h, cls, 64);
    if (weq(cls, L"#32770")) {
        found_ = h;
        return FALSE;
    }
    return TRUE;
}

static HWND text_, icon_;
static int buttons_;
static BOOL CALLBACK find_children(HWND h, LPARAM l) {
    (void)l;
    WCHAR cls[64];
    GetClassNameW(h, cls, 64);
    int id = GetDlgCtrlID(h);
    if (weq(cls, L"Static") && id == 0xffff)
        text_ = h;
    else if (weq(cls, L"Static") && id == 20)
        icon_ = h;
    else if (weq(cls, L"Button"))
        buttons_++;
    return TRUE;
}

static long long permille(long long a, long long b) {
    return b ? a * 1000 / b : -1;
}

static void measure(const char *name, HWND box) {
    RECT wr, cr, sr, orr;
    GetWindowRect(box, &wr);
    GetClientRect(box, &cr);
    text_ = icon_ = 0;
    buttons_ = 0;
    EnumChildWindows(box, find_children, 0);
    int ww = work_.right - work_.left, wh = work_.bottom - work_.top;
    int bw = wr.right - wr.left, bh = wr.bottom - wr.top;
    head("box", name);
    out("window="), dec(bw), out("x"), dec(bh), out(" client="), dec(cr.right), out("x"), dec(cr.bottom);
    out(" width-permille-of-work="), dec(permille(bw, ww)), out(" height-permille-of-work="), dec(permille(bh, wh));
    out(" inside-work="), out(yn(wr.left >= work_.left && wr.top >= work_.top && wr.right <= work_.right &&
                                 wr.bottom <= work_.bottom));
    out(" centre-dx-work="), dec((wr.left + wr.right) / 2 - (work_.left + work_.right) / 2);
    out(" centre-dy-work="), dec((wr.top + wr.bottom) / 2 - (work_.top + work_.bottom) / 2);
    out(" left-at-work-left="), out(yn(wr.left == work_.left)), out(" top-at-work-top="), out(yn(wr.top == work_.top));
    if (owner_ && GetWindowRect(owner_, &orr)) {
        out(" centre-dx-owner="), dec((wr.left + wr.right) / 2 - (orr.left + orr.right) / 2);
        out(" centre-dy-owner="), dec((wr.top + wr.bottom) / 2 - (orr.top + orr.bottom) / 2);
    }
    out(" buttons="), dec(buttons_), out(" icon="), out(yn(icon_ != 0)), out(" style="), out(numx((DWORD)GetWindowLongW(box, GWL_STYLE)));
    out(" exstyle="), out(numx((DWORD)GetWindowLongW(box, GWL_EXSTYLE))), out("\n");
    if (!text_) {
        obs_s("box", name, "text-static-missing");
        return;
    }
    GetWindowRect(text_, &sr);
    int sw = sr.right - sr.left, sh = sr.bottom - sr.top;
    HFONT f = (HFONT)SendMessageW(text_, WM_GETFONT, 0, 0);
    LOGFONTW lf;
    zero(&lf, sizeof lf);
    if (f)
        GetObjectW(f, sizeof lf, &lf);
    HDC dc = GetDC(text_);
    HGDIOBJ old = SelectObject(dc, f ? (HGDIOBJ)f : GetStockObject(DEFAULT_GUI_FONT));
    TEXTMETRICW tm;
    GetTextMetricsW(dc, &tm);
    static WCHAR t[8192];
    int n = GetWindowTextW(text_, t, 8192);
    SIZE ext;
    ext.cx = ext.cy = 0;
    GetTextExtentPoint32W(dc, t, n, &ext);
    RECT calc = {0, 0, sw, 0};
    int dh = DrawTextW(dc, t, n, &calc, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS);
    RECT calc2 = {0, 0, sw, 0};
    DrawTextW(dc, t, n, &calc2, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS | DT_EDITCONTROL);
    SelectObject(dc, old);
    ReleaseDC(text_, dc);
    head("box", name);
    out("text="), dec(sw), out("x"), dec(sh), out(" text-length-kept="), out(yn(n == (int)wlen(cur_->text)));
    out(" width-in-avechar-x100="), dec(tm.tmAveCharWidth ? sw * 100 / tm.tmAveCharWidth : -1);
    out(" lines="), dec(tm.tmHeight ? sh / tm.tmHeight : -1), out(" height-rem="), dec(tm.tmHeight ? sh % tm.tmHeight : -1);
    out(" one-line-extent="), dec(ext.cx), out(" width-permille-of-extent="), dec(permille(sw, ext.cx));
    out(" width-permille-of-work="), dec(permille(sw, ww)), out(" drawtext-height="), dec(dh);
    out(" drawtext-height-is-static="), out(yn(dh == sh)), out(" drawtext-width-le-static="), out(yn(calc.right <= sw));
    out(" drawtext-wide="), dec(calc.right), out(" editcontrol-height="), dec(calc2.bottom);
    out(" text-left-in-client="), dec(sr.left - wr.left), out(" text-top-in-window="), dec(sr.top - wr.top);
    out(" font-is-message-font="), out(yn(lf.lfHeight == ncm_.lfMessageFont.lfHeight && weq(lf.lfFaceName, ncm_.lfMessageFont.lfFaceName)));
    out("\n");
}

static void run_case(box_case *c) {
    cur_ = c;
    box_result_ = -1;
    found_ = 0;
    DWORD tid = 0;
    HANDLE th = CreateThread(0, 0, box_thread, 0, 0, &tid);
    box_tid_ = tid;
    for (int i = 0; i < 250 && !found_; i++) {
        Sleep(20);
        EnumThreadWindows(tid, find_box, 0);
        if (found_ && !IsWindowVisible(found_))
            found_ = 0;
    }
    if (!found_) {
        obs_s("box", c->name, "not-found");
        TerminateThread(th, 1);
        CloseHandle(th);
        return;
    }
    Sleep(300);
    measure(c->name, found_);
    PostMessageW(found_, WM_CLOSE, 0, 0);
    if (WaitForSingleObject(th, 3000) != WAIT_OBJECT_0) {
        PostMessageW(found_, WM_COMMAND, IDOK, 0);
        if (WaitForSingleObject(th, 3000) != WAIT_OBJECT_0) {
            obs_s("box", c->name, "did-not-close");
            TerminateThread(th, 1);
        }
    }
    CloseHandle(th);
    head("box", c->name);
    out("result="), dec(box_result_), out("\n");
}

static void boxes(void) {
    WNDCLASSW wc;
    zero(&wc, sizeof wc);
    wc.lpfnWndProc = owner_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m11probeowner";
    RegisterClassW(&wc);
    // The texts: words of 4 to 9 letters.
    static const WCHAR *const words[] = {L"lorem", L"ipsum", L"dolor", L"amet", L"consectetur", L"adipiscing", L"elit",
                                         L"sed", L"eiusmod", L"tempor"};
    WCHAR *p = long_;
    for (unsigned i = 0; p < long_ + 600; i++) {
        p = wput(p, words[i % 10]);
        *p++ = ' ';
    }
    p[-1] = 0;
    p = medium_;
    for (unsigned i = 0; p < medium_ + 120; i++) {
        p = wput(p, words[(i * 3) % 10]);
        *p++ = ' ';
    }
    p[-1] = 0;
    for (unsigned i = 0; i < 300; i++)
        unbreak_[i] = (WCHAR)('a' + i % 26);
    unbreak_[300] = 0;
    p = huge_;
    for (unsigned i = 0; p < huge_ + 6000; i++) {
        p = wput(p, words[(i * 7) % 10]);
        *p++ = ' ';
    }
    p[-1] = 0;
    p = lines_;
    for (unsigned i = 0; i < 60; i++) {
        p = wput(p, L"line ");
        p = wnum(p, i);
        *p++ = '\n';
    }
    p[-1] = 0;
    p = longcap_;
    for (unsigned i = 0; p < longcap_ + 300; i++) {
        p = wput(p, words[(i * 9) % 10]);
        *p++ = ' ';
    }
    p[-1] = 0;
    static box_case cases[] = {
        {"short", L"Short message.", L"Probe", MB_OK, 0},
        {"medium", medium_, L"Probe", MB_OK, 0},
        {"long-one-line", long_, L"Probe", MB_OK, 0},
        {"long-one-line-owned", long_, L"Probe", MB_OK, 1},
        {"long-one-line-error-icon", long_, L"Probe", MB_OK | MB_ICONERROR, 0},
        {"long-one-line-yes-no-cancel", long_, L"Probe", MB_YESNOCANCEL, 0},
        {"unbreakable", unbreak_, L"Probe", MB_OK, 0},
        {"sixty-lines", lines_, L"Probe", MB_OK, 0},
        {"very-long", huge_, L"Probe", MB_OK, 0},
        {"long-caption", L"Short message.", longcap_, MB_OK, 0},
        {"short-owned", L"Short message.", L"Probe", MB_OK, 1},
        {"long-one-line-topmost", long_, L"Probe", MB_OK | MB_TOPMOST, 0},
    };
    obs("box", "long-one-line-length", wlen(long_));
    obs("box", "medium-length", wlen(medium_));
    obs("box", "very-long-length", wlen(huge_));
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++)
        run_case(&cases[i]);
}

void entry(void) {
    typedef UINT(WINAPI * dpi_fn)(void);
    ncm_.cbSize = sizeof ncm_;
    SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof ncm_, &ncm_, 0);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &work_, 0);
    HDC dc = GetDC(0);
    HFONT mf = CreateFontIndirectW(&ncm_.lfMessageFont);
    HGDIOBJ old = SelectObject(dc, mf);
    TEXTMETRICW tm;
    GetTextMetricsW(dc, &tm);
    SelectObject(dc, old);
    ReleaseDC(0, dc);
    head("display", "work-area");
    dec(work_.right - work_.left), out("x"), dec(work_.bottom - work_.top), out(" origin-zero=");
    out(yn(!work_.left && !work_.top)), out(" screen="), dec(GetSystemMetrics(SM_CXSCREEN)), out("x");
    dec(GetSystemMetrics(SM_CYSCREEN)), out("\n");
    head("display", "message-font");
    out("height="), dec(ncm_.lfMessageFont.lfHeight), out(" face=["), put_w(ncm_.lfMessageFont.lfFaceName, 32);
    out("] tm-height="), dec(tm.tmHeight), out(" avechar="), dec(tm.tmAveCharWidth), out(" maxchar=");
    dec(tm.tmMaxCharWidth), out("\n");
    dpi_fn dpi = (dpi_fn)(void *)GetProcAddress(GetModuleHandleA("user32.dll"), "GetDpiForSystem");
    if (dpi)
        obs("display", "system-dpi", dpi());
    fam("boxes", boxes);
    out("observe done 1\n");
    ExitProcess(0);
}
