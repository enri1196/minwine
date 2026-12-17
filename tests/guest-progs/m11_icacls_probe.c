// level: crt
// link: advapi32 shell32 ole32 uuid
//
// M11, God of War Ragnarok's PlayStation PC SDK runtime (D800): a
// native-Windows observation probe of icacls.exe and of the advapi32
// functions minwine's own icacls builds on. Observation only: it holds no
// expected values and makes no verdict.
//
//   names.*     LookupAccountSidW over the well-known SIDs and a list of
//               others (the en-US name table), its size protocol;
//               LookupAccountNameW over a list of names, its size protocol
//   sidstr.*    ConvertStringSidToSidW and ConvertSidToStringSidW
//   sddl.*      ConvertStringSecurityDescriptorToSecurityDescriptorW then
//               ConvertSecurityDescriptorToStringSecurityDescriptorW: how
//               masks, ACE flags, control flags and SIDs are written back
//   case.*      icacls.exe runs (CreateProcessW): the command line, the exit
//               code, stdout and stderr (each line between | marks, with its
//               line end; bytes past ASCII as \xNN), and the descriptors of
//               the objects as SDDL (owner, group, DACL, label)
//   save.*      the /save file: its size, first bytes and text
//   ref.*       the same entry added by SetNamedSecurityInfoW and by
//               SetFileSecurityW on a folder with children, to compare with
//               icacls' propagation
//
// The objects live under <PD>\MinwineIcacls (C:\ProgramData), under
// <PROFILE>\MinwineIcacls and under <TEMP>\MinwineIcacls; Sony's command
// runs on its own folder under C:\ProgramData. Paths, the machine and user
// names and the machine's SIDs are printed as <TOKENS> (the account
// domain's sub-authorities as S-1-5-21-<M>). No address or pid is printed.
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <shlobj.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

// ---- text --------------------------------------------------------------

static const char *u8(const WCHAR *w) {
    static char bufs[4][16384];
    static int next;
    char *b = bufs[next++ & 3];
    if (!w)
        return "<null>";
    if (!WideCharToMultiByte(CP_UTF8, 0, w, -1, b, sizeof bufs[0], NULL, NULL))
        strcpy(b, "<too long>");
    return b;
}

/// A formatted wide string in one of eight rotating buffers.
static const WCHAR *F(const WCHAR *f, ...) {
    static WCHAR bufs[8][2048];
    static int next;
    WCHAR *b = bufs[next++ & 7];
    va_list a;
    va_start(a, f);
    _vsnwprintf(b, 2047, f, a);
    va_end(a);
    b[2047] = 0;
    return b;
}

struct token {
    WCHAR from[MAX_PATH * 2];
    const WCHAR *to;
};
static struct token tokens[24];
static int ntokens;

static void add_token(const WCHAR *from, const WCHAR *to) {
    size_t n = wcslen(from);
    if (n == 0 || ntokens == 24)
        return;
    wcscpy(tokens[ntokens].from, from);
    if (n > 3 && tokens[ntokens].from[n - 1] == L'\\')
        tokens[ntokens].from[n - 1] = 0;
    tokens[ntokens].to = to;
    ntokens++;
}

static int by_length(const void *a, const void *b) {
    return (int)wcslen(((const struct token *)b)->from) - (int)wcslen(((const struct token *)a)->from);
}

static WCHAR pd[MAX_PATH], profile[MAX_PATH], temp[MAX_PATH];
static WCHAR B[MAX_PATH], U[MAX_PATH], T[MAX_PATH], IO[MAX_PATH], SYS[MAX_PATH];
static WCHAR user_name[256], computer[256];
static BYTE user_sid[SECURITY_MAX_SID_SIZE];

static void setup_tokens(void) {
    WCHAR b[MAX_PATH * 2];
    DWORD n;
    add_token(B, L"<B>");
    add_token(U, L"<U>");
    add_token(T, L"<T>");
    add_token(pd, L"<PD>");
    add_token(profile, L"<PROFILE>");
    add_token(temp, L"<TEMP>");
    if (GetLongPathNameW(temp, b, MAX_PATH * 2))
        add_token(b, L"<TEMP>");
    n = 256;
    if (GetComputerNameW(computer, &n))
        add_token(computer, L"<COMPUTER>");
    n = 256;
    if (GetUserNameW(user_name, &n))
        add_token(user_name, L"<USER>");
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        BYTE buf[256];
        DWORD len;
        if (GetTokenInformation(tok, TokenUser, buf, sizeof buf, &len)) {
            CopySid(sizeof user_sid, user_sid, ((TOKEN_USER *)buf)->User.Sid);
            LPWSTR sid = NULL;
            if (ConvertSidToStringSidW(((TOKEN_USER *)buf)->User.Sid, &sid)) {
                add_token(sid, L"<USER-SID>");
                LocalFree(sid);
            }
            BYTE dom[SECURITY_MAX_SID_SIZE];
            DWORD dn = sizeof dom;
            sid = NULL;
            if (GetWindowsAccountDomainSid(user_sid, dom, &dn) && ConvertSidToStringSidW(dom, &sid)) {
                add_token(sid, L"S-1-5-21-<M>");
                LocalFree(sid);
            }
        }
        CloseHandle(tok);
    }
    qsort(tokens, ntokens, sizeof tokens[0], by_length);
}

/// `in` with each token replaced (ASCII case ignored), the probe's account
/// domain S-1-5-21-a-b-c written S-1-5-21-<M>, another one S-1-5-21-<X>.
static void normalize(const WCHAR *in, WCHAR *out, size_t cap) {
    size_t o = 0;
    while (*in && o + 16 < cap) {
        int hit = 0;
        for (int t = 0; t < ntokens; t++) {
            size_t n = wcslen(tokens[t].from);
            if (_wcsnicmp(in, tokens[t].from, n) == 0) {
                size_t m = wcslen(tokens[t].to);
                if (o + m + 1 >= cap)
                    break;
                wcscpy(out + o, tokens[t].to);
                o += m;
                in += n;
                hit = 1;
                break;
            }
        }
        if (hit)
            continue;
        // Another account domain than the probe's own (not the made-up
        // S-1-5-21-1-2-3 the probe uses).
        if (_wcsnicmp(in, L"S-1-5-21-", 9) == 0 && _wcsnicmp(in + 9, L"1-2-3-", 6) != 0) {
            // Three sub-authorities of digits.
            const WCHAR *p = in + 9;
            int parts = 0;
            while (parts < 3 && iswdigit(*p)) {
                while (iswdigit(*p))
                    p++;
                parts++;
                if (parts < 3) {
                    if (*p != L'-')
                        break;
                    p++;
                }
            }
            if (parts == 3) {
                wcscpy(out + o, L"S-1-5-21-<X>");
                o += 12;
                in = p;
                continue;
            }
        }
        out[o++] = *in++;
    }
    out[o] = 0;
}

static const char *norm8(const WCHAR *w) {
    static WCHAR b[4][8192];
    static int next;
    WCHAR *o = b[next++ & 3];
    if (!w)
        return "<null>";
    normalize(w, o, 8192);
    return u8(o);
}

// ---- files ---------------------------------------------------------------

static void rmtree(const WCHAR *path) {
    DWORD a = GetFileAttributesW(path);
    if (a == INVALID_FILE_ATTRIBUTES)
        return;
    if ((a & FILE_ATTRIBUTE_DIRECTORY) && !(a & FILE_ATTRIBUTE_REPARSE_POINT)) {
        WIN32_FIND_DATAW fd;
        HANDLE h = FindFirstFileW(F(L"%ls\\*", path), &fd);
        if (h != INVALID_HANDLE_VALUE) {
            do {
                if (wcscmp(fd.cFileName, L".") && wcscmp(fd.cFileName, L".."))
                    rmtree(F(L"%ls\\%ls", path, fd.cFileName));
            } while (FindNextFileW(h, &fd));
            FindClose(h);
        }
        SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
        RemoveDirectoryW(path);
    } else {
        SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
        if (a & FILE_ATTRIBUTE_DIRECTORY)
            RemoveDirectoryW(path);
        else
            DeleteFileW(path);
    }
}

static void mkdir_(const WCHAR *path) {
    if (!CreateDirectoryW(path, NULL) && GetLastError() != ERROR_ALREADY_EXISTS)
        printf("setup mkdir %s err=%lu\n", norm8(path), GetLastError());
}

static void mkfile(const WCHAR *path) {
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("setup mkfile %s err=%lu\n", norm8(path), GetLastError());
        return;
    }
    DWORD w;
    WriteFile(h, "x", 1, &w, NULL);
    CloseHandle(h);
}

/// A tree: dir\a.txt, dir\b.log, dir\sub\c.txt, dir\sub\deep\d.txt.
static void mktree(const WCHAR *dir) {
    mkdir_(dir);
    mkfile(F(L"%ls\\a.txt", dir));
    mkfile(F(L"%ls\\b.log", dir));
    mkdir_(F(L"%ls\\sub", dir));
    mkfile(F(L"%ls\\sub\\c.txt", dir));
    mkdir_(F(L"%ls\\sub\\deep", dir));
    mkfile(F(L"%ls\\sub\\deep\\d.txt", dir));
}

// ---- descriptors -----------------------------------------------------------

#define ALL_INFO (OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION)

static void sd(const char *label, const WCHAR *path) {
    PSECURITY_DESCRIPTOR p = NULL;
    DWORD e = GetNamedSecurityInfoW(path, SE_FILE_OBJECT, ALL_INFO, NULL, NULL, NULL, NULL, &p);
    if (e) {
        printf("  sd %s err=%lu\n", label, e);
        return;
    }
    LPWSTR s = NULL;
    if (!ConvertSecurityDescriptorToStringSecurityDescriptorW(p, SDDL_REVISION_1, ALL_INFO, &s, NULL))
        printf("  sd %s to-string err=%lu\n", label, GetLastError());
    else
        printf("  sd %s %s\n", label, norm8(s));
    LocalFree(s);
    LocalFree(p);
}

