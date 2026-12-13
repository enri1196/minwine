// level: kernel32-only
// link: user32 wtsapi32 uiautomationcore mfplat mf mfreadwrite
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, Hogwarts Legacy (D858): the DLLs its main exe
// (Phoenix/Binaries/Win64/HogwartsLegacy.exe) imports that minwine lacked.
// The static imports below are themselves the first check: the loader
// refused the exe with "wtsapi32.dll not found" before.
//
// - wtsapi32 (D858): WTSRegisterSessionNotification with either flag on a
//   window is TRUE (twice: a second registration is allowed, Learn), and
//   WTSUnRegisterSessionNotification once per registration is TRUE; no
//   WM_WTSSESSION_CHANGE arrives. A NULL window, a destroyed window's
//   handle and flags other than NOTIFY_FOR_THIS_SESSION and
//   NOTIFY_FOR_ALL_SESSIONS are FALSE with ERROR_INVALID_PARAMETER
//   (inferred: Learn names no code).
// - uiautomationcore (D858), with no UI Automation client running:
//   UiaClientsAreListening is FALSE; UiaRaiseAutomationEvent and
//   UiaRaiseAutomationPropertyChangedEvent are S_OK and leave the
//   provider's reference count as it was (Learn: UI Automation takes a
//   reference for the handlers and drops it when they finish); a NULL
//   provider is E_INVALIDARG (inferred). UiaReturnRawElementProvider(hwnd,
//   0, 0, NULL) is 0 (Learn). UiaHostProviderFromHwnd is E_INVALIDARG with
//   a NULL provider for a NULL or destroyed window or a NULL out pointer
//   (inferred). Two answers are minwine's limits, not Windows': the host
//   provider for a window is E_NOTIMPL with a NULL provider (Windows makes
//   one), and UiaReturnRawElementProvider with a provider for
//   UiaRootObjectId is 0 (Windows returns a key for the client).
// - mfplat, mf, mfreadwrite are absent DLLs (D735): imported statically
//   and never called, the modules are loaded from System32; LoadLibraryW
//   gives the same module and GetProcAddress of a function Windows'
//   DLL exports is NULL with ERROR_PROC_NOT_FOUND.
//
// Self-checking (D49, oracle = no): Wine's wtsapi32 accepts any window and
// flags, and minwine's two limits differ from Windows; no native run has
// been made. Prints a named line per check, "FAIL <name> got <value> want
// <value>" for each difference, then "m11 hogwarts dlls: pass|fail", and
// exits with the failure count. Prints no address or host path.

#include "k32.h"
#include <wtsapi32.h>

__declspec(dllimport) BOOL WINAPI UiaClientsAreListening(void);
__declspec(dllimport) HRESULT WINAPI UiaHostProviderFromHwnd(HWND, void **);
__declspec(dllimport) HRESULT WINAPI UiaRaiseAutomationEvent(void *, int);
__declspec(dllimport) HRESULT WINAPI UiaRaiseAutomationPropertyChangedEvent(void *, int, VARIANT, VARIANT);
__declspec(dllimport) LRESULT WINAPI UiaReturnRawElementProvider(HWND, WPARAM, LPARAM, void *);
__declspec(dllimport) HRESULT WINAPI MFStartup(ULONG, DWORD);
__declspec(dllimport) HRESULT WINAPI MFCreateTopology(void **);
__declspec(dllimport) HRESULT WINAPI MFCreateSinkWriterFromURL(LPCWSTR, void *, void *, void **);

/// `UIA_AutomationFocusChangedEventId`, `UIA_NamePropertyId`,
/// `UiaRootObjectId` (uiautomationclient.h, uiautomationcoreapi.h).
#define FOCUS_CHANGED_EVENT 20005
#define NAME_PROPERTY 30005
#define ROOT_OBJECT_ID (-25)

static int failures;

static void expect(const char *name, long long got, long long want) {
    out(name);
    out(" ");
    dec(got);
    out("\n");
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void expect_hr(const char *name, HRESULT got, HRESULT want) {
    out(name);
    out(" ");
    hex((DWORD)got);
    out("\n");
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        hex((DWORD)got);
        out(" want ");
        hex((DWORD)want);
        out("\n");
    }
}

static WCHAR lower(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}

