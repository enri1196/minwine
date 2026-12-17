// level: crt
// link: advapi32
//
// M11 (D951): minwine's icacls.exe and the advapi32 functions it builds on,
// checked against native run 50122810967
// (docs/m11-evidence/icacls/run-50122810967, m11_icacls_probe on Windows
// Server 2025). Each check names the run's case it repeats.
//
//   sony       the PlayStation PC SDK's command, `\"` making one name of the
//              rest of the line: exit 123 and Windows' texts (sony-exact)
//   grant      /grant on a file and (OI)(CI)(WO,W,D) on a folder: the output
//              and the DACL left (grant-simple-R, grant-dir-(OI)(CI)(WO,W,D))
//   deny       /deny, the display of the deny, /remove (deny-*, remove-*)
//   label      /setintegritylevel H read back as S:AI(ML;;NW;;;HI)
//              (integrity-H)
//   errors     no arguments, a missing file, a bad permission (usage-none,
//              display-missing, grant-combo-(RD, WD))
//   accounts   LookupAccountSidW/NameW, ConvertStringSidToSidW,
//              ConvertSidToStringSidW (names.*, sidstr.*)
//
// Self-checking (D49, oracle = no): Wine's icacls is not Windows'. Prints
// "<check>: ok" or "FAIL <check>" lines (no path, SID of the machine,
// address or pid) and exits with the failure count. It removes what it
// creates.
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int failures;
static WCHAR dir_[MAX_PATH], file_[MAX_PATH], sub_[MAX_PATH], app[MAX_PATH], io_o[MAX_PATH], io_e[MAX_PATH];
static char out_[1 << 16], err_[1 << 14];
static DWORD exit_;

static void verify(const char *label, int ok) {
    if (ok)
        printf("%s: ok\n", label);
    else {
        printf("FAIL %s\n", label);
        failures++;
    }
}

/// `w` in ASCII (paths here are ASCII).
static const char *a(const WCHAR *w) {
    static char bufs[4][2048];
    static int next;
    char *b = bufs[next++ & 3];
    int i = 0;
    for (; w[i] && i < 2047; i++)
        b[i] = (char)w[i];
    b[i] = 0;
    return b;
}

static DWORD read_all(const WCHAR *path, char *buf, DWORD cap) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                           OPEN_EXISTING, 0, NULL);
    DWORD n = 0;
    if (h != INVALID_HANDLE_VALUE) {
        ReadFile(h, buf, cap - 1, &n, NULL);
        CloseHandle(h);
    }
    buf[n] = 0;
    return n;
}