/// The SDDL of `path`'s DACL alone, into `out`.
static void dacl_text(const WCHAR *path, WCHAR *out, size_t cap) {
    out[0] = 0;
    PSECURITY_DESCRIPTOR p = NULL;
    if (GetNamedSecurityInfoW(path, SE_FILE_OBJECT, ALL_INFO, NULL, NULL, NULL, NULL, &p))
        return;
    LPWSTR s = NULL;
    if (ConvertSecurityDescriptorToStringSecurityDescriptorW(p, SDDL_REVISION_1, ALL_INFO, &s, NULL)) {
        wcsncpy(out, s, cap - 1);
        out[cap - 1] = 0;
    }
    LocalFree(s);
    LocalFree(p);
}

/// SetFileSecurityW of an SDDL string's parts.
static void set_sddl(const WCHAR *path, const WCHAR *sddl, SECURITY_INFORMATION si) {
    PSECURITY_DESCRIPTOR p = NULL;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &p, NULL)) {
        printf("  set-sddl %s err=%lu\n", u8(sddl), GetLastError());
        return;
    }
    if (!SetFileSecurityW(path, si, p))
        printf("  set-sddl %s on %s err=%lu\n", u8(sddl), norm8(path), GetLastError());
    LocalFree(p);
}

// ---- running icacls ---------------------------------------------------------

static BYTE outbuf[1 << 20], errbuf[1 << 16];

static DWORD read_all(const WCHAR *path, BYTE *buf, DWORD cap) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                           OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD n = 0;
    ReadFile(h, buf, cap, &n, NULL);
    CloseHandle(h);
    return n;
}

/// Print captured output: each line as `  <tag>|text|<end>` where end is
/// CRLF, LF, CR or EOF; bytes past ASCII as \xNN; UTF-16 (if the bytes
/// look like it) decoded first and its units past ASCII as \uXXXX.
static void print_stream(const char *tag, const BYTE *b, DWORD n) {
    static WCHAR w[1 << 20];
    int utf16 = 0;
    if (n >= 4) {
        DWORD zeros = 0;
        for (DWORD i = 1; i < n; i += 2)
            zeros += b[i] == 0;
        utf16 = zeros * 4 > n;
    }
    DWORD m = 0;
    if (utf16) {
        for (DWORD i = 0; i + 1 < n && m + 1 < sizeof w / 2; i += 2)
            w[m++] = (WCHAR)(b[i] | b[i + 1] << 8);
        printf("  %s-encoding utf16 bytes-odd=%s\n", tag, (n & 1) ? "yes" : "no");
    } else {
        for (DWORD i = 0; i < n && m + 1 < sizeof w / 2; i++)
            w[m++] = b[i];
    }
    w[m] = 0;
    DWORD i = 0;
    int lines = 0;
    while (i < m) {
        static WCHAR line[8192], norm[16384];
        DWORD k = 0;
        while (i < m && w[i] != L'\r' && w[i] != L'\n') {
            if (k + 8 < 8192) {
                if (w[i] >= 0x20 && w[i] < 0x7F)
                    line[k++] = w[i];
                else if (w[i] < 0x100 && !utf16)
                    k += swprintf(line + k, 8, L"\\x%02X", w[i]);
                else
                    k += swprintf(line + k, 8, L"\\u%04X", w[i]);
            }
            i++;
        }
        line[k] = 0;
        const char *end = "EOF";
        if (i < m && w[i] == L'\r' && i + 1 < m && w[i + 1] == L'\n') {
            end = "CRLF";
            i += 2;
        } else if (i < m && w[i] == L'\r') {
            end = "CR";
            i++;
        } else if (i < m && w[i] == L'\n') {
            end = "LF";
            i++;
        }
        normalize(line, norm, 16384);
        printf("  %s|%s|%s\n", tag, u8(norm), end);
        lines++;
    }
    if (!lines)
        printf("  %s (empty)\n", tag);
}

