// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: user32
//
// The strings of list box and combo box messages between ANSI and Unicode
// senders, windows, subclasses and superclasses: LB_ADDSTRING, LB_INSERTSTRING,
// LB_FINDSTRING, LB_FINDSTRINGEXACT, LB_SELECTSTRING, LB_GETTEXT,
// LB_GETTEXTLEN and their CB_* forms, through SendMessage, SendMessageTimeout,
// SendDlgItemMessage and CallWindowProc, from this thread and another one.
//
// Without an argument it prints a list box's answers, which Learn documents and
// Wine 11.23 gives alike (case m10_box_text, a golden). With `selfcheck` it
// checks the rest itself (case m10_box_text_selfcheck): a combo box answers as
// the list box does, line by line. Wine makes no combo box without a display,
// so that part has no golden; Wine on a display agrees. With `codepage` it is the
// copy of itself that `selfcheck` starts with a UTF-8 manifest. Windows are
// message-only ones or their children: no display is needed.
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

// A value that is no string: an address of no memory. The 32-bit build has its low
// half.
#define VALUE ((LPARAM)0x7ffe12345678)

static HINSTANCE self;
static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// A line of a box's answers: printed, or kept in `kept` to be compared.
static char *kept;

static void out(const char *format, ...) {
    va_list args;
    va_start(args, format);
    if (kept)
        kept += vsprintf(kept, format, args);
    else
        vprintf(format, args);
    va_end(args);
}

// The bytes or units of a string.
static const char *hex_a(const char *s) {
    static char b[4][512];
    static int k;
    char *d = b[k++ & 3];
    int n = sprintf(d, "a");
    for (; *s && n < 500; s++)
        n += sprintf(d + n, ":%02x", (unsigned char)*s);
    return d;
}

static const char *hex_w(const WCHAR *s) {
    static char b[4][512];
    static int k;
    char *d = b[k++ & 3];
    int n = sprintf(d, "w");
    for (; *s && n < 500; s++)
        n += sprintf(d + n, ":%x", *s);
    return d;
}

// The messages of one kind of box.
struct box {
    const char *name;
    const WCHAR *class;
    DWORD style, owner_draw, has_strings;
    UINT add, insert, find, exact, select, text, length, data, current;
};

static const struct box list = {"list",          L"LISTBOX",       0,
                                LBS_OWNERDRAWFIXED, LBS_HASSTRINGS, LB_ADDSTRING,
                                LB_INSERTSTRING, LB_FINDSTRING,    LB_FINDSTRINGEXACT,
                                LB_SELECTSTRING, LB_GETTEXT,       LB_GETTEXTLEN,
                                LB_GETITEMDATA,  LB_GETCURSEL};
static const struct box combo = {"combo",         L"COMBOBOX",      CBS_DROPDOWNLIST,
                                 CBS_OWNERDRAWFIXED, CBS_HASSTRINGS, CB_ADDSTRING,
                                 CB_INSERTSTRING, CB_FINDSTRING,    CB_FINDSTRINGEXACT,
                                 CB_SELECTSTRING, CB_GETLBTEXT,     CB_GETLBTEXTLEN,
                                 CB_GETITEMDATA,  CB_GETCURSEL};

static HWND make(const WCHAR *class, DWORD style) {
    return CreateWindowExW(0, class, L"", WS_CHILD | style, 0, 0, 200, 100, HWND_MESSAGE, (HMENU)7, self, 0);
}

typedef LRESULT(WINAPI *send_fn)(HWND, UINT, WPARAM, LPARAM);

// An item as both kinds of sender read it, and what follows an ANSI caller's
// text in its buffer.
static void show(const struct box *b, HWND h, int i) {
    WCHAR w[64];
    char a[64];
    memset(w, 0xcc, sizeof w);
    memset(a, 0xcc, sizeof a);
    LRESULT nw = SendMessageW(h, b->text, i, (LPARAM)w), na = SendMessageA(h, b->text, i, (LPARAM)a);
    out("  item %d: %lld %s | %lld %s", i, (long long)nw, hex_w(w), (long long)na, hex_a(a));
    out(" | the lengths %lld %lld | the next byte %02x\n", (long long)SendMessageW(h, b->length, i, 0),
           (long long)SendMessageA(h, b->length, i, 0), (unsigned char)a[strlen(a) + 1]);
}

// caf\xe9 \x80: U+00E9 and U+20AC in code page 1252.
#define CAFE "caf\xe9 \x80"
#define CAFE_W L"caf\u00e9 \u20ac"

