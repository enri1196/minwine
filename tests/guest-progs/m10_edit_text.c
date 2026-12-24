// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: user32
//
// The text of edit control messages between ANSI and Unicode senders, windows,
// subclasses and superclasses: EM_REPLACESEL, EM_GETLINE and
// EM_SETPASSWORDCHAR, through SendMessage, CallWindowProc, the message queue
// and hooks. And the control messages with pointers, which cannot be posted.
//
// Without an argument it prints what Learn documents and Wine gives alike
// (case m10_edit_text, a golden). With `selfcheck` it checks the rest itself
// (case m10_edit_text_selfcheck). With `codepage` it is the copy of itself
// that `selfcheck` starts with a UTF-8 manifest. Windows are message-only ones
// or their children: no display is needed.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static HINSTANCE self;
static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// `n` bytes or units.
static const char *hex_a(const void *s, int n) {
    static char b[4][512];
    static int k;
    char *d = b[k++ & 3];
    int at = sprintf(d, "a");
    for (int i = 0; i < n && at < 500; i++)
        at += sprintf(d + at, ":%02x", ((const unsigned char *)s)[i]);
    return d;
}

static const char *hex_w(const void *s, int n) {
    static char b[4][512];
    static int k;
    char *d = b[k++ & 3];
    int at = sprintf(d, "w");
    for (int i = 0; i < n && at < 500; i++)
        at += sprintf(d + at, ":%x", ((const WCHAR *)s)[i]);
    return d;
}

static HWND make(const WCHAR *class, DWORD style) {
    return CreateWindowExW(0, class, L"", WS_CHILD | style, 0, 0, 400, 200, HWND_MESSAGE, (HMENU)7, self, 0);
}

// caf\xe9 \x80: U+00E9 and U+20AC in code page 1252.
#define CAFE "caf\xe9 \x80"
#define CAFE_W L"caf\u00e9 \u20ac"

// A line in a buffer of `max` characters: the answer, the characters copied.
static LRESULT line_a(HWND h, int line, WORD max, char *b) {
    memset(b, 0xcc, 64);
    *(WORD *)b = max;
    return SendMessageA(h, EM_GETLINE, line, (LPARAM)b);
}

static LRESULT line_w(HWND h, int line, WORD max, WCHAR *b) {
    memset(b, 0xcc, 128);
    *b = max;
    return SendMessageW(h, EM_GETLINE, line, (LPARAM)b);
}

static void lines(HWND h, int line) {
    static const WORD size[] = {60, 6, 4, 1};
    for (int i = 0; i < 4; i++) {
        char a[64];
        WCHAR w[64];
        LRESULT na = line_a(h, line, size[i], a), nw = line_w(h, line, size[i], w);
        printf("  line %d in %d: %lld %s | %lld %s\n", line, size[i], (long long)na, hex_a(a, (int)na), (long long)nw,
               hex_w(w, (int)nw));
    }
}

static void all(HWND h, const char *what) {
    WCHAR w[64] = {0};
    int n = GetWindowTextW(h, w, 64);
    printf("  %s: %d %s\n", what, n, hex_w(w, n));
}

// ------------------------------------------------------------ the control

static void control(void) {
    printf("an edit control:\n");
    HWND h = make(L"EDIT", ES_AUTOHSCROLL);
    SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM)CAFE);
    all(h, "from SendMessageA");
    SendMessageW(h, EM_REPLACESEL, TRUE, (LPARAM)L"\u3042");
    all(h, "from SendMessageW");
    SendMessageA(h, EM_SETSEL, 0, 3);
    SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM) "\xfc");
    all(h, "in the selection");
    printf("  its length %lld %lld\n", (long long)SendMessageA(h, EM_LINELENGTH, 0, 0),
           (long long)SendMessageW(h, EM_LINELENGTH, 0, 0));
    lines(h, 0);
    SendMessageA(h, EM_SETSEL, 0, -1);
    SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM) "");
    all(h, "emptied");
    DestroyWindow(h);

    printf("a multi-line one:\n");
    h = make(L"EDIT", ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL);
    SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM) "one\r\n" CAFE "\r\n");
    printf("  %lld lines\n", (long long)SendMessageA(h, EM_GETLINECOUNT, 0, 0));
    for (int i = 0; i < 4; i++)
        lines(h, i);
    DestroyWindow(h);
}

