// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 20 (D313 to D316): manifests and activation contexts,
// self-checking. Every expected value is one native probe runs r1 to r3
// printed (docs/m9-evidence/task20-actctx-probe-r{1,2,3}-windows); values
// that depend on the build (versions, cookies' stack half) are compared
// with what the same process reports, not with constants. It prints
// "FAIL <name> <got> <expected>" per failed check, "<family>: ok|fail" per
// family and "m9 actctx: pass|fail"; its exit code is the number of
// failures. Families:
// - process: copies of itself with an external <exe>.manifest each, run as
//   children that check their own version answer, code page, settings and
//   comctl32 redirection, and manifests CreateProcess refuses;
// - create: CreateActCtxW from files, argument errors, the parser limits;
// - query: QueryActCtxW's classes, sizes and errors;
// - stack: cookies, nesting, out-of-order, stale and bogus deactivation;
// - lifetime: references and zombies;
// - find: FindActCtxSectionString/Guid;
// - threads: the context a new thread, a pool callback and an APC see.
// Embedded manifests need UpdateResource (Task 41), so they are the
// probe's (run r1), not this fixture's.

#pragma clang diagnostic ignored "-Wunused-function"

#include "k32.h"
#include <stddef.h>
#include <winternl.h>

#ifdef __i386__
#include "seh32.h"
#define ARCH "x86"
#define ARCH_W L"x86"
#else
#define ARCH "amd64"
#define ARCH_W L"amd64"
#endif

typedef NTSTATUS(NTAPI *rtl_mb2u_fn)(PWCH, ULONG, PULONG, const CHAR *, ULONG);
typedef NTSTATUS(NTAPI *rtl_get_version_fn)(RTL_OSVERSIONINFOW *);
typedef NTSTATUS(NTAPI *rtl_activate_fn)(ULONG, HANDLE, ULONG_PTR *);
typedef NTSTATUS(NTAPI *rtl_find_string_fn)(ULONG, const GUID *, ULONG, const UNICODE_STRING *, PVOID);
typedef BOOL(WINAPI *settings_fn)(DWORD, HANDLE, PCWSTR, PCWSTR, PWSTR, SIZE_T, SIZE_T *);

static rtl_mb2u_fn RtlMultiByteToUnicodeN_;
static rtl_get_version_fn RtlGetVersion_;
static rtl_activate_fn RtlActivateActivationContext_;
static rtl_find_string_fn RtlFindActivationContextSectionString_;
static settings_fn QueryActCtxSettingsW_;

static int fails, family_fails;
static char pfx[48];

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void fail(const char *name, long long got, long long want) {
    out("FAIL ");
    out(pfx);
    out(name);
    out(" ");
    dec(got);
    out(" ");
    dec(want);
    out("\n");
    fails++;
    family_fails++;
}

#define CHECK(name, got, want)                               \
    do {                                                     \
        long long g_ = (long long)(got), w_ = (long long)(want); \
        if (g_ != w_)                                        \
            fail(name, g_, w_);                              \
    } while (0)

static void family_done(const char *name) {
    out(pfx);
    out(name);
    out(family_fails ? ": fail\n" : ": ok\n");
    family_fails = 0;
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wput_a(WCHAR *d, const char *s) {
    while (*s)
        *d++ = (WCHAR)(unsigned char)*s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
    return d;
}

static int wstarts(const WCHAR *s, const WCHAR *p) {
    while (*p)
        if (*s++ != *p++)
            return 0;
    return 1;
}

static int wends(const WCHAR *s, unsigned n, const WCHAR *tail) {
    unsigned t = wlen(tail);
    if (t > n)
        return 0;
    for (unsigned i = 0; i < t; i++)
        if (s[n - t + i] != tail[i])
            return 0;
    return 1;
}

static void resolve(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    RtlMultiByteToUnicodeN_ = (rtl_mb2u_fn)GetProcAddress(nt, "RtlMultiByteToUnicodeN");
    RtlGetVersion_ = (rtl_get_version_fn)GetProcAddress(nt, "RtlGetVersion");
    RtlActivateActivationContext_ = (rtl_activate_fn)GetProcAddress(nt, "RtlActivateActivationContext");
    RtlFindActivationContextSectionString_ =
        (rtl_find_string_fn)GetProcAddress(nt, "RtlFindActivationContextSectionString");
    QueryActCtxSettingsW_ = (settings_fn)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "QueryActCtxSettingsW");
}

static unsigned char big[1 << 16];
static WCHAR wbuf[4096];
static WCHAR self_path[MAX_PATH], dir[MAX_PATH];

// ------------------------------------------------------------ manifests

#define XMLDECL "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
#define ASM_OPEN "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
#define ASM_CLOSE "</assembly>\r\n"
#define IDENTITY \
    "<assemblyIdentity type=\"win32\" name=\"minwine.fixture.actctx\" version=\"1.0.0.0\" processorArchitecture=\"" ARCH "\"/>\r\n"
#define COMPAT(list) \
    "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application>" list "</application></compatibility>\r\n"
#define OS_WIN81 "<supportedOS Id=\"{1f676c76-80e1-4239-95bb-83d0f6d0da78}\"/>"
#define OS_WIN10 "<supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/>"
#define WS(list) \
    "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>" list "</windowsSettings></application>\r\n"
#define ACP(v) "<activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">" v "</activeCodePage>"
#define DPIAWARE(v) "<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">" v "</dpiAware>"
#define COMCTL6 \
    "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" " \
    "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"      \
    "</dependentAssembly></dependency>\r\n"