// A Unicode box and an ANSI sender.
static void ansi_sender(const struct box *b) {
    out("%s, SendMessageA:\n", b->name);
    HWND h = make(b->class, b->style);
    out("  add %lld %lld\n", (long long)SendMessageA(h, b->add, 0, (LPARAM) "pear"),
           (long long)SendMessageA(h, b->add, 0, (LPARAM)CAFE));
    out("  insert %lld %lld\n", (long long)SendMessageA(h, b->insert, 0, (LPARAM) "apple"),
           (long long)SendMessageA(h, b->insert, -1, (LPARAM) ""));
    // U+3042 is not in the code page.
    out("  add a Unicode one %lld\n", (long long)SendMessageW(h, b->add, 0, (LPARAM)L"\u3042x\u00e9"));
    for (int i = 0; i < 5; i++)
        show(b, h, i);
    out("  find %lld %lld %lld\n", (long long)SendMessageA(h, b->find, -1, (LPARAM) "CAF\xc9"),
           (long long)SendMessageA(h, b->find, -1, (LPARAM) "pe"),
           (long long)SendMessageA(h, b->find, -1, (LPARAM) "zz"));
    out("  find exactly %lld %lld\n", (long long)SendMessageA(h, b->exact, -1, (LPARAM) "PEAR"),
           (long long)SendMessageA(h, b->exact, -1, (LPARAM) "pe"));
    LRESULT chosen = SendMessageA(h, b->select, -1, (LPARAM) "caf");
    out("  select %lld, the selection %lld", (long long)chosen, (long long)SendMessageA(h, b->current, 0, 0));
    out(", another %lld\n", (long long)SendMessageA(h, b->select, -1, (LPARAM) "zz"));
    char a[8] = "keep";
    out("  no such item %lld %lld %s\n", (long long)SendMessageA(h, b->text, 99, (LPARAM)a),
           (long long)SendMessageA(h, b->length, 99, 0), a);
    // A long string.
    static char big[5001], back[5002];
    for (int i = 0; i < 5000; i++)
        big[i] = (char)(i % 7 == 0 ? 0xe9 : 'a' + i % 26);
    LRESULT at = SendMessageA(h, b->add, 0, (LPARAM)big);
    LRESULT n = SendMessageA(h, b->text, at, (LPARAM)back);
    out("  5000 characters: %lld %lld %d\n", (long long)n, (long long)SendMessageA(h, b->length, at, 0),
           strcmp(big, back) == 0);
    DestroyWindow(h);
}

// An owner-drawn box without strings keeps the caller's value; with them it
// is a string again.
static void owner_drawn(const struct box *b) {
    static const char text[] = "a value";
    out("%s, owner-drawn:\n", b->name);
    HWND h = make(b->class, b->style | b->owner_draw);
    LRESULT i = SendMessageA(h, b->add, 0, (LPARAM)text), j = SendMessageA(h, b->insert, 0, VALUE);
    out("  no strings: %lld %lld, the values %d %d\n", (long long)i, (long long)j,
           SendMessageA(h, b->data, 1, 0) == (LRESULT)text, SendMessageA(h, b->data, 0, 0) == VALUE);
    LONGLONG v[2] = {0, 0x1122334455667788};
    // A value is 8 bytes; the 32-bit build's 4 are printed as those 8.
    const int scale = 8 / sizeof(LRESULT);
    LRESULT n = scale * SendMessageA(h, b->text, 1, (LPARAM)v);
    out("  its text %lld: the value %d, nothing after it %d, the length %lld\n", (long long)n,
           v[0] == (LONGLONG)text, v[1] == 0x1122334455667788, (long long)(scale * SendMessageA(h, b->length, 1, 0)));
    out("  the value found: %lld\n", (long long)SendMessageA(h, b->exact, -1, (LPARAM)text));
    DestroyWindow(h);
    h = make(b->class, b->style | b->owner_draw | b->has_strings);
    out("  with strings: %lld\n", (long long)SendMessageA(h, b->add, 0, (LPARAM)CAFE));
    show(b, h, 0);
    DestroyWindow(h);
}

// ------------------------------------------------------------ subclasses

static WNDPROC old_a, old_w;
static const struct box *seen_box;
static char seen[1024];
static int quiet;

static void saw(const char *s) {
    if (strlen(seen) + strlen(s) + 2 < sizeof seen)
        strcat(strcat(seen, " "), s);
}