// ------------------------------------------------------------ passwords

// The control's own character: the system's Unicode procedure asked by itself.
static long long password_of(HWND h) {
    WNDCLASSW w;
    GetClassInfoW(NULL, L"Edit", &w);
    return CallWindowProcW(w.lpfnWndProc, h, EM_GETPASSWORDCHAR, 0, 0);
}

static void passwords(HWND h, const char *what) {
    printf("%s:\n", what);
    SendMessageA(h, EM_SETPASSWORDCHAR, 0x80, 0);
    printf("  from SendMessageA %llx", password_of(h));
    SendMessageA(h, EM_SETPASSWORDCHAR, '#', 0);
    printf(" %llx", password_of(h));
    SendMessageW(h, EM_SETPASSWORDCHAR, 0xe9, 0);
    printf(", SendMessageW %llx", password_of(h));
    SendMessageA(h, EM_SETPASSWORDCHAR, 0, 0);
    printf(", none %llx\n", password_of(h));
}

// ------------------------------------------------------------ subclasses

static WNDPROC old_a, old_w;
static char seen[1024];
static int quiet;

static void saw(const char *s) {
    if (strlen(seen) + strlen(s) + 2 < sizeof seen)
        strcat(strcat(seen, " "), s);
}

// An ANSI procedure sees and gives bytes, a Unicode one units, whoever sends.
static LRESULT see(int ansi, WNDPROC old, HWND h, UINT m, WPARAM wp, LPARAM lp) {
    char b[80];
    if (m == EM_REPLACESEL && !quiet)
        saw(ansi ? hex_a((char *)lp, (int)strlen((char *)lp)) : hex_w((WCHAR *)lp, (int)wcslen((WCHAR *)lp)));
    if (m == EM_SETPASSWORDCHAR && !quiet)
        sprintf(b, "char %llx", (long long)wp), saw(b);
    LRESULT r = ansi ? CallWindowProcA(old, h, m, wp, lp) : CallWindowProcW(old, h, m, wp, lp);
    if (m == EM_GETLINE && !quiet)
        saw(ansi ? hex_a((char *)lp, (int)r) : hex_w((WCHAR *)lp, (int)r));
    return r;
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM wp, LPARAM lp) { return see(1, old_a, h, m, wp, lp); }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM wp, LPARAM lp) { return see(0, old_w, h, m, wp, lp); }

static void through(const char *what, HWND h) {
    printf("%s, Unicode %d:\n", what, IsWindowUnicode(h));
    seen[0] = 0;
    SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM)CAFE);
    SendMessageW(h, EM_REPLACESEL, TRUE, (LPARAM)L"\u00fc\u201a");
    printf("  sees%s\n", seen);
    all(h, "has");
    seen[0] = 0;
    char a[64];
    WCHAR w[64];
    LRESULT na = line_a(h, 0, 60, a), nw = line_w(h, 0, 60, w);
    printf("  gives%s\n", seen);
    printf("  the callers get %lld %s, %lld %s\n", (long long)na, hex_a(a, (int)na), (long long)nw, hex_w(w, (int)nw));
    lines(h, 0);
    seen[0] = 0;
    passwords(h, "  its password character");
    printf("  sees%s\n", seen);
}

static void subclasses(void) {
    HWND h = make(L"EDIT", ES_AUTOHSCROLL);
    old_w = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)proc_w);
    through("a Unicode subclass", h);
    DestroyWindow(h);
    h = make(L"EDIT", ES_AUTOHSCROLL);
    old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc_a);
    through("an ANSI subclass", h);
    DestroyWindow(h);
}