/// Does `s` end with `tail`, ignoring ASCII case?
static int ends_with_ci(const WCHAR *s, const WCHAR *tail) {
    int n = 0, m = 0;
    while (s[n])
        n++;
    while (tail[m])
        m++;
    if (m > n)
        return 0;
    for (int i = 0; i < m; i++)
        if (lower(s[n - m + i]) != lower(tail[i]))
            return 0;
    return 1;
}

/// The module `dll` is loaded from System32.
static void from_system32(const char *name, const WCHAR *dll, const WCHAR *tail) {
    WCHAR path[MAX_PATH];
    HMODULE m = GetModuleHandleW(dll);
    DWORD n = m ? GetModuleFileNameW(m, path, MAX_PATH) : 0;
    expect(name, n > 0 && ends_with_ci(path, tail), 1);
}

// ------------------------------------------------------------ windows

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    return DefWindowProcW(w, m, wp, lp);
}

/// A message-only window of class m11_hogwarts.
static HWND window(void) {
    return CreateWindowExW(0, L"m11_hogwarts", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, GetModuleHandleW(NULL), NULL);
}

// ------------------------------------------------------------ wtsapi32

static void wtsapi32(HWND w, HWND stale) {
    from_system32("wts-loaded", L"wtsapi32.dll", L"\\System32\\wtsapi32.dll");
    expect("wts-register-this", WTSRegisterSessionNotification(w, NOTIFY_FOR_THIS_SESSION), 1);
    expect("wts-register-all", WTSRegisterSessionNotification(w, NOTIFY_FOR_ALL_SESSIONS), 1);

    SetLastError(0);
    expect("wts-register-null", WTSRegisterSessionNotification(NULL, NOTIFY_FOR_THIS_SESSION), 0);
    expect("wts-register-null-error", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0);
    expect("wts-register-stale", WTSRegisterSessionNotification(stale, NOTIFY_FOR_THIS_SESSION), 0);
    expect("wts-register-stale-error", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0);
    expect("wts-register-flags", WTSRegisterSessionNotification(w, 2), 0);
    expect("wts-register-flags-error", GetLastError(), ERROR_INVALID_PARAMETER);

    // The session never changes: nothing is posted to the window.
    MSG m;
    expect("wts-no-message", PeekMessageW(&m, w, WM_WTSSESSION_CHANGE, WM_WTSSESSION_CHANGE, PM_REMOVE), 0);

    expect("wts-unregister-1", WTSUnRegisterSessionNotification(w), 1);
    expect("wts-unregister-2", WTSUnRegisterSessionNotification(w), 1);
    SetLastError(0);
    expect("wts-unregister-null", WTSUnRegisterSessionNotification(NULL), 0);
    expect("wts-unregister-null-error", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0);
    expect("wts-unregister-stale", WTSUnRegisterSessionNotification(stale), 0);
    expect("wts-unregister-stale-error", GetLastError(), ERROR_INVALID_PARAMETER);
}

// ------------------------------------------------------------ uiautomationcore

/// A provider: an object whose vtable has IRawElementProviderSimple's
/// seven slots and counts its references and the other calls.
struct provider {
    void **vtbl;
    LONG refs;
    LONG calls;
};