/// icacls with `args` (the command line after "icacls "), in `cwd`.
static void run(const char *name, const WCHAR *args, const WCHAR *cwd) {
    static WCHAR line[4096], app[MAX_PATH], o[MAX_PATH], e[MAX_PATH];
    swprintf(app, MAX_PATH, L"%ls\\icacls.exe", SYS);
    swprintf(line, 4096, L"icacls %ls", args);
    swprintf(o, MAX_PATH, L"%ls\\out.bin", IO);
    swprintf(e, MAX_PATH, L"%ls\\err.bin", IO);
    printf("== case %s\n", name);
    printf("  cmd %s\n", norm8(line));
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE ho = CreateFileW(o, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    HANDLE he = CreateFileW(e, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    HANDLE hi = CreateFileW(L"NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, NULL);
    STARTUPINFOW si = {sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = hi;
    si.hStdOutput = ho;
    si.hStdError = he;
    PROCESS_INFORMATION pi;
    BOOL ok = CreateProcessW(app, line, NULL, NULL, TRUE, 0, NULL, cwd ? cwd : B, &si, &pi);
    CloseHandle(ho);
    CloseHandle(he);
    CloseHandle(hi);
    if (!ok) {
        printf("  create err=%lu\n", GetLastError());
        return;
    }
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 1);
        printf("  timeout\n");
    }
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    printf("  exit %lu\n", code);
    DWORD n = read_all(o, outbuf, sizeof outbuf);
    print_stream("o", outbuf, n);
    n = read_all(e, errbuf, sizeof errbuf);
    print_stream("e", errbuf, n);
}

/// The first `n` bytes of the last stdout in hex.
static void raw_head(const char *label, DWORD n) {
    static WCHAR o[MAX_PATH];
    swprintf(o, MAX_PATH, L"%ls\\out.bin", IO);
    DWORD m = read_all(o, outbuf, sizeof outbuf);
    printf("  raw %s size=%lu head=", label, m);
    for (DWORD i = 0; i < m && i < n; i++)
        printf("%02x", outbuf[i]);
    printf("\n");
}

// ---- names ----------------------------------------------------------------

static void lookup_sid(const char *label, PSID sid) {
    WCHAR name[256], dom[256];
    DWORD nn = 256, dn = 256;
    SID_NAME_USE use = 0;
    LPWSTR s = NULL;
    ConvertSidToStringSidW(sid, &s);
    SetLastError(0);
    BOOL ok = LookupAccountSidW(NULL, sid, name, &nn, dom, &dn, &use);
    if (ok)
        printf("names.sid %s %s name=\"%s\" domain=\"%s\" use=%d nn=%lu dn=%lu\n", label, norm8(s), norm8(name),
               norm8(dom), use, nn, dn);
    else
        printf("names.sid %s %s err=%lu\n", label, norm8(s), GetLastError());
    LocalFree(s);
}

static void lookup_sid_str(const WCHAR *s) {
    PSID sid = NULL;
    if (!ConvertStringSidToSidW(s, &sid)) {
        printf("names.sid %s parse err=%lu\n", u8(s), GetLastError());
        return;
    }
    lookup_sid("str", sid);
    LocalFree(sid);
}

static void lookup_name(const WCHAR *name) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    WCHAR dom[256];
    DWORD sn = 0, dn = 0;
    SID_NAME_USE use = 0;
    SetLastError(0);
    BOOL ok = LookupAccountNameW(NULL, name, NULL, &sn, NULL, &dn, &use);
    DWORD err = GetLastError();
    printf("names.name \"%s\" size-query ok=%d err=%lu sn=%lu dn=%lu\n", norm8(name), ok, err, sn, dn);
    sn = sizeof sid;
    dn = 256;
    SetLastError(0);
    ok = LookupAccountNameW(NULL, name, sid, &sn, dom, &dn, &use);
    if (!ok) {
        printf("names.name \"%s\" err=%lu\n", norm8(name), GetLastError());
        return;
    }
    LPWSTR s = NULL;
    ConvertSidToStringSidW(sid, &s);
    printf("names.name \"%s\" sid=%s domain=\"%s\" use=%d sn=%lu dn=%lu\n", norm8(name), norm8(s), norm8(dom), use, sn,
           dn);
    LocalFree(s);
}

static const WCHAR *const SID_LIST[] = {
    L"S-1-0-0", L"S-1-1-0", L"S-1-2-0", L"S-1-2-1", L"S-1-3-0", L"S-1-3-1", L"S-1-3-2", L"S-1-3-3", L"S-1-3-4",
    L"S-1-5-1", L"S-1-5-2", L"S-1-5-3", L"S-1-5-4", L"S-1-5-6", L"S-1-5-7", L"S-1-5-8", L"S-1-5-9", L"S-1-5-10",
    L"S-1-5-11", L"S-1-5-12", L"S-1-5-13", L"S-1-5-14", L"S-1-5-15", L"S-1-5-17", L"S-1-5-18", L"S-1-5-19",
    L"S-1-5-20", L"S-1-5-32", L"S-1-5-32-544", L"S-1-5-32-545", L"S-1-5-32-546", L"S-1-5-32-547", L"S-1-5-32-548",
    L"S-1-5-32-549", L"S-1-5-32-550", L"S-1-5-32-551", L"S-1-5-32-552", L"S-1-5-32-554", L"S-1-5-32-555",
    L"S-1-5-32-556", L"S-1-5-32-557", L"S-1-5-32-558", L"S-1-5-32-559", L"S-1-5-32-560", L"S-1-5-32-561",
    L"S-1-5-32-562", L"S-1-5-32-568", L"S-1-5-32-569", L"S-1-5-32-573", L"S-1-5-32-574", L"S-1-5-32-575",
    L"S-1-5-32-576", L"S-1-5-32-577", L"S-1-5-32-578", L"S-1-5-32-579", L"S-1-5-32-580", L"S-1-5-32-581",
    L"S-1-5-32-583", L"S-1-5-32-999", L"S-1-5-64-10", L"S-1-5-64-14", L"S-1-5-64-21", L"S-1-5-80-0",
    L"S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464", L"S-1-5-83-0", L"S-1-5-84-0-0-0-0-0",
    L"S-1-5-90-0", L"S-1-5-113", L"S-1-5-114", L"S-1-5-1000", L"S-1-15-2-1", L"S-1-15-2-2", L"S-1-15-3-1",
    L"S-1-16-0", L"S-1-16-4096", L"S-1-16-8192", L"S-1-16-8448", L"S-1-16-12288", L"S-1-16-16384",
    L"S-1-16-20480", L"S-1-16-28672", L"S-1-18-1", L"S-1-18-2", L"S-1-5-21-1-2-3-4", L"S-1-5-21-1-2-3-500",
    L"S-1-5-99", L"S-1-9-1", NULL};

static const WCHAR *const NAME_LIST[] = {
    L"Users", L"users", L"BUILTIN\\Users", L"builtin\\users", L"Everyone", L"everyone", L"\\Everyone",
    L"NT AUTHORITY\\SYSTEM", L"SYSTEM", L"Administrators", L"BUILTIN\\Administrators", L"Authenticated Users",
    L"NT AUTHORITY\\Authenticated Users", L"CREATOR OWNER", L"CREATOR GROUP", L"OWNER RIGHTS", L"Guests",
    L"Power Users", L"Remote Desktop Users", L"Backup Operators", L"INTERACTIVE", L"NETWORK", L"SERVICE",
    L"BATCH", L"LOCAL", L"LOCAL SERVICE", L"NT AUTHORITY\\LOCAL SERVICE", L"NETWORK SERVICE",
    L"ANONYMOUS LOGON", L"BUILTIN", L"NT AUTHORITY", L"ALL APPLICATION PACKAGES",
    L"APPLICATION PACKAGE AUTHORITY\\ALL APPLICATION PACKAGES", L"ALL RESTRICTED APPLICATION PACKAGES",
    L"TrustedInstaller", L"NT SERVICE\\TrustedInstaller", L"High Mandatory Level",
    L"Mandatory Label\\High Mandatory Level", L"Medium Mandatory Level", L"Low Mandatory Level",
    L"System Mandatory Level", L"NoSuchUser123", L"BUILTIN\\NoSuchUser123", L"", L"S-1-5-32-545",
    L"*S-1-5-32-545", L"Users ", L" Users", L"NT AUTHORITY\\", NULL};

static void names(void) {
    for (int t = 0; t <= 120; t++) {
        BYTE sid[SECURITY_MAX_SID_SIZE];
        DWORD n = sizeof sid;
        if (!CreateWellKnownSid((WELL_KNOWN_SID_TYPE)t, NULL, sid, &n))
            continue;
        char label[16];
        sprintf(label, "wk%d", t);
        lookup_sid(label, sid);
    }
    for (const WCHAR *const *s = SID_LIST; *s; s++)
        lookup_sid_str(*s);
    // The machine's own accounts: its administrator, guest, None group, and
    // the user.
    lookup_sid("user", user_sid);
    BYTE dom[SECURITY_MAX_SID_SIZE];
    DWORD dn = sizeof dom;
    if (GetWindowsAccountDomainSid(user_sid, dom, &dn)) {
        static const DWORD rids[] = {500, 501, 503, 504, 513, 1000, 1001, 999999};
        for (int i = 0; i < 8; i++) {
            BYTE s[SECURITY_MAX_SID_SIZE];
            PSID p = (PSID)s;
            BYTE count = *GetSidSubAuthorityCount(dom);
            InitializeSid(p, GetSidIdentifierAuthority(dom), count + 1);
            for (BYTE k = 0; k < count; k++)
                *GetSidSubAuthority(p, k) = *GetSidSubAuthority(dom, k);
            *GetSidSubAuthority(p, count) = rids[i];
            char label[16];
            sprintf(label, "rid%lu", rids[i]);
            lookup_sid(label, p);
        }
    }
    // Size protocol of LookupAccountSidW.
    {
        BYTE sid[SECURITY_MAX_SID_SIZE];
        DWORD n = sizeof sid;
        CreateWellKnownSid(WinBuiltinUsersSid, NULL, sid, &n);
        DWORD nn = 0, dn2 = 0;
        SID_NAME_USE use = 0;
        SetLastError(0);
        BOOL ok = LookupAccountSidW(NULL, sid, NULL, &nn, NULL, &dn2, &use);
        printf("names.sid-size-query ok=%d err=%lu nn=%lu dn=%lu use=%d\n", ok, GetLastError(), nn, dn2, use);
        WCHAR name[3], d[3];
        nn = 3;
        dn2 = 3;
        SetLastError(0);
        ok = LookupAccountSidW(NULL, sid, name, &nn, d, &dn2, &use);
        printf("names.sid-short ok=%d err=%lu nn=%lu dn=%lu\n", ok, GetLastError(), nn, dn2);
        WCHAR big[64];
        nn = 64;
        dn2 = 0;
        SetLastError(0);
        ok = LookupAccountSidW(NULL, sid, big, &nn, NULL, &dn2, &use);
        printf("names.sid-no-domain ok=%d err=%lu nn=%lu dn=%lu\n", ok, GetLastError(), nn, dn2);
    }
    for (const WCHAR *const *s = NAME_LIST; *s; s++)
        lookup_name(*s);
    lookup_name(user_name);
    lookup_name(F(L"%ls\\%ls", computer, user_name));
    lookup_name(F(L".\\%ls", user_name));
    lookup_name(computer);
}

// ---- SID strings -------------------------------------------------------------

static void sidstr(void) {
    static const WCHAR *const in[] = {
        L"S-1-5-32-545", L"s-1-5-32-545", L"BU", L"bu", L"SY", L"WD", L"LA", L"DA", L"S-1-5", L"S-1-5-",
        L"S-1", L"S-2-5-32", L"S-1-0x10-1", L"S-1-0X10-1", L"S-1-281474976710655-1", L"S-1-281474976710656-1",
        L"S-1-4294967296-1", L"S-1-5-4294967295", L"S-1-5-4294967296", L"S-1-5-32-545 ", L" S-1-5-32-545",
        L"S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15", L"S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15-16", L"",
        L"S-1-5-0x20", L"S-01-5-32", L"S-1-05-32", L"S-1-5-032", NULL};
    for (const WCHAR *const *s = in; *s; s++) {
        PSID sid = NULL;
        SetLastError(0);
        if (!ConvertStringSidToSidW(*s, &sid)) {
            printf("sidstr.parse \"%s\" err=%lu\n", u8(*s), GetLastError());
            continue;
        }
        LPWSTR back = NULL;
        ConvertSidToStringSidW(sid, &back);
        printf("sidstr.parse \"%s\" -> %s len=%lu\n", u8(*s), norm8(back), GetLengthSid(sid));
        LocalFree(back);
        LocalFree(sid);
    }
    // Authorities past 32 bits print in hex.
    SID_IDENTIFIER_AUTHORITY big = {{0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC}};
    PSID s = NULL;
    if (AllocateAndInitializeSid(&big, 1, 7, 0, 0, 0, 0, 0, 0, 0, &s)) {
        LPWSTR t = NULL;
        ConvertSidToStringSidW(s, &t);
        printf("sidstr.big-authority %s\n", u8(t));
        LocalFree(t);
        FreeSid(s);
    }
    SetLastError(0);
    LPWSTR t = NULL;
    BYTE bad[12] = {2, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0};
    printf("sidstr.bad-revision ok=%d err=%lu\n", ConvertSidToStringSidW(bad, &t), GetLastError());
    SetLastError(0);
    printf("sidstr.null-sid ok=%d err=%lu\n", ConvertSidToStringSidW(NULL, &t), GetLastError());
}

// ---- SDDL round trips ------------------------------------------------------------

static void sddl_round(const WCHAR *in) {
    PSECURITY_DESCRIPTOR p = NULL;
    ULONG size = 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(in, SDDL_REVISION_1, &p, &size)) {
        printf("sddl \"%s\" parse err=%lu\n", norm8(in), GetLastError());
        return;
    }
    LPWSTR s = NULL;
    ULONG len = 0;
    SECURITY_INFORMATION all = ALL_INFO | SACL_SECURITY_INFORMATION;
    if (!ConvertSecurityDescriptorToStringSecurityDescriptorW(p, SDDL_REVISION_1, all, &s, &len))
        printf("sddl \"%s\" to-string err=%lu\n", norm8(in), GetLastError());
    else
        printf("sddl \"%s\" -> \"%s\" len=%lu wcslen=%u\n", norm8(in), norm8(s), len, (unsigned)wcslen(s));
    LocalFree(s);
    // DACL only.
    if (ConvertSecurityDescriptorToStringSecurityDescriptorW(p, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &s, &len))
        printf("sddl \"%s\" dacl-only \"%s\"\n", norm8(in), norm8(s));
    LocalFree(s);
    LocalFree(p);
}

static const DWORD MASKS[] = {
    0x1f01ff, 0x1301bf, 0x1200a9, 0x120089, 0x100116, 0x110000, 0x10000,  0x20000,    0x40000,    0x80000,
    0x100000, 0x1000000, 0x2000000, 0x10000000, 0x20000000, 0x40000000, 0x80000000, 0xe0000000, 0xf0000000, 1,
    2,        4,        8,        0x10,       0x20,       0x40,       0x80,       0x100,      0x116,      0x1ff,
    3,        0xd0116,  0x1d0116, 0x1201bf,   0x1300bf,   0x1f0000,   0xf0000,    0xf003f,    0x20019,    0x20006,
    0x1e01ff, 0x1301ff, 0x120116, 0x1000116,  0x12019f,   0x100000 | 0x80, 0x10116, 0xc0000000, 0xa0000000, 0,
    0x200,    0x400,    0x800,    0x10000000 | 0x1f01ff, 0x80000000 | 0x20000000, 0x1201ff, 0x1200a0, 0x1301b9,
    0x110116, 0x1f01fe};
#define NMASKS (sizeof MASKS / sizeof MASKS[0])