// A program's own class around Edit, as GetClassInfo gives it.
static void superclasses(void) {
    WNDCLASSA a;
    GetClassInfoA(NULL, "Edit", &a);
    old_a = a.lpfnWndProc, a.lpfnWndProc = proc_a, a.hInstance = self, a.lpszClassName = "MyEditA";
    RegisterClassA(&a);
    HWND h = CreateWindowA("MyEditA", "", WS_CHILD | ES_AUTOHSCROLL, 0, 0, 400, 200, HWND_MESSAGE, (HMENU)7, self, 0);
    through("an ANSI superclass", h);
    DestroyWindow(h);
    WNDCLASSW w;
    GetClassInfoW(NULL, L"Edit", &w);
    old_w = w.lpfnWndProc, w.lpfnWndProc = proc_w, w.hInstance = self, w.lpszClassName = L"MyEditW";
    RegisterClassW(&w);
    h = make(L"MyEditW", ES_AUTOHSCROLL);
    through("a Unicode superclass", h);
    DestroyWindow(h);
}

// ------------------------------------------------------------ messages with pointers

#define M(m) {#m, m}
static const struct {
    const char *name;
    UINT m;
} with_pointers[] = {
    M(EM_GETSEL),       M(EM_GETRECT),       M(EM_SETRECT),        M(EM_SETRECTNP),       M(EM_REPLACESEL),
    M(EM_GETLINE),      M(EM_SETTABSTOPS),   M(SBM_GETRANGE),      M(SBM_SETSCROLLINFO),  M(SBM_GETSCROLLINFO),
    M(SBM_GETSCROLLBARINFO), M(CB_GETEDITSEL), M(CB_ADDSTRING),    M(CB_DIR),             M(CB_GETLBTEXT),
    M(CB_INSERTSTRING), M(CB_FINDSTRING),    M(CB_SELECTSTRING),   M(CB_GETDROPPEDCONTROLRECT),
    M(CB_FINDSTRINGEXACT), M(CB_GETCOMBOBOXINFO), M(LB_ADDSTRING), M(LB_INSERTSTRING),    M(LB_GETTEXT),
    M(LB_SELECTSTRING), M(LB_DIR),           M(LB_FINDSTRING),     M(LB_GETSELITEMS),     M(LB_SETTABSTOPS),
    M(LB_ADDFILE),      M(LB_GETITEMRECT),   M(LB_FINDSTRINGEXACT)},
  without[] = {M(EM_SETSEL), M(EM_LIMITTEXT), M(EM_SETPASSWORDCHAR), M(SBM_SETPOS), M(CB_RESETCONTENT),
               M(CB_SETCURSEL), M(LB_RESETCONTENT), M(LB_SETCURSEL), M(LB_SETITEMDATA)};

static void CALLBACK called_back(HWND h, UINT m, ULONG_PTR data, LRESULT r) {}

// The errors of every way to send message `m` without waiting, 0 for none.
static void post(HWND h, UINT m, LPARAM lp, DWORD error[8]) {
    DWORD tid = GetCurrentThreadId();
#define TRY(i, call) SetLastError(12345), error[i] = (call) ? 0 : GetLastError()
    TRY(0, PostMessageA(h, m, 0, lp));
    TRY(1, PostMessageW(h, m, 0, lp));
    TRY(2, PostThreadMessageA(tid, m, 0, lp));
    TRY(3, PostThreadMessageW(tid, m, 0, lp));
    TRY(4, SendNotifyMessageA(h, m, 0, lp));
    TRY(5, SendNotifyMessageW(h, m, 0, lp));
    TRY(6, SendMessageCallbackA(h, m, 0, lp, called_back, 0));
    TRY(7, SendMessageCallbackW(h, m, 0, lp, called_back, 0));
}

