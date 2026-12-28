// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// Asks shlwapi.dll about its functions of windows, dates, versions, GUIDs and connection
// points, and last about its message boxes, which a thread of the program describes and
// closes (D1467). It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"
#include <ocidl.h>

#define STORED L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\LowRegistry\\DontShowMeThisDialogAgain"
/// What SHMessageBoxCheck has written for a box that is not to be shown again.
static void stored(void) {
    BYTE b[20];
    DWORD n = sizeof b, kind = 99;
    LSTATUS r = RegGetValueW(HKEY_CURRENT_USER, STORED, L"{6D0E9C1A-0117-4D0B-9E55-3B1F0C5A1717}", RRF_RT_ANY, &kind, b, &n);
    printf(" stored %ld", r);
    if (!r) printf(" type %lu,", kind), hex(b, (int)n);
}
static volatile LONG boxes;
static volatile WORD button;
static volatile BOOL tick;

#define WIDE 0
#include "m11_shlwapi_probe3.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe3.c"
#undef WIDE

// ----------------------------------------------------------- connection points

static HRESULT find_answer, advise_answer, container_answer;
static int no_point, no_container;
static LONG refs;
static char calls[300];
#define CALLED(...) sprintf(calls + strlen(calls), __VA_ARGS__)

static HRESULT WINAPI object_query(IUnknown *this, REFIID iid, void **out);
static ULONG WINAPI object_ref(IUnknown *this) { return (void)this, (ULONG)++refs; }
static ULONG WINAPI object_release(IUnknown *this) { return (void)this, (ULONG)--refs; }
static HRESULT WINAPI enum_points(void *this, void **out) { return (void)this, (void)out, CALLED(" enum"), E_NOTIMPL; }
static HRESULT WINAPI find_point(void *this, REFIID iid, void **out);
static HRESULT WINAPI get_interface(void *this, IID *iid) { return (void)this, (void)iid, CALLED(" interface"), E_NOTIMPL; }
static HRESULT WINAPI get_container(void *this, void **out) { return (void)this, (void)out, CALLED(" container"), E_NOTIMPL; }
static HRESULT WINAPI advise(void *this, IUnknown *sink, DWORD *cookie) {
    (void)this;
    CALLED(" advise(%s, cookie %lu)", sink ? "sink" : "NULL", *cookie);
    if (SUCCEEDED(advise_answer)) *cookie = 17;
    return advise_answer;
}
static HRESULT WINAPI unadvise(void *this, DWORD cookie) { return (void)this, CALLED(" unadvise(%lu)", cookie), advise_answer; }
static void *const point_vtable[] = {object_query, object_ref, object_release, get_interface, get_container, advise, unadvise, enum_points};
static void *const container_vtable[] = {object_query, object_ref, object_release, enum_points, find_point};
static const void *point = point_vtable, *container = container_vtable;
static HRESULT WINAPI find_point(void *this, REFIID iid, void **out) {
    (void)this;
    CALLED(" find(%s)", iid ? "iid" : "NULL");
    *out = NULL;
    if (SUCCEEDED(find_answer) && !no_point) *out = &point, refs++;
    return find_answer;
}
static HRESULT WINAPI object_query(IUnknown *this, REFIID iid, void **out) {
    (void)this;
    CALLED(" query(%s)", IsEqualGUID(iid, &IID_IConnectionPointContainer) ? "container" : "other");
    *out = NULL;
    if (SUCCEEDED(container_answer) && !no_container) *out = &container, refs++;
    return container_answer;
}