static HRESULT WINAPI p_query(struct provider *p, REFIID iid, void **out) {
    (void)iid;
    p->calls++;
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI p_addref(struct provider *p) {
    return ++p->refs;
}
static ULONG WINAPI p_release(struct provider *p) {
    return --p->refs;
}
static HRESULT WINAPI p_other(struct provider *p) {
    p->calls++;
    return E_FAIL;
}

static void *provider_vtbl[7] = {
    (void *)p_query, (void *)p_addref, (void *)p_release, (void *)p_other,
    (void *)p_other, (void *)p_other,  (void *)p_other,
};

static void uiautomationcore(HWND w, HWND stale) {
    from_system32("uia-loaded", L"uiautomationcore.dll", L"\\System32\\uiautomationcore.dll");
    expect("uia-clients-listening", UiaClientsAreListening(), 0);

    struct provider p = {provider_vtbl, 1, 0};
    expect_hr("uia-raise-event", UiaRaiseAutomationEvent(&p, FOCUS_CHANGED_EVENT), S_OK);
    expect("uia-raise-event-refs", p.refs, 1);
    expect_hr("uia-raise-event-null", UiaRaiseAutomationEvent(NULL, FOCUS_CHANGED_EVENT), E_INVALIDARG);
    VARIANT empty;
    empty.vt = VT_EMPTY;
    expect_hr("uia-raise-property", UiaRaiseAutomationPropertyChangedEvent(&p, NAME_PROPERTY, empty, empty), S_OK);
    expect("uia-raise-property-refs", p.refs, 1);
    expect_hr("uia-raise-property-null", UiaRaiseAutomationPropertyChangedEvent(NULL, NAME_PROPERTY, empty, empty),
              E_INVALIDARG);

    expect("uia-return-destroyed", UiaReturnRawElementProvider(w, 0, 0, NULL), 0);
    // minwine's limit: no client can connect, so no key (Windows gives one).
    expect("uia-return-root-limit", UiaReturnRawElementProvider(w, 0, ROOT_OBJECT_ID, &p), 0);
    expect("uia-return-root-refs", p.refs, 1);

    void *host = (void *)1;
    expect_hr("uia-host-null-window", UiaHostProviderFromHwnd(NULL, &host), E_INVALIDARG);
    expect("uia-host-null-window-provider", host == NULL, 1);
    host = (void *)1;
    expect_hr("uia-host-stale", UiaHostProviderFromHwnd(stale, &host), E_INVALIDARG);
    expect("uia-host-stale-provider", host == NULL, 1);
    expect_hr("uia-host-null-out", UiaHostProviderFromHwnd(w, NULL), E_INVALIDARG);
    // minwine's limit: no host provider object (Windows makes one).
    host = (void *)1;
    expect_hr("uia-host-window-limit", UiaHostProviderFromHwnd(w, &host), E_NOTIMPL);
    expect("uia-host-window-provider", host == NULL, 1);
    expect("uia-provider-calls", p.calls, 0);
}

// ------------------------------------------------------------ absent DLLs

static void absent(const char *name, const WCHAR *dll, const WCHAR *tail, const char *function) {
    char n[64];
    int i = 0;
    for (const char *s = name; *s; s++)
        n[i++] = *s;
    const char *suffix[] = {"-static", "-load", "-proc", "-proc-error"};
    HMODULE m = GetModuleHandleW(dll);
    for (int k = 0; k < 4; k++) {
        int j = i;
        for (const char *s = suffix[k]; *s; s++)
            n[j++] = *s;
        n[j] = 0;
        if (k == 0) {
            from_system32(n, dll, tail);
        } else if (k == 1) {
            HMODULE l = LoadLibraryW(dll);
            expect(n, l != NULL && l == m, 1);
            if (l)
                FreeLibrary(l);
        } else if (k == 2) {
            SetLastError(0);
            expect(n, GetProcAddress(m, function) == NULL, 1);
        } else {
            expect(n, GetLastError(), ERROR_PROC_NOT_FOUND);
        }
    }
}

static void absent_dlls(void) {
    // Referenced, never called: the static imports are bound to thunks.
    void *volatile imports[3] = {(void *)MFStartup, (void *)MFCreateTopology, (void *)MFCreateSinkWriterFromURL};
    expect("absent-imports-bound", imports[0] && imports[1] && imports[2], 1);
    absent("absent-mfplat", L"mfplat.dll", L"\\System32\\mfplat.dll", "MFCreateAttributes");
    absent("absent-mf", L"mf.dll", L"\\System32\\mf.dll", "MFCreateMediaSession");
    absent("absent-mfreadwrite", L"mfreadwrite.dll", L"\\System32\\mfreadwrite.dll", "MFCreateSourceReaderFromURL");
}

void entry(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_hogwarts";
    expect("window-class", RegisterClassW(&wc) != 0, 1);
    HWND w = window();
    HWND stale = window();
    expect("window", w != NULL && stale != NULL, 1);
    expect("window-stale", DestroyWindow(stale) && !IsWindow(stale), 1);

    wtsapi32(w, stale);
    uiautomationcore(w, stale);
    absent_dlls();
    DestroyWindow(w);

    out(failures ? "m11 hogwarts dlls: fail\n" : "m11 hogwarts dlls: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