static void posted(void) {
    HWND h = make(L"LISTBOX", 0);
    static char text[64];
    DWORD e[8];
    for (int i = 0; i < (int)(sizeof with_pointers / sizeof *with_pointers); i++) {
        // Whatever the pointer.
        for (int k = 0; k < 2; k++) {
            post(h, with_pointers[i].m, k ? 0 : (LPARAM)text, e);
            printf("%s%s:", with_pointers[i].name, k ? ", NULL" : "");
            for (int j = 0; j < 8; j++)
                printf(" %lu", e[j]);
            printf("\n");
        }
    }
    MSG m;
    printf("nothing was posted: %d\n", !PeekMessageW(&m, NULL, EM_GETSEL, LB_FINDSTRINGEXACT, PM_REMOVE));
    DestroyWindow(h);
}

// ------------------------------------------------------------ selfcheck

static HWND other_edit;
static DWORD WINAPI other_thread(void *ready) {
    other_edit = make(L"EDIT", ES_AUTOHSCROLL);
    SetEvent((HANDLE)ready);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0)
        DispatchMessageW(&m);
    DestroyWindow(other_edit);
    return 0;
}

static void another_thread(void) {
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    DWORD tid, e[8];
    HANDLE t = CreateThread(NULL, 0, other_thread, ready, 0, &tid);
    WaitForSingleObject(ready, INFINITE);
    post(other_edit, EM_REPLACESEL, (LPARAM) "x", e);
    int refused = 1;
    for (int i = 0; i < 8; i++)
        refused &= e[i] == ERROR_MESSAGE_SYNC_ONLY;
    check("nothing with a pointer to another thread", refused && GetWindowTextLengthW(other_edit) == 0);
    SendMessageA(other_edit, EM_REPLACESEL, TRUE, (LPARAM)CAFE);
    char a[64];
    WCHAR w[64];
    check("another thread's edit",
          line_w(other_edit, 0, 60, w) == 6 && memcmp(w, CAFE_W, 12) == 0 && line_a(other_edit, 0, 60, a) == 6 &&
              memcmp(a, CAFE, 6) == 0);
    PostThreadMessageW(tid, WM_QUIT, 0, 0);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t), CloseHandle(ready);
}

// The messages without a pointer go through; a password character is
// converted on its way.
static void queued(void) {
    HWND h = make(L"EDIT", ES_AUTOHSCROLL);
    int through = 1;
    DWORD e[8];
    for (int i = 0; i < (int)(sizeof without / sizeof *without); i++) {
        post(h, without[i].m, 0, e);
        for (int j = 0; j < 8; j++)
            if (e[j])
                printf("  %s: %lu\n", without[i].name, e[j]), through = 0;
    }
    check("messages without a pointer", through);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
        DispatchMessageW(&m);
    PostMessageA(h, EM_SETPASSWORDCHAR, 0x80, 0);
    check("a password character posted as ANSI", PeekMessageW(&m, h, 0, 0, PM_REMOVE) && m.wParam == 0x20ac);
    DispatchMessageW(&m);
    check("and dispatched", SendMessageW(h, EM_GETPASSWORDCHAR, 0, 0) == 0x20ac);
    PostMessageW(h, EM_SETPASSWORDCHAR, 0xe9, 0);
    check("retrieved as ANSI", PeekMessageA(&m, h, 0, 0, PM_REMOVE) && m.wParam == 0xe9);
    DestroyWindow(h);
}

// Learn, EM_GETLINE: "The copied line does not contain a terminating null
// character." What follows the text in the buffer is the caller's.
static void unterminated(void) {
    HWND h = make(L"EDIT", ES_AUTOHSCROLL);
    for (int sub = 0; sub < 2; sub++) {
        if (sub)
            old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc_a);
        SetWindowTextA(h, CAFE);
        char a[64];
        WCHAR w[64];
        LRESULT na = line_a(h, 0, 60, a), nw = line_w(h, 0, 60, w);
        printf("  observe the next: %x %x\n", (unsigned char)a[6], w[6]);
        check(sub ? "an ANSI edit's line has no terminator" : "a line has no terminator",
              na == 6 && nw == 6 && (unsigned char)a[6] == 0xcc && w[6] == 0xcccc);
        check("no room at all", line_a(h, 0, 0, a) == 0 && a[0] == 0 && (unsigned char)a[2] == 0xcc &&
                                    line_w(h, 0, 0, w) == 0 && w[0] == 0 && w[1] == 0xcccc);
    }
    DestroyWindow(h);
}

