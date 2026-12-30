// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1640 and D1641: exports that a D3D12 game imports: the Windows
// Runtime's two functions, a byte stream on an IStream, SymFromAddrW,
// WinHttpSetCredentials, vcruntime140's own names, and the forwarders of
// kernel32 and cryptsp. Self-checking; the rules are Learn's or inferred, as the
// decisions say.
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>
#include <winhttp.h>

static int failed;

static void check(const char *what, unsigned long got, unsigned long want) {
    if (got != want) {
        failed++;
        printf("FAILED %s: %08lx, not %08lx\n", what, got, want);
    }
}

static FARPROC of(const char *dll, const char *name) {
    HMODULE m = LoadLibraryA(dll);
    FARPROC f = m ? GetProcAddress(m, name) : NULL;
    if (!f) {
        failed++;
        printf("FAILED %s!%s is missing\n", dll, name);
        ExitProcess(1);
    }
    return f;
}

// An HSTRING, as C++/WinRT's headers lay it out.
typedef struct {
    UINT32 flags, length, padding[2];
    const WCHAR *text;
} String;

static void runtime(void) {
    typedef HRESULT(WINAPI * Factory)(String *, REFIID, void **);
    typedef BOOL(WINAPI * Originate)(HRESULT, String *, IUnknown *);
    Factory factory = (Factory)(void *)of("combase.dll", "RoGetActivationFactory");
    Originate originate = (Originate)(void *)of("combase.dll", "RoOriginateLanguageException");
    String class = {1, 21, {0, 0}, L"Windows.Foundation.Uri"}, message = {1, 5, {0, 0}, L"brokenX"};
    IErrorInfo *info = NULL;
    BSTR text = NULL;
    void *p = &p;
    check("factory: no place", factory(&class, &IID_IUnknown, NULL), E_INVALIDARG);
    check("factory: no apartment", factory(&class, &IID_IUnknown, &p), CO_E_NOTINITIALIZED);
    check("factory: nothing", p != NULL, 0);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    p = &p;
    check("factory: no class", factory(&class, &IID_IUnknown, &p), REGDB_E_CLASSNOTREG);
    check("factory: nothing either", p != NULL, 0);
    check("originate: a success", originate(S_OK, &message, NULL), FALSE);
    check("no error object", GetErrorInfo(0, &info), S_FALSE);
    check("originate", originate(E_FAIL, &message, NULL), TRUE);
    check("the error object", GetErrorInfo(0, &info), S_OK);
    check("its text", IErrorInfo_GetDescription(info, &text), S_OK);
    check("the text", text && !wcscmp(text, L"broke"), 1);
    SysFreeString(text);
    IErrorInfo_Release(info);
    check("originate: no text", originate(E_FAIL, NULL, NULL), TRUE);
    SetErrorInfo(0, NULL);
}

// IMFByteStream's methods by their places (mfobjects.h).
typedef HRESULT(WINAPI * Out)(void *, void *);
typedef HRESULT(WINAPI * Transfer)(void *, void *, ULONG, ULONG *);
typedef HRESULT(WINAPI * Begin)(void *, void *, ULONG, void *, IUnknown *);
typedef HRESULT(WINAPI * End)(void *, void *, ULONG *);
typedef HRESULT(WINAPI * Set)(void *, ULONGLONG);
typedef HRESULT(WINAPI * Seek)(void *, DWORD, LONGLONG, DWORD, ULONGLONG *);
#define M(object, slot, type) ((type)(*(void ***)(object))[slot])

typedef struct {
    void **vtbl;
    HANDLE done;
    void *stream;
    HRESULT ended;
    ULONG got;
} Callback;
static HRESULT WINAPI cb_query(Callback *c, REFIID iid, void **out) {
    (void)iid;
    *out = c;
    return S_OK;
}
static ULONG WINAPI cb_count(Callback *c) {
    (void)c;
    return 1;
}
static HRESULT WINAPI cb_parameters(Callback *c, DWORD *flags, DWORD *queue) {
    (void)c, (void)flags, (void)queue;
    return E_NOTIMPL;
}
static HRESULT WINAPI cb_invoke(Callback *c, void *result) {
    c->ended = M(c->stream, 11, End)(c->stream, result, &c->got);
    SetEvent(c->done);
    return S_OK;
}