static void sddl(void) {
    for (unsigned i = 0; i < NMASKS; i++)
        sddl_round(F(L"D:(A;;0x%lx;;;BU)", MASKS[i]));
    static const WCHAR *const in[] = {
        L"D:(A;OICIIONPID;FA;;;BU)", L"D:(A;CIOI;FA;;;BU)", L"D:(A;IDOI;FA;;;BU)", L"D:(A;SA;FA;;;BU)",
        L"D:PAI(A;;FA;;;BU)", L"D:AI(A;;FA;;;BU)", L"D:P(A;;FA;;;BU)", L"D:AR(A;;FA;;;BU)",
        L"D:PARAI(A;;FA;;;BU)", L"D:NO_ACCESS_CONTROL", L"D:", L"D:P", L"O:BAG:SY", L"O:SYG:SYD:(D;;FA;;;WD)",
        L"D:(D;OICI;0x1301bf;;;WD)(A;;FA;;;BU)", L"S:(ML;;NW;;;HI)", L"S:(ML;OICI;NWNR;;;LW)",
        L"S:(ML;;NWNRNX;;;ME)", L"S:(ML;;0x8;;;SI)", L"S:PAI(ML;;NW;;;HI)", L"D:(A;;KA;;;BU)",
        L"D:(A;;GA;;;BU)(A;;GRGW;;;BU)(A;;GXGR;;;BU)", L"D:(A;;FAGA;;;BU)", L"D:(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BU)",
        L"D:(A;;RPWPCCDCLCSWRCWDWOGA;;;S-1-5-21-1-2-3-500)", L"O:S-1-5-21-1-2-3-500", L"O:S-1-5-21-1-2-3-1001",
        L"O:S-1-5-32-545G:S-1-5-32-544", NULL};
    for (const WCHAR *const *s = in; *s; s++)
        sddl_round(*s);
    for (const WCHAR *const *s = SID_LIST; *s; s++)
        sddl_round(F(L"D:(A;;FA;;;%ls)", *s));
    // The machine's own domain RIDs (LA, LG, …?).
    LPWSTR me = NULL;
    BYTE dom[SECURITY_MAX_SID_SIZE];
    DWORD dn = sizeof dom;
    if (GetWindowsAccountDomainSid(user_sid, dom, &dn) && ConvertSidToStringSidW(dom, &me)) {
        static const DWORD rids[] = {500, 501, 512, 513, 514, 515, 516, 517, 518, 519, 520, 553, 1000};
        for (int i = 0; i < 13; i++)
            sddl_round(F(L"D:(A;;FA;;;%ls-%lu)", me, rids[i]));
        LocalFree(me);
    }
    // The API's protocol: NULL length, an absolute descriptor, no flags.
    PSECURITY_DESCRIPTOR p = NULL;
    ConvertStringSecurityDescriptorToSecurityDescriptorW(L"O:BAD:(A;;FA;;;BU)", 1, &p, NULL);
    LPWSTR s = NULL;
    ULONG len = 99;
    SetLastError(0);
    BOOL ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(p, 1, 0, &s, &len);
    printf("sddl.no-flags ok=%d err=%lu s=\"%s\" len=%lu\n", ok, GetLastError(), ok ? u8(s) : "", len);
    LocalFree(s);
    SetLastError(0);
    ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(p, 2, DACL_SECURITY_INFORMATION, &s, &len);
    printf("sddl.revision2 ok=%d err=%lu\n", ok, GetLastError());
    SECURITY_DESCRIPTOR abs;
    InitializeSecurityDescriptor(&abs, 1);
    SetSecurityDescriptorDacl(&abs, TRUE, NULL, FALSE);
    s = NULL;
    SetLastError(0);
    ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(&abs, 1, DACL_SECURITY_INFORMATION, &s, &len);
    printf("sddl.absolute-null-dacl ok=%d err=%lu s=\"%s\"\n", ok, GetLastError(), ok ? u8(s) : "");
    LocalFree(s);
    LocalFree(p);
}

// ---- icacls cases -------------------------------------------------------------

#define Q(path) F(L"\"%ls\"", path)

static void display_cases(void) {
    run("usage-none", L"", NULL);
    run("usage-help", L"/?", NULL);
    mkdir_(F(L"%ls\\fresh", B));
    mkfile(F(L"%ls\\fresh.txt", B));
    mkdir_(F(L"%ls\\fresh", U));
    mkdir_(F(L"%ls\\fresh", T));
    run("display-pd-dir", Q(F(L"%ls\\fresh", B)), NULL);
    raw_head("display-pd-dir", 96);
    sd("pd-dir", F(L"%ls\\fresh", B));
    sd("pd-base", B);
    run("display-pd-file", Q(F(L"%ls\\fresh.txt", B)), NULL);
    sd("pd-file", F(L"%ls\\fresh.txt", B));
    run("display-profile-dir", Q(F(L"%ls\\fresh", U)), NULL);
    sd("profile-dir", F(L"%ls\\fresh", U));
    run("display-temp-dir", Q(F(L"%ls\\fresh", T)), NULL);
    sd("temp-dir", F(L"%ls\\fresh", T));
    run("display-trailing", Q(F(L"%ls\\fresh\\", B)), NULL);
    run("display-trailing-unquoted", F(L"%ls\\fresh\\", B), NULL);
    run("display-trailing-file", F(L"%ls\\fresh.txt\\", B), NULL);
    run("display-relative", L"fresh", B);
    run("display-relative-dot", L".\\fresh", B);
    run("display-dot", L".", F(L"%ls\\fresh", B));
    run("display-dotdot", L"..\\fresh.txt", F(L"%ls\\fresh", B));
    run("display-forward", F(L"%ls/fresh", B), NULL);
    run("display-lowercase", F(L"%ls\\FRESH.TXT", B), NULL);
    run("display-missing", Q(F(L"%ls\\nope", B)), NULL);
    run("display-missing-c", F(L"%ls /c", Q(F(L"%ls\\nope", B))), NULL);
    run("display-missing-dir", Q(F(L"%ls\\nodir\\x", B)), NULL);
    run("display-missing-q", F(L"%ls /q", Q(F(L"%ls\\nope", B))), NULL);
    mktree(F(L"%ls\\tree", B));
    run("display-t", F(L"%ls /t", Q(F(L"%ls\\tree", B))), NULL);
    run("display-t-q", F(L"%ls /t /q", Q(F(L"%ls\\tree", B))), NULL);
    run("display-t-c", F(L"%ls /T /C", Q(F(L"%ls\\tree", B))), NULL);
    run("display-q", F(L"%ls /q", Q(F(L"%ls\\tree", B))), NULL);
    run("display-wild", Q(F(L"%ls\\tree\\*", B)), NULL);
    run("display-wild-txt", Q(F(L"%ls\\tree\\*.txt", B)), NULL);
    run("display-wild-txt-t", F(L"%ls /t", Q(F(L"%ls\\tree\\*.txt", B))), NULL);
    run("display-wild-question", Q(F(L"%ls\\tree\\?.txt", B)), NULL);
    run("display-wild-none", Q(F(L"%ls\\tree\\*.zzz", B)), NULL);
    run("display-wild-none-c", F(L"%ls /c", Q(F(L"%ls\\tree\\*.zzz", B))), NULL);
    run("display-wild-dir", Q(F(L"%ls\\tr*", B)), NULL);
    run("display-wild-relative", L"tree\\*.log", B);
    run("display-t-relative", L"tree /t", B);
    run("display-two-names", F(L"%ls %ls", Q(F(L"%ls\\fresh", B)), Q(F(L"%ls\\fresh.txt", B))), NULL);
    run("display-bad-option", F(L"%ls /bogus", Q(F(L"%ls\\fresh", B))), NULL);
    run("display-c-l", F(L"%ls /c /l", Q(F(L"%ls\\fresh", B))), NULL);
    run("display-dash-option", F(L"%ls -t", Q(F(L"%ls\\fresh", B))), NULL);
    run("display-drive-root", L"C:\\", NULL);
    run("display-drive", L"C:", B);
    // Links: a file link and a folder link, the target with its own entry.
    mkfile(F(L"%ls\\target.txt", B));
    set_sddl(F(L"%ls\\target.txt", B), L"D:P(A;;FA;;;SY)(A;;FR;;;WD)", DACL_SECURITY_INFORMATION);
    BOOL l1 = CreateSymbolicLinkW(F(L"%ls\\link.txt", B), F(L"%ls\\target.txt", B), 0);
    printf("setup symlink-file %d err=%lu\n", l1, l1 ? 0 : GetLastError());
    BOOL l2 = CreateSymbolicLinkW(F(L"%ls\\linkdir", B), F(L"%ls\\fresh", B), SYMBOLIC_LINK_FLAG_DIRECTORY);
    printf("setup symlink-dir %d err=%lu\n", l2, l2 ? 0 : GetLastError());
    run("display-link", Q(F(L"%ls\\link.txt", B)), NULL);
    run("display-link-l", F(L"%ls /l", Q(F(L"%ls\\link.txt", B))), NULL);
    run("display-linkdir", Q(F(L"%ls\\linkdir", B)), NULL);
    run("display-linkdir-l", F(L"%ls /l", Q(F(L"%ls\\linkdir", B))), NULL);
    run("grant-link-l", F(L"%ls /l /grant Guests:R", Q(F(L"%ls\\link.txt", B))), NULL);
    sd("link-after", F(L"%ls\\link.txt", B));
    sd("target-after", F(L"%ls\\target.txt", B));
    run("grant-link", F(L"%ls /grant Guests:W", Q(F(L"%ls\\link.txt", B))), NULL);
    sd("target-after2", F(L"%ls\\target.txt", B));
}