/// icacls with `args`: its exit code, stdout and stderr.
static int run(const WCHAR *args) {
    static WCHAR line[4096];
    swprintf(line, 4096, L"icacls %ls", args);
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE ho = CreateFileW(io_o, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    HANDLE he = CreateFileW(io_e, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    STARTUPINFOW si = {sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = ho;
    si.hStdError = he;
    PROCESS_INFORMATION pi;
    BOOL ok = CreateProcessW(app, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
    CloseHandle(ho);
    CloseHandle(he);
    if (!ok) {
        printf("create err=%lu\n", GetLastError());
        return 0;
    }
    WaitForSingleObject(pi.hProcess, 60000);
    GetExitCodeProcess(pi.hProcess, &exit_);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    read_all(io_o, out_, sizeof out_);
    read_all(io_e, err_, sizeof err_);
    return 1;
}

/// `path`'s descriptor parts `si` as SDDL, in `out`.
static void sddl_of(const WCHAR *path, SECURITY_INFORMATION si, WCHAR *out, size_t cap) {
    out[0] = 0;
    PSECURITY_DESCRIPTOR p = NULL;
    if (GetNamedSecurityInfoW(path, SE_FILE_OBJECT, si, NULL, NULL, NULL, NULL, &p))
        return;
    LPWSTR s = NULL;
    if (ConvertSecurityDescriptorToStringSecurityDescriptorW(p, SDDL_REVISION_1, si, &s, NULL)) {
        wcsncpy(out, s, cap - 1);
        out[cap - 1] = 0;
        LocalFree(s);
    }
    LocalFree(p);
}

static void expect_text(const char *label, const char *got, const char *want) {
    int ok = strcmp(got, want) == 0;
    verify(label, ok);
    if (!ok)
        printf("  got  [%s]\n  want [%s]\n", got, want);
}

static void sony(void) {
    static WCHAR args[1024];
    static char want[2048];
    // sony-exact: the folder quoted with a trailing backslash.
    swprintf(args, 1024, L"\"%ls\\\" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)", dir_);
    run(args);
    verify("sony exit 123", exit_ == 123);
    expect_text("sony stdout", out_, "Successfully processed 0 files; Failed processing 1 files\r\n");
    snprintf(want, sizeof want,
             "%s\" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D): The filename, directory name, or volume label "
             "syntax is incorrect.\r\n",
             a(dir_));
    expect_text("sony stderr", err_, want);
}

static void grant(void) {
    static WCHAR args[1024], s[4096];
    static char want[2048];
    swprintf(args, 1024, L"\"%ls\" /grant Users:R", file_);
    run(args);
    verify("grant exit 0", exit_ == 0);
    snprintf(want, sizeof want, "processed file: %s\r\nSuccessfully processed 1 files; Failed processing 0 files\r\n",
             a(file_));
    expect_text("grant stdout", out_, want);
    sddl_of(file_, DACL_SECURITY_INFORMATION, s, 4096);
    verify("grant dacl starts with (A;;FR;;;BU)", wcsncmp(s, L"D:AI(A;;FR;;;BU)", 16) == 0);
    swprintf(args, 1024, L"\"%ls\" /grant Users:(OI)(CI)(WO,W,D)", sub_);
    run(args);
    verify("grant dir exit 0", exit_ == 0);
    sddl_of(sub_, DACL_SECURITY_INFORMATION, s, 4096);
    verify("grant dir dacl starts with (A;OICI;0x190116;;;BU)", wcsncmp(s, L"D:AI(A;OICI;0x190116;;;BU)", 26) == 0);
    // grant-simple-R's display: the new entry first, the name's width of
    // indentation after.
    swprintf(args, 1024, L"\"%ls\"", file_);
    run(args);
    snprintf(want, sizeof want, "%s BUILTIN\\Users:(R)\n", a(file_));
    verify("display first line", strncmp(out_, want, strlen(want)) == 0);
}

static void deny(void) {
    static WCHAR args[1024];
    static char want[2048];
    swprintf(args, 1024, L"\"%ls\" /deny Everyone:W", file_);
    run(args);
    verify("deny exit 0", exit_ == 0);
    swprintf(args, 1024, L"\"%ls\"", file_);
    run(args);
    snprintf(want, sizeof want, "%s Everyone:(DENY)(W)\n", a(file_));
    verify("deny display first", strncmp(out_, want, strlen(want)) == 0);
    swprintf(args, 1024, L"\"%ls\" /remove:d Everyone", file_);
    run(args);
    verify("remove exit 0", exit_ == 0);
    swprintf(args, 1024, L"\"%ls\"", file_);
    run(args);
    verify("remove display", strstr(out_, "Everyone") == NULL);
}

static void label(void) {
    static WCHAR args[1024], s[4096];
    swprintf(args, 1024, L"\"%ls\" /setintegritylevel H", sub_);
    run(args);
    verify("label exit 0", exit_ == 0);
    sddl_of(sub_, LABEL_SECURITY_INFORMATION, s, 4096);
    verify("label reads back S:AI(ML;;NW;;;HI)", wcscmp(s, L"S:AI(ML;;NW;;;HI)") == 0);
    if (wcscmp(s, L"S:AI(ML;;NW;;;HI)"))
        printf("  got [%s]\n", a(s));
}

static void errors(void) {
    static WCHAR args[1024];
    static char want[2048];
    run(L"");
    verify("no arguments exit 160", exit_ == 160);
    verify("no arguments usage", strncmp(out_, "\r\nICACLS name /save aclfile [/T] [/C] [/L] [/Q]\r\n", 49) == 0);
    swprintf(args, 1024, L"\"%ls\\nope.txt\"", dir_);
    run(args);
    verify("missing exit 2", exit_ == 2);
    snprintf(want, sizeof want, "%s\\nope.txt: The system cannot find the file specified.\r\n", a(dir_));
    expect_text("missing stderr", err_, want);
    swprintf(args, 1024, L"\"%ls\" /grant Users:(RD, WD)", file_);
    run(args);
    verify("bad permission exit 87", exit_ == 87);
    expect_text("bad permission stderr", err_, "Invalid parameter \"Users:(RD,\"\r\n");
}

static void accounts(void) {
    PSID sid = NULL;
    verify("ConvertStringSidToSidW s-1-5-32-545", ConvertStringSidToSidW(L"s-1-5-32-545", &sid));
    WCHAR name[64], domain[64];
    DWORD nn = 64, dn = 64;
    SID_NAME_USE use = 0;
    BOOL ok = sid && LookupAccountSidW(NULL, sid, name, &nn, domain, &dn, &use);
    verify("LookupAccountSidW BUILTIN\\Users alias",
           ok && !wcscmp(name, L"Users") && !wcscmp(domain, L"BUILTIN") && use == SidTypeAlias && nn == 5 && dn == 7);
    LPWSTR s = NULL;
    verify("ConvertSidToStringSidW", sid && ConvertSidToStringSidW(sid, &s) && !wcscmp(s, L"S-1-5-32-545"));
    LocalFree(s);
    BYTE buf[68];
    DWORD cb = sizeof buf;
    dn = 64;
    ok = LookupAccountNameW(NULL, L"builtin\\users", buf, &cb, domain, &dn, &use);
    verify("LookupAccountNameW builtin\\users", ok && sid && EqualSid(buf, sid) && use == SidTypeAlias && dn == 7);
    cb = sizeof buf;
    dn = 64;
    SetLastError(0);
    verify("LookupAccountNameW unknown 1332",
           !LookupAccountNameW(NULL, L"NoSuchUser123", buf, &cb, domain, &dn, &use) && GetLastError() == 1332);
    LocalFree(sid);
}

int main(void) {
    WCHAR tmp[MAX_PATH];
    GetTempPathW(MAX_PATH, tmp);
    swprintf(dir_, MAX_PATH, L"%lsmw_icacls_case", tmp);
    swprintf(file_, MAX_PATH, L"%ls\\f.txt", dir_);
    swprintf(sub_, MAX_PATH, L"%ls\\d", dir_);
    swprintf(io_o, MAX_PATH, L"%lsmw_icacls_out.bin", tmp);
    swprintf(io_e, MAX_PATH, L"%lsmw_icacls_err.bin", tmp);
    GetSystemDirectoryW(app, MAX_PATH);
    wcscat(app, L"\\icacls.exe");
    CreateDirectoryW(dir_, NULL);
    CreateDirectoryW(sub_, NULL);
    HANDLE h = CreateFileW(file_, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(h);
    accounts();
    sony();
    grant();
    deny();
    label();
    errors();
    DeleteFileW(file_);
    RemoveDirectoryW(sub_);
    RemoveDirectoryW(dir_);
    DeleteFileW(io_o);
    DeleteFileW(io_e);
    printf("failures %d\n", failures);
    return failures;
}
