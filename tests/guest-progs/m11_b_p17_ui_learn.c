// level: crt
// link: shlwapi user32 ole32 uuid advapi32
//
// M11, D1324: shlwapi's dialogs (SHMessageBoxCheck, ShellMessageBox) and
// window functions, and the parts of its other small ones that Wine answers
// differently, by Learn's pages; minwine's inferred answers are marked
// "inferred" at their check. Self-checking (D49).
// Native run 52106714478 confirmed the checks up to "guid-a", where the
// program hung on Windows (D1418). A comment names the later run and the line of its output
// (docs/m11-evidence/typed) that an answer comes from.
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include "m11_b_p17.h"

// Not below LowRegistry, as Learn has it (C45 probe6, "a box not to show").
#define SUPPRESSED L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\DontShowMeThisDialogAgain"
#define NAME L"{6D0E9C1A-0017-4D0B-9E55-3B1F0C5A1717}"
#define NAME_A "{6D0E9C1A-0017-4D0B-9E55-3B1F0C5A1717}"

/// What the other thread does to the next dialog of a title, and what it saw.
static struct {
    const WCHAR *title; // NULL for any
    WCHAR shown[60];
    WCHAR text[200];
    int button;
    BOOL tick, seen, has_check, task;
} plan;

static void look(HWND child) {
    WCHAR class[32], text[200];
    GetClassNameW(child, class, 32);
    GetWindowTextW(child, text, 200);
    if (!lstrcmpiW(class, L"DirectUIHWND")) plan.task = TRUE;
    if (!lstrcmpiW(class, L"Static") && text[0]) lstrcpyW(plan.text, text);
    if (!lstrcmpiW(class, L"Button") && (GetWindowLongW(child, GWL_STYLE) & BS_TYPEMASK) == BS_AUTOCHECKBOX) {
        plan.has_check = TRUE;
        if (plan.tick) SendMessageW(child, BM_CLICK, 0, 0);
    }
}

/// A dialog of this program, whatever its title.
static BOOL CALLBACK mine(HWND w, LPARAM found) {
    DWORD pid;
    WCHAR class[32];
    GetWindowThreadProcessId(w, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(w) || !GetClassNameW(w, class, 32) || lstrcmpW(class, L"#32770")) return TRUE;
    *(HWND *)found = w;
    return FALSE;
}

static DWORD WINAPI press(void *p) {
    (void)p;
    for (int i = 0; i < 400; i++, Sleep(25)) {
        HWND box = NULL;
        if (plan.title) box = FindWindowW(L"#32770", plan.title);
        else EnumWindows(mine, (LPARAM)&box);
        if (!box || !IsWindowVisible(box)) continue;
        plan.seen = TRUE;
        GetWindowTextW(box, plan.shown, 60);
        for (HWND c = GetWindow(box, GW_CHILD); c; c = GetWindow(c, GW_HWNDNEXT)) look(c);
        // Windows shows a task dialog, whose parts are no windows: TDM_CLICK_VERIFICATION and
        // TDM_CLICK_BUTTON.
        if (plan.task && plan.tick) PostMessageW(box, WM_USER + 113, TRUE, 0);
        if (plan.task && plan.button) PostMessageW(box, WM_USER + 102, plan.button, 0);
        else PostMessageW(box, plan.button ? WM_COMMAND : WM_CLOSE, plan.button, 0);
        return 0;
    }
    return 1;
}

/// Whether the box says this. Of a task dialog it cannot be seen.
static BOOL says(const WCHAR *text) {
    return plan.seen && (plan.task || same_w(plan.text, text));
}

static HANDLE next(const WCHAR *title, int button, BOOL tick) {
    memset(&plan, 0, sizeof plan);
    plan.title = title;
    plan.button = button;
    plan.tick = tick;
    return CreateThread(NULL, 0, press, NULL, 0, NULL);
}

static void end(HANDLE t) {
    WaitForSingleObject(t, 20000);
    CloseHandle(t);
}

