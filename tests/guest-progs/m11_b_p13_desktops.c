// level: crt
// link: user32 advapi32
//
// M11, D1317, self-checking (D49, oracle = no): window stations and desktops
// by Microsoft Learn's pages of the functions. The errors Learn doesn't name
// are native run r2's (52106714478, D1419), and printed as "observe" lines.
// That run was a service's, without the desktop that has the input.
// With an argument the program is its own second process, which finds by name
// what the first one made.
#define _WIN32_WINNT 0x0A00
#include "m11_b_p13.h"

static void observe(const char *what, int ok) {
    printf("observe %s: error %lu\n", what, ok ? 0 : GetLastError());
    fflush(stdout);
}

static int text_is(HANDLE h, int index, const wchar_t *want) {
    wchar_t s[100];
    DWORD need = 0;
    return GetUserObjectInformationW(h, index, s, sizeof s, &need) && !_wcsicmp(s, want) && need == 2 * (wcslen(want) + 1);
}
static DWORD number(HANDLE h, int index) {
    DWORD v = 12345, need = 0;
    return GetUserObjectInformationW(h, index, &v, sizeof v, &need) && need == 4 ? v : 54321;
}
static int flags(HANDLE h, USEROBJECTFLAGS *f) {
    DWORD need;
    memset(f, 0xCC, sizeof *f);
    return GetUserObjectInformationW(h, UOI_FLAGS, f, sizeof *f, &need) && need == sizeof *f;
}

#define COOKIE ((LPARAM)0x5A5A1234)
static int found, calls, straight;
static const wchar_t *wanted;
static const char *wanted_a;
static void *stack;
static void upright(void) {
    void *here = __builtin_frame_address(0);
    if (!stack) stack = here;
    straight &= here == stack;
}
static BOOL CALLBACK each(LPWSTR name, LPARAM lp) {
    upright();
    calls++;
    found += lp == COOKIE && !_wcsicmp(name, wanted);
    return 7;
}
static BOOL CALLBACK each_a(LPSTR name, LPARAM lp) {
    calls++;
    found += lp == COOKIE && !_stricmp(name, wanted_a);
    return 7;
}
static BOOL CALLBACK stop(LPWSTR name, LPARAM lp) {
    (void)name, (void)lp;
    calls++;
    return 0;
}
static HWND top;
static BOOL CALLBACK each_window(HWND h, LPARAM lp) {
    calls++;
    found += lp == COOKIE && h == top;
    return 1;
}
#define LIST(call) (found = calls = 0, straight = 1, stack = NULL, (call))

static DWORD WINAPI thread_desktop(void *out) {
    *(HDESK *)out = GetThreadDesktop(GetCurrentThreadId());
    return 0;
}

// A thread that asks for a descriptor in a buffer that is none, and one that
// asks properly after it.
static LONG CALLBACK leave(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) ExitThread(3);
    return EXCEPTION_CONTINUE_SEARCH;
}
static DWORD WINAPI asks(void *into) {
    static char room[1024];
    SECURITY_INFORMATION which = DACL_SECURITY_INFORMATION;
    DWORD need;
    BOOL ok = GetUserObjectSecurity(GetProcessWindowStation(), &which, into ? into : room, sizeof room, &need);
    return ok ? 1 : 2;
}
static DWORD asked(void *into) {
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, asks, into, 0, NULL);
    if (WaitForSingleObject(t, 5000) != WAIT_OBJECT_0) return 99;
    GetExitCodeThread(t, &code), CloseHandle(t);
    return code;
}

static int second(void) {
    HDESK d = OpenDesktopW(L"p13 SHARED", 0, FALSE, GENERIC_ALL);
    return d && text_is(d, UOI_NAME, L"P13 shared") && CloseDesktop(d) ? 42 : 1;
}