// An ANSI procedure sees and gives bytes, a Unicode one units, whoever sends.
static LRESULT see(int ansi, WNDPROC old, HWND h, UINT m, WPARAM wp, LPARAM lp) {
    const struct box *b = seen_box;
    int in = b && (m == b->add || m == b->insert || m == b->find || m == b->exact || m == b->select);
    if (in && !quiet)
        saw(ansi ? hex_a((const char *)lp) : hex_w((const WCHAR *)lp));
    LRESULT r = ansi ? CallWindowProcA(old, h, m, wp, lp) : CallWindowProcW(old, h, m, wp, lp);
    if (b && m == b->text && r >= 0 && !quiet)
        saw(ansi ? hex_a((const char *)lp) : hex_w((const WCHAR *)lp));
    return r;
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM wp, LPARAM lp) { return see(1, old_a, h, m, wp, lp); }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM wp, LPARAM lp) { return see(0, old_w, h, m, wp, lp); }

static void through(const char *what, const struct box *b, HWND h) {
    WCHAR w[32];
    char a[32];
    out("%s, %s, Unicode %d:\n", b->name, what, IsWindowUnicode(h));
    seen_box = b;
    seen[0] = 0;
    SendMessageA(h, b->add, 0, (LPARAM)CAFE);
    SendMessageW(h, b->add, 0, (LPARAM)L"\u00e9t\u00e9");
    SendMessageA(h, b->find, -1, (LPARAM) "\xe9t");
    SendMessageW(h, b->exact, -1, (LPARAM)CAFE_W);
    out("  sees%s\n", seen);
    seen[0] = 0;
    LRESULT na = SendMessageA(h, b->text, 1, (LPARAM)a), nw = SendMessageW(h, b->text, 0, (LPARAM)w);
    out("  gives%s\n", seen);
    out("  the callers get %lld %s, %lld %s\n", (long long)na, hex_a(a), (long long)nw, hex_w(w));
    out("  the lengths %lld %lld\n", (long long)SendMessageA(h, b->length, 1, 0),
           (long long)SendMessageW(h, b->length, 0, 0));
    out("  found %lld %lld\n", (long long)SendMessageA(h, b->exact, -1, (LPARAM)CAFE),
           (long long)SendMessageW(h, b->find, -1, (LPARAM)L"\u00e9"));
    seen_box = NULL;
}

static void subclasses(const struct box *b) {
    HWND h = make(b->class, b->style);
    old_w = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)proc_w);
    through("a Unicode subclass", b, h);
    DestroyWindow(h);
    h = make(b->class, b->style);
    old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc_a);
    through("an ANSI subclass", b, h);
    // The procedure called by itself.
    seen_box = NULL;
    LRESULT i = CallWindowProcA(old_a, h, b->add, 0, (LPARAM)CAFE);
    out("  CallWindowProcA %lld\n", (long long)i);
    show(b, h, (int)i);
    // An owner-drawn box without strings: the value through both conversions.
    DestroyWindow(h);
    h = make(b->class, b->style | b->owner_draw);
    old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc_a);
    i = SendMessageW(h, b->add, 0, VALUE);
    out("  no strings: %d\n", SendMessageW(h, b->data, i, 0) == VALUE);
    DestroyWindow(h);
}

// A program's own class around the system's: its name is not the box's. The
// procedure is the one a box of the system's gives an ANSI or Unicode caller.
static void superclasses(const struct box *b) {
    HWND box = make(b->class, b->style);
    old_a = (WNDPROC)GetWindowLongPtrA(box, GWLP_WNDPROC);
    old_w = (WNDPROC)GetWindowLongPtrW(box, GWLP_WNDPROC);
    int extra = (int)GetClassLongPtrW(box, GCL_CBWNDEXTRA);
    WNDCLASSA a = {.lpfnWndProc = proc_a, .cbWndExtra = extra, .hInstance = self};
    a.lpszClassName = b == &list ? "MyListA" : "MyComboA";
    RegisterClassA(&a);
    HWND h = make(b == &list ? L"MyListA" : L"MyComboA", b->style);
    through("an ANSI superclass", b, h);
    DestroyWindow(h);
    WNDCLASSW w = {.lpfnWndProc = proc_w, .cbWndExtra = extra, .hInstance = self};
    w.lpszClassName = b == &list ? L"MyListW" : L"MyComboW";
    RegisterClassW(&w);
    h = make(w.lpszClassName, b->style);
    through("a Unicode superclass", b, h);
    DestroyWindow(h);
    DestroyWindow(box);
}

// ------------------------------------------------------------ other senders