static void connections(void) {
    F(HRESULT, ConnectToConnectionPoint, (IUnknown *, REFIID, BOOL, IUnknown *, DWORD *, IConnectionPoint **));
    DWORD cookie;
    IConnectionPoint *out;
    IUnknown *o = (IUnknown *)&container;
#define CONNECT(what, sink, iid, yes, target, cookies, outs)                                                            \
    printf("connect %s:", what), refs = 0, cookie = 5, out = BAD, calls[0] = 0,                                         \
        ASK(pConnectToConnectionPoint(sink, iid, yes, target, cookies, outs)),                                          \
        printf(" cookie %lu, out %s, references %ld, calls%s\n", cookie, out == BAD ? "untouched" : out ? "point" : "NULL", refs, calls)
    CONNECT("one", o, &IID_IDispatch, TRUE, o, &cookie, &out);
    CONNECT("without out", o, &IID_IDispatch, TRUE, o, &cookie, NULL);
    CONNECT("off", NULL, &IID_IDispatch, FALSE, o, &cookie, &out);
    CONNECT("off with a sink", o, &IID_IDispatch, FALSE, o, &cookie, &out);
    CONNECT("without a sink", NULL, &IID_IDispatch, TRUE, o, &cookie, &out);
    CONNECT("without a target", o, &IID_IDispatch, TRUE, NULL, &cookie, &out);
    CONNECT("without a cookie", o, &IID_IDispatch, TRUE, o, NULL, &out);
    CONNECT("off without a cookie", o, &IID_IDispatch, FALSE, o, NULL, &out);
    CONNECT("without an IID", o, NULL, TRUE, o, &cookie, &out);
    CONNECT("with a bad cookie", o, &IID_IDispatch, TRUE, o, BAD, &out);
    CONNECT("off with a bad cookie", o, &IID_IDispatch, FALSE, o, BAD, &out);
    CONNECT("with a bad out", o, &IID_IDispatch, TRUE, o, &cookie, BAD);
    CONNECT("with a bad target", o, &IID_IDispatch, TRUE, BAD, &cookie, &out);
    advise_answer = E_FAIL;
    CONNECT("to a point that fails", o, &IID_IDispatch, TRUE, o, &cookie, &out);
    advise_answer = S_FALSE;
    CONNECT("to a point that says S_FALSE", o, &IID_IDispatch, TRUE, o, &cookie, &out);
    advise_answer = S_OK, find_answer = (HRESULT)0x80040200;
    CONNECT("without a point", o, &IID_IDispatch, TRUE, o, &cookie, &out);
    find_answer = S_OK, container_answer = E_NOINTERFACE;
    CONNECT("without a container", o, &IID_IDispatch, TRUE, o, &cookie, &out);
    container_answer = S_OK;
    CONNECT("again", o, &IID_IDispatch, TRUE, o, &cookie, &out);
}

static void menus(void) {
    F(int, GetMenuPosFromID, (HMENU, UINT));
    F(HRESULT, SHIsChildOrSelf, (HWND, HWND));
    F(HRESULT, SHAutoComplete, (HWND, DWORD));
    F(BOOL, SHIsLowMemoryMachine, (DWORD));
    F(HRESULT, WhichPlatform, (void));
    HMENU menu = CreateMenu(), sub = CreatePopupMenu();
    AppendMenuW(sub, MF_STRING, 30, L"in the sub-menu");
    AppendMenuW(menu, MF_STRING, 10, L"ten");
    AppendMenuW(menu, MF_SEPARATOR, 0, NULL);
    AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"popup");
    AppendMenuW(menu, MF_STRING, 10, L"ten again");
    AppendMenuW(menu, MF_STRING, 20, L"twenty");
    MENUITEMINFOW info = {.cbSize = sizeof info, .fMask = MIIM_ID, .wID = 25};
    SetMenuItemInfoW(menu, 2, TRUE, &info);
    printf("menu positions:");
    static const UINT ids[] = {10, 20, 30, 25, 0, 99, 0xFFFFFFFF};
    for (int i = 0; i < 7; i++) ASK(pGetMenuPosFromID(menu, ids[i]));
    printf("\nmenu NULL:"), ASK(pGetMenuPosFromID(NULL, 10)), ASK(pGetMenuPosFromID(BAD, 10)), ASK(pGetMenuPosFromID(NULL, 0xFFFFFFFF));
    DestroyMenu(menu);
    HWND top = CreateWindowW(L"Static", L"m11 top", WS_OVERLAPPEDWINDOW, 0, 0, 80, 80, NULL, NULL, NULL, NULL), child = CreateWindowW(L"Static", L"in", WS_CHILD, 0, 0, 9, 9, top, NULL, NULL, NULL), owned = CreateWindowW(L"Static", L"by", WS_POPUP, 0, 0, 9, 9, top, NULL, NULL, NULL);
    printf("\nchild:"), ASK(pSHIsChildOrSelf(top, top)), ASK(pSHIsChildOrSelf(top, child)), ASK(pSHIsChildOrSelf(child, top)), ASK(pSHIsChildOrSelf(top, owned)), ASK(pSHIsChildOrSelf(GetDesktopWindow(), top));
    printf("\nchild NULL:"), ASK(pSHIsChildOrSelf(NULL, NULL)), ASK(pSHIsChildOrSelf(top, NULL)), ASK(pSHIsChildOrSelf(NULL, top)), ASK(pSHIsChildOrSelf(BAD, BAD)), ASK(pSHIsChildOrSelf(BAD, top)), ASK(pSHIsChildOrSelf(top, BAD));
    HWND edit = CreateWindowW(L"Edit", L"", WS_CHILD, 0, 0, 9, 9, top, NULL, NULL, NULL);
    printf("\ncomplete:"), ASK(pSHAutoComplete(NULL, 0)), ASK(pSHAutoComplete(BAD, 0)), ASK(pSHAutoComplete(child, 0x10)), ASK(pSHAutoComplete(edit, 0x10)), ASK(pSHAutoComplete(edit, 0)), ASK(pSHAutoComplete(edit, 0x30000000)), ASK(pSHAutoComplete(edit, 0x90000000));
    printf("\nsmall ones:"), ASK(pSHIsLowMemoryMachine(0)), ASK(pSHIsLowMemoryMachine(1)), ASK(pWhichPlatform()), printf("\n");
    DestroyWindow(top);
}