static void boxes(void) {
    HKEY k;
    HANDLE t;
    int r;
    RegDeleteKeyValueW(HKEY_CURRENT_USER, SUPPRESSED, NAME);
    t = next(L"P17 seeds", IDYES, FALSE);
    r = SHMessageBoxCheckW(NULL, L"Sow the seeds?", L"P17 seeds", MB_YESNO | MB_ICONQUESTION, IDNO, NAME);
    end(t);
    check("check-yes", r == IDYES && says(L"Sow the seeds?") && (plan.task || plan.has_check));
    t = next(L"P17 seeds", 0, FALSE);
    r = SHMessageBoxCheckW(NULL, L"Sow the seeds?", L"P17 seeds", MB_OK, IDOK, NAME);
    end(t);
    // Closing it is Cancel, or OK where that is the only button (C47 probe8, "ok: 1").
    check("check-closed", r == IDOK && plan.seen);
    t = next(L"P17 seeds", 0, FALSE);
    r = SHMessageBoxCheckW(NULL, L"Sow the seeds?", L"P17 seeds", MB_YESNOCANCEL, IDOK, NAME);
    end(t);
    check("check-closed-cancel", r == IDCANCEL && plan.seen);
    // An icon that is none does not show ("another icon: 2").
    t = next(L"P17 seeds", 0, FALSE);
    r = SHMessageBoxCheckW(NULL, L"Sow the seeds?", L"P17 seeds", MB_OKCANCEL | 0x50, IDOK, NAME);
    end(t);
    check("check-icon", r == IDCANCEL && plan.seen);
    // Without a title the program's name (C45 probe6, "a checked box without a title"), not
    // Learn's "Error!".
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    t = next(PathFindFileNameW(self), IDCANCEL, TRUE);
    r = SHMessageBoxCheckA(NULL, "Water them?", NULL, MB_OKCANCEL, IDOK, NAME_A);
    end(t);
    check("check-ticked", r == IDCANCEL && says(L"Water them?"));
    check("check-stored", !RegOpenKeyExW(HKEY_CURRENT_USER, SUPPRESSED, 0, KEY_READ, &k)
        && !RegQueryValueExW(k, NAME, NULL, NULL, NULL, NULL) && !RegCloseKey(k));
    // "Simply returns the default value", whichever button was clicked.
    check("check-default", SHMessageBoxCheckW(NULL, L"Water them?", L"P17 none", MB_OKCANCEL, 1717, NAME) == 1717);
    RegDeleteKeyValueW(HKEY_CURRENT_USER, SUPPRESSED, NAME);
    // An empty title is none (C48 probe9, "an empty title").
    t = next(PathFindFileNameW(self), IDOK, FALSE);
    r = SHMessageBoxCheckW(NULL, L"Water them?", L"", MB_OK, 5, NAME);
    end(t);
    check("check-no-title", r == IDOK && plan.seen);
    // No text is an empty one (C45 probe6, "a checked box without a text").
    t = next(L"P17 none", IDOK, FALSE);
    r = SHMessageBoxCheckW(NULL, NULL, L"P17 none", MB_OK, 5, NAME);
    end(t);
    check("check-no-text", r == IDOK && plan.seen);
    // Of the types that Learn does not list too (C46 probe7, "retry and cancel").
    t = next(L"P17 types", IDCANCEL, FALSE);
    r = SHMessageBoxCheckW(NULL, L"x", L"P17 types", MB_RETRYCANCEL, 5, NAME);
    end(t);
    check("check-type", r == IDCANCEL && plan.seen);
    // But of a type that is none ("seven: 0 (error 87)").
    SetLastError(0);
    check("check-no-type", SHMessageBoxCheckW(NULL, L"x", L"P17 types", 7, 5, NAME) == 0 && GetLastError() == ERROR_INVALID_PARAMETER);

    typedef int(__cdecl * box_w)(HINSTANCE, HWND, LPCWSTR, LPCWSTR, UINT, ...);
    typedef int(__cdecl * box_a)(HINSTANCE, HWND, LPCSTR, LPCSTR, UINT, ...);
    box_w bw = (box_w)(void *)proc_of("shlwapi.dll", "ShellMessageBoxW");
    box_a ba = (box_a)(void *)proc_of("shlwapi.dll", "ShellMessageBoxA");
    t = next(L"P17 basket", IDNO, FALSE);
    r = bw(NULL, NULL, L"%1!d! pears and %2", L"P17 basket", MB_YESNO, 17, L"plums");
    end(t);
    check("shell-box", r == IDNO && says(L"17 pears and plums"));
    t = next(L"P17 basket", IDYES, FALSE);
    r = ba(NULL, NULL, "%2 before %1", "P17 basket", MB_YESNO, "lunch", "breakfast");
    end(t);
    check("shell-box-a", r == IDYES && says(L"breakfast before lunch"));
    HWND owner = CreateWindowW(L"Static", L"P17 owner", WS_OVERLAPPEDWINDOW, 0, 0, 80, 80, NULL, NULL, NULL, NULL);
    t = next(NULL, IDNO, FALSE);
    r = bw(NULL, owner, L"By the owner's name", NULL, MB_YESNO);
    end(t);
    // The program's name, and not the owner's as Learn has it (C47 probe8, "of an owner"), also for
    // an empty title and a string that is none ("of an owner, a string that is none").
    check("shell-box-owner", r == IDNO && same_w(plan.shown, PathFindFileNameW(self)));
    t = next(NULL, IDNO, FALSE);
    r = bw(NULL, owner, L"By the program's name", MAKEINTRESOURCEW(77), MB_YESNO);
    end(t);
    check("shell-box-no-title", r == IDNO && same_w(plan.shown, PathFindFileNameW(self)));
    // A string that the module does not have is an empty text (C45 probe6, "a box of a string
    // that is none").
    t = next(L"P17 resource", IDNO, FALSE);
    r = bw(GetModuleHandleW(NULL), NULL, MAKEINTRESOURCEW(17), L"P17 resource", MB_YESNO);
    end(t);
    check("shell-box-resource", r == IDNO && plan.seen);

    HWND child = CreateWindowW(L"Static", L"in", WS_CHILD, 0, 0, 9, 9, owner, NULL, NULL, NULL);
    HWND deep = CreateWindowW(L"Static", L"in", WS_CHILD, 0, 0, 9, 9, child, NULL, NULL, NULL);
    FN("shlwapi.dll", HRESULT, SHIsChildOrSelf, HWND, HWND);
    check("child", pSHIsChildOrSelf(owner, owner) == S_OK && pSHIsChildOrSelf(owner, child) == S_OK
        && pSHIsChildOrSelf(owner, deep) == S_OK && pSHIsChildOrSelf(child, owner) == S_FALSE);
    // Not a success without an effect.
    CoInitialize(NULL);
    HWND edit = CreateWindowW(L"Edit", L"", WS_CHILD, 0, 0, 9, 9, owner, NULL, NULL, NULL);
    printf("observe: SHAutoComplete %s\n", SHAutoComplete(edit, SHACF_FILESYS_ONLY) == S_OK ? "works" : "fails");
    CoUninitialize();
    DestroyWindow(owner);
}