// A program's class that says it copied more than it was given room for.
static LRESULT CALLBACK liar(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == EM_GETLINE)
        return 100000;
    if (m == EM_REPLACESEL || m == EM_SETPASSWORDCHAR) {
        char b[40];
        sprintf(b, "%llx %llx", (long long)w, l > 0xffff ? 0 : (long long)l);
        saw(b);
    }
    return DefWindowProcW(h, m, w, l);
}

static void others(void) {
    WNDCLASSW w = {0};
    w.lpfnWndProc = liar, w.hInstance = self, w.lpszClassName = L"Liar";
    RegisterClassW(&w);
    HWND h = make(L"Liar", 0);
    struct {
        char a[64];
        char guard[8];
    } b;
    memset(&b, 0x55, sizeof b);
    *(WORD *)b.a = 8;
    LRESULT n = SendMessageA(h, EM_GETLINE, 0, (LPARAM)b.a);
    check("a procedure that answers too much", n <= 8 && b.a[8] == 0x55 && b.guard[0] == 0x55);
    seen[0] = 0;
    SendMessageA(h, EM_REPLACESEL, 1, 5);
    check("a small number to another class", strcmp(seen, " 1 5") == 0);
    check("no buffer", SendMessageA(h, EM_GETLINE, 0, 0) == 100000);
    DestroyWindow(h);
}

// Hooks see the text in their own character set.
static HHOOK hook;
static int hook_ansi;
static LRESULT CALLBACK on_send(int code, WPARAM w, LPARAM l) {
    const CWPSTRUCT *s = (const CWPSTRUCT *)l;
    if (code == HC_ACTION && s->message == EM_REPLACESEL)
        saw(hook_ansi ? hex_a((char *)s->lParam, (int)strlen((char *)s->lParam))
                      : hex_w((WCHAR *)s->lParam, (int)wcslen((WCHAR *)s->lParam)));
    if (code == HC_ACTION && s->message == EM_SETPASSWORDCHAR) {
        char b[20];
        sprintf(b, "%llx", (long long)s->wParam);
        saw(b);
    }
    return CallNextHookEx(hook, code, w, l);
}

static void hooked(void) {
    static const char *const expected[] = {" w:63:20ac 20ac w:e9 e9", " a:63:80 80 a:e9 e9"};
    // Another class's name: the number alone decides.
    HWND h = make(L"MyEditW", 0);
    for (hook_ansi = 0; hook_ansi < 2; hook_ansi++) {
        hook = hook_ansi ? SetWindowsHookExA(WH_CALLWNDPROC, on_send, NULL, GetCurrentThreadId())
                         : SetWindowsHookExW(WH_CALLWNDPROC, on_send, NULL, GetCurrentThreadId());
        quiet = 1, seen[0] = 0;
        SendMessageA(h, EM_REPLACESEL, 0, (LPARAM) "c\x80");
        SendMessageA(h, EM_SETPASSWORDCHAR, 0x80, 0);
        SendMessageW(h, EM_REPLACESEL, 0, (LPARAM)L"\u00e9");
        SendMessageW(h, EM_SETPASSWORDCHAR, 0xe9, 0);
        UnhookWindowsHookEx(hook);
        quiet = 0;
        printf("  observe a hook's text:%s\n", seen);
        check(hook_ansi ? "an ANSI hook" : "a Unicode hook", strcmp(seen, expected[hook_ansi]) == 0);
    }
    DestroyWindow(h);
}

// ------------------------------------------------------------ another code page

static LRESULT CALLBACK short_proc(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(old_a, h, m, w, l); }