static void versions(void) {
    F(HRESULT, DllGetVersion, (DLLVERSIONINFO *));
    static const DWORD sizes[] = {0, 4, 19, 20, 21, 24, 31, 32, 33, 100, 0xFFFFFFFF};
    for (int i = 0; i < 11; i++) {
        BYTE b[40];
        memset(b, 0xEE, sizeof b), *(DWORD *)b = sizes[i];
        printf("version in %lu:", sizes[i]), ASK(pDllGetVersion((void *)b));
        // The first number, the platform and what the larger form has.
        printf(" size %lu, major %lu, minor %lu, platform %lu,", *(DWORD *)b, ((DWORD *)b)[1], ((DWORD *)b)[2], ((DWORD *)b)[4]), hex(b + 20, 4), printf(", whole %x.%x, last word %x\n", ((WORD *)b)[15], ((WORD *)b)[14], ((WORD *)b)[12]);
    }
    printf("version NULL:"), ASK(pDllGetVersion(NULL)), ASK(pDllGetVersion(BAD)), printf("\n");
}

// ------------------------------------------------------------------ the boxes

static BOOL CALLBACK item(HWND child, LPARAM l) {
    WCHAR class[32], text[200];
    (void)l;
    GetClassNameW(child, class, 32), GetWindowTextW(child, text, 200);
    printf("   item %d %ls style %lx", GetDlgCtrlID(child), class, GetWindowLongW(child, GWL_STYLE)), units(text, lstrlenW(text)), printf("\n");
    if (tick && !lstrcmpiW(class, L"Button") && (GetWindowLongW(child, GWL_STYLE) & BS_TYPEMASK) == BS_AUTOCHECKBOX) SendMessageW(child, BM_CLICK, 0, 0);
    return TRUE;
}
static BOOL CALLBACK window(HWND w, LPARAM l) {
    WCHAR class[32], text[200];
    DWORD process;
    (void)l;
    GetWindowThreadProcessId(w, &process), GetClassNameW(w, class, 32);
    if (process != GetCurrentProcessId() || lstrcmpW(class, L"#32770") || !IsWindowVisible(w)) return TRUE;
    GetWindowTextW(w, text, 200);
    printf("\n  box"), units(text, lstrlenW(text)), printf(" owner %s, style %lx %lx\n", GetWindow(w, GW_OWNER) ? "yes" : "no", GetWindowLongW(w, GWL_STYLE), GetWindowLongW(w, GWL_EXSTYLE));
    EnumChildWindows(w, item, 0);
    PostMessageW(w, button ? WM_COMMAND : WM_CLOSE, button, 0);
    InterlockedIncrement(&boxes);
    Sleep(300);
    // One that is still there is closed however it goes.
    if (IsWindow(w)) printf("  still there\n"), PostMessageW(w, WM_CLOSE, 0, 0), Sleep(300);
    if (IsWindow(w)) PostMessageW(w, WM_COMMAND, IDOK, 0), Sleep(300);
    if (IsWindow(w)) PostMessageW(w, WM_COMMAND, IDNO, 0), Sleep(300);
    return TRUE;
}
static DWORD WINAPI watcher(void *data) {
    (void)data;
    for (int quiet = 0; quiet < 100; quiet++) {
        LONG had = boxes;
        Sleep(100);
        EnumWindows(window, 0);
        if (boxes != had) quiet = 0;
    }
    printf("\n!! nothing for ten seconds\n");
    ExitProcess(3);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    PART(guidsA), PART(guidsW);
    PART(datesA), PART(datesW);
    PART(connections);
    PART(menus);
    PART(versions);
    CreateThread(NULL, 0, watcher, NULL, 0, NULL);
    PART(shownA), PART(shownW);
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

static T *NAME(fresh)(T *b, int n) {
    for (int i = 0; i < n; i++) b[i] = '~';
    b[n] = 0;
    return b;
}

static void NAME(guids)(void) {
    BOOL(WINAPI * p)(const T *, GUID *) = (void *)GetProcAddress(shl, (LPCSTR)(ULONG_PTR)(WIDE ? 270 : 269));
    static const T *const texts[] = {T_("{0000010C-0000-0000-C000-000000000046}"), T_("{0000010c-aBcD-0000-C000-000000000046}"), T_("0000010C-0000-0000-C000-000000000046"), T_("{0000010C-0000-0000-C000-000000000046"), T_("{0000010C-0000-0000-C000-000000000046}x"), T_("{0000010C-0000-0000-C000-00000000004}"), T_(" {0000010C-0000-0000-C000-000000000046}"), T_(""), T_("{}"), T_("{0000010C-0000-0000-C000-00000000004G}"), T_("{0000010C 0000 0000 C000 000000000046}"), T_("{0000010C-0000-0000-C000000000000046}"), T_("(0000010C-0000-0000-C000-000000000046)"), T_("{ 000010C-0000-0000-C000-000000000046}"), T_("{+000010C-0000-0000-C000-000000000046}"), T_("{0x00010C-0000-0000-C000-000000000046}"), T_("{0000010C-0000-0000-C000-000000000046} ")};
    for (int i = 0; i < 17; i++) {
        GUID id;
        memset(&id, 0xEE, 16);
        printf("guid %d:", i), ASK(p(texts[i], &id)), hex(&id, 16), printf("\n");
    }
    GUID id;
    printf("guid NULL:"), ASK(p(NULL, &id)), ASK(p(texts[0], NULL)), ASK(p(texts[2], NULL)), ASK(p(BAD, &id)), ASK(p(texts[0], BAD)), printf("\n");
}

static void NAME(dates)(void) {
    FT(int, SHFormatDateTime, (const FILETIME *, DWORD *, T *, UINT));
    // 2026-03-05 14:07:09, a day that is neither today nor near it.
    SYSTEMTIME st = {.wYear = 2026, .wMonth = 3, .wDay = 5, .wHour = 14, .wMinute = 7, .wSecond = 9};
    FILETIME local, then, now;
    SystemTimeToFileTime(&st, &local), LocalFileTimeToFileTime(&local, &then), GetSystemTimeAsFileTime(&now);
    T b[120];
#define DATE(what, time, flags_of, room)                                                                                 \
    ({                                                                                                                 \
        DWORD f = flags_of;                                                                                            \
        NAME(fresh)(b, 100);                                                                                           \
        printf("%s, flags %lx in %d:", what, f, room), ASK(pSHFormatDateTime(time, &f, b, room)), printf(" flags %lx", f), SHOW(b, 60), printf("\n"); \
    })
    for (DWORD bits = 0; bits < 32; bits++) DATE("date", &then, bits, 100);
    static const DWORD more[] = {0x101, 0x102, 0x103, 0x10C, 0x204, 0x208, 0x304, 0x10104, 0x100, 0x200, 0x400, 0x800, 0x80000000, 0x20, 0x40, 0x80, 0x15, 0x1C, 0x115, 0x18};
    for (int i = 0; i < 20; i++) DATE("date", &then, more[i], 100);
    for (int days = -3; days < 4; days++) {
        ULARGE_INTEGER u = {.LowPart = now.dwLowDateTime, .HighPart = now.dwHighDateTime};
        u.QuadPart += days * 864000000000LL;
        FILETIME near_ = {u.LowPart, u.HighPart};
        DWORD f = 0x14;
        // The word alone, since the rest is the day of the run.
        NAME(fresh)(b, 100), printf("in %d days:", days), ASK(pSHFormatDateTime(&near_, &f, b, 100) > 0), printf(" flags %lx", f), SHOW(b, 14), printf("\n");
    }
    static const FILETIME odd[] = {{0, 0}, {1, 0}, {0xFFFFFFFF, 0xFFFFFFFF}, {0xFFFFFFFF, 0x7FFFFFFF}, {0, 0x80000000}};
    for (int i = 0; i < 5; i++) DATE("odd date", &odd[i], 5, 100), DATE("odd date", &odd[i], 0x1C, 100);
    static const int rooms[] = {0, 1, 2, 5, 8, 9, 10, 11, 12, 18, 19, 20, 21, 22, 23, 24};
    for (int i = 0; i < 16; i++) DATE("room", &then, 5, rooms[i]);
    for (int i = 0; i < 16; i++) DATE("room", &then, 0x102, rooms[i]);
    printf("date NULL:"), ASK(pSHFormatDateTime(NULL, NULL, b, 100)), NAME(fresh)(b, 60), ASK(pSHFormatDateTime(&then, NULL, b, 100)), SHOW(b, 24), ASK(pSHFormatDateTime(&then, NULL, NULL, 100)), ASK(pSHFormatDateTime(&then, NULL, NULL, 0));
    printf("\ndate bad:"), ASK(pSHFormatDateTime(BAD, NULL, b, 100)), ASK(pSHFormatDateTime(&then, BAD, b, 100)), ASK(pSHFormatDateTime(&then, NULL, BAD, 100)), printf("\n");
}

static void NAME(shown)(void) {
    int(__cdecl * box)(HINSTANCE, HWND, const T *, const T *, UINT, ...) = (void *)GetProcAddress(shl, WIDE ? "ShellMessageBoxW" : "ShellMessageBoxA");
    FT(int, SHMessageBoxCheck, (HWND, const T *, const T *, UINT, int, const T *));
    HINSTANCE user = GetModuleHandleW(L"user32.dll");
    HWND owner = CreateWindowW(L"Static", L"m11 owner", WS_OVERLAPPEDWINDOW, 0, 0, 80, 80, NULL, NULL, NULL, NULL);
#define BOX(what, press, ...) printf("box %s:", what), button = press, ASK(box(__VA_ARGS__)), printf("\n")
    BOX("with inserts", IDNO, NULL, NULL, T_("%1!d! pears and %2"), T_("basket"), MB_YESNO, 17, T_("plums"));
    BOX("with a bad insert text", IDOK, NULL, NULL, T_("50% of %1"), T_("basket"), MB_OK, T_("all"));
    BOX("without a title", IDOK, NULL, NULL, T_("text"), NULL, MB_OK);
    BOX("by its owner", IDOK, NULL, owner, T_("text"), NULL, MB_OK);
    BOX("with both", IDOK, NULL, owner, T_("text"), T_("title"), MB_OK);
    BOX("of nothing", IDOK, NULL, NULL, T_(""), T_("title"), MB_OK);
    BOX("of NULL", IDOK, NULL, NULL, NULL, T_("title"), MB_OK);
    BOX("of a resource that is not there", IDOK, user, NULL, (const T *)(ULONG_PTR)65000, T_("title"), MB_OK);
    BOX("of a title that is not there", IDOK, user, NULL, T_("text"), (const T *)(ULONG_PTR)65000, MB_OK);
    BOX("without a module", IDOK, NULL, NULL, (const T *)(ULONG_PTR)65000, T_("title"), MB_OK);
    BOX("of a bad text", IDOK, NULL, NULL, (const T *)(ULONG_PTR)0x10010, T_("title"), MB_OK);
#define CHECK(what, press, tick_it, ...) printf("check %s:", what), button = press, tick = tick_it, ASK(pSHMessageBoxCheck(__VA_ARGS__)), tick = FALSE, stored(), printf("\n")
#define VALUE T_("{6D0E9C1A-0117-4D0B-9E55-3B1F0C5A1717}")
    RegDeleteKeyValueW(HKEY_CURRENT_USER, STORED, L"{6D0E9C1A-0117-4D0B-9E55-3B1F0C5A1717}");
    CHECK("yes", IDYES, FALSE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_YESNO | MB_ICONQUESTION, IDNO, VALUE);
    CHECK("no", IDNO, FALSE, NULL, T_("Sow the seeds?"), NULL, MB_YESNO, IDYES, VALUE);
    CHECK("closed", 0, FALSE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_YESNO, 1717, VALUE);
    CHECK("cancel", IDCANCEL, FALSE, owner, T_("Sow the seeds?"), T_("seeds"), MB_OKCANCEL | MB_ICONSTOP, IDOK, VALUE);
    CHECK("another type", IDOK, FALSE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_RETRYCANCEL, IDOK, VALUE);
    CHECK("of NULL", IDOK, FALSE, NULL, NULL, T_("seeds"), MB_OK, IDOK, VALUE);
    CHECK("without a name", IDOK, FALSE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_OK, IDOK, NULL);
    CHECK("ticked", IDOK, TRUE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_OK, 1717, VALUE);
    CHECK("after that", IDOK, FALSE, NULL, T_("Sow the seeds?"), T_("seeds"), MB_OK, 1717, VALUE);
    RegDeleteKeyValueW(HKEY_CURRENT_USER, STORED, L"{6D0E9C1A-0117-4D0B-9E55-3B1F0C5A1717}");
    DestroyWindow(owner);
}
#endif
