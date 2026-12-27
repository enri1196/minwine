// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// M11: the enumeration functions of user32 call the program's procedure with
// exactly the arguments its type declares (WNDENUMPROC two, PROPENUMPROC
// three, PROPENUMPROCEX four). In 32-bit code the procedure pops its own
// arguments, so one too many leaves the function's stack pointer off after
// the first call: it then loses its place in the list. In 64-bit code the
// same mistake does no harm.
//
// Self-checking against documented Windows behaviour (the cases have
// `oracle = no`): it prints "FAIL <check>" for each check that does not hold
// and exits with the number of failures. Each list has several entries, since
// one call alone may look right. The order of a list is not checked. No
// address or handle is printed.
//
// With no argument, on message-only windows (no display needed):
//   props    EnumPropsW and A, EnumPropsExW and A: each name with its value
//   child    EnumChildWindows over children and grandchildren: each window
//            once, lParam unchanged, FALSE ends it at once
// With the argument `top-level`, on hidden top-level windows (these need a
// display):
//   thread   EnumThreadWindows
//   windows  EnumWindows

#define _WIN32_WINNT 0x0A00
#include <windows.h>

#define COUNT(a) (sizeof(a) / sizeof(a)[0])
#define COOKIE ((LPARAM)0x12345678)

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *name, BOOL ok) {
    if (!ok) {
        out("FAIL ");
        out(name);
        out("\r\n");
        failures++;
    }
}

// ---------------------------------------------------------- windows

static HWND wanted[8];
static int seen[8];
static int wanted_count, calls, stop_after;
static BOOL lparam_ok;

static BOOL CALLBACK window_proc(HWND h, LPARAM l) {
    calls++;
    lparam_ok = lparam_ok && l == COOKIE;
    for (int i = 0; i < wanted_count; i++) {
        seen[i] += wanted[i] == h;
    }
    return calls != stop_after;
}

static void start(int stop) {
    for (int i = 0; i < (int)COUNT(seen); i++) {
        seen[i] = 0;
    }
    calls = 0;
    stop_after = stop;
    lparam_ok = TRUE;
}

static BOOL each_once(void) {
    for (int i = 0; i < wanted_count; i++) {
        if (seen[i] != 1) {
            return FALSE;
        }
    }
    return lparam_ok;
}

static HWND window(DWORD style, HWND parent) {
    return CreateWindowExW(0, L"STATIC", L"", style, 0, 0, 10, 10, parent, 0, GetModuleHandleW(0), 0);
}

static void children(void) {
    HWND top = window(0, HWND_MESSAGE);
    check("child.parent", top != 0);
    wanted_count = 0;
    for (int i = 0; i < 4; i++) {
        wanted[wanted_count++] = window(WS_CHILD, top);
    }
    // Two of a child's own.
    HWND middle = wanted[1];
    wanted[wanted_count++] = window(WS_CHILD, middle);
    wanted[wanted_count++] = window(WS_CHILD, middle);
    for (int i = 0; i < wanted_count; i++) {
        check("child.create", wanted[i] != 0);
    }
    start(0);
    EnumChildWindows(top, window_proc, COOKIE);
    check("child.each_once", each_once());
    check("child.calls", calls == wanted_count);
    start(2);
    EnumChildWindows(top, window_proc, COOKIE);
    check("child.stop", calls == 2 && lparam_ok);
    check("child.destroy", DestroyWindow(top));
}

static void top_levels(void) {
    wanted_count = 0;
    for (int i = 0; i < 4; i++) {
        wanted[wanted_count++] = window(WS_POPUP, 0);
        check("thread.create", wanted[i] != 0);
    }
    start(0);
    check("thread.result", EnumThreadWindows(GetCurrentThreadId(), window_proc, COOKIE));
    check("thread.each_once", each_once());
    start(2);
    check("thread.stop", !EnumThreadWindows(GetCurrentThreadId(), window_proc, COOKIE) && calls == 2 && lparam_ok);
    start(0);
    check("windows.result", EnumWindows(window_proc, COOKIE));
    check("windows.each_once", each_once());
    start(2);
    check("windows.stop", !EnumWindows(window_proc, COOKIE) && calls == 2 && lparam_ok);
    for (int i = 0; i < wanted_count; i++) {
        check("thread.destroy", DestroyWindow(wanted[i]));
    }
}