#define APP(body) XMLDECL ASM_OPEN IDENTITY body ASM_CLOSE

static int write_file(const WCHAR *path, const void *p, unsigned n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD w = 0;
    BOOL ok = n == 0 || WriteFile(f, p, n, &w, 0);
    CloseHandle(f);
    return ok && w == n ? 0 : (int)GetLastError();
}

// ------------------------------------------------------------ children

static void child_version(int os) {
    OSVERSIONINFOEXW v;
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    CHECK("GetVersionExW", GetVersionExW((OSVERSIONINFOW *)&v), 1);
    RTL_OSVERSIONINFOW rv;
    zero(&rv, sizeof rv);
    rv.dwOSVersionInfoSize = sizeof rv;
    RtlGetVersion_(&rv);
    DWORD major = os == 10 ? rv.dwMajorVersion : 6, minor = os == 10 ? rv.dwMinorVersion : os == 81 ? 3 : 2;
    DWORD build = os == 10 ? rv.dwBuildNumber : os == 81 ? 9600 : 9200;
    CHECK("version-major", v.dwMajorVersion, major);
    CHECK("version-minor", v.dwMinorVersion, minor);
    CHECK("version-build", v.dwBuildNumber, build);
    CHECK("GetVersion", GetVersion(), build << 16 | minor << 8 | major);
    CHECK("RtlGetVersion-unchanged", rv.dwMajorVersion >= 10, 1);
    OSVERSIONINFOEXW w;
    zero(&w, sizeof w);
    w.dwOSVersionInfoSize = sizeof w;
    w.dwMajorVersion = 6;
    w.dwMinorVersion = 3;
    ULONGLONG m = VerSetConditionMask(VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL), VER_MINORVERSION,
                                      VER_GREATER_EQUAL);
    SetLastError(0);
    BOOL r = VerifyVersionInfoW(&w, VER_MAJORVERSION | VER_MINORVERSION, m);
    CHECK("verify-ge-6.3", r, os != 8);
    if (!r)
        CHECK("verify-ge-6.3-error", GetLastError(), 1150);
}

static void child_codepage(int utf8) {
    CHECK("GetACP", GetACP(), utf8 ? 65001 : 1252);
    CPINFO ci;
    zero(&ci, sizeof ci);
    GetCPInfo(CP_ACP, &ci);
    CHECK("GetCPInfo-max", ci.MaxCharSize, utf8 ? 4 : 1);
    WCHAR w[4] = {0};
    CHECK("MultiByteToWideChar-c3a9", MultiByteToWideChar(CP_ACP, 0, "\xc3\xa9", 2, w, 4), utf8 ? 1 : 2);
    CHECK("MultiByteToWideChar-c3a9-unit", w[0], utf8 ? 0xE9 : 0xC3);
    char a[8] = {0};
    WCHAR euro[1] = {0x20AC};
    CHECK("WideCharToMultiByte-20ac", WideCharToMultiByte(CP_ACP, 0, euro, 1, a, 8, 0, 0), utf8 ? 3 : 1);
    CHECK("WideCharToMultiByte-20ac-byte", (unsigned char)a[0], utf8 ? 0xE2 : 0x80);
    WCHAR r[4] = {0};
    ULONG got = 0;
    CHECK("RtlMultiByteToUnicodeN", (DWORD)RtlMultiByteToUnicodeN_(r, sizeof r, &got, "\xc3\xa9", 2), 0);
    CHECK("RtlMultiByteToUnicodeN-bytes", got, utf8 ? 2 : 4);
    CHECK("RtlMultiByteToUnicodeN-unit", r[0], utf8 ? 0xE9 : 0xC3);
}

static void child_setting(const WCHAR *name, const WCHAR *want) {
    SIZE_T n = 0;
    zero(wbuf, 256);
    SetLastError(0);
    BOOL ok = QueryActCtxSettingsW_(0, 0, 0, name, wbuf, 200, &n);
    if (!want) {
        CHECK("settings-absent", ok, 0);
        CHECK("settings-absent-error", GetLastError(), 14007);
        return;
    }
    CHECK("settings", ok, 1);
    CHECK("settings-chars", n, wlen(want) + 1);
    CHECK("settings-text", wstarts(wbuf, want) && wlen(wbuf) == wlen(want), 1);
}

static void child_comctl(int v6) {
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    CHECK("find-dll-comctl32",
          FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d), 1);
    CHECK("find-dll-format", d.ulDataFormatVersion, 1);
    CHECK("find-dll-len", d.ulLength, 20);
    if (v6)
        CHECK("find-dll-roster", d.ulAssemblyRosterIndex, 2);
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    CHECK("find-class-Button",
          FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_WINDOW_CLASS_REDIRECTION, L"Button", &d), 1);
    if (d.lpData && d.ulLength >= 16) {
        DWORD *e = (DWORD *)d.lpData;
        const WCHAR *name = (const WCHAR *)((char *)d.lpData + e[3]);
        unsigned n = e[2] / 2;
        if (v6) {
            CHECK("class-versioned-prefix", wstarts(name, L"6.0."), 1);
            CHECK("class-versioned-suffix", wends(name, n, L"!Button"), 1);
        } else {
            CHECK("class-unversioned", n == 6 && wstarts(name, L"Button"), 1);
        }
    }
    HANDLE h = (HANDLE)1;
    CHECK("GetCurrentActCtx", GetCurrentActCtx(&h), 1);
    CHECK("GetCurrentActCtx-null", h == 0, 1);
}