static void bytes(void) {
    static void *vtbl[] = {(void *)cb_query, (void *)cb_count, (void *)cb_count, (void *)cb_parameters,
                           (void *)cb_invoke};
    typedef HRESULT(WINAPI * Create)(IStream *, void **);
    Create create = (Create)(void *)of("mfplat.dll", "MFCreateMFByteStreamOnStream");
    HRESULT(WINAPI * startup)(ULONG, DWORD) = (void *)of("mfplat.dll", "MFStartup");
    IStream *s = NULL;
    void *b = NULL;
    char data[16] = {0};
    ULONG n = 0;
    ULONGLONG at = 0;
    DWORD flag = 7;
    Callback c = {vtbl, CreateEventW(NULL, FALSE, FALSE, NULL), NULL, E_FAIL, 0};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    check("stream: none", create(NULL, &b), E_POINTER);
    check("stream: no place", create(s, NULL), E_POINTER);
    check("stream", create(s, &b), S_OK);
    check("write", M(b, 12, Transfer)(b, "0123456789", 10, &n), S_OK);
    check("written", n, 10);
    check("length", M(b, 4, Out)(b, &at), S_OK);
    check("the length", (ULONG)at, 10);
    check("at the end", M(b, 8, Out)(b, &flag), S_OK);
    check("the end", flag, TRUE);
    check("move", M(b, 7, Set)(b, 2), S_OK);
    check("position", M(b, 6, Out)(b, &at), S_OK);
    check("the position", (ULONG)at, 2);
    check("not at the end", M(b, 8, Out)(b, &flag) + flag, FALSE);
    check("read", M(b, 9, Transfer)(b, data, 3, &n), S_OK);
    check("the bytes", n == 3 && !memcmp(data, "234", 3), 1);
    check("seek", M(b, 15, Seek)(b, 1, -1, 0, &at), S_OK);
    check("where", (ULONG)at, 4);
    check("seek from nowhere", M(b, 15, Seek)(b, 9, 0, 0, &at), E_INVALIDARG);
    check("capabilities", M(b, 3, Out)(b, &flag), S_OK);
    check("readable, seekable", flag & 5, 5);
    check("startup", startup(0x20070, 0), S_OK);
    c.stream = b;
    check("begin", M(b, 10, Begin)(b, data, 16, &c, NULL), S_OK);
    check("callback", WaitForSingleObject(c.done, 10000), WAIT_OBJECT_0);
    check("end", c.ended, S_OK);
    check("the rest", c.got == 6 && !memcmp(data, "456789", 6), 1);
    check("end of nothing", M(b, 11, End)(b, NULL, &n), E_INVALIDARG);
    check("flush", M(b, 16, HRESULT(WINAPI *)(void *))(b), S_OK);
    IUnknown_Release((IUnknown *)b);
    check("the last reference", IStream_Release(s), 0);
    CloseHandle(c.done);
}

typedef struct {
    ULONG SizeOfStruct, TypeIndex;
    ULONG64 Reserved[2];
    ULONG Index, Size;
    ULONG64 ModBase;
    ULONG Flags;
    ULONG64 Value, Address;
    ULONG Register, Scope, Tag, NameLen, MaxNameLen;
    WCHAR Name[64];
} Symbol;

static void symbols(void) {
    typedef BOOL(WINAPI * Init)(HANDLE, PCSTR, BOOL);
    typedef BOOL(WINAPI * From)(HANDLE, DWORD64, DWORD64 *, Symbol *);
    Init init = (Init)(void *)of("dbghelp.dll", "SymInitialize");
    From from = (From)(void *)of("dbghelp.dll", "SymFromAddrW");
    Symbol s = {0};
    DWORD64 above = 0, at = (DWORD_PTR)GetProcAddress(GetModuleHandleA("combase.dll"), "CoInitializeEx");
    s.SizeOfStruct = 88;
    s.MaxNameLen = 64;
    init((HANDLE)4, NULL, FALSE);
    check("symbol", from((HANDLE)4, at + 1, &above, &s), TRUE);
    check("its name", !wcscmp(s.Name, L"CoInitializeEx") && s.NameLen == 14 && above == 1, 1);
    s.MaxNameLen = 3;
    s.Name[3] = L'#';
    check("symbol, little room", from((HANDLE)4, at, NULL, &s), TRUE);
    check("its short name", !wcscmp(s.Name, L"Co") && s.Name[3] == L'#', 1);
}