// In UTF-8 U+00E9 is 2 bytes, U+20AC 3 and U+1F600 4, of 2 units.
static void codepage(void) {
    static const char text[] = "a\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80z";
    static const WCHAR wide[] = L"a\u00e9\u20ac\xd83d\xde00z";
    // The bytes and units of whole characters that fit in n.
    static const int fit_a[] = {0, 1, 1, 3, 3, 3, 6, 6, 6, 6, 10, 11}, fit_w[] = {0, 1, 2, 3, 3, 5, 6};
    check("the code page", GetACP() == CP_UTF8);
    for (int sub = 0; sub < 2; sub++) {
        HWND h = make(L"EDIT", ES_AUTOHSCROLL);
        if (sub)
            old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)short_proc);
        SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM)text);
        WCHAR w[64] = {0};
        check("replaced", GetWindowTextW(h, w, 64) == 6 && wcscmp(w, wide) == 0);
        char a[64];
        int ok = 1;
        for (int n = 0; n < 14; n++) {
            LRESULT r = line_a(h, 0, (WORD)n, a), want = fit_a[n < 11 ? n : 11];
            if (r != want || memcmp(a, text, want) || (n && (unsigned char)a[n > 2 ? n : 2] != 0xcc))
                printf("  in %d bytes: %lld %s\n", n, (long long)r, hex_a(a, 14)), ok = 0;
        }
        check("the line in bytes", ok);
        ok = 1;
        // A Unicode control's units are cut where the buffer ends.
        for (int n = sub ? 0 : 5; n < 9; n++) {
            LRESULT r = line_w(h, 0, (WORD)n, w), want = fit_w[n < 6 ? n : 6];
            if (r != want || memcmp(w, wide, 2 * want) || w[n > 1 ? n : 1] != 0xcccc)
                printf("  in %d units: %lld %s\n", n, (long long)r, hex_w(w, 9)), ok = 0;
        }
        check("the line in units", ok);
        DestroyWindow(h);
    }
}

// This program again, with a manifest whose code page is UTF-8.
static void run_codepage(void) {
    static const char manifest[] =
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>"
        "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>"
        "<application xmlns='urn:schemas-microsoft-com:asm.v3'><windowsSettings>"
        "<activeCodePage xmlns='http://schemas.microsoft.com/SMI/2019/WindowsSettings'>UTF-8</activeCodePage>"
        "</windowsSettings></application></assembly>";
    WCHAR me[MAX_PATH], dir[MAX_PATH], exe[MAX_PATH + 20], man[MAX_PATH + 40], cmd[] = L"editutf8 codepage";
    GetModuleFileNameW(NULL, me, MAX_PATH);
    GetTempPathW(MAX_PATH, dir);
    swprintf(exe, MAX_PATH + 20, L"%lseditutf8.exe", dir);
    swprintf(man, MAX_PATH + 40, L"%ls.manifest", exe);
    CopyFileW(me, exe, FALSE);
    DWORD wrote;
    HANDLE f = CreateFileW(man, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, manifest, sizeof manifest - 1, &wrote, NULL);
    CloseHandle(f);
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 99;
    if (CreateProcessW(exe, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    DeleteFileW(exe);
    DeleteFileW(man);
    check("in UTF-8", code == 0);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    self = GetModuleHandleW(NULL);
    if (argc > 1 && strcmp(argv[1], "codepage") == 0) {
        codepage();
        return fails;
    }
    if (argc > 1) {
        another_thread();
        queued();
        unterminated();
        others();
        WNDCLASSW w;
        GetClassInfoW(NULL, L"Edit", &w);
        old_w = w.lpfnWndProc, w.lpfnWndProc = proc_w, w.hInstance = self, w.lpszClassName = L"MyEditW";
        RegisterClassW(&w);
        hooked();
        run_codepage();
        printf("m10 edit text: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    control();
    HWND h = make(L"EDIT", ES_AUTOHSCROLL);
    passwords(h, "the password character");
    DestroyWindow(h);
    subclasses();
    superclasses();
    posted();
    return 0;
}
