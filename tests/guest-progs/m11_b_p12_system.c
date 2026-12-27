// level: kernel32-only
// link: user32 advapi32
// M11 (D1314): broadcasts, power and suspend registrations, and the window
// station's information and security.
//
// Self-checking. The scenarios come from the functions' pages on Microsoft
// Learn: who gets a broadcast, what a query's answers do, which registration a
// handle ends, sizes and errors of the object functions. Codes that Learn does
// not name are inferred. Native run r2 (52106714478, D1419) answered some of
// them otherwise: those are marked as minwine's own, for its desktop had other
// programs' windows, which get a broadcast and answer it too.

#include "m11_b_p12.h"

#ifndef BSF_LUID
#define BSF_LUID 0x400
#endif

static UINT message;
static HWND first, second;
static LRESULT answer;
static int got_first, got_second;
static struct {
    GUID guid;
    DWORD length, value;
    int count;
} power;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == message && m) {
        got_first += h == first && w == 11 && l == 22;
        got_second += h == second && w == 11 && l == 22;
        return answer;
    }
    if (m == WM_POWERBROADCAST && w == PBT_POWERSETTINGCHANGE) {
        POWERBROADCAST_SETTING *p = (void *)l;
        power.guid = p->PowerSetting;
        power.length = p->DataLength;
        power.value = *(DWORD *)p->Data;
        power.count++;
        return TRUE;
    }
    return DefWindowProcW(h, m, w, l);
}

static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

// Runs the messages until a power setting's value came, or for two seconds: on
// Windows it comes when it comes (run r2).
static void pump_power(void) {
    for (int i = 0; i < 200 && !power.count; i++, Sleep(10)) pump();
}

static BOOL counts(int a, int b) {
    BOOL ok = got_first == a && got_second == b;
    got_first = got_second = 0;
    return ok;
}

static void broadcasts(void) {
    DWORD to = BSM_APPLICATIONS;
#ifdef _WIN64
    BSMINFO info = {sizeof info};
#endif
    HWND child = CreateWindowExW(0, L"P12System", L"", WS_CHILD, 0, 0, 1, 1, first, NULL, NULL, NULL);
    answer = TRUE;
    minwine_own("sent", BroadcastSystemMessageW(0, &to, message, 11, 22) > 0 && counts(1, 1));
    check("applications got it", to == BSM_APPLICATIONS);
    to = BSM_ALLCOMPONENTS;
    minwine_own("to all components", BroadcastSystemMessageA(BSF_NOHANG, &to, message, 11, 22) > 0 && counts(1, 1) && (to & BSM_APPLICATIONS));
    check("no list of recipients", BroadcastSystemMessageExA(BSF_FORCEIFHUNG, NULL, message, 11, 22, NULL) > 0 && counts(1, 1));
    to = BSM_APPLICATIONS;
    check("posted", BroadcastSystemMessageW(BSF_POSTMESSAGE, &to, message, 11, 22) > 0 && counts(0, 0));
    pump();
    check("arrives later", counts(1, 1));
    check("BSF_SENDNOTIFYMESSAGE", BroadcastSystemMessageW(BSF_SENDNOTIFYMESSAGE, &to, message, 11, 22) > 0 && counts(1, 1));
    BroadcastSystemMessageW(BSF_IGNORECURRENTTASK | BSF_NOHANG, &to, message, 11, 22);
    check("BSF_IGNORECURRENTTASK leaves this process out", counts(0, 0));

    // first is behind second in z-order, so second is asked before it.
    SetWindowPos(second, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    // With a BSMINFO the 32-bit call ended the program on Windows (0xC0000409,
    // run r2): only the 64-bit program makes it.
#ifdef _WIN64
    minwine_own("query, all agree", BroadcastSystemMessageExW(BSF_QUERY | BSF_NOHANG, &to, message, 11, 22, &info) > 0);
#else
    BroadcastSystemMessageW(BSF_QUERY | BSF_NOHANG, &to, message, 11, 22);
#endif
    counts(0, 0);
    answer = BROADCAST_QUERY_DENY;
    to = BSM_APPLICATIONS;
#ifdef _WIN64
    check("query, denied", BroadcastSystemMessageExW(BSF_QUERY, &to, message, 11, 22, &info) == 0);
    minwine_own("the denying window is told", info.hwnd == second && counts(0, 1));
#endif
    long(WINAPI * plain)(DWORD, DWORD *, UINT, WPARAM, LPARAM) = USER32(long(WINAPI *)(DWORD, DWORD *, UINT, WPARAM, LPARAM), "BroadcastSystemMessage");
    check("query without a BSMINFO, by the name without A or W", plain(BSF_QUERY, &to, message, 11, 22) == 0);
    counts(0, 0);
    answer = TRUE;

    // Not -1 on Windows, and nobody is told (run r2): 0, and the error, are
    // inferred.
    FAILS("unknown flag", BroadcastSystemMessageW(0x8000, &to, message, 11, 22), ERROR_INVALID_PARAMETER);
    FAILS("a posted query", BroadcastSystemMessageW(BSF_QUERY | BSF_POSTMESSAGE, &to, message, 11, 22), ERROR_INVALID_PARAMETER);
#ifdef _WIN64
    info.cbSize = 1;
    FAILS("wrong cbSize", BroadcastSystemMessageExW(0, &to, message, 11, 22, &info), ERROR_INVALID_PARAMETER);
#endif
    pump();
    check("none of them was sent", counts(0, 0));
    DestroyWindow(child);
}

static BOOL told(const GUID *g) {
    const DWORD *a = (const DWORD *)&power.guid, *b = (const DWORD *)g;
    return power.count == 1 && a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3] && power.length == sizeof(DWORD);
}