static DWORD WINAPI other_thread(void *arg) {
    HWND *h = arg;
    *h = CreateWindowExW(0, L"LISTBOX", L"", WS_POPUP, 0, 0, 200, 100, HWND_MESSAGE, 0, self, 0);
    SetEvent((HANDLE)h[1]);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0)
        DispatchMessageW(&m);
    DestroyWindow(*h);
    return 0;
}

static void senders(void) {
    HWND h = make(L"LISTBOX", 0);
    DWORD_PTR r = 99;
    LRESULT ok = SendMessageTimeoutA(h, LB_ADDSTRING, 0, (LPARAM)CAFE, SMTO_NORMAL, 5000, &r);
    out("SendMessageTimeoutA: %lld %lld\n", (long long)ok, (long long)r);
    show(&list, h, 0);
    DestroyWindow(h);

    HWND other[2] = {0, (HWND)CreateEventW(NULL, FALSE, FALSE, NULL)};
    DWORD tid;
    HANDLE t = CreateThread(NULL, 0, other_thread, other, 0, &tid);
    WaitForSingleObject((HANDLE)other[1], INFINITE);
    out("another thread's list: %lld\n", (long long)SendMessageA(other[0], LB_ADDSTRING, 0, (LPARAM)CAFE));
    show(&list, other[0], 0);
    PostThreadMessageW(tid, WM_QUIT, 0, 0);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

// ------------------------------------------------------------ selfcheck

static LPARAM foreign_lparam;
static LRESULT CALLBACK foreign_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == LB_ADDSTRING) {
        foreign_lparam = l;
        if (l > 0xffff)
            saw(hex_w((const WCHAR *)l));
        return 3;
    }
    return DefWindowProcW(h, m, w, l);
}

// All of a box's answers.
static void answers(const struct box *b) {
    ansi_sender(b);
    owner_drawn(b);
    subclasses(b);
    superclasses(b);
}

// The combo box's lines are the list box's, but for its name.
static void combo_as_list(void) {
    static char l[16384], c[16384];
    kept = l;
    answers(&list);
    kept = c;
    answers(&combo);
    kept = NULL;
    int same = 1;
    char *p = l, *q = c;
    while (same && *p && *q) {
        char *pe = strchr(p, '\n'), *qe = strchr(q, '\n');
        *pe = *qe = 0;
        const char *x = strncmp(p, "list,", 5) ? p : p + 5, *y = strncmp(q, "combo,", 6) ? q : q + 6;
        same = strcmp(x, y) == 0;
        if (!same)
            printf("  the list: %s\n  the combo: %s\n", p, q);
        p = pe + 1, q = qe + 1;
    }
    check("a combo box answers as a list box", same && *l && !*p && !*q);
}

// A drop-down's edit shows the string selected by an ANSI one.
static void combo_edit(void) {
    HWND h = make(L"COMBOBOX", CBS_DROPDOWN);
    SendMessageA(h, CB_ADDSTRING, 0, (LPARAM) "one");
    SendMessageA(h, CB_ADDSTRING, 0, (LPARAM)CAFE);
    WCHAR w[32] = {0};
    char a[32] = {0};
    check("selected in a drop-down", SendMessageA(h, CB_SELECTSTRING, -1, (LPARAM) "caf") == 1);
    GetWindowTextW(h, w, 32);
    GetWindowTextA(h, a, 32);
    check("the edit's text", wcscmp(w, CAFE_W) == 0 && strcmp(a, CAFE) == 0);
    DestroyWindow(h);
}

static void dialog_item(void) {
    WNDCLASSW wc = {.lpfnWndProc = DefWindowProcW, .hInstance = self, .lpszClassName = L"BoxParent"};
    RegisterClassW(&wc);
    HWND parent = CreateWindowExW(0, L"BoxParent", L"", WS_POPUP, 0, 0, 300, 200, HWND_MESSAGE, 0, self, 0);
    HWND h = CreateWindowExW(0, L"LISTBOX", L"", WS_CHILD, 0, 0, 200, 100, parent, (HMENU)7, self, 0);
    WCHAR w[32] = {0};
    char a[32] = {0};
    check("SendDlgItemMessageA adds", SendDlgItemMessageA(parent, 7, LB_ADDSTRING, 0, (LPARAM)CAFE) == 0 &&
                                          SendMessageW(h, LB_GETTEXT, 0, (LPARAM)w) == 6 && wcscmp(w, CAFE_W) == 0);
    check("SendDlgItemMessageA reads",
          SendDlgItemMessageA(parent, 7, LB_GETTEXT, 0, (LPARAM)a) == 6 && strcmp(a, CAFE) == 0);
    DestroyWindow(parent);
}