/// Display of each mask and flag set set by SetFileSecurityW.
static void notation_cases(void) {
    WCHAR *dir = (WCHAR *)F(L"%ls\\masks", B);
    static WCHAR d[MAX_PATH];
    wcscpy(d, dir);
    mkdir_(d);
    for (unsigned i = 0; i < NMASKS; i++) {
        const WCHAR *f = F(L"%ls\\m%lx.txt", d, MASKS[i]);
        mkfile(f);
        set_sddl(f, F(L"D:P(A;;0x%lx;;;BU)", MASKS[i]), DACL_SECURITY_INFORMATION);
        char name[32];
        sprintf(name, "mask-%lx", MASKS[i]);
        run(name, Q(f), NULL);
    }
    static const WCHAR *const dacls[] = {
        L"D:P(A;OICI;FA;;;BU)", L"D:P(A;OI;FA;;;BU)", L"D:P(A;CI;FA;;;BU)", L"D:P(A;OICIIO;FA;;;BU)",
        L"D:P(A;OICINP;FA;;;BU)", L"D:P(A;CIIONP;FA;;;BU)", L"D:P(A;IO;FA;;;BU)", L"D:P(A;NP;FA;;;BU)",
        L"D:P(A;ID;FA;;;BU)", L"D:P(A;OICIID;FA;;;BU)", L"D:P(D;;FA;;;BU)", L"D:P(D;OICI;0x100116;;;BU)",
        L"D:P(D;;0x1301bf;;;BU)(A;;FA;;;WD)", L"D:P(A;;FA;;;WD)(D;;FA;;;BU)", L"D:P(A;ID;FA;;;WD)(A;;FA;;;BU)",
        L"D:NO_ACCESS_CONTROL", L"D:P", L"D:P(A;;GA;;;CO)(A;OICIIO;GA;;;CO)", L"D:P(A;;FA;;;S-1-5-21-1-2-3-4)",
        L"D:P(A;;FA;;;S-1-5-99)", L"D:P(A;;FA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)",
        L"D:P(A;;FA;;;AC)(A;;FA;;;S-1-15-2-2)", L"D:P(A;SA;FA;;;BU)", L"D:P(A;;FA;;;BU)(A;;FR;;;BU)",
        L"D:P(OA;;CR;00000000-0000-0000-0000-000000000000;;WD)", NULL};
    for (int i = 0; dacls[i]; i++) {
        const WCHAR *f = F(L"%ls\\dacl%d", d, i);
        mkdir_(f);
        set_sddl(f, dacls[i], DACL_SECURITY_INFORMATION);
        char name[32];
        sprintf(name, "notation-%d", i);
        printf("== notation %d %s\n", i, u8(dacls[i]));
        run(name, Q(f), NULL);
        sprintf(name, "notation-%d-verify", i);
        run(name, F(L"%ls /verify", Q(f)), NULL);
    }
    // Labels set by SetFileSecurityW.
    static const WCHAR *const labels[] = {L"S:(ML;;NW;;;HI)", L"S:(ML;OICI;NWNR;;;LW)", L"S:(ML;;NWNRNX;;;ME)",
                                          L"S:(ML;;NW;;;SI)", NULL};
    for (int i = 0; labels[i]; i++) {
        const WCHAR *f = F(L"%ls\\label%d", d, i);
        mkdir_(f);
        set_sddl(f, labels[i], LABEL_SECURITY_INFORMATION);
        char name[32];
        sprintf(name, "label-%d", i);
        printf("== label %d %s\n", i, u8(labels[i]));
        run(name, Q(f), NULL);
        sd(name, f);
    }
}

/// `/grant Users:<perm>` on a new file (or folder) each, then the display.
static void grant_on(const char *kind, const WCHAR *perm, int folder) {
    static int n;
    const WCHAR *f = F(L"%ls\\g\\%hs%d", B, kind, n++);
    static WCHAR p[MAX_PATH];
    wcscpy(p, f);
    if (folder)
        mkdir_(p);
    else
        mkfile(p);
    char name[96];
    snprintf(name, sizeof name, "grant-%s-%s", kind, u8(perm));
    run(name, F(L"%ls /grant Users:%ls", Q(p), perm), NULL);
    sd(name, p);
    run(name, Q(p), NULL);
}

static void grant_cases(void) {
    mkdir_(F(L"%ls\\g", B));
    static const WCHAR *const simple[] = {L"N", L"F", L"M", L"RX", L"R", L"W", L"D", L"r", L"rx", L"(R)", L"(RX)",
                                          L"(N)", NULL};
    for (int i = 0; simple[i]; i++)
        grant_on("simple", simple[i], 0);
    static const WCHAR *const specific[] = {
        L"(DE)", L"(RC)", L"(WDAC)", L"(WO)", L"(S)", L"(AS)", L"(MA)", L"(GR)", L"(GW)", L"(GE)", L"(GA)",
        L"(RD)", L"(WD)", L"(AD)", L"(REA)", L"(WEA)", L"(X)", L"(DC)", L"(RA)", L"(WA)", L"(de)", NULL};
    for (int i = 0; specific[i]; i++)
        grant_on("specific", specific[i], 0);
    static const WCHAR *const combos[] = {L"(WO,W,D)",  L"(RX,W)",    L"(R,W)",   L"(M,WDAC)", L"(F,S)",
                                          L"(GR,GE)",   L"(RD,X)",    L"(W,D)",   L"(D,W,WO)", L"(RD,WD,AD)",
                                          L"(R,RD)",    L"(S,RD,RA)", L"(N,R)",   L"(R,N)",    L"(RD, WD)",
                                          L"(RD,,WD)",  L"(RD,WD",    L"RD",      L"(Q)",      L"Q",
                                          L"(OI)(CI)R", L"(OI)(CI)(WO,W,D)",     L"(OI)(CI)", L"(I)R", L"(OI)",
                                          L"(OI)(OI)R", L"(XX)R",     L"(OI)(CI)(IO)(NP)F", L"R(OI)", L"",
                                          NULL};
    for (int i = 0; combos[i]; i++)
        grant_on("combo", combos[i], 0);
    static const WCHAR *const inherit[] = {L"(OI)(CI)R", L"(OI)R", L"(CI)R", L"(OI)(CI)(IO)R", L"(OI)(CI)(NP)R",
                                           L"(CI)(IO)(NP)R", L"(IO)R", L"(NP)R", L"(OI)(CI)(WO,W,D)", L"(CI)(OI)F",
                                           L"(oi)(ci)f", NULL};
    for (int i = 0; inherit[i]; i++)
        grant_on("dir", inherit[i], 1);

    // Merging, replacing, several per command.
    const WCHAR *f;
    static WCHAR p[MAX_PATH];
#define FRESH(name)                                    \
    do {                                               \
        f = F(L"%ls\\g\\%ls", B, name);                \
        wcscpy(p, f);                                  \
        mkfile(p);                                     \
    } while (0)
    FRESH(L"merge.txt");
    run("merge-1", F(L"%ls /grant Users:R", Q(p)), NULL);
    run("merge-2", F(L"%ls /grant Users:W", Q(p)), NULL);
    sd("merge", p);
    run("merge-3", F(L"%ls /grant Users:(OI)R", Q(p)), NULL);
    sd("merge-flags", p);
    FRESH(L"merge-dir");
    rmtree(p);
    mkdir_(p);
    run("merge-dir-1", F(L"%ls /grant Users:(OI)(CI)R", Q(p)), NULL);
    run("merge-dir-2", F(L"%ls /grant Users:R", Q(p)), NULL);
    run("merge-dir-3", F(L"%ls /grant Users:(OI)(CI)W", Q(p)), NULL);
    run("merge-dir-4", F(L"%ls /grant Users:(CI)(OI)D", Q(p)), NULL);
    sd("merge-dir", p);
    run("merge-dir-r", F(L"%ls /grant:r Users:(OI)X", Q(p)), NULL);
    sd("merge-dir-r", p);
    FRESH(L"replace.txt");
    run("replace-1", F(L"%ls /grant Users:R /grant Everyone:R", Q(p)), NULL);
    run("replace-2", F(L"%ls /deny Users:WD", Q(p)), NULL);
    run("replace-3", F(L"%ls /grant:r Users:W", Q(p)), NULL);
    sd("replace", p);
    run("replace-4", F(L"%ls /GRANT:R Users:RX", Q(p)), NULL);
    sd("replace-upper", p);
    FRESH(L"multi.txt");
    run("multi-1", F(L"%ls /grant Users:R Everyone:W Guests:RX", Q(p)), NULL);
    sd("multi-1", p);
    run("multi-2", F(L"%ls /grant Users:F /deny Everyone:D", Q(p)), NULL);
    sd("multi-2", p);
    run("multi-3", F(L"%ls /deny Guests:W /grant Guests:R /remove Everyone", Q(p)), NULL);
    sd("multi-3", p);
    run("multi-4", F(L"%ls /grant Users:R /setowner Administrators", Q(p)), NULL);
    sd("multi-4", p);
    run("multi-5", F(L"%ls /grant Users:R /inheritance:d", Q(p)), NULL);
    sd("multi-5", p);
    run("multi-6", F(L"%ls /grant Users:R /t", Q(p)), NULL);
    run("multi-7", F(L"%ls /grant Users:R Users:W", Q(p)), NULL);
    sd("multi-7", p);
    FRESH(L"deny.txt");
    run("deny-1", F(L"%ls /deny Users:W", Q(p)), NULL);
    sd("deny-1", p);
    run("deny-2", F(L"%ls /deny Users:D", Q(p)), NULL);
    sd("deny-2", p);
    run("deny-3", F(L"%ls /deny Users:(OI)R", Q(p)), NULL);
    run("deny-display", Q(p), NULL);
    run("deny-4", F(L"%ls /grant Users:F", Q(p)), NULL);
    sd("deny-4", p);
    run("deny-5", F(L"%ls /deny:r Users:F", Q(p)), NULL);
    FRESH(L"remove.txt");
    run("remove-setup", F(L"%ls /grant Users:R Everyone:R /deny Users:W Everyone:W", Q(p)), NULL);
    sd("remove-setup", p);
    run("remove-g", F(L"%ls /remove:g Users", Q(p)), NULL);
    sd("remove-g", p);
    run("remove-d", F(L"%ls /remove:d Everyone", Q(p)), NULL);
    sd("remove-d", p);
    run("remove", F(L"%ls /remove Users Everyone", Q(p)), NULL);
    sd("remove", p);
    run("remove-absent", F(L"%ls /remove Guests", Q(p)), NULL);
    run("remove-perm", F(L"%ls /remove Users:R", Q(p)), NULL);
    run("remove-x", F(L"%ls /remove:x Users", Q(p)), NULL);
    run("remove-G-upper", F(L"%ls /REMOVE:G Users", Q(p)), NULL);
    run("remove-unknown", F(L"%ls /remove NoSuchUser123", Q(p)), NULL);
    run("remove-inherited", F(L"%ls /remove SYSTEM", Q(p)), NULL);
    sd("remove-inherited", p);
    // Names.
    static const WCHAR *const who[] = {
        L"Users", L"BUILTIN\\Users", L"Everyone", L"\"Authenticated Users\"", L"\"NT AUTHORITY\\Authenticated Users\"",
        L"\"CREATOR OWNER\"", L"SYSTEM", L"\"NT AUTHORITY\\SYSTEM\"", L"Administrators", L"*S-1-1-0",
        L"*S-1-5-32-545", L"*s-1-5-32-545", L"*BU", L"*S-1-5-21-1-2-3-4", L"*S-1-5-99", L"*S-1-5-99x",
        L"*S-1-5", L"S-1-5-32-545", L"NoSuchUser123", L"\"OWNER RIGHTS\"", L"\"ALL APPLICATION PACKAGES\"",
        L"\"NT SERVICE\\TrustedInstaller\"", L"users", NULL};
    for (int i = 0; who[i]; i++) {
        static WCHAR q[MAX_PATH];
        wcscpy(q, F(L"%ls\\g\\who%d.txt", B, i));
        mkfile(q);
        char name[96];
        snprintf(name, sizeof name, "who-%s", u8(who[i]));
        run(name, F(L"%ls /grant %ls:R", Q(q), who[i]), NULL);
        run(name, Q(q), NULL);
    }
    {
        static WCHAR q[MAX_PATH];
        wcscpy(q, F(L"%ls\\g\\quoted.txt", B));
        mkfile(q);
        run("who-quoted-whole", F(L"%ls /grant \"Authenticated Users:R\"", Q(q)), NULL);
        run("who-user", F(L"%ls /grant %ls:F", Q(q), user_name), NULL);
        run("who-computer-user", F(L"%ls /grant %ls\\%ls:M", Q(q), computer, user_name), NULL);
        run("who-display", Q(q), NULL);
        sd("who", q);
    }
}