static void powers(void) {
    static const GUID source = {0x5d3e9a59, 0xe9d5, 0x4b00, {0xa6, 0xbd, 0xff, 0x34, 0xff, 0x51, 0x65, 0x48}};
    static const GUID console = {0x6fe69556, 0x704a, 0x47a0, {0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47}};
    static const GUID unknown = {1, 2, 3, {4}};
    SYSTEM_POWER_STATUS s;
    GetSystemPowerStatus(&s);
    HPOWERNOTIFY h = RegisterPowerSettingNotification(first, &source, DEVICE_NOTIFY_WINDOW_HANDLE);
    check("a power setting", h != NULL);
    check("nothing during the call", power.count == 0);
    pump_power();
    check("its value comes", told(&source) && power.value == (s.ACLineStatus == 0 ? 1 : 0));
    power.count = 0;
    HPOWERNOTIFY c = RegisterPowerSettingNotification(first, &console, DEVICE_NOTIFY_WINDOW_HANDLE);
    pump_power();
    minwine_own("the console's display is on", c != h && told(&console) && power.value == 1);
    power.count = 0;
    HPOWERNOTIFY u = RegisterPowerSettingNotification(first, &unknown, DEVICE_NOTIFY_WINDOW_HANDLE);
    pump();
    check("an unknown setting has a handle and no value", u && !power.count);
    check("unregistered", UnregisterPowerSettingNotification(h) && UnregisterPowerSettingNotification(c) && UnregisterPowerSettingNotification(u));
    OWN_FAILS("a second time", UnregisterPowerSettingNotification(h), ERROR_INVALID_HANDLE);
    OWN_FAILS("no window", RegisterPowerSettingNotification(NULL, &source, 0), ERROR_INVALID_WINDOW_HANDLE);
    // Without a setting Windows' call faults (run r2), and the rest was not
    // reached there.
    FAILS("unknown flags", RegisterPowerSettingNotification(first, &source, 9), ERROR_INVALID_PARAMETER);

    HPOWERNOTIFY w = RegisterSuspendResumeNotification(first, DEVICE_NOTIFY_WINDOW_HANDLE);
    struct {
        void *callback, *context;
    } params = {(void *)proc, NULL}, none = {0};
    HPOWERNOTIFY cb = RegisterSuspendResumeNotification(&params, 2 /* DEVICE_NOTIFY_CALLBACK */);
    check("suspend and resume, a window and a callback", w && cb && w != cb);
    FAILS("a suspend handle is no power setting's", UnregisterPowerSettingNotification(w), ERROR_INVALID_HANDLE);
    check("unregistered too", UnregisterSuspendResumeNotification(w) && UnregisterSuspendResumeNotification(cb));
    FAILS("not twice", UnregisterSuspendResumeNotification(cb), ERROR_INVALID_HANDLE);
    FAILS("no callback", RegisterSuspendResumeNotification(&none, 2), ERROR_INVALID_PARAMETER);
    FAILS("suspend, no window", RegisterSuspendResumeNotification(NULL, 0), ERROR_INVALID_WINDOW_HANDLE);
}