static int child(const WCHAR *name) {
    unsigned i = 0;
    for (; name[i] && i < 40; i++)
        pfx[i] = (char)name[i];
    pfx[i] = '.';
    pfx[i + 1] = 0;
    int os = 8, utf8 = 0, v6 = 0;
    const WCHAR *dpi = 0;
    if (wstarts(name, L"win10"))
        os = 10;
    if (wstarts(name, L"win81"))
        os = 81;
    if (wstarts(name, L"utf8") || wstarts(name, L"foo"))
        utf8 = 1;
    if (wstarts(name, L"comctl6"))
        v6 = 1;
    if (wstarts(name, L"dpi"))
        dpi = L"true/pm";
    child_version(os);
    child_codepage(utf8);
    child_setting(L"dpiAware", dpi);
    child_comctl(v6);
    family_done("child");
    return fails;
}

typedef struct {
    const char *name;
    const char *text;
    int start_error; // 0: it starts
} variant;

static const variant variants[] = {
    {"none", 0, 0},
    {"identity", APP(""), 0},
    {"win81", APP(COMPAT(OS_WIN81)), 0},
    {"win10", APP(COMPAT(OS_WIN10)), 0},
    {"win10-unknown", APP(COMPAT(OS_WIN10 "<supportedOS Id=\"{00000000-1111-2222-3333-444444444444}\"/>")), 0},
    {"utf8", APP(WS(ACP("UTF-8"))), 0},
    {"utf8-lower", APP(WS(ACP("utf-8"))), 0},
    {"foo", APP(WS(ACP("foo"))), 0},
    {"legacy", APP(WS(ACP("Legacy"))), 0},
    {"en-us", APP(WS(ACP("en-US"))), 0},
    {"dpi", APP(WS(DPIAWARE("true/pm"))), 0},
    {"comctl6", APP(COMCTL6), 0},
    {"win10-utf16", 0, 0}, // generated
    {"malformed", XMLDECL ASM_OPEN IDENTITY "<compatibility>", 14001},
    {"dep-missing",
     APP("<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"minwine.nonexistent\" version=\"1.0.0.0\" "
         "processorArchitecture=\"" ARCH "\" publicKeyToken=\"0000000000000000\"/></dependentAssembly></dependency>"),
     14001},
    {"bad-guid", APP(COMPAT("<supportedOS Id=\"not-a-guid\"/>")), 14001},
    {"unknown-asmv1", APP("<foo/>"), 14001},
    {"no-manifestversion", XMLDECL "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\">" IDENTITY ASM_CLOSE, 14001},
    {"dtd", XMLDECL "<!DOCTYPE assembly [<!ENTITY x \"y\">]>" ASM_OPEN IDENTITY ASM_CLOSE, 14001},
    {"entity", APP("<description>&x;</description>"), 14001},
    {"empty", "", 1006},
};

static WCHAR exe_path[MAX_PATH], man_path[MAX_PATH], cmd[MAX_PATH * 2];
static char pipe_buf[4096];
static char mbuf[1 << 21];