// A bad address: an exception for the caller or an error, and the box as it
// was.
static int survives(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    LRESULT r = 0;
    int raised = 0;
#ifdef __i386__
    struct frame32 f;
    if (GUARD32(f))
        r = SendMessageA(h, m, wp, lp);
    else
        raised = 1;
    unguard32(&f);
#else
    __try {
        r = SendMessageA(h, m, wp, lp);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        raised = 1;
    }
#endif
    printf("  observe message %x: %s %lld\n", m, raised ? "an exception" : "returned", (long long)r);
    return raised || r <= 0;
}

static void bad_pointers(const struct box *b) {
    HWND h = make(b->class, b->style);
    SendMessageA(h, b->add, 0, (LPARAM) "x");
    char *page = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    check("a string at a bad address", survives(h, b->add, 0, (LPARAM)page));
    check("a string at a small one", survives(h, b->add, 0, 0x10));
    check("a buffer at a bad address", survives(h, b->text, 0, (LPARAM)page));
    char a[4] = {0};
    check("the box goes on", SendMessageA(h, b->text, 0, (LPARAM)a) == 1 && strcmp(a, "x") == 0);
    DestroyWindow(h);
}

static void run_codepage(void);

static void selfcheck(void) {
    combo_as_list();
    combo_edit();
    dialog_item();
    bad_pointers(&list);
    bad_pointers(&combo);
    WNDCLASSW w = {0};
    w.lpfnWndProc = foreign_proc, w.hInstance = self, w.lpszClassName = L"Foreign";
    RegisterClassW(&w);
    HWND h = make(L"Foreign", 0);
    seen[0] = 0;
    LRESULT r = SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)CAFE);
    printf("observe another class: %lld%s\n", (long long)r, seen);
    SendMessageA(h, LB_ADDSTRING, 0, 5);
    check("a small number to another class", foreign_lparam == 5);
    DestroyWindow(h);
    run_codepage();
}

// ------------------------------------------------------------ another code page

// In UTF-8 the lengths differ: U+00E9 is 2 bytes, U+20AC 3.
static void codepage(void) {
    static const char text[] = "caf\xc3\xa9 \xe2\x82\xac";
    check("the code page", GetACP() == CP_UTF8);
    const struct box *boxes[] = {&list, &combo};
    for (int k = 0; k < 2; k++) {
        const struct box *b = boxes[k];
        for (int sub = 0; sub < 2; sub++) {
            HWND h = make(b->class, b->style);
            if (sub)
                old_a = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)proc_a);
            WCHAR w[32] = {0};
            char a[32];
            memset(a, 0xcc, sizeof a);
            check("add", SendMessageA(h, b->add, 0, (LPARAM)text) == 0);
            LRESULT n = SendMessageA(h, b->length, 0, 0);
            printf("  observe the ANSI length %lld\n", (long long)n);
            // Learn: "always at least as large as the actual length".
            check("the ANSI length", n >= (LRESULT)strlen(text));
            check("the ANSI text", SendMessageA(h, b->text, 0, (LPARAM)a) == (LRESULT)strlen(text) &&
                                       strcmp(a, text) == 0 && (unsigned char)a[sizeof text] == 0xcc);
            check("the Unicode text", SendMessageW(h, b->text, 0, (LPARAM)w) == 6 && wcscmp(w, CAFE_W) == 0);
            n = SendMessageW(h, b->length, 0, 0);
            printf("  observe the Unicode length %lld\n", (long long)n);
            check("the Unicode length", n >= 6);
            check("found", SendMessageA(h, b->exact, -1, (LPARAM)text) == 0);
            DestroyWindow(h);
        }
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
    WCHAR me[MAX_PATH], dir[MAX_PATH], exe[MAX_PATH + 20], man[MAX_PATH + 40], cmd[] = L"boxutf8 codepage";
    GetModuleFileNameW(NULL, me, MAX_PATH);
    GetTempPathW(MAX_PATH, dir);
    swprintf(exe, MAX_PATH + 20, L"%lsboxutf8.exe", dir);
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
    if (argc > 1) {
        if (strcmp(argv[1], "codepage") == 0)
            codepage();
        else
            selfcheck();
        if (strcmp(argv[1], "selfcheck") == 0)
            printf("m10 box text: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    answers(&list);
    senders();
    return 0;
}