static void propagation_cases(void) {
    // icacls /grant (OI)(CI) on a folder with children made before it.
    static WCHAR p[MAX_PATH];
    wcscpy(p, F(L"%ls\\prop", B));
    mktree(p);
    // A child with a protected DACL, a child with its own explicit entry.
    set_sddl(F(L"%ls\\b.log", p), L"D:P(A;;FA;;;SY)(A;;FA;;;BA)", DACL_SECURITY_INFORMATION);
    run("prop-child-grant", F(L"%ls /grant Guests:R", Q(F(L"%ls\\a.txt", p))), NULL);
    sd("prop-before-a", F(L"%ls\\a.txt", p));
    run("prop-grant", F(L"%ls /grant Users:(OI)(CI)(WO,W,D)", Q(p)), NULL);
    sd("prop-root", p);
    sd("prop-a", F(L"%ls\\a.txt", p));
    sd("prop-b-protected", F(L"%ls\\b.log", p));
    sd("prop-sub", F(L"%ls\\sub", p));
    sd("prop-sub-c", F(L"%ls\\sub\\c.txt", p));
    sd("prop-deep", F(L"%ls\\sub\\deep", p));
    sd("prop-deep-d", F(L"%ls\\sub\\deep\\d.txt", p));
    run("prop-display-t", F(L"%ls /t", Q(p)), NULL);
    run("prop-remove", F(L"%ls /remove Users", Q(p)), NULL);
    sd("prop-remove-a", F(L"%ls\\a.txt", p));
    sd("prop-remove-deep-d", F(L"%ls\\sub\\deep\\d.txt", p));
    run("prop-grant-t", F(L"%ls /grant Users:(OI)(CI)R /t", Q(p)), NULL);
    sd("prop-t-root", p);
    sd("prop-t-a", F(L"%ls\\a.txt", p));
    sd("prop-t-sub", F(L"%ls\\sub", p));
    sd("prop-t-deep-d", F(L"%ls\\sub\\deep\\d.txt", p));
    run("prop-grant-file-t", F(L"%ls /grant Guests:W /t", Q(p)), NULL);
    sd("prop-file-t-root", p);
    sd("prop-file-t-a", F(L"%ls\\a.txt", p));
    sd("prop-file-t-deep-d", F(L"%ls\\sub\\deep\\d.txt", p));
    run("prop-deny", F(L"%ls /deny Everyone:(CI)(WDAC)", Q(p)), NULL);
    sd("prop-deny-sub", F(L"%ls\\sub", p));

    // Reference: the same entry by SetNamedSecurityInfoW and SetFileSecurityW.
    for (int api = 0; api < 2; api++) {
        static WCHAR r[MAX_PATH];
        wcscpy(r, F(L"%ls\\ref%d", B, api));
        mktree(r);
        PACL old = NULL, acl = NULL;
        PSECURITY_DESCRIPTOR psd = NULL;
        GetNamedSecurityInfoW(r, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, &old, NULL, &psd);
        EXPLICIT_ACCESSW ea = {0};
        ea.grfAccessPermissions = 0x1d0116;
        ea.grfAccessMode = GRANT_ACCESS;
        ea.grfInheritance = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        BYTE users[SECURITY_MAX_SID_SIZE];
        DWORD n = sizeof users;
        CreateWellKnownSid(WinBuiltinUsersSid, NULL, users, &n);
        ea.Trustee.TrusteeForm = TRUSTEE_IS_SID;
        ea.Trustee.ptstrName = (LPWSTR)users;
        DWORD e = SetEntriesInAclW(1, &ea, old, &acl);
        if (api == 0) {
            e = e ? e : SetNamedSecurityInfoW(r, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, acl, NULL);
            printf("ref.named err=%lu\n", e);
        } else {
            SECURITY_DESCRIPTOR s;
            InitializeSecurityDescriptor(&s, 1);
            SetSecurityDescriptorDacl(&s, TRUE, acl, FALSE);
            BOOL ok = SetFileSecurityW(r, DACL_SECURITY_INFORMATION, &s);
            printf("ref.file ok=%d err=%lu\n", ok, ok ? 0 : GetLastError());
        }
        LocalFree(acl);
        LocalFree(psd);
        char l[32];
        sprintf(l, "ref%d-root", api);
        sd(l, r);
        sprintf(l, "ref%d-a", api);
        sd(l, F(L"%ls\\a.txt", r));
        sprintf(l, "ref%d-deep-d", api);
        sd(l, F(L"%ls\\sub\\deep\\d.txt", r));
    }
}

static void sony_cases(void) {
    // The custom action's own command, on its own folder: present with a
    // child, and absent.
    static WCHAR dir[MAX_PATH];
    wcscpy(dir, F(L"%ls\\Sony Interactive Entertainment Inc\\PSPC_SDK\\S22\\4.00.00.15", pd));
    mkdir_(F(L"%ls\\Sony Interactive Entertainment Inc", pd));
    mkdir_(F(L"%ls\\Sony Interactive Entertainment Inc\\PSPC_SDK", pd));
    mkdir_(F(L"%ls\\Sony Interactive Entertainment Inc\\PSPC_SDK\\S22", pd));
    mkdir_(dir);
    mkfile(F(L"%ls\\child.dll", dir));
    mkdir_(F(L"%ls\\sub", dir));
    sd("sony-before", dir);
    run("sony-exact", F(L"\"%ls\\\" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)", dir), NULL);
    sd("sony-after", dir);
    sd("sony-after-child", F(L"%ls\\child.dll", dir));
    sd("sony-after-sub", F(L"%ls\\sub", dir));
    run("sony-display", Q(dir), NULL);
    run("sony-exact-again", F(L"\"%ls\\\" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)", dir), NULL);
    sd("sony-again", dir);
    run("sony-no-q", F(L"\"%ls\\\" /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)", dir), NULL);
    run("sony-unquoted", F(L"%ls\\ /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)", dir), NULL);
    run("sony-missing",
        F(L"\"%ls\\Sony Interactive Entertainment Inc\\PSPC_SDK\\S22\\4.00.00.99\\\" /q /grant "
          L"*S-1-5-32-545:(OI)(CI)(WO,W,D)",
          pd),
        NULL);
    rmtree(F(L"%ls\\Sony Interactive Entertainment Inc", pd));
}

static void owner_cases(void) {
    static WCHAR p[MAX_PATH];
    wcscpy(p, F(L"%ls\\owner.txt", B));
    mkfile(p);
    sd("owner-before", p);
    run("setowner-admins", F(L"%ls /setowner Administrators", Q(p)), NULL);
    sd("setowner-admins", p);
    run("setowner-users", F(L"%ls /setowner Users", Q(p)), NULL);
    sd("setowner-users", p);
    run("setowner-system-sid", F(L"%ls /setowner *S-1-5-18", Q(p)), NULL);
    sd("setowner-system", p);
    run("setowner-user", F(L"%ls /setowner %ls", Q(p), user_name), NULL);
    sd("setowner-user", p);
    run("setowner-unknown", F(L"%ls /setowner NoSuchUser123", Q(p)), NULL);
    run("setowner-none", F(L"%ls /setowner", Q(p)), NULL);
    run("setowner-missing", F(L"%ls /setowner Administrators", Q(F(L"%ls\\nope", B))), NULL);
    run("setowner-q", F(L"%ls /setowner Administrators /q", Q(p)), NULL);
    static WCHAR t[MAX_PATH];
    wcscpy(t, F(L"%ls\\ownertree", B));
    mktree(t);
    run("setowner-t", F(L"%ls /setowner *S-1-5-32-544 /t", Q(t)), NULL);
    sd("setowner-t-deep-d", F(L"%ls\\sub\\deep\\d.txt", t));
    run("setowner-t-c-q", F(L"%ls /setowner %ls /t /c /q", Q(t), user_name), NULL);
}

static void find_verify_cases(void) {
    static WCHAR t[MAX_PATH];
    wcscpy(t, F(L"%ls\\find", B));
    mktree(t);
    run("find-setup", F(L"%ls /grant Users:R", Q(F(L"%ls\\sub\\c.txt", t))), NULL);
    run("find-setup2", F(L"%ls /deny Users:W", Q(F(L"%ls\\a.txt", t))), NULL);
    run("findsid-users-t", F(L"%ls /findsid Users /t", Q(t)), NULL);
    run("findsid-users", F(L"%ls /findsid Users", Q(t)), NULL);
    run("findsid-users-c-q", F(L"%ls /findsid Users /t /c /q", Q(t)), NULL);
    run("findsid-system-t", F(L"%ls /findsid *S-1-5-18 /t", Q(t)), NULL);
    run("findsid-everyone", F(L"%ls /findsid Everyone /t", Q(t)), NULL);
    run("findsid-unknown", F(L"%ls /findsid NoSuchUser123 /t", Q(t)), NULL);
    run("findsid-none", F(L"%ls /findsid", Q(t)), NULL);
    run("findsid-wild", F(L"%ls /findsid Users", Q(F(L"%ls\\*", t))), NULL);
    run("verify-t", F(L"%ls /verify /t", Q(t)), NULL);
    run("verify", F(L"%ls /verify", Q(t)), NULL);
    static const WCHAR *const bad[] = {L"D:P(A;;FA;;;BU)(D;;FA;;;WD)", L"D:P(A;ID;FA;;;BU)(A;;FA;;;WD)",
                                       L"D:P(D;ID;FA;;;BU)(A;ID;FA;;;WD)(A;;FR;;;SY)", L"D:P(A;;FA;;;BU)(A;;FR;;;BU)",
                                       L"D:P(A;;FA;;;BU)(A;;FA;;;BU)", NULL};
    for (int i = 0; bad[i]; i++) {
        static WCHAR f[MAX_PATH];
        wcscpy(f, F(L"%ls\\nc%d.txt", t, i));
        mkfile(f);
        set_sddl(f, bad[i], DACL_SECURITY_INFORMATION);
        printf("== noncanonical %d %s\n", i, u8(bad[i]));
        char name[32];
        sprintf(name, "verify-nc%d", i);
        run(name, F(L"%ls /verify", Q(f)), NULL);
        sprintf(name, "display-nc%d", i);
        run(name, Q(f), NULL);
        sprintf(name, "grant-nc%d", i);
        run(name, F(L"%ls /grant Guests:R", Q(f)), NULL);
        sd(name, f);
    }
    run("verify-t-nc", F(L"%ls /verify /t", Q(t)), NULL);
    run("verify-t-c-q", F(L"%ls /verify /t /c /q", Q(t)), NULL);
}