static void run_variant(const variant *v) {
    WCHAR *p = wput(exe_path, dir);
    p = wput(p, L"\\v-");
    p = wput_a(p, v->name);
    wput(p, L".exe");
    wput(wput(man_path, exe_path), L".manifest");
    if (!CopyFileW(self_path, exe_path, FALSE)) {
        fail(v->name, GetLastError(), 0);
        return;
    }
    if (v->text) {
        write_file(man_path, v->text, slen(v->text));
    } else if (v->name[0] == 'w') {
        static const char t[] = "<?xml version=\"1.0\" encoding=\"UTF-16\"?>" ASM_OPEN IDENTITY COMPAT(OS_WIN10) ASM_CLOSE;
        unsigned n = 0;
        mbuf[n++] = (char)0xFF;
        mbuf[n++] = (char)0xFE;
        for (unsigned i = 0; t[i]; i++) {
            mbuf[n++] = t[i];
            mbuf[n++] = 0;
        }
        write_file(man_path, mbuf, n);
    }
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0)) {
        fail(v->name, GetLastError(), 0);
        return;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    p = wput(cmd, L"\"");
    p = wput(p, exe_path);
    p = wput(p, L"\" child ");
    wput_a(p, v->name);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    SetLastError(0);
    BOOL ok = CreateProcessW(exe_path, cmd, 0, 0, TRUE, 0, 0, dir, &si, &pi);
    DWORD e = GetLastError();
    CloseHandle(wr);
    char name[64];
    unsigned k = 0;
    for (const char *s = "start-"; *s; s++)
        name[k++] = *s;
    for (const char *s = v->name; *s && k < 60; s++)
        name[k++] = *s;
    name[k] = 0;
    if (v->start_error) {
        CHECK(name, ok ? 0 : (long long)e, v->start_error);
        if (ok) {
            WaitForSingleObject(pi.hProcess, 20000);
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
        CloseHandle(rd);
        return;
    }
    CHECK(name, ok ? 0 : (long long)e, 0);
    if (!ok) {
        CloseHandle(rd);
        return;
    }
    DWORD start = GetTickCount();
    for (;;) {
        DWORD w = WaitForSingleObject(pi.hProcess, 20);
        DWORD avail = 0;
        while (PeekNamedPipe(rd, 0, 0, 0, &avail, 0) && avail) {
            DWORD got = 0;
            if (!ReadFile(rd, pipe_buf, avail < sizeof pipe_buf ? avail : sizeof pipe_buf, &got, 0) || !got)
                break;
            out_n(pipe_buf, got);
        }
        if (w == WAIT_OBJECT_0)
            break;
        if (GetTickCount() - start > 30000) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            fail(name, 0xDEAD, 0);
            break;
        }
    }
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    if (code) {
        // The child printed its FAIL lines; count them here.
        fails += (int)code;
        family_fails += (int)code;
    }
    CloseHandle(rd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void process_family(void) {
    for (unsigned i = 0; i < sizeof variants / sizeof variants[0]; i++)
        run_variant(&variants[i]);
    family_done("process");
}

// ------------------------------------------------------------ in-process

static WCHAR ok_path[MAX_PATH], acp_path[MAX_PATH], bad_path[MAX_PATH], lim_path[MAX_PATH];
static HANDLE ctx_a, ctx_b;

static HANDLE create(DWORD size, DWORD flags, const WCHAR *src, DWORD *err) {
    ACTCTXW c;
    zero(&c, sizeof c);
    c.cbSize = size;
    c.dwFlags = flags;
    c.lpSource = src;
    SetLastError(0);
    HANDLE h = CreateActCtxW(&c);
    *err = GetLastError();
    return h;
}

static void create_check(const char *name, DWORD size, DWORD flags, const WCHAR *src, DWORD want_err) {
    DWORD e = 0;
    HANDLE h = create(size, flags, src, &e);
    if (want_err) {
        CHECK(name, h == INVALID_HANDLE_VALUE, 1);
        CHECK(name, e, want_err);
    } else {
        CHECK(name, h != INVALID_HANDLE_VALUE && h != 0, 1);
    }
    if (h && h != INVALID_HANDLE_VALUE)
        ReleaseActCtx(h);
}

static void prepare(void) {
    wput(wput(ok_path, dir), L"\\ok.manifest");
    wput(wput(acp_path, dir), L"\\acp.manifest");
    wput(wput(bad_path, dir), L"\\bad.manifest");
    wput(wput(lim_path, dir), L"\\limit.manifest");
    static const char ok_text[] = APP(COMPAT(OS_WIN10) COMCTL6);
    static const char acp_text[] = APP(WS(ACP("UTF-8") DPIAWARE("true")));
    static const char bad_text[] = XMLDECL ASM_OPEN "<compat";
    write_file(ok_path, ok_text, slen(ok_text));
    write_file(acp_path, acp_text, slen(acp_text));
    write_file(bad_path, bad_text, slen(bad_text));
}

static unsigned m_len;
static void m_add(const char *s) {
    unsigned n = slen(s);
    for (unsigned i = 0; i < n && m_len < sizeof mbuf; i++)
        mbuf[m_len++] = s[i];
}

static DWORD create_depth(int depth) {
    m_len = 0;
    m_add(XMLDECL ASM_OPEN IDENTITY "<x:d xmlns:x=\"urn:minwine-fixture\">");
    for (int i = 1; i < depth; i++)
        m_add("<x:d>");
    for (int i = 0; i < depth; i++)
        m_add("</x:d>");
    m_add(ASM_CLOSE);
    write_file(lim_path, mbuf, m_len);
    DWORD e = 0;
    HANDLE h = create(sizeof(ACTCTXW), 0, lim_path, &e);
    if (h != INVALID_HANDLE_VALUE) {
        ReleaseActCtx(h);
        return 0;
    }
    return e;
}

static DWORD create_size(unsigned total) {
    static const char pre[] = XMLDECL ASM_OPEN IDENTITY "<!--";
    static const char post[] = "-->" ASM_CLOSE;
    HANDLE f = CreateFileW(lim_path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD w;
    WriteFile(f, pre, slen(pre), &w, 0);
    unsigned left = total - slen(pre) - slen(post);
    for (unsigned i = 0; i < sizeof mbuf; i++)
        mbuf[i] = 'p';
    while (left) {
        unsigned n = left < sizeof mbuf ? left : sizeof mbuf;
        WriteFile(f, mbuf, n, &w, 0);
        left -= n;
    }
    WriteFile(f, post, slen(post), &w, 0);
    CloseHandle(f);
    DWORD e = 0;
    HANDLE h = create(sizeof(ACTCTXW), 0, lim_path, &e);
    if (h != INVALID_HANDLE_VALUE) {
        ReleaseActCtx(h);
        return 0;
    }
    return e;
}

static void create_family(void) {
    create_check("create-ok", sizeof(ACTCTXW), 0, ok_path, 0);
    create_check("create-size0", 0, 0, ok_path, 87);
    create_check("create-size-small", sizeof(ACTCTXW) - 4, 0, ok_path, 0);
    create_check("create-size-v1", 32, 0, ok_path, 0);
    create_check("create-null-source", sizeof(ACTCTXW), 0, 0, 87);
    create_check("create-missing-file", sizeof(ACTCTXW), 0, L"C:\\nonexistent-mw\\x.manifest", 3);
    create_check("create-malformed", sizeof(ACTCTXW), 0, bad_path, 14001);
    create_check("create-bad-flags", sizeof(ACTCTXW), 0x80000000, ok_path, 87);
    create_check("create-hmodule-nosource", sizeof(ACTCTXW), ACTCTX_FLAG_HMODULE_VALID, 0, 14001);
    DWORD e = 0;
    HANDLE h = create(sizeof(ACTCTXW), ACTCTX_FLAG_SET_PROCESS_DEFAULT, ok_path, &e);
    CHECK("create-set-process-default", h == 0, 1);
    CHECK("create-set-process-default-error", e, 0);
    create_check("create-exe-without-resource-flag", sizeof(ACTCTXW), 0, self_path, 1813);
    ACTCTXA ca;
    zero(&ca, sizeof ca);
    ca.cbSize = sizeof ca;
    char ap[MAX_PATH];
    unsigned i = 0;
    for (; ok_path[i] && i < MAX_PATH - 1; i++)
        ap[i] = (char)ok_path[i];
    ap[i] = 0;
    ca.lpSource = ap;
    h = CreateActCtxA(&ca);
    CHECK("create-a", h != INVALID_HANDLE_VALUE, 1);
    if (h != INVALID_HANDLE_VALUE)
        ReleaseActCtx(h);
    // The parser's limits (run r3).
    // Windows' nesting limit depends on more than depth (run r3 measured
    // 1,636 with a shorter namespace; fixture run r1 refused 1,636 with
    // this one): 1,000 and 2,000 held in every shape.
    CHECK("limit-depth-1000", create_depth(1000), 0);
    CHECK("limit-depth-2000", create_depth(2000), 14001);
    CHECK("limit-size-8372224", create_size(8372224), 0);
    CHECK("limit-size-8437760", create_size(8437760), 14105);
    write_file(lim_path, "", 0);
    DWORD empty = 0;
    HANDLE he = create(sizeof(ACTCTXW), 0, lim_path, &empty);
    CHECK("limit-empty", he == INVALID_HANDLE_VALUE ? (long long)empty : 0, 1006);
    DeleteFileW(lim_path);
    family_done("create");
}

static void query_family(void) {
    DWORD e = 0;
    HANDLE h = create(sizeof(ACTCTXW), 0, ok_path, &e);
    if (h == INVALID_HANDLE_VALUE) {
        fail("query-create", e, 0);
        family_done("query");
        return;
    }
    SIZE_T need = 0;
    ACTIVATION_CONTEXT_BASIC_INFORMATION b;
    zero(&b, sizeof b);
    CHECK("query-basic", QueryActCtxW(0, h, 0, ActivationContextBasicInformation, &b, sizeof b, &need), 1);
    CHECK("query-basic-size", need, sizeof b);
    CHECK("query-basic-handle", b.hActCtx == h, 1);
    if (b.hActCtx)
        ReleaseActCtx(b.hActCtx);
    CHECK("query-detailed", QueryActCtxW(0, h, 0, ActivationContextDetailedInformation, big, sizeof big, &need), 1);
    ACTIVATION_CONTEXT_DETAILED_INFORMATION *d = (ACTIVATION_CONTEXT_DETAILED_INFORMATION *)big;
    CHECK("query-detailed-format", d->ulFormatVersion, 1);
    CHECK("query-detailed-root-type", d->ulRootManifestPathType, 2);
    CHECK("query-detailed-config-type", d->ulRootConfigurationPathType, 1);
    CHECK("query-detailed-appdir-type", d->ulAppDirPathType, 2);
    CHECK("query-detailed-root-path",
          d->lpRootManifestPath && wends(d->lpRootManifestPath, wlen(d->lpRootManifestPath), L"ok.manifest"), 1);
    SIZE_T full = need;
    SetLastError(0);
    CHECK("query-detailed-small", QueryActCtxW(0, h, 0, ActivationContextDetailedInformation, big, 8, &need), 0);
    CHECK("query-detailed-small-error", GetLastError(), 122);
    CHECK("query-detailed-small-need", need, full);
    SetLastError(0);
    CHECK("query-class-99", QueryActCtxW(0, h, 0, 99, big, sizeof big, &need), 0);
    CHECK("query-class-99-error", GetLastError(), 87);
    SetLastError(0);
    CHECK("query-bad-flags", QueryActCtxW(0x40000000, h, 0, ActivationContextBasicInformation, big, 16, &need), 0);
    CHECK("query-bad-flags-error", GetLastError(), 87);
    CHECK("query-compat", QueryActCtxW(0, h, 0, 6, big, sizeof big, &need), 1);
    CHECK("query-compat-size", need, 40);
    CHECK("query-compat-count", *(DWORD *)big, 1);
    CHECK("query-compat-guid", *(DWORD *)(big + 8), 0x8e0f7a12);
    CHECK("query-compat-type", *(DWORD *)(big + 24), 1);
    DWORD idx = 1;
    CHECK("query-assembly-1", QueryActCtxW(0, h, &idx, 3, big, sizeof big, &need), 1);
    ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *a = (ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *)big;
    CHECK("query-assembly-1-flags", a->ulFlags, 0x11);
    CHECK("query-assembly-1-id",
          wstarts(a->lpAssemblyEncodedAssemblyIdentity,
                  L"minwine.fixture.actctx,processorArchitecture=\"" ARCH_W L"\",type=\"win32\",version=\"1.0.0.0\""),
          1);
    CHECK("query-assembly-1-dir", a->lpAssemblyDirectoryName == 0, 1);
    idx = 2;
    CHECK("query-assembly-2", QueryActCtxW(0, h, &idx, 3, big, sizeof big, &need), 1);
    CHECK("query-assembly-2-id",
          wstarts(a->lpAssemblyEncodedAssemblyIdentity,
                  L"Microsoft.Windows.Common-Controls,processorArchitecture=\"" ARCH_W L"\",publicKeyToken=\"6595b64144ccf1df\","
                  L"type=\"win32\",version=\"6.0."),
          1);
    CHECK("query-assembly-2-dir", a->lpAssemblyDirectoryName != 0, 1);
    CHECK("query-assembly-2-manifest-type", a->ulManifestPathType, 2);
    // The create family set the process default from ok.manifest (this
    // process had none): NULL now answers with that context (fixture run
    // r1).
    CHECK("query-handle", QueryActCtxW(0, h, 0, ActivationContextDetailedInformation, big, sizeof big, &need), 1);
    DWORD assemblies = d->ulAssemblyCount;
    CHECK("query-default", QueryActCtxW(0, 0, 0, ActivationContextDetailedInformation, big, sizeof big, &need), 1);
    CHECK("query-default-size", need, full);
    CHECK("query-default-assemblies", d->ulAssemblyCount, assemblies);
    ReleaseActCtx(h);
    family_done("query");
}

static HANDLE current(void) {
    HANDLE h = (HANDLE)1;
    if (!GetCurrentActCtx(&h))
        return (HANDLE)2;
    if (h)
        ReleaseActCtx(h);
    return h;
}

static DWORD deact_code;

static int deactivate(DWORD flags, ULONG_PTR cookie) {
    deact_code = 0;
#ifdef __i386__
    struct frame32 f;
    volatile int r = -1;
    if (GUARD32(f)) {
        SetLastError(0);
        r = DeactivateActCtx(flags, cookie) ? 1 : 0;
        deact_code = GetLastError();
    } else {
        deact_code = f.code;
    }
    unguard32(&f);
    return r;
#else
    __try {
        SetLastError(0);
        BOOL ok = DeactivateActCtx(flags, cookie);
        deact_code = GetLastError();
        return ok ? 1 : 0;
    } __except (deact_code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        return -1;
    }
#endif
}

static void stack_family(void) {
    DWORD e = 0;
    ctx_a = create(sizeof(ACTCTXW), 0, ok_path, &e);
    ctx_b = create(sizeof(ACTCTXW), 0, acp_path, &e);
    if (ctx_a == INVALID_HANDLE_VALUE || ctx_b == INVALID_HANDLE_VALUE) {
        fail("stack-create", e, 0);
        family_done("stack");
        return;
    }
    CHECK("stack-current-start", current() == 0, 1);
    ULONG_PTR c1 = 0, c2 = 0, c3 = 0;
    CHECK("stack-activate-a", ActivateActCtx(ctx_a, &c1), 1);
    CHECK("stack-activate-b", ActivateActCtx(ctx_b, &c2), 1);
    // The low half is the sequence, the top four bits are 1 (a 32-bit
    // program's cookie: D1153).
    const int half = 4 * sizeof(ULONG_PTR);
    CHECK("stack-cookie-1-seq", c1 & (((ULONG_PTR)1 << half) - 1), 1);
    CHECK("stack-cookie-2-seq", c2 & (((ULONG_PTR)1 << half) - 1), 2);
    CHECK("stack-cookie-high", c1 >> half == c2 >> half, 1);
    CHECK("stack-cookie-marker", (c1 >> (2 * half - 4)) & 0xF, 1);
    CHECK("stack-current-b", current() == ctx_b, 1);
    CHECK("stack-deactivate-b", deactivate(0, c2), 1);
    CHECK("stack-current-a", current() == ctx_a, 1);
    CHECK("stack-deactivate-a", deactivate(0, c1), 1);
    CHECK("stack-current-none", current() == 0, 1);
    CHECK("stack-deactivate-stale", deactivate(0, c1), 1);
    CHECK("stack-deactivate-bogus", deactivate(0, 0x12345678), -1);
    CHECK("stack-deactivate-bogus-code", deact_code, 0xC000000D);
    CHECK("stack-deactivate-zero", deactivate(0, 0), 1);
    ActivateActCtx(ctx_a, &c1);
    ActivateActCtx(ctx_b, &c2);
    CHECK("stack-early", deactivate(0, c1), -1);
    CHECK("stack-early-code", deact_code, 0xC015000F);
    CHECK("stack-early-current", current() == ctx_b, 1);
    CHECK("stack-force-early", deactivate(DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION, c1), -1);
    CHECK("stack-force-early-code", deact_code, 0xC015000F);
    CHECK("stack-bad-flags", deactivate(2, c2), 0);
    CHECK("stack-bad-flags-error", deact_code, 87);
    CHECK("stack-unwind-b", deactivate(0, c2), 1);
    CHECK("stack-unwind-a", deactivate(0, c1), 1);
    CHECK("stack-twice", ActivateActCtx(ctx_a, &c1) && ActivateActCtx(ctx_a, &c2), 1);
    CHECK("stack-twice-cookies-differ", c1 != c2, 1);
    deactivate(0, c2);
    deactivate(0, c1);
    ActivateActCtx(ctx_a, &c1);
    CHECK("stack-activate-null", ActivateActCtx(0, &c2), 1);
    CHECK("stack-null-current", current() == 0, 1);
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    CHECK("stack-null-find-system-default",
          FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d), 1);
    deactivate(0, c2);
    CHECK("stack-after-null-current", current() == ctx_a, 1);
    deactivate(0, c1);
    SetLastError(0);
    CHECK("stack-activate-invalid", ActivateActCtx(INVALID_HANDLE_VALUE, &c3), 0);
    CHECK("stack-activate-invalid-error", GetLastError(), 87);
    SetLastError(0);
    CHECK("stack-activate-nocookie", ActivateActCtx(ctx_a, 0), 0);
    CHECK("stack-activate-nocookie-error", GetLastError(), 87);
    SetLastError(0);
    CHECK("stack-getcurrent-null", GetCurrentActCtx(0), 0);
    CHECK("stack-getcurrent-null-error", GetLastError(), 87);
    ULONG_PTR rc = 0;
    CHECK("rtl-activate-bad-flags", (DWORD)RtlActivateActivationContext_(0x80, ctx_b, &rc), 0xC000000D);
    CHECK("stack-current-end", current() == 0, 1);
    family_done("stack");
}

static void lifetime_family(void) {
    DWORD e = 0;
    HANDLE h = create(sizeof(ACTCTXW), 0, ok_path, &e);
    AddRefActCtx(h);
    ReleaseActCtx(h);
    SIZE_T need = 0;
    CHECK("life-after-addref-release", QueryActCtxW(0, h, 0, ActivationContextBasicInformation, big, 16, &need), 1);
    ReleaseActCtx(*(HANDLE *)big);
    CHECK("life-zombify", ZombifyActCtx(h), 1);
    CHECK("life-zombie-query", QueryActCtxW(0, h, 0, 6, big, sizeof big, &need), 1);
    ULONG_PTR c = 0;
    CHECK("life-zombie-activate", ActivateActCtx(h, &c), 1);
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    CHECK("life-zombie-find", FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d),
          1);
    CHECK("life-zombie-deactivate", deactivate(0, c), 1);
    CHECK("life-zombify-again", ZombifyActCtx(h), 1);
    ReleaseActCtx(h);
    SetLastError(0);
    CHECK("life-zombify-null", ZombifyActCtx(0), 0);
    CHECK("life-zombify-null-error", GetLastError(), 87);
    SetLastError(0);
    CHECK("life-zombify-invalid", ZombifyActCtx(INVALID_HANDLE_VALUE), 0);
    CHECK("life-zombify-invalid-error", GetLastError(), 87);
    AddRefActCtx(0);
    ReleaseActCtx(0);
    AddRefActCtx(INVALID_HANDLE_VALUE);
    ReleaseActCtx(INVALID_HANDLE_VALUE);
    family_done("lifetime");
}

static BOOL find(DWORD flags, ULONG section, const WCHAR *key, DWORD size, ACTCTX_SECTION_KEYED_DATA *d) {
    zero(d, sizeof *d);
    d->cbSize = size;
    SetLastError(0);
    return FindActCtxSectionStringW(flags, 0, section, key, d);
}

static void find_family(void) {
    ACTCTX_SECTION_KEYED_DATA d;
    CHECK("find-none-active", find(FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION,
                                   L"comctl32.dll", sizeof d, &d),
          1);
    CHECK("find-none-active-hactctx", d.hActCtx == 0, 1);
    ULONG_PTR c = 0;
    ActivateActCtx(ctx_a, &c);
    CHECK("find-comctl32", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", sizeof d, &d), 1);
    CHECK("find-comctl32-roster", d.ulAssemblyRosterIndex, 2);
    CHECK("find-comctl32-len", d.ulLength, 20);
    CHECK("find-comctl32-hactctx-none", d.hActCtx == 0, 1);
    CHECK("find-upper", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"COMCTL32.DLL", sizeof d, &d), 1);
    CHECK("find-noext", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32", sizeof d, &d), 0);
    CHECK("find-noext-error", GetLastError(), 14007);
    CHECK("find-hactctx", find(FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION,
                               L"comctl32.dll", sizeof d, &d),
          1);
    CHECK("find-hactctx-a", d.hActCtx == ctx_a, 1);
    if (d.hActCtx)
        ReleaseActCtx(d.hActCtx);
    CHECK("find-missing", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"nonexistent-mw.dll", sizeof d, &d), 0);
    CHECK("find-missing-error", GetLastError(), 14007);
    CHECK("find-class", find(0, ACTIVATION_CONTEXT_SECTION_WINDOW_CLASS_REDIRECTION, L"SysListView32", sizeof d, &d), 1);
    CHECK("find-size-small", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", 16, &d), 0);
    CHECK("find-size-small-error", GetLastError(), 87);
    CHECK("find-size-v1", find(0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll",
                               offsetof(ACTCTX_SECTION_KEYED_DATA, ulAssemblyRosterIndex), &d),
          1);
    CHECK("find-size-v1-roster-untouched", d.ulAssemblyRosterIndex, 0);
    CHECK("find-bad-flags", find(0x100, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", sizeof d, &d), 0);
    CHECK("find-bad-flags-error", GetLastError(), 87);
    CHECK("find-section-99", find(0, 99, L"comctl32.dll", sizeof d, &d), 0);
    CHECK("find-section-99-error", GetLastError(), 14000);
    CHECK("find-section-0", find(0, 0, L"comctl32.dll", sizeof d, &d), 0);
    CHECK("find-section-0-error", GetLastError(), 14000);
    SetLastError(0);
    CHECK("find-null-data", FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", 0),
          0);
    CHECK("find-null-data-error", GetLastError(), 87);
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    CHECK("find-a", FindActCtxSectionStringA(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, "comctl32.dll", &d), 1);
    GUID g = {0x12345678, 0x1234, 0x5678, {1, 2, 3, 4, 5, 6, 7, 8}};
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    CHECK("find-guid-missing", FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_COM_SERVER_REDIRECTION, &g, &d), 0);
    CHECK("find-guid-missing-error", GetLastError(), 14007);
    d.cbSize = 8;
    SetLastError(0);
    CHECK("find-guid-size-small", FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_COM_SERVER_REDIRECTION, &g, &d),
          0);
    CHECK("find-guid-size-small-error", GetLastError(), 87);
    d.cbSize = sizeof d;
    SetLastError(0);
    CHECK("find-guid-string-section", FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, &g, &d), 0);
    CHECK("find-guid-string-section-error", GetLastError(), 14002);
    UNICODE_STRING u;
    u.Buffer = (PWSTR)L"nonexistent-mw.dll";
    u.Length = 36;
    u.MaximumLength = 38;
    CHECK("rtl-find-missing",
          (DWORD)RtlFindActivationContextSectionString_(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, &u, &d),
          0xC0150008);
    deactivate(0, c);
    family_done("find");
}

static volatile LONG seen_thread, seen_pool, seen_apc;
static HANDLE pool_done, apc_ready, apc_go;

static LONG which(void) {
    HANDLE h = current();
    return h == 0 ? 0 : h == ctx_a ? 1 : h == ctx_b ? 2 : 3;
}

static DWORD WINAPI thread_seen(void *p) {
    (void)p;
    seen_thread = which();
    return 0;
}

static void CALLBACK pool_seen(PTP_CALLBACK_INSTANCE i, void *p) {
    (void)i;
    (void)p;
    seen_pool = which();
    SetEvent(pool_done);
}

/* A work callback takes a third argument, which a 32-bit callee pops. */
static void CALLBACK work_seen(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)w;
    pool_seen(i, p);
}