static int faults;
static LONG WINAPI caught(EXCEPTION_POINTERS *p) {
    faults += p->ExceptionRecord->ExceptionCode == 0xE0001234;
    return EXCEPTION_CONTINUE_SEARCH;
}
static void CALLBACK timer(HWND h, UINT m, UINT_PTR id, DWORD t) {
    KillTimer(h, id);
    RaiseException(0xE0001234, 0, 0, NULL);
}

// The security functions given addresses that are not the program's: `bad` says
// which one. What they raise, if they do, ends in the TimerProc around them.
static int bad;
static void CALLBACK bad_security(HWND h, UINT m, UINT_PTR id, DWORD t) {
    HANDLE s = GetProcessWindowStation();
    SECURITY_INFORMATION which = DACL_SECURITY_INFORMATION;
    BYTE sd[1024];
    DWORD need;
    KillTimer(h, id);
    void *no = (void *)0x10;
    switch (bad) {
    case 0: GetUserObjectSecurity(s, &which, no, sizeof sd, &need); break;
    case 1: GetUserObjectSecurity(s, &which, sd, sizeof sd, no); break;
    case 2: GetUserObjectSecurity(s, no, sd, sizeof sd, &need); break;
    default: SetUserObjectSecurity(s, &which, no); break;
    }
}

static DWORD WINAPI watch(void *done) {
    if (WaitForSingleObject(done, 20000) == WAIT_TIMEOUT) {
        check("the window station stays usable", FALSE);
        ExitProcess(1);
    }
    return 0;
}

static void bad_addresses(void) {
    HANDLE done = CreateEventW(NULL, TRUE, FALSE, NULL), s = GetProcessWindowStation();
    HANDLE dog = CreateThread(NULL, 0, watch, done, 0, NULL);
    SECURITY_INFORMATION which = DACL_SECURITY_INFORMATION;
    BYTE sd[1024];
    BOOL ok = TRUE, on = TRUE;
    DWORD need;
    MSG m;
    SetUserObjectInformationW(GetCurrentProcess(), 7, &on, sizeof on);
    for (bad = 0; bad < 4; bad++) {
        SetTimer(NULL, 0, 10, bad_security);
        if (GetMessageW(&m, NULL, WM_TIMER, WM_TIMER)) DispatchMessageW(&m);
        ok &= GetUserObjectSecurity(s, &which, sd, sizeof sd, &need) && SetUserObjectSecurity(s, &which, sd);
    }
    SetEvent(done);
    WaitForSingleObject(dog, INFINITE);
    check("the window station stays usable after bad addresses", ok);
}