static void reset_inherit_cases(void) {
    static WCHAR t[MAX_PATH];
    wcscpy(t, F(L"%ls\\reset", B));
    mktree(t);
    run("reset-setup1", F(L"%ls /grant Users:F", Q(F(L"%ls\\sub", t))), NULL);
    run("reset-setup2", F(L"%ls /inheritance:r /grant Users:F", Q(F(L"%ls\\a.txt", t))), NULL);
    sd("reset-setup-a", F(L"%ls\\a.txt", t));
    run("reset-setup3", F(L"%ls /setowner Users", Q(F(L"%ls\\b.log", t))), NULL);
    run("reset-sub", F(L"%ls /reset", Q(F(L"%ls\\sub", t))), NULL);
    sd("reset-sub", F(L"%ls\\sub", t));
    run("reset-t", F(L"%ls /reset /t", Q(t)), NULL);
    sd("reset-t-root", t);
    sd("reset-t-a", F(L"%ls\\a.txt", t));
    sd("reset-t-b", F(L"%ls\\b.log", t));
    sd("reset-t-deep-d", F(L"%ls\\sub\\deep\\d.txt", t));
    run("reset-t-c-q", F(L"%ls /reset /t /c /q", Q(t)), NULL);
    run("reset-wild", F(L"%ls /reset", Q(F(L"%ls\\*", t))), NULL);

    static WCHAR f[MAX_PATH];
    wcscpy(f, F(L"%ls\\inh.txt", t));
    mkfile(f);
    run("inherit-setup", F(L"%ls /grant Users:W", Q(f)), NULL);
    sd("inherit-before", f);
    run("inheritance-d", F(L"%ls /inheritance:d", Q(f)), NULL);
    sd("inheritance-d", f);
    run("inheritance-e", F(L"%ls /inheritance:e", Q(f)), NULL);
    sd("inheritance-e", f);
    run("inheritance-r", F(L"%ls /inheritance:r", Q(f)), NULL);
    sd("inheritance-r", f);
    run("inheritance-e2", F(L"%ls /inheritance:e", Q(f)), NULL);
    sd("inheritance-e2", f);
    run("inheritance-D-upper", F(L"%ls /INHERITANCE:D", Q(f)), NULL);
    run("inheritance-x", F(L"%ls /inheritance:x", Q(f)), NULL);
    run("inheritance-none", F(L"%ls /inheritance", Q(f)), NULL);
    run("inheritance-d-twice", F(L"%ls /inheritance:d /inheritance:e", Q(f)), NULL);
    // On a folder with children: inheritance:r on the folder.
    static WCHAR d[MAX_PATH];
    wcscpy(d, F(L"%ls\\inhdir", t));
    mktree(d);
    run("inheritance-r-dir", F(L"%ls /inheritance:r /grant Users:(OI)(CI)F", Q(d)), NULL);
    sd("inheritance-r-dir", d);
    sd("inheritance-r-dir-a", F(L"%ls\\a.txt", d));
    sd("inheritance-r-dir-deep-d", F(L"%ls\\sub\\deep\\d.txt", d));
}

static void integrity_cases(void) {
    static const WCHAR *const levels[] = {L"H",     L"M",      L"L",         L"h",    L"(OI)(CI)H", L"(CI)L",
                                          L"(OI)M", L"Low",    L"high",      L"X",    L"",          L"(IO)H",
                                          L"(NP)(CI)H", L"(OI)(CI)", NULL};
    for (int i = 0; levels[i]; i++) {
        static WCHAR f[MAX_PATH];
        wcscpy(f, F(L"%ls\\il%d", B, i));
        mkdir_(f);
        char name[64];
        snprintf(name, sizeof name, "integrity-%s", u8(levels[i]));
        run(name, F(L"%ls /setintegritylevel %ls", Q(f), levels[i]), NULL);
        sd(name, f);
        run(name, Q(f), NULL);
    }
    static WCHAR f[MAX_PATH];
    wcscpy(f, F(L"%ls\\ilfile.txt", B));
    mkfile(f);
    run("integrity-file-h", F(L"%ls /setintegritylevel H", Q(f)), NULL);
    run("integrity-file-l", F(L"%ls /setintegritylevel L", Q(f)), NULL);
    sd("integrity-file", f);
    run("integrity-file-oici", F(L"%ls /setintegritylevel (OI)(CI)M", Q(f)), NULL);
    sd("integrity-file-oici", f);
    run("integrity-t", F(L"%ls /setintegritylevel L /t", Q(F(L"%ls\\tree", B))), NULL);
    sd("integrity-t-deep-d", F(L"%ls\\tree\\sub\\deep\\d.txt", B));
    run("integrity-t-display", F(L"%ls /t", Q(F(L"%ls\\tree", B))), NULL);
}

static void print_file(const char *label, const WCHAR *path) {
    static BYTE b[1 << 16];
    DWORD n = read_all(path, b, sizeof b);
    DWORD a = GetFileAttributesW(path);
    printf("  file %s exists=%s size=%lu head=", label, a == INVALID_FILE_ATTRIBUTES ? "no" : "yes", n);
    for (DWORD i = 0; i < n && i < 48; i++)
        printf("%02x", b[i]);
    printf("\n");
    print_stream("f", b, n);
}