int main(int argc, char **argv) {
    USEROBJECTFLAGS f;
    (void)argv;
    if (argc > 1) return second();

    HWINSTA own = GetProcessWindowStation();
    HDESK desk = GetThreadDesktop(GetCurrentThreadId());
    check("the process has a window station", own != NULL && own == GetProcessWindowStation());
    check("it is WinSta0", text_is(own, UOI_NAME, L"WinSta0") && text_is(own, UOI_TYPE, L"WindowStation"));
    check("it is visible and its handle not inherited", flags(own, &f) && f.dwFlags == WSF_VISIBLE && !f.fInherit && !f.fReserved);
    check("the thread has a desktop", desk != NULL && desk == GetThreadDesktop(GetCurrentThreadId()));
    check("it is Default", text_is(desk, UOI_NAME, L"Default") && text_is(desk, UOI_TYPE, L"Desktop"));
    at_a_desktop("it gets the input", number(desk, UOI_IO) == 1);
    check("it has a heap", number(desk, UOI_HEAPSIZE) >= 512);
    HDESK other = NULL;
    HANDLE t = CreateThread(NULL, 0, thread_desktop, &other, 0, NULL);
    WaitForSingleObject(t, 10000), CloseHandle(t);
    check("another thread is on the same", other == desk);
    SetLastError(1234);
    check("no thread has no desktop", !GetThreadDesktop(3) && GetLastError() == 1234);
    DWORD need = 0;
    wchar_t small[2];
    check("a short buffer says what it needs", !GetUserObjectInformationW(desk, UOI_NAME, small, sizeof small, &need) &&
                                                   GetLastError() == ERROR_INSUFFICIENT_BUFFER && need == 16);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, L"Default");
    minwine_own("an event is neither", !GetUserObjectInformationW(event, UOI_NAME, small, sizeof small, &need) &&
                                     GetLastError() == ERROR_INVALID_HANDLE);
    check("nor can it be closed as one", !CloseDesktop((HDESK)event) && !CloseWindowStation((HWINSTA)event));
    CloseHandle(event);

    // Opening.
    HDESK d = OpenInputDesktop(0, TRUE, GENERIC_READ);
    at_a_desktop("the input desktop opens", d && d != desk && text_is(d, UOI_NAME, L"Default"));
    at_a_desktop("and is inherited as asked", flags(d, &f) && f.fInherit == TRUE);
    at_a_desktop("it closes", CloseDesktop(d));
    // Undocumented, and in no header.
    HDESK(WINAPI * input)(void) = (void *)GetProcAddress(GetModuleHandleW(L"user32"), "GetInputDesktop");
    at_a_desktop("GetInputDesktop is it", input && input() && text_is(input(), UOI_NAME, L"Default"));
    check("and is closed", !CloseDesktop(d) && GetLastError() == ERROR_INVALID_HANDLE);
    check("the thread's own does not", !CloseDesktop(desk) && text_is(desk, UOI_NAME, L"Default"));
    observe("CloseDesktop of the thread's", 0);
    check("names have no case", (d = OpenDesktopA("dEFAULT", 0, FALSE, GENERIC_READ)) != NULL && CloseDesktop(d));
    check("a missing desktop does not open", !OpenDesktopW(L"p13 missing", 0, FALSE, GENERIC_READ));
    observe("OpenDesktop of a missing one", 0);
    HWINSTA w = OpenWindowStationW(L"winsta0", TRUE, GENERIC_READ);
    check("WinSta0 opens", w && w != own && text_is(w, UOI_NAME, L"WinSta0") && flags(w, &f) && f.fInherit);
    check("and closes", CloseWindowStation(w));
    check("the process's own does not", !CloseWindowStation(own));
    observe("CloseWindowStation of the process's", 0);
    check("a missing station does not open", !OpenWindowStationA("p13 missing", FALSE, GENERIC_READ));
    observe("OpenWindowStation of a missing one", 0);

    // A desktop of the program's own.
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    d = CreateDesktopW(L"P13 shared", NULL, NULL, 0, GENERIC_ALL, &sa);
    check("a desktop is made", d && text_is(d, UOI_NAME, L"P13 shared") && text_is(d, UOI_TYPE, L"Desktop"));
    check("inheritable as asked", flags(d, &f) && f.fInherit);
    is("it gets no input", number(d, UOI_IO), 0);
    f = (USEROBJECTFLAGS){0};
    check("its handle is no longer inherited", SetUserObjectInformationW(d, UOI_FLAGS, &f, sizeof f) && flags(d, &f) && !f.fInherit);
    int cut = !GetUserObjectInformationA(d, UOI_NAME, small, sizeof small, &need);
    printf("observe the ANSI name: %d, needs %lu\n", cut, need);
    minwine_own("the ANSI name", cut && need == 11);
    SECURITY_INFORMATION which = DACL_SECURITY_INFORMATION;
    SECURITY_DESCRIPTOR nobody;
    ACL none;
    char kept[512];
    BOOL there = 0, defaulted;
    ACL *acl = NULL;
    DWORD how;
    InitializeSecurityDescriptor(&nobody, SECURITY_DESCRIPTOR_REVISION);
    InitializeAcl(&none, sizeof none, ACL_REVISION);
    SetSecurityDescriptorDacl(&nobody, TRUE, &none, FALSE);
    check("it has a descriptor", !GetUserObjectSecurity(d, &which, NULL, 0, &need) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    check("of its own", SetUserObjectSecurity(d, &which, &nobody) && GetUserObjectSecurity(d, &which, kept, sizeof kept, &need) &&
                            GetSecurityDescriptorDacl(kept, &there, &acl, &defaulted) && there && acl && acl->AceCount == 0);
    // Nobody could open it by name now: on Windows the descriptor decides.
    SetSecurityDescriptorDacl(&nobody, TRUE, NULL, FALSE);
    check("and another", SetUserObjectSecurity(d, &which, &nobody));
    acl = NULL;
    check("not the first desktop's", GetUserObjectSecurity(desk, &which, kept, sizeof kept, &need) &&
                                         GetSecurityDescriptorDacl(kept, &there, &acl, &defaulted) && (!there || !acl || acl->AceCount));
    void *v = AddVectoredExceptionHandler(1, leave);
    how = asked((void *)16);
    RemoveVectoredExceptionHandler(v);
    check("a bad buffer fails", how == 2 || how == 3);
    is("and stops nobody else", asked(NULL), 1);
    HDESK again_ = CreateDesktopExA("p13 SHARED", NULL, NULL, 0, GENERIC_ALL, NULL, 1024, NULL);
    HDESK third = CreateDesktopExW(L"P13 Shared", NULL, NULL, 0, GENERIC_ALL, NULL, 1024, NULL);
    check("by the wide function too", third && third != d && text_is(third, UOI_NAME, L"P13 shared") && CloseDesktop(third));
    check("made again it is opened", again_ && again_ != d && text_is(again_, UOI_NAME, L"P13 shared"));
    check("a backslash is no name", !CreateDesktopW(L"a\\b", NULL, NULL, 0, GENERIC_ALL, NULL));
    observe("CreateDesktop with a backslash", 0);
    check("a device is reserved", !CreateDesktopW(L"p13 x", L"d", NULL, 0, GENERIC_ALL, NULL));
    observe("CreateDesktop with a device", 0);
    check("DESKTOP_CREATEWINDOW is needed", !CreateDesktopW(L"p13 x", NULL, NULL, 0, DESKTOP_READOBJECTS, NULL));
    observe("CreateDesktop without DESKTOP_CREATEWINDOW", 0);
    HANDLE p = again("second");
    DWORD code = 0;
    WaitForSingleObject(p, 30000), GetExitCodeProcess(p, &code), CloseHandle(p);
    is("another process finds it by name", code, 42);

    // Listing.
    wanted = L"Default";
    is("the desktops are listed", LIST(EnumDesktopsW(own, each, COOKIE)), 7);
    check("Default among them", found == 1 && calls >= 2 && straight);
    wanted = L"P13 shared";
    check("and the program's", LIST(EnumDesktopsW(NULL, each, COOKIE)) == 7 && found == 1);
    wanted_a = "Default";
    check("in ANSI too", LIST(EnumDesktopsA(own, each_a, COOKIE)) == 7 && found == 1);
    check("a FALSE ends it", !LIST(EnumDesktopsW(own, stop, COOKIE)) && calls == 1);
    wanted = L"WinSta0", wanted_a = "WinSta0";
    check("the window stations are listed", LIST(EnumWindowStationsW(each, COOKIE)) == 7 && found == 1 && straight);
    check("in ANSI too", LIST(EnumWindowStationsA(each_a, COOKIE)) == 7 && found == 1);

    // Windows are on Default only.
    top = CreateWindowExW(0, L"STATIC", L"p13", WS_OVERLAPPED, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    check("the thread's desktop has its windows", LIST(EnumDesktopWindows(desk, each_window, COOKIE)) && found == 1);
    check("NULL is the thread's", LIST(EnumDesktopWindows(NULL, each_window, COOKIE)) && found == 1);
    LIST(EnumDesktopWindows(d, each_window, COOKIE));
    is("the new one has none", calls, 0);
    SetLastError(0);
    int on = SetThreadDesktop(d);
    check("a thread with a window can't change its desktop", !on && GetLastError());
    observe("SetThreadDesktop with a window", on);
    check("nor choose its own again", !SetThreadDesktop(desk) && GetLastError() == ERROR_BUSY);
    DestroyWindow(top);
    check("but without one", SetThreadDesktop(desk));
    at_a_desktop("switching to the input desktop succeeds", SwitchDesktop(desk));
    check("a bad handle does not", !SwitchDesktop((HDESK)(LONG_PTR)0x7FFFFFF0) && !SetThreadDesktop(NULL));
    // minwine's limits: a native run answers 1 here, and shows the desktop, so
    // it is only asked there to stay away from it.
    check("both handles close", CloseDesktop(again_) && CloseDesktop(d));
    check("and the desktop is gone", !OpenDesktopW(L"P13 shared", 0, FALSE, GENERIC_ALL));

    // A window station of the program's own.
    w = CreateWindowStationW(NULL, 0, GENERIC_ALL, NULL);
    wchar_t name[100] = L"";
    check("an unnamed window station is made", w && GetUserObjectInformationW(w, UOI_NAME, name, sizeof name, &need));
    check("named after the logon session", !wcsncmp(name, L"Service-0x", 10) && name[wcslen(name) - 1] == L'$');
    check("it is not visible", flags(w, &f) && f.dwFlags == 0);
    check("a second is the same", (own = CreateWindowStationA("", 0, GENERIC_ALL, NULL)) && text_is(own, UOI_NAME, name) &&
                                      CloseWindowStation(own));
    own = GetProcessWindowStation();
    check("CWF_CREATE_ONLY wants a new one", !CreateWindowStationW(NULL, CWF_CREATE_ONLY, GENERIC_ALL, NULL) &&
                                                 GetLastError() == ERROR_ALREADY_EXISTS);
    HWINSTA n = CreateWindowStationW(L"p13 station", 0, GENERIC_ALL, NULL);
    observe("CreateWindowStation with a name", n != NULL);
    if (n) CloseWindowStation(n);
    check("it becomes the process's", SetProcessWindowStation(w) && GetProcessWindowStation() == w);
    check("which can't be closed then", !CloseWindowStation(w));
    check("a desktop is made in it", (d = CreateDesktopA("Default", NULL, NULL, 0, GENERIC_ALL, NULL)) != NULL);
    is("without input", number(d, UOI_IO), 0);
    wanted = L"Default";
    // The services of a logon session share its station: run r2 had more there.
    check("listed there", LIST(EnumDesktopsW(NULL, each, COOKIE)) == 7 && found == 1);
    SetLastError(0);
    check("there is no input desktop there", !OpenInputDesktop(0, FALSE, GENERIC_READ));
    observe("OpenInputDesktop from another station", 0);
    check("a desktop of an invisible station is not shown", !SwitchDesktop(d) && GetLastError());
    observe("SwitchDesktop on another station", 0);
    check("the thread stays where it was", GetThreadDesktop(GetCurrentThreadId()) == desk);
    check("back again", SetProcessWindowStation(own) && GetProcessWindowStation() == own);
    check("a desktop is no window station", !SetProcessWindowStation((HWINSTA)desk) && GetLastError() == ERROR_INVALID_HANDLE);
    check("all closes", CloseDesktop(d) && CloseWindowStation(w));
    printf("failures: %d\n", failures);
    return failures;
}