static int got;
static LRESULT CALLBACK top(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == RegisterWindowMessageW(L"p17-broadcast") && w == 17 && l == -17) got++;
    return DefWindowProcW(h, m, w, l);
}

static void broadcast(void) {
    WNDCLASSW c = { .lpfnWndProc = top, .lpszClassName = L"p17-top" };
    RegisterClassW(&c);
    HWND h = CreateWindowW(L"p17-top", L"", WS_OVERLAPPEDWINDOW, 0, 0, 9, 9, NULL, NULL, NULL, NULL);
    UINT m = RegisterWindowMessageW(L"p17-broadcast");
    SHSendMessageBroadcastW(m, 17, -17);
    SHSendMessageBroadcastA(m, 17, -17);
    check("broadcast", got == 2);
    HMODULE dll = GetModuleHandleA("shlwapi.dll");
    check("ordinals", GetProcAddress(dll, (LPCSTR)432) == GetProcAddress(dll, "SHSendMessageBroadcastA")
        && GetProcAddress(dll, (LPCSTR)433) == GetProcAddress(dll, "SHSendMessageBroadcastW") && GetProcAddress(dll, (LPCSTR)219));
    DestroyWindow(h);
}

static void dates(void) {
    FILETIME now, day, other;
    ULARGE_INTEGER u;
    WCHAR w[100], want[100], time[40];
    char a[100];
    SYSTEMTIME st;
    DWORD f = FDTF_LONGDATE | FDTF_RELATIVE | FDTF_NOAUTOREADINGORDER;
    GetSystemTimeAsFileTime(&now);
    // "The day of the week is changed to Today."
    int n = SHFormatDateTimeW(&now, &f, w, 100);
    check("today", n == lstrlenW(w) && !wcsncmp(w, L"Today, ", 7) && f & FDTF_RELATIVE);
    u.LowPart = now.dwLowDateTime;
    u.HighPart = now.dwHighDateTime;
    u.QuadPart -= 864000000000ULL;
    other.dwLowDateTime = u.LowPart;
    other.dwHighDateTime = u.HighPart;
    f = FDTF_LONGDATE | FDTF_RELATIVE | FDTF_NOAUTOREADINGORDER;
    SHFormatDateTimeW(&other, &f, w, 100);
    check("yesterday", !wcsncmp(w, L"Yesterday, ", 11) && f & FDTF_RELATIVE);
    f = FDTF_SHORTDATE | FDTF_RELATIVE | FDTF_NOAUTOREADINGORDER;
    SHFormatDateTimeW(&now, &f, w, 100);
    // The day's name in place of the short date too (C43 probe4, "day 0, flags 12").
    check("relative-short", f == (FDTF_SHORTDATE | FDTF_RELATIVE | FDTF_NOAUTOREADINGORDER) && same_w(w, L"Today"));
    // Marks without being asked; not the flag that says which, as Learn has it
    // (run 52106714478).
    f = FDTF_DEFAULT;
    SHFormatDateTimeW(&now, &f, w, 100);
    check("marks", f == FDTF_DEFAULT && w[0] == 0x200E);
    n = SHFormatDateTimeW(&now, NULL, want, 100);
    check("null-flags", n && same_w(want, w));
    f = FDTF_SHORTDATE | FDTF_RTLDATE;
    SHFormatDateTimeW(&now, &f, w, 100);
    check("marks-rtl", f == (FDTF_SHORTDATE | FDTF_RTLDATE) && w[0] == 0x200F);
    // An ANSI text has a '?' for each (run 52106714478).
    f = FDTF_DEFAULT;
    n = SHFormatDateTimeA(&now, &f, a, 100);
    FileTimeToLocalFileTime(&now, &day);
    FileTimeToSystemTime(&day, &st);
    GetDateFormatW(LOCALE_USER_DEFAULT, 0, &st, L"?M/?d/?yyyy", w, 100);
    GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, &st, NULL, time, 40);
    wsprintfW(want, L"%s ??%s", w, time);
    MultiByteToWideChar(CP_ACP, 0, a, -1, w, 100);
    check("ansi", n == lstrlenA(a) + 1 && same_w(w, want));
    // Windows answers something: which of the two, the run does not show.
    f = FDTF_SHORTDATE | FDTF_LONGDATE;
    observe("two dates", SHFormatDateTimeW(&now, &f, w, 100));
    f = FDTF_LONGDATE | FDTF_NOAUTOREADINGORDER;
    check("small", SHFormatDateTimeW(&now, &f, w, 5) == 0 && SHFormatDateTimeW(&now, &f, w, 0) == 0);
}