static void credentials(void) {
    typedef BOOL(WINAPI * Credentials)(HINTERNET, DWORD, DWORD, LPCWSTR, LPCWSTR, void *);
    typedef HINTERNET(WINAPI * Open)(LPCWSTR, DWORD, LPCWSTR, LPCWSTR, DWORD);
    typedef BOOL(WINAPI * Close)(HINTERNET);
    Credentials set = (Credentials)(void *)of("winhttp.dll", "WinHttpSetCredentials");
    HINTERNET s = ((Open)(void *)of("winhttp.dll", "WinHttpOpen"))(NULL, 1, NULL, NULL, 0);
    SetLastError(0);
    check("credentials: no handle", set(NULL, 0, 1, L"u", L"p", NULL), FALSE);
    check("its error", GetLastError(), ERROR_INVALID_HANDLE);
    check("credentials: a session", set(s, 0, 1, L"u", L"p", NULL), FALSE);
    check("the session's error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    ((Close)(void *)of("winhttp.dll", "WinHttpCloseHandle"))(s);
}

static void names(void) {
    static const char *const kernel[] = {"OpenProcessToken", "SetThreadToken",       "CreateProcessAsUserA",
                                         "CreateProcessAsUserW", "timeBeginPeriod",  "timeEndPeriod",
                                         "timeGetDevCaps",   "timeGetSystemTime",    "timeGetTime"};
    static const char *const crypt[] = {"CryptGenKey", "CryptEncrypt", "CryptSignHashW", "CryptGetProvParam"};
    DWORD(WINAPI * now)(void) = (void *)of("kernel32.dll", "timeGetTime");
    BOOL(WINAPI * open)(HANDLE, DWORD, HANDLE *) = (void *)of("api-ms-win-core-processthreads-l1-1-8.dll", "OpenProcessToken");
    DWORD(__cdecl * file)(HMODULE, WCHAR *, DWORD) = (void *)of("vcruntime140.dll", "__vcrt_GetModuleFileNameW");
    HMODULE(__cdecl * load)(LPCWSTR, HANDLE, DWORD) = (void *)of("vcruntime140.dll", "__vcrt_LoadLibraryExW");
    BOOL(__cdecl * section)(CRITICAL_SECTION *, DWORD, DWORD) =
        (void *)of("vcruntime140.dll", "__vcrt_InitializeCriticalSectionEx");
    WCHAR a[MAX_PATH], b[MAX_PATH];
    CRITICAL_SECTION cs;
    HANDLE token = NULL;
    HMODULE m;
    unsigned i;
    for (i = 0; i < sizeof kernel / sizeof *kernel; i++)
        of("kernel32.dll", kernel[i]);
    for (i = 0; i < sizeof crypt / sizeof *crypt; i++)
        check(crypt[i], of("cryptsp.dll", crypt[i]) == of("advapi32.dll", crypt[i]), 1);
    check("the time", now() != 0, 1);
    check("a token", open(GetCurrentProcess(), TOKEN_QUERY, &token), TRUE);
    CloseHandle(token);
    check("a path", file(NULL, a, MAX_PATH) == GetModuleFileNameW(NULL, b, MAX_PATH) && !wcscmp(a, b), 1);
    m = load(L"version.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    check("a module", m && m == GetModuleHandleW(L"version.dll"), 1);
    check("a section", section(&cs, 100, 0), TRUE);
    EnterCriticalSection(&cs);
    LeaveCriticalSection(&cs);
    DeleteCriticalSection(&cs);
}

#ifdef _WIN64
// The handler's answers for a frame without a `__try` block: an exception must not
// leave, an unwind goes on. The child ends in terminate.
static void no_exception(int child) {
    typedef DWORD(WINAPI * Handler)(EXCEPTION_RECORD *, void *, CONTEXT *, void *);
    Handler handler = (Handler)(void *)of("vcruntime140.dll", "__C_specific_handler_noexcept");
    struct {
        ULONG64 pc, base;
        void *entry;
        ULONG64 frame, target;
        CONTEXT *context;
        void *handler;
        DWORD *scopes;
        void *history;
        DWORD index, fill;
    } dc = {0};
    DWORD none = 0;
    CONTEXT context;
    EXCEPTION_RECORD record = {0};
    WCHAR line[MAX_PATH + 32];
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    memset(&context, 0, sizeof context);
    dc.scopes = &none;
    dc.context = &context;
    record.ExceptionCode = 0xE0000001;
    if (child) {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        handler(&record, NULL, &context, &dc);
        ExitProcess(77);
    }
    record.ExceptionFlags = 2; // EXCEPTION_UNWINDING
    check("an unwind", handler(&record, NULL, &context, &dc), 1);
    line[0] = L'"';
    GetModuleFileNameW(NULL, line + 1, MAX_PATH);
    wcscat(line, L"\" child");
    check("a child", CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi), TRUE);
    check("its end", WaitForSingleObject(pi.hProcess, 20000), WAIT_OBJECT_0);
    GetExitCodeProcess(pi.hProcess, &code);
    check("terminated", code != 0 && code != 77 && code != STILL_ACTIVE, 1);
}
#endif

int main(int argc, char **argv) {
    (void)argv;
#ifdef _WIN64
    no_exception(argc > 1);
#else
    (void)argc;
#endif
    names();
    runtime();
    bytes();
    symbols();
    credentials();
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