// ---------------------------------------------------------- properties

static const WCHAR *const NAMES[] = {L"minwine-one", L"minwine-two", L"minwine-three", L"minwine-four"};
static const char *const NAMES_A[] = {"minwine-one", "minwine-two", "minwine-three", "minwine-four"};
static HWND owner;

static HANDLE value(int i) {
    return (HANDLE)(INT_PTR)(0x100 + i);
}

static void prop(HWND h, int i, HANDLE v) {
    calls++;
    if (i >= 0 && h == owner && v == value(i)) {
        seen[i]++;
    }
}

static int find_w(const WCHAR *name) {
    for (int i = 0; i < (int)COUNT(NAMES); i++) {
        if (lstrcmpW(name, NAMES[i]) == 0) {
            return i;
        }
    }
    return -1;
}

static int find_a(const char *name) {
    for (int i = 0; i < (int)COUNT(NAMES_A); i++) {
        if (lstrcmpA(name, NAMES_A[i]) == 0) {
            return i;
        }
    }
    return -1;
}

static BOOL CALLBACK prop_w(HWND h, LPCWSTR name, HANDLE v) {
    prop(h, find_w(name), v);
    return calls != stop_after;
}

static BOOL CALLBACK prop_a(HWND h, LPCSTR name, HANDLE v) {
    prop(h, find_a(name), v);
    return calls != stop_after;
}

static BOOL CALLBACK prop_ex_w(HWND h, LPWSTR name, HANDLE v, ULONG_PTR data) {
    lparam_ok = lparam_ok && data == (ULONG_PTR)COOKIE;
    prop(h, find_w(name), v);
    return calls != stop_after;
}

static BOOL CALLBACK prop_ex_a(HWND h, LPSTR name, HANDLE v, ULONG_PTR data) {
    lparam_ok = lparam_ok && data == (ULONG_PTR)COOKIE;
    prop(h, find_a(name), v);
    return calls != stop_after;
}

static void props(void) {
    owner = window(0, HWND_MESSAGE);
    check("props.window", owner != 0);
    for (int i = 0; i < (int)COUNT(NAMES); i++) {
        check("props.set", SetPropW(owner, NAMES[i], value(i)));
    }
    wanted_count = COUNT(NAMES);
    start(0);
    check("props.w", EnumPropsW(owner, prop_w) == TRUE && each_once() && calls == wanted_count);
    start(0);
    check("props.a", EnumPropsA(owner, prop_a) == TRUE && each_once() && calls == wanted_count);
    start(0);
    check("props.ex_w", EnumPropsExW(owner, prop_ex_w, COOKIE) == TRUE && each_once() && calls == wanted_count);
    start(0);
    check("props.ex_a", EnumPropsExA(owner, prop_ex_a, COOKIE) == TRUE && each_once() && calls == wanted_count);
    start(2);
    check("props.stop", EnumPropsW(owner, prop_w) == FALSE && calls == 2);
    for (int i = 0; i < (int)COUNT(NAMES); i++) {
        check("props.remove", RemovePropW(owner, NAMES[i]) == value(i));
    }
    check("props.destroy", DestroyWindow(owner));
}

void entry(void) {
    const WCHAR *line = GetCommandLineW();
    int n = lstrlenW(line);
    if (n > 9 && lstrcmpW(line + n - 9, L"top-level") == 0) {
        top_levels();
    } else {
        props();
        children();
    }
    ExitProcess(failures);
}