static void others(void) {
    FN("shlwapi.dll", HRESULT, DllGetVersion, DLLVERSIONINFO *);
    FN("shlwapi.dll", BOOL, GUIDFromStringW, LPCWSTR, GUID *);
    DLLVERSIONINFO2 v = { { sizeof v } };
    GUID id = { 17 };
    check("version", pDllGetVersion(&v.info1) == S_OK && v.info1.dwMajorVersion >= 6);
    // One of these two is not NT and the same major number on Windows (run
    // 52106714478), which does not show which.
    observe("version platform", v.info1.dwPlatformID);
    observe("version whole", v.ullVersion >> 48);
    observe("version", v.info1.dwMajorVersion * 100 + v.info1.dwMinorVersion);
    v.info1.cbSize = 7;
    check("version-size", pDllGetVersion(&v.info1) == E_INVALIDARG);
    check("guid", pGUIDFromStringW(L"{0000010C-0000-0000-C000-000000000046}", &id) && IsEqualGUID(&id, &IID_IPersist));
    check("guid-bad", !pGUIDFromStringW(L"0000010C-0000-0000-C000-000000000046", &id)
        && !pGUIDFromStringW(L"{0000010C-0000-0000-C000-00000000004}", &id) && !pGUIDFromStringW(L"", &id));
    // Learn: by ordinal, 269 for the A form and 270 for the W form.
    HMODULE shl = GetModuleHandleA("shlwapi.dll");
    BOOL(WINAPI * from_a)(LPCSTR, GUID *) = (void *)GetProcAddress(shl, (LPCSTR)269);
    check("guid-ordinal", GetProcAddress(shl, (LPCSTR)270) == (FARPROC)(void *)pGUIDFromStringW);
    id.Data1 = 17;
    check("guid-a", from_a && from_a("{0000010C-0000-0000-C000-000000000046}", &id) && IsEqualGUID(&id, &IID_IPersist)
        && !from_a("{0000010C-0000-0000-C000-00000000004}", &id) && !from_a("", &id));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    dates();
    others();
    boxes();
    broadcast();
    printf("failures: %d\n", fails);
    return fails != 0;
}