static void CALLBACK apc_seen(ULONG_PTR p) {
    (void)p;
    seen_apc = which();
}

static DWORD WINAPI apc_target(void *p) {
    (void)p;
    SetEvent(apc_ready);
    WaitForSingleObjectEx(apc_go, 10000, TRUE);
    return 0;
}

static void threads_family(void) {
    ULONG_PTR c = 0;
    ActivateActCtx(ctx_a, &c);
    seen_thread = -1;
    HANDLE t = CreateThread(0, 0, thread_seen, 0, 0, 0);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    CHECK("thread-new-sees-creator", seen_thread, 1);
    pool_done = CreateEventW(0, TRUE, FALSE, 0);
    seen_pool = -1;
    CHECK("pool-submit", TrySubmitThreadpoolCallback(pool_seen, 0, 0), 1);
    WaitForSingleObject(pool_done, 10000);
    CHECK("pool-callback-sees-submitter", seen_pool, 1);
    PTP_WORK w = CreateThreadpoolWork(work_seen, 0, 0);
    deactivate(0, c);
    ResetEvent(pool_done);
    seen_pool = -1;
    if (w) {
        SubmitThreadpoolWork(w);
        WaitForSingleObject(pool_done, 10000);
        WaitForThreadpoolWorkCallbacks(w, FALSE);
        CloseThreadpoolWork(w);
    }
    CHECK("pool-work-sees-creator", seen_pool, 1);
    apc_ready = CreateEventW(0, TRUE, FALSE, 0);
    apc_go = CreateEventW(0, TRUE, FALSE, 0);
    seen_apc = -1;
    t = CreateThread(0, 0, apc_target, 0, 0, 0);
    WaitForSingleObject(apc_ready, 10000);
    ActivateActCtx(ctx_a, &c);
    QueueUserAPC(apc_seen, t, 0);
    deactivate(0, c);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    CHECK("apc-sees-queuer", seen_apc, 1);
    CHECK("threads-current-end", current() == 0, 1);
    CloseHandle(pool_done);
    CloseHandle(apc_ready);
    CloseHandle(apc_go);
    family_done("threads");
}