static void save_restore_cases(void) {
    static WCHAR t[MAX_PATH], acl[MAX_PATH];
    wcscpy(t, F(L"%ls\\save", B));
    mktree(t);
    run("save-setup1", F(L"%ls /grant Users:(OI)(CI)(WO,W,D)", Q(t)), NULL);
    run("save-setup2", F(L"%ls /deny Guests:W", Q(F(L"%ls\\a.txt", t))), NULL);
    run("save-setup3", F(L"%ls /inheritance:r /grant Users:F", Q(F(L"%ls\\b.log", t))), NULL);
    run("save-setup4", F(L"%ls /setintegritylevel H", Q(F(L"%ls\\sub\\c.txt", t))), NULL);
    mkfile(F(L"%ls\\with space.txt", t));
    static const WCHAR *const objs[] = {L"", L"\\a.txt", L"\\b.log", L"\\sub", L"\\sub\\c.txt", L"\\sub\\deep",
                                        L"\\sub\\deep\\d.txt", L"\\with space.txt", NULL};
    static WCHAR before[8][2048];
    for (int i = 0; objs[i]; i++) {
        dacl_text(F(L"%ls%ls", t, objs[i]), before[i], 2048);
        printf("  before %s %s\n", norm8(objs[i]), norm8(before[i]));
    }
    wcscpy(acl, F(L"%ls\\acl.txt", B));
    run("save-wild-t", F(L"%ls /save %ls /t", Q(F(L"%ls\\*", t)), Q(acl)), NULL);
    print_file("save-wild-t", acl);
    run("save-dir", F(L"%ls /save %ls", Q(t), Q(F(L"%ls\\acl-dir.txt", B))), NULL);
    print_file("save-dir", F(L"%ls\\acl-dir.txt", B));
    run("save-dir-t", F(L"%ls /save %ls /t", Q(t), Q(F(L"%ls\\acl-dir-t.txt", B))), NULL);
    print_file("save-dir-t", F(L"%ls\\acl-dir-t.txt", B));
    run("save-file", F(L"%ls /save %ls", Q(F(L"%ls\\a.txt", t)), Q(F(L"%ls\\acl-file.txt", B))), NULL);
    print_file("save-file", F(L"%ls\\acl-file.txt", B));
    run("save-c-q", F(L"%ls /save %ls /t /c /q", Q(F(L"%ls\\*", t)), Q(F(L"%ls\\acl-q.txt", B))), NULL);
    print_file("save-c-q", F(L"%ls\\acl-q.txt", B));
    run("save-relative", L"save\\* /save acl-rel.txt /t", B);
    print_file("save-relative", F(L"%ls\\acl-rel.txt", B));
    run("save-existing", F(L"%ls /save %ls", Q(F(L"%ls\\a.txt", t)), Q(acl)), NULL);
    print_file("save-existing-overwritten", acl);
    run("save-wild-t-again", F(L"%ls /save %ls /t", Q(F(L"%ls\\*", t)), Q(acl)), NULL);
    run("save-missing-dir", F(L"%ls /save %ls", Q(F(L"%ls\\a.txt", t)), Q(F(L"%ls\\nodir\\x.txt", B))), NULL);
    run("save-none", F(L"%ls /save", Q(t)), NULL);
    run("save-missing-object", F(L"%ls /save %ls", Q(F(L"%ls\\nope", B)), Q(F(L"%ls\\acl-nope.txt", B))), NULL);
    print_file("save-missing-object", F(L"%ls\\acl-nope.txt", B));

    // Change everything, then restore.
    run("restore-change", F(L"%ls /grant Everyone:F /t", Q(t)), NULL);
    run("restore-change2", F(L"%ls /reset", Q(F(L"%ls\\b.log", t))), NULL);
    run("restore", F(L"%ls /restore %ls", Q(F(L"%ls\\", t)), Q(acl)), NULL);
    for (int i = 0; objs[i]; i++) {
        static WCHAR after[2048];
        dacl_text(F(L"%ls%ls", t, objs[i]), after, 2048);
        printf("  restored %s matches=%s %s\n", norm8(objs[i]), wcscmp(after, before[i]) ? "no" : "yes", norm8(after));
    }
    run("restore-change3", F(L"%ls /grant Everyone:F /t", Q(t)), NULL);
    run("restore-no-backslash", F(L"%ls /restore %ls", Q(t), Q(acl)), NULL);
    run("restore-c-q", F(L"%ls /restore %ls /c /q", Q(t), Q(acl)), NULL);
    for (int i = 0; objs[i]; i++) {
        static WCHAR after[2048];
        dacl_text(F(L"%ls%ls", t, objs[i]), after, 2048);
        printf("  restored2 %s matches=%s\n", norm8(objs[i]), wcscmp(after, before[i]) ? "no" : "yes");
    }
    run("restore-substitute", F(L"%ls /restore %ls /substitute Users Everyone", Q(t), Q(acl)), NULL);
    sd("restore-substitute-a", F(L"%ls\\a.txt", t));
    sd("restore-substitute-sub", F(L"%ls\\sub", t));
    run("restore-substitute-sid", F(L"%ls /restore %ls /substitute *S-1-1-0 Guests", Q(t), Q(acl)), NULL);
    run("restore-relative", L"save /restore acl.txt", B);
    run("restore-missing-file", F(L"%ls /restore %ls", Q(t), Q(F(L"%ls\\nope.txt", B))), NULL);
    run("restore-on-file", F(L"%ls /restore %ls", Q(F(L"%ls\\a.txt", t)), Q(acl)), NULL);
    run("restore-wild", F(L"%ls /restore %ls", Q(F(L"%ls\\*", t)), Q(acl)), NULL);
    run("restore-t", F(L"%ls /restore %ls /t", Q(t), Q(acl)), NULL);
    run("restore-none", F(L"%ls /restore", Q(t)), NULL);
    // A file of our own making: missing objects, bad SDDL, short lines.
    static const char *const files[] = {
        "a.txt\r\nD:P(A;;FA;;;BU)\r\n", "nope.txt\r\nD:P(A;;FA;;;BU)\r\n", "a.txt\r\nD:P(A;;QQ;;;BU)\r\n",
        "a.txt\r\n", "a.txt\nD:P(A;;FR;;;BU)\n", "a.txt\r\nO:BAD:P(A;;FA;;;BU)S:(ML;;NW;;;LW)\r\n",
        "A.TXT\r\nD:P(A;;FA;;;WD)\r\nsub\\c.txt\r\nD:AI(A;;FA;;;SY)\r\n", "\r\n\r\n", NULL};
    for (int i = 0; files[i]; i++) {
        static WCHAR mine[MAX_PATH];
        wcscpy(mine, F(L"%ls\\mine%d.txt", B, i));
        HANDLE h = CreateFileW(mine, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        for (const char *c = files[i]; *c; c++) {
            WCHAR u = (BYTE)*c;
            DWORD w;
            WriteFile(h, &u, 2, &w, NULL);
        }
        CloseHandle(h);
        printf("== restore file %d \"", i);
        for (const char *c = files[i]; *c; c++) {
            if (*c == '\r')
                printf("\\r");
            else if (*c == '\n')
                printf("\\n");
            else
                printf("%c", *c);
        }
        printf("\"\n");
        char name[32];
        sprintf(name, "restore-mine%d", i);
        run(name, F(L"%ls /restore %ls", Q(t), Q(mine)), NULL);
        sd(name, F(L"%ls\\a.txt", t));
    }
    // An ANSI file and one with a byte-order mark.
    {
        static WCHAR mine[MAX_PATH];
        wcscpy(mine, F(L"%ls\\mine-ansi.txt", B));
        HANDLE h = CreateFileW(mine, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        DWORD w;
        WriteFile(h, "a.txt\r\nD:P(A;;FA;;;BU)\r\n", 25, &w, NULL);
        CloseHandle(h);
        run("restore-ansi", F(L"%ls /restore %ls", Q(t), Q(mine)), NULL);
        wcscpy(mine, F(L"%ls\\mine-bom.txt", B));
        h = CreateFileW(mine, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        WriteFile(h, "\xff\xfe", 2, &w, NULL);
        for (const char *c = "a.txt\r\nD:P(A;;FR;;;BU)\r\n"; *c; c++) {
            WCHAR u = (BYTE)*c;
            WriteFile(h, &u, 2, &w, NULL);
        }
        CloseHandle(h);
        run("restore-bom", F(L"%ls /restore %ls", Q(t), Q(mine)), NULL);
        sd("restore-bom", F(L"%ls\\a.txt", t));
    }
}

static void error_cases(void) {
    static WCHAR p[MAX_PATH];
    wcscpy(p, F(L"%ls\\err.txt", B));
    mkfile(p);
    static const WCHAR *const tails[] = {
        L"/grant", L"/grant Users", L"/grant Users:", L"/grant :R", L"/grant NoSuchUser123:R",
        L"/grant *S-1-5-99x:R", L"/grant Users:R NoSuchUser123:W", L"/grant NoSuchUser123:R /c", L"/deny",
        L"/remove", L"/remove:", L"/grant:x Users:R", L"/grant:", L"/setowner", L"/findsid", L"/save",
        L"/restore x", L"/inheritance:", L"/setintegritylevel", L"/t /grant", L"/GRANT Users:R", L"/Grant:R Users:R",
        L"-grant Users:R", L"grant Users:R", L"/grant Users:R extra", L"/q /c /t /l", L"/c /c", L"/t /t",
        L"/grant Users:R /grant:r Users:W", L"/deny Users:(OI)(CI)", L"/substitute Users Everyone", L"/?", L"/grant /?",
        L"/grant Users:(OI)(CI)R", L"/setowner Users Everyone", L"/findsid Users Everyone", L"/verify Users",
        L"/reset Users", L"/save x /restore y", NULL};
    for (int i = 0; tails[i]; i++) {
        char name[96];
        snprintf(name, sizeof name, "error-%s", u8(tails[i]));
        run(name, F(L"%ls %ls", Q(p), tails[i]), NULL);
    }
    sd("error-after", p);
    run("error-no-name-grant", L"/grant Users:R", NULL);
    run("error-only-t", L"/t", NULL);
    run("error-missing-grant", F(L"%ls /grant Users:R", Q(F(L"%ls\\nope", B))), NULL);
    run("error-missing-grant-c", F(L"%ls /grant Users:R /c", Q(F(L"%ls\\nope", B))), NULL);
    run("error-missing-reset", F(L"%ls /reset", Q(F(L"%ls\\nope", B))), NULL);
    run("error-missing-dir-grant", F(L"%ls /grant Users:R", Q(F(L"%ls\\nodir\\x", B))), NULL);
    run("error-empty-name", L"\"\" /grant Users:R", NULL);
    run("error-bad-name", L"\"a<b\" /grant Users:R", NULL);

    // Access denied: OWNER RIGHTS denied everything (no implicit owner rights).
    static WCHAR d[MAX_PATH];
    wcscpy(d, F(L"%ls\\denied", B));
    mkdir_(d);
    mkfile(F(L"%ls\\ok.txt", d));
    mkfile(F(L"%ls\\no.txt", d));
    set_sddl(F(L"%ls\\no.txt", d), L"D:P(D;;FA;;;WD)(D;;FA;;;OW)", DACL_SECURITY_INFORMATION);
    sd("denied-no", F(L"%ls\\no.txt", d));
    run("denied-display", Q(F(L"%ls\\no.txt", d)), NULL);
    run("denied-grant", F(L"%ls /grant Users:R", Q(F(L"%ls\\no.txt", d))), NULL);
    run("denied-wild", F(L"%ls /grant Users:R", Q(F(L"%ls\\*", d))), NULL);
    run("denied-wild-c", F(L"%ls /grant Users:R /c", Q(F(L"%ls\\*", d))), NULL);
    run("denied-dir-t", F(L"%ls /t", Q(d)), NULL);
    run("denied-dir-t-c", F(L"%ls /t /c", Q(d)), NULL);
    run("denied-save", F(L"%ls /save %ls /c", Q(F(L"%ls\\*", d)), Q(F(L"%ls\\acl-denied.txt", B))), NULL);
    print_file("denied-save", F(L"%ls\\acl-denied.txt", B));
    run("denied-setowner", F(L"%ls /setowner Administrators", Q(F(L"%ls\\no.txt", d))), NULL);
    sd("denied-after-setowner", F(L"%ls\\no.txt", d));
    run("denied-reset", F(L"%ls /reset", Q(F(L"%ls\\no.txt", d))), NULL);
    sd("denied-after-reset", F(L"%ls\\no.txt", d));
}

int main(void) {
    SHGetFolderPathW(NULL, CSIDL_COMMON_APPDATA, NULL, 0, pd);
    SHGetFolderPathW(NULL, CSIDL_PROFILE, NULL, 0, profile);
    GetTempPathW(MAX_PATH, temp);
    size_t tn = wcslen(temp);
    if (tn > 3 && temp[tn - 1] == L'\\')
        temp[tn - 1] = 0;
    GetSystemDirectoryW(SYS, MAX_PATH);
    swprintf(B, MAX_PATH, L"%ls\\MinwineIcacls", pd);
    swprintf(U, MAX_PATH, L"%ls\\MinwineIcacls", profile);
    swprintf(T, MAX_PATH, L"%ls\\MinwineIcacls", temp);
    swprintf(IO, MAX_PATH, L"%ls\\MinwineIcaclsIo", temp);
    setup_tokens();
    rmtree(B);
    rmtree(U);
    rmtree(T);
    rmtree(IO);
    mkdir_(B);
    mkdir_(U);
    mkdir_(T);
    mkdir_(IO);
    printf("probe m11_icacls_probe\n");
    names();
    sidstr();
    sddl();
    display_cases();
    notation_cases();
    grant_cases();
    propagation_cases();
    sony_cases();
    owner_cases();
    find_verify_cases();
    reset_inherit_cases();
    integrity_cases();
    save_restore_cases();
    error_cases();
    printf("probe done\n");
    fflush(stdout);
    return 0;
}