static void objects(void) {
    HWINSTA s = GetProcessWindowStation();
    char name[16];
    DWORD need = 0;
    check("the name in bytes", GetUserObjectInformationA(s, UOI_NAME, name, sizeof name, &need) && !lstrcmpA(name, "WinSta0") && need == 8);
    check("the type in bytes", GetUserObjectInformationA(s, UOI_TYPE, name, sizeof name, &need) && !lstrcmpA(name, "WindowStation") && need == 14);
    FAILS("a short buffer", GetUserObjectInformationA(s, UOI_NAME, name, 3, &need), ERROR_INSUFFICIENT_BUFFER);
    check("needs", need == 8);

    USEROBJECTFLAGS f = {TRUE, FALSE, WSF_VISIBLE}, now = {0};
    check("inherit it", SetUserObjectInformationW(s, UOI_FLAGS, &f, sizeof f));
    check("it is", GetUserObjectInformationW(s, UOI_FLAGS, &now, sizeof now, NULL) && now.fInherit && now.dwFlags == WSF_VISIBLE);
    f.fInherit = FALSE;
    check("no longer", SetUserObjectInformationA(s, UOI_FLAGS, &f, sizeof f) && GetUserObjectInformationA(s, UOI_FLAGS, &now, sizeof now, NULL) && !now.fInherit);
    FAILS("a name cannot be set", SetUserObjectInformationW(s, UOI_NAME, name, sizeof name), ERROR_INVALID_PARAMETER);
    FAILS("no object", SetUserObjectInformationW(NULL, UOI_FLAGS, &f, sizeof f), ERROR_INVALID_HANDLE);
    FAILS("too short", SetUserObjectInformationW(s, UOI_FLAGS, &f, 2), ERROR_INSUFFICIENT_BUFFER);

    // UOI_TIMERPROC_EXCEPTION_SUPPRESSION: TRUE, the default, discards what a
    // TimerProc raises.
    BOOL on = TRUE, off = FALSE;
    check("exception suppression", SetUserObjectInformationW(GetCurrentProcess(), 7, &on, sizeof on));
    FAILS("only for the current process", SetUserObjectInformationW(s, 7, &on, sizeof on), ERROR_INVALID_HANDLE);
    void *v = AddVectoredExceptionHandler(1, caught);
    MSG m;
    SetTimer(NULL, 0, 10, timer);
    if (GetMessageW(&m, NULL, WM_TIMER, WM_TIMER)) DispatchMessageW(&m);
    check("a TimerProc's exception is discarded", faults == 1);
    RemoveVectoredExceptionHandler(v);
    check("no suppression", SetUserObjectInformationW(GetCurrentProcess(), 7, &off, sizeof off));

    SECURITY_INFORMATION which = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    static BYTE sd[1024], again[1024];
    need = 0;
    FAILS("security, no room", GetUserObjectSecurity(s, &which, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER);
    check("security", need && need <= sizeof sd && GetUserObjectSecurity(s, &which, sd, sizeof sd, &need));
    check("a valid descriptor", IsValidSecurityDescriptor(sd) && GetSecurityDescriptorLength(sd) == need);
    SECURITY_DESCRIPTOR open;
    InitializeSecurityDescriptor(&open, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorDacl(&open, TRUE, NULL, FALSE);
    which = DACL_SECURITY_INFORMATION;
    check("a new DACL", SetUserObjectSecurity(s, &which, &open));
    BOOL present = FALSE, defaulted;
    ACL *acl = (ACL *)1;
    check("is there", GetUserObjectSecurity(s, &which, again, sizeof again, &need) && GetSecurityDescriptorDacl(again, &present, &acl, &defaulted) && present && !acl);
    FAILS("security of no object", GetUserObjectSecurity(NULL, &which, sd, sizeof sd, &need), ERROR_INVALID_HANDLE);
    FAILS("set for no object", SetUserObjectSecurity(NULL, &which, &open), ERROR_INVALID_HANDLE);
}

void entry(void) {
    begin();
    message = RegisterWindowMessageW(L"P12 broadcast");
    reg(L"P12System", proc);
    first = CreateWindowExW(0, L"P12System", L"", WS_OVERLAPPEDWINDOW, 0, 0, 50, 50, NULL, NULL, NULL, NULL);
    second = CreateWindowExW(0, L"P12System", L"", WS_POPUP, 0, 0, 50, 50, NULL, NULL, NULL, NULL);
    pump();
    broadcasts();
    powers();
    objects();
    bad_addresses();
    DestroyWindow(second);
    DestroyWindow(first);
    end();
}