// ------------------------------------------------------------ runner

static void cleanup(void) {
    WIN32_FIND_DATAW fd;
    WCHAR pattern[MAX_PATH];
    wput(wput(pattern, dir), L"\\*");
    HANDLE f = FindFirstFileW(pattern, &fd);
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (fd.cFileName[0] == '.')
                continue;
            WCHAR p[MAX_PATH];
            wput(wput(wput(p, dir), L"\\"), fd.cFileName);
            DeleteFileW(p);
        } while (FindNextFileW(f, &fd));
        FindClose(f);
    }
    RemoveDirectoryW(dir);
}

void entry(void) {
    resolve();
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        if (cl[i] == ' ' && cl[i + 1] == 'c' && cl[i + 2] == 'h' && cl[i + 3] == 'i' && cl[i + 4] == 'l' &&
            cl[i + 5] == 'd' && cl[i + 6] == ' ')
            ExitProcess((UINT)child(cl + i + 7));
    }
    GetModuleFileNameW(0, self_path, MAX_PATH);
    WCHAR *p = dir + GetTempPathW(MAX_PATH - 40, dir);
    p = wput(p, L"mwactctx-");
    wnum(p, GetCurrentProcessId());
    CreateDirectoryW(dir, 0);
    prepare();
    process_family();
    create_family();
    query_family();
    stack_family();
    lifetime_family();
    find_family();
    threads_family();
    if (ctx_a && ctx_a != INVALID_HANDLE_VALUE)
        ReleaseActCtx(ctx_a);
    if (ctx_b && ctx_b != INVALID_HANDLE_VALUE)
        ReleaseActCtx(ctx_b);
    cleanup();
    out(fails ? "m9 actctx: fail\n" : "m9 actctx: pass\n");
    ExitProcess((UINT)fails);
}
