// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 42 slice 1 (D674 item 11): an observation-only probe of the UCRT
// process family (spawn and exec in every form, _cwait, _pipe, _popen,
// _wpopen, _pclose, system, _wsystem, _loaddll, _unloaddll,
// _getdllprocaddr and their _o_ twins) on native Windows (run r1,
// windows-2025, build 26100) and under minwine for comparison. No verdict
// and no golden: every line is "observe <family>-<key> <values...>" and the
// program exits 0 (a watchdog ends it with exit 0 and an
// "observe probe-timeout <family>" line if a family runs past 60 s).
//
// What never prints: pointers, handle values, process ids, the user name
// and absolute paths. In printed text the probe's own path is <self>, its
// directory <dir>, the working directory <cwd> and the temporary directory
// <tmp> (the longest match wins). Handles are compared, never printed:
// "same" (the parent's value), "inv" (-1 or 0), "other"; a returned
// handle's class is "process", "handle", "closed" or "inv". Text prints
// with "\" as "\\" and units outside printable ASCII (and space and '"')
// as \uXXXX (wide) or \xHH (narrow); command lines also print as UTF-16
// hex, four digits a unit. Results print as
// "ret=<r> errno=<e> dos=<_doserrno> gle=<GetLastError> ih=<number of
// invalid-parameter handler calls>", all set to 0 before the call.
//
// Every Task 42 name and every _o_ twin is resolved at run time with
// GetProcAddress on ucrtbase.dll; an absent one prints "absent" and its
// family goes on, so the probe also runs under minwine. The application's
// invalid-parameter handler is one that counts and returns. The _o_ twins
// run in children (role @twin), so one that ends its process through the
// OS state's handler shows as that child's exit status.
//
// The program starts itself for every child: the first argument that
// begins with "@" selects the role (@argv, @env, @exit, @detach, @execmid,
// @exectarget, @whoami, @fd, @sleep, @twin). The interpreter role is found
// in the raw command line ("@interp <key> <status> <mode>"), because UCRT
// starts it as "ComSpec /c <command>". Children end themselves after 30 s.
// The probe sets M9CP_ROOT=1; a process that has it but no role (an
// unchecked NULL or empty argv) prints "observe child-norole cmd=<text>"
// and exits 0 instead of running the families again.
//
// Families, in order (D674 item 11):
// - exports: the 70 ucrtbase rows and the 70 api-ms-win-crt-* set rows of
//   the ledger (awk -F'\t' '$6=="T42"' docs/m9-api-scope.tsv):
//     observe exports-<dll>-<name> <module of the address>|absent|nomodule
// - argv: _spawnv, _spawnve, _spawnl and _wspawnv of the probe with spaces,
//   tabs, quotes, backslashes before quotes, an empty string and non-ASCII
//   text; the child prints its command line (hex and text) and its narrow
//   and wide argv.
// - env: envp NULL after _putenv/_wputenv/SetEnvironmentVariableW, an
//   explicit envp, an empty one, duplicate names, a wide envp; the child
//   prints its M9P_ variables, its "=" variables against the parent's, the
//   variable count, whether the block is sorted, and (for 24 or fewer) the
//   names in block order.
// - modes: _P_WAIT exit codes, _P_NOWAIT and _P_NOWAITO with _cwait,
//   _P_DETACH and the child's console, bad modes, _cwait on a closed
//   handle, a non-process handle, NULL and with action 1.
// - exec: an intermediate child (atexit handler, buffered stdout) that
//   calls _execv (or _spawnv _P_OVERLAY) of a target that exits 42; the
//   waiter's status and the order of both children's lines; a failed
//   _execv in the probe itself.
// - search: _spawnvp/_wspawnvp/_spawnv over copies of the probe (and real
//   batch files) on a scratch PATH: extension order, PATHEXT, separators,
//   missing names, directories, no PATH, the working directory.
// - errno: not an image, a directory, command lines of 32,766 to 32,768
//   units, NULL argv, argv[0] and name, an empty argv[0].
// - fdinherit: a file (append, text), a _O_NOINHERIT file, a pipe, _dup,
//   _dup2 to 9, descriptor 5 closed; the child prints lpReserved2 (count,
//   flag bytes, handles) and each descriptor; again through CreateProcessW.
// - pipe: _pipe text modes, size 0, NULL, CR LF translation both ways, end
//   of file (write end, duplicate, inheriting child), a full table with
//   GetProcessHandleCount.
// - interp: ComSpec = the probe: system, _wsystem, _popen, _wpopen, _pclose.
// - popen: _popen modes r w rt rb wt wb r+ x and "".
// - nocomspec: ComSpec removed and PATH empty; then ComSpec missing.
// - dll: _loaddll, _getdllprocaddr, _unloaddll.
// - twins: each _o_ twin on an input that fails without the handler; the
//   application's errno (and the OS errno through _o__errno) before and
//   after.
// Added for run r3 after the families above (which are unchanged from r2,
// except that modes-cwait-event compares its return with the event handle
// instead of printing it), each case in its own CreateProcessW child
// ("@q <family> <case>"), so a crash shows as "<family>-<case>-exit <code>":
// - wenv: r2's env-crash after env-dup: _wspawnve with an ASCII, a
//   non-ASCII, an empty and a NULL wide envp, and _wspawnv; again after
//   _wgetenv or _wputenv in the child; _spawnve narrow.
// - sysenv: system() and ComSpec (r2: ENOMEM): ComSpec = the probe inherited
//   (SetEnvironmentVariableW in the parent), by _putenv, _wputenv, or
//   SetEnvironmentVariableW in the child; getenv/_wgetenv/OS as self,
//   other or unset, and system(NULL), system, _wsystem.
// - osenv: _o_system after _wputenv, SetEnvironmentVariableW only, and a
//   CRT-only ComSpec ("exit 7" returning 7 means cmd.exe ran); _o_getenv
//   and _o__wgetenv against _putenv and SetEnvironmentVariableW.
// - execflush: an intermediate with a buffered fopen file, buffered
//   stdout, atexit and _onexit handlers, then _execv, _spawnv _P_OVERLAY or
//   (control) a return; its exit code, the target's line, the file.
// - batch: _spawnl and CreateProcessW (application name, command line) of
//   a .bat with ComSpec unset and PATH empty, and with ComSpec set.
// - sysroot: CreateProcessW (CREATE_UNICODE_ENVIRONMENT) and CreateProcessA
//   with blocks lacking SystemRoot, holding SYSTEMROOT=x, and empty; the
//   child's names in order and SystemRoot as real, given, other or unset.
// Added for the slice-3 case (D676 item 1), after the families above, which
// are unchanged:
// - wenvdrive: the wenv cases again, each in a child that first sets "=C:"
//   with SetEnvironmentVariableW, to show whether a drive variable ends
//   26100's fault with an explicit envp.
// The scratch directory is <dir>\m9cp.tmp, removed at the start and the
// end. ComSpec, PATH, PATHEXT and the working directory are restored after
// each family that changes them. The interpreter policy (no cmd.exe ships)
// is D674 item 2.

#include <windows.h>

#include <corecrt_startup.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <wchar.h>

// ------------------------------------------------------------ types

typedef intptr_t(__cdecl *spawnv_t)(int, const char *, const char *const *);
typedef intptr_t(__cdecl *spawnve_t)(int, const char *, const char *const *, const char *const *);
typedef intptr_t(__cdecl *spawnl_t)(int, const char *, const char *, ...);
typedef intptr_t(__cdecl *wspawnv_t)(int, const wchar_t *, const wchar_t *const *);
typedef intptr_t(__cdecl *wspawnve_t)(int, const wchar_t *, const wchar_t *const *, const wchar_t *const *);
typedef intptr_t(__cdecl *execv_t)(const char *, const char *const *);
typedef intptr_t(__cdecl *execve_t)(const char *, const char *const *, const char *const *);
typedef intptr_t(__cdecl *wexecv_t)(const wchar_t *, const wchar_t *const *);
typedef intptr_t(__cdecl *wexecve_t)(const wchar_t *, const wchar_t *const *, const wchar_t *const *);
typedef intptr_t(__cdecl *cwait_t)(int *, intptr_t, int);
typedef int(__cdecl *pipe_t)(int *, unsigned, int);
typedef FILE *(__cdecl *popen_t)(const char *, const char *);
typedef FILE *(__cdecl *wpopen_t)(const wchar_t *, const wchar_t *);
typedef int(__cdecl *pclose_t)(FILE *);
typedef int(__cdecl *system_t)(const char *);
typedef int(__cdecl *wsystem_t)(const wchar_t *);
typedef intptr_t(__cdecl *loaddll_t)(const char *);
typedef int(__cdecl *unloaddll_t)(intptr_t);
typedef void *(__cdecl *getdllprocaddr_t)(intptr_t, const char *, intptr_t);
typedef int(__cdecl *onexit_exec_t)(_onexit_table_t *);
typedef int *(__cdecl *errno_fn_t)(void);

static HMODULE ucrt;
static spawnv_t p_spawnv, p_spawnvp;
static spawnve_t p_spawnve, p_spawnvpe;
static spawnl_t p_spawnl;
static wspawnv_t p_wspawnv, p_wspawnvp;
static wspawnve_t p_wspawnve;
static execv_t p_execv;
static cwait_t p_cwait;
static pipe_t p_pipe;
static popen_t p_popen;
static wpopen_t p_wpopen;
static pclose_t p_pclose;
static system_t p_system;
static wsystem_t p_wsystem;
static loaddll_t p_loaddll;
static unloaddll_t p_unloaddll;
static getdllprocaddr_t p_getdllprocaddr;

static DWORD(WINAPI *p_GetProcessId)(HANDLE);
static HWND(WINAPI *p_GetConsoleWindow)(void);
static BOOL(WINAPI *p_GetProcessHandleCount)(HANDLE, PDWORD);

static void *U(const char *name) {
    return ucrt ? (void *)GetProcAddress(ucrt, name) : NULL;
}

static void resolve_all(void) {
    ucrt = GetModuleHandleW(L"ucrtbase.dll");
    p_spawnv = (spawnv_t)U("_spawnv");
    p_spawnvp = (spawnv_t)U("_spawnvp");
    p_spawnve = (spawnve_t)U("_spawnve");
    p_spawnvpe = (spawnve_t)U("_spawnvpe");
    p_spawnl = (spawnl_t)U("_spawnl");
    p_wspawnv = (wspawnv_t)U("_wspawnv");
    p_wspawnvp = (wspawnv_t)U("_wspawnvp");
    p_wspawnve = (wspawnve_t)U("_wspawnve");
    p_execv = (execv_t)U("_execv");
    p_cwait = (cwait_t)U("_cwait");
    p_pipe = (pipe_t)U("_pipe");
    p_popen = (popen_t)U("_popen");
    p_wpopen = (wpopen_t)U("_wpopen");
    p_pclose = (pclose_t)U("_pclose");
    p_system = (system_t)U("system");
    p_wsystem = (wsystem_t)U("_wsystem");
    p_loaddll = (loaddll_t)U("_loaddll");
    p_unloaddll = (unloaddll_t)U("_unloaddll");
    p_getdllprocaddr = (getdllprocaddr_t)U("_getdllprocaddr");
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    p_GetProcessId = (DWORD(WINAPI *)(HANDLE))(void *)GetProcAddress(k32, "GetProcessId");
    p_GetConsoleWindow = (HWND(WINAPI *)(void))(void *)GetProcAddress(k32, "GetConsoleWindow");
    p_GetProcessHandleCount = (BOOL(WINAPI *)(HANDLE, PDWORD))(void *)GetProcAddress(k32, "GetProcessHandleCount");
}

// ------------------------------------------------------------ output

static HANDLE out_h;
static char line_[65536];

static void emit(const char *s, size_t n) {
    DWORD w;
    WriteFile(out_h, s, (DWORD)n, &w, NULL);
}

/// The key (first word) of the last line printed: a crash names it.
static char last_key_[96] = "none";

static void obs(const char *fmt, ...) {
    int n = 8;
    memcpy(line_, "observe ", 8);
    va_list ap;
    va_start(ap, fmt);
    int m = vsnprintf(line_ + n, sizeof line_ - (size_t)n - 2, fmt, ap);
    va_end(ap);
    if (m < 0)
        m = 0;
    if ((size_t)(n + m) > sizeof line_ - 2)
        m = (int)(sizeof line_ - 2) - n;
    line_[n + m] = '\n';
    emit(line_, (size_t)(n + m + 1));
    int k = 0;
    while (k < m && k < (int)sizeof last_key_ - 1 && line_[n + k] != ' ' && line_[n + k] != '\n') {
        last_key_[k] = line_[n + k];
        k++;
    }
    last_key_[k] = 0;
}

static char sbuf_[8][16384];
static unsigned snext_;
static char *sb(void) {
    return sbuf_[snext_++ & 7];
}

// ------------------------------------------------------------ paths and text

static WCHAR selfw[MAX_PATH], dirw[MAX_PATH], cwdw[MAX_PATH], tmpw[MAX_PATH], scrw[MAX_PATH];
static char selfa[MAX_PATH * 2], dira[MAX_PATH * 2], cwda[MAX_PATH * 2], tmpa[MAX_PATH * 2], scra[MAX_PATH * 2];

struct tok {
    const WCHAR *w;
    const char *a;
    const char *name;
};
static struct tok toks[4];

static void to_acp(const WCHAR *w, char *a, int cap) {
    if (!WideCharToMultiByte(CP_ACP, 0, w, -1, a, cap, NULL, NULL))
        a[0] = 0;
}

static void init_paths(void) {
    GetModuleFileNameW(NULL, selfw, MAX_PATH);
    wcscpy(dirw, selfw);
    WCHAR *slash = wcsrchr(dirw, L'\\');
    if (slash)
        *slash = 0;
    GetCurrentDirectoryW(MAX_PATH, cwdw);
    size_t n = wcslen(cwdw);
    if (n > 3 && cwdw[n - 1] == L'\\')
        cwdw[n - 1] = 0;
    GetTempPathW(MAX_PATH, tmpw);
    n = wcslen(tmpw);
    if (n > 3 && tmpw[n - 1] == L'\\')
        tmpw[n - 1] = 0;
    wcscpy(scrw, dirw);
    wcscat(scrw, L"\\m9cp.tmp");
    to_acp(selfw, selfa, sizeof selfa);
    to_acp(dirw, dira, sizeof dira);
    to_acp(cwdw, cwda, sizeof cwda);
    to_acp(tmpw, tmpa, sizeof tmpa);
    to_acp(scrw, scra, sizeof scra);
    toks[0] = (struct tok){selfw, selfa, "<self>"};
    toks[1] = (struct tok){dirw, dira, "<dir>"};
    toks[2] = (struct tok){cwdw, cwda, "<cwd>"};
    toks[3] = (struct tok){tmpw, tmpa, "<tmp>"};
}

static WCHAR foldw(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? (WCHAR)(c + 32) : c;
}
static char folda(char c) {
    return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c;
}

/// Length of the longest token at `s`, and which.
static size_t tok_at_w(const WCHAR *s, int *which) {
    size_t best = 0;
    for (int t = 0; t < 4; t++) {
        const WCHAR *p = toks[t].w;
        if (!p || !*p)
            continue;
        size_t i = 0;
        while (p[i] && s[i] && foldw(s[i]) == foldw(p[i]))
            i++;
        if (!p[i] && i > best) {
            best = i;
            *which = t;
        }
    }
    return best;
}

static size_t tok_at_a(const char *s, int *which) {
    size_t best = 0;
    for (int t = 0; t < 4; t++) {
        const char *p = toks[t].a;
        if (!p || !*p)
            continue;
        size_t i = 0;
        while (p[i] && s[i] && folda(s[i]) == folda(p[i]))
            i++;
        if (!p[i] && i > best) {
            best = i;
            *which = t;
        }
    }
    return best;
}

static const char HEXD[] = "0123456789abcdef";

/// Wide text, sanitized; `hex`: four hex digits a unit.
static char *fmt_w(const WCHAR *s, int hex) {
    char *b = sb();
    size_t k = 0, cap = sizeof sbuf_[0] - 16;
    if (!s) {
        strcpy(b, "(null)");
        return b;
    }
    if (!*s) {
        strcpy(b, "(empty)");
        return b;
    }
    while (*s && k < cap) {
        int which = 0;
        size_t n = tok_at_w(s, &which);
        if (n) {
            const char *t = toks[which].name;
            while (*t && k < cap)
                b[k++] = *t++;
            s += n;
            continue;
        }
        WCHAR c = *s++;
        if (hex) {
            b[k++] = HEXD[(c >> 12) & 15];
            b[k++] = HEXD[(c >> 8) & 15];
            b[k++] = HEXD[(c >> 4) & 15];
            b[k++] = HEXD[c & 15];
        } else if (c == '\\') {
            b[k++] = '\\';
            b[k++] = '\\';
        } else if (c > 0x20 && c < 0x7f && c != '"') {
            b[k++] = (char)c;
        } else {
            b[k++] = '\\';
            b[k++] = 'u';
            b[k++] = HEXD[(c >> 12) & 15];
            b[k++] = HEXD[(c >> 8) & 15];
            b[k++] = HEXD[(c >> 4) & 15];
            b[k++] = HEXD[c & 15];
        }
    }
    if (*s)
        k += (size_t)sprintf(b + k, "...");
    b[k] = 0;
    return b;
}

static char *fmt_a(const char *s) {
    char *b = sb();
    size_t k = 0, cap = sizeof sbuf_[0] - 16;
    if (!s) {
        strcpy(b, "(null)");
        return b;
    }
    if (!*s) {
        strcpy(b, "(empty)");
        return b;
    }
    while (*s && k < cap) {
        int which = 0;
        size_t n = tok_at_a(s, &which);
        if (n) {
            const char *t = toks[which].name;
            while (*t && k < cap)
                b[k++] = *t++;
            s += n;
            continue;
        }
        unsigned char c = (unsigned char)*s++;
        if (c == '\\') {
            b[k++] = '\\';
            b[k++] = '\\';
        } else if (c > 0x20 && c < 0x7f && c != '"') {
            b[k++] = (char)c;
        } else {
            b[k++] = '\\';
            b[k++] = 'x';
            b[k++] = HEXD[c >> 4];
            b[k++] = HEXD[c & 15];
        }
    }
    b[k] = 0;
    return b;
}

/// Bytes as hex (at most 64), "-" when none.
static char *fmt_hex(const unsigned char *p, size_t n) {
    char *b = sb();
    size_t k = 0;
    if (!n)
        b[k++] = '-';
    for (size_t i = 0; i < n && i < 64; i++) {
        b[k++] = HEXD[p[i] >> 4];
        b[k++] = HEXD[p[i] & 15];
    }
    if (n > 64)
        k += (size_t)sprintf(b + k, "...(%u)", (unsigned)n);
    b[k] = 0;
    return b;
}

/// A line read back from a child: printable ASCII as it is, other bytes \xHH.
static char *fmt_line(const char *s) {
    char *b = sb();
    size_t k = 0, cap = sizeof sbuf_[0] - 8;
    for (; *s && k < cap; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '\n')
            continue;
        if (c >= 0x20 && c < 0x7f)
            b[k++] = (char)c;
        else {
            b[k++] = '\\';
            b[k++] = 'x';
            b[k++] = HEXD[c >> 4];
            b[k++] = HEXD[c & 15];
        }
    }
    b[k] = 0;
    return b;
}

static void wjoin(WCHAR *dst, const WCHAR *a, const WCHAR *b) {
    wcscpy(dst, a);
    wcscat(dst, L"\\");
    wcscat(dst, b);
}

static void ajoin(char *dst, const char *a, const char *b) {
    strcpy(dst, a);
    strcat(dst, "\\");
    strcat(dst, b);
}

// ------------------------------------------------------------ results

static volatile int ih_count;
static void __cdecl ih_handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    ih_count++;
}

typedef struct {
    long long r;
    int e;
    unsigned long de;
    DWORD gle;
    int ih;
} res_t;

static void pre_call(void) {
    errno = 0;
    _doserrno = 0;
    ih_count = 0;
    SetLastError(0);
}

static res_t post_call(long long r) {
    res_t x;
    x.gle = GetLastError();
    x.r = r;
    x.e = errno;
    x.de = _doserrno;
    x.ih = ih_count;
    return x;
}

#define CALL(res, expr)                                                                                                \
    do {                                                                                                               \
        pre_call();                                                                                                    \
        long long r__ = (long long)(intptr_t)(expr);                                                                   \
        res = post_call(r__);                                                                                          \
    } while (0)

static char *fmt_res(res_t x) {
    char *b = sb();
    snprintf(b, sizeof sbuf_[0], "ret=%lld errno=%d dos=%lu gle=%lu ih=%d", x.r, x.e, x.de, (unsigned long)x.gle, x.ih);
    return b;
}

static const char *hrel(intptr_t h, intptr_t parent) {
    if (h == -1 || h == 0)
        return "inv";
    return h == parent ? "same" : "other";
}

static const char *hclass(intptr_t h) {
    if (h == -1 || h == 0)
        return "inv";
    DWORD fl;
    if (!GetHandleInformation((HANDLE)h, &fl))
        return "closed";
    if (p_GetProcessId && p_GetProcessId((HANDLE)h))
        return "process";
    return "handle";
}

static const char *fdclass(int fd, intptr_t *hout) {
    int saved = ih_count;
    intptr_t h = _get_osfhandle(fd);
    ih_count = saved;
    if (hout)
        *hout = h;
    if (h == -1 || h == -2)
        return "inv";
    switch (GetFileType((HANDLE)h)) {
    case FILE_TYPE_DISK:
        return "disk";
    case FILE_TYPE_PIPE:
        return "pipe";
    case FILE_TYPE_CHAR:
        return "char";
    default:
        return "unknown";
    }
}

/// PeekNamedPipe on a descriptor's handle: "data:<n>", "empty", "eof" or "err:<e>".
static const char *peek_fd(int fd, DWORD *avail) {
    intptr_t h = _get_osfhandle(fd);
    DWORD a = 0;
    if (avail)
        *avail = 0;
    if (h == -1 || h == -2)
        return "badfd";
    if (!PeekNamedPipe((HANDLE)h, NULL, 0, NULL, &a, NULL)) {
        DWORD e = GetLastError();
        if (e == ERROR_BROKEN_PIPE)
            return "eof";
        char *b = sb();
        snprintf(b, 32, "err:%lu", (unsigned long)e);
        return b;
    }
    if (avail)
        *avail = a;
    if (!a)
        return "empty";
    char *b = sb();
    snprintf(b, 32, "data:%lu", (unsigned long)a);
    return b;
}

static const char *console_state(void) {
    if (!p_GetConsoleWindow)
        return "unknown";
    return p_GetConsoleWindow() ? "yes" : "no";
}

// ------------------------------------------------------------ environment

static WCHAR *env_get(const WCHAR *name) {
    DWORD n = GetEnvironmentVariableW(name, NULL, 0);
    if (!n)
        return NULL;
    WCHAR *v = (WCHAR *)malloc((n + 1) * sizeof(WCHAR));
    GetEnvironmentVariableW(name, v, n + 1);
    return v;
}

/// Set or (value NULL) remove through _wputenv, so the CRT's and the OS
/// environment agree.
static void env_set(const WCHAR *name, const WCHAR *value) {
    size_t n = wcslen(name) + (value ? wcslen(value) : 0) + 4;
    WCHAR *b = (WCHAR *)malloc(n * sizeof(WCHAR));
    wcscpy(b, name);
    wcscat(b, L"=");
    if (value)
        wcscat(b, value);
    _wputenv(b);
    free(b);
}

static WCHAR *saved_comspec, *saved_path, *saved_pathext;
static void env_save(void) {
    saved_comspec = env_get(L"ComSpec");
    saved_path = env_get(L"PATH");
    saved_pathext = env_get(L"PATHEXT");
}
static void env_restore(void) {
    env_set(L"ComSpec", saved_comspec);
    env_set(L"PATH", saved_path);
    env_set(L"PATHEXT", saved_pathext);
}

static unsigned fnv_w(const WCHAR *s) {
    unsigned h = 2166136261u;
    for (; *s; s++) {
        h ^= *s;
        h *= 16777619u;
    }
    return h;
}

// ------------------------------------------------------------ scratch

static void rmtree(const WCHAR *dir) {
    WCHAR pat[MAX_PATH];
    wjoin(pat, dir, L"*");
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW(pat, &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            if (!wcscmp(fd.cFileName, L".") || !wcscmp(fd.cFileName, L".."))
                continue;
            WCHAR p[MAX_PATH];
            wjoin(p, dir, fd.cFileName);
            if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
                rmtree(p);
            else {
                SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
                DeleteFileW(p);
            }
        } while (FindNextFileW(h, &fd));
        FindClose(h);
    }
    RemoveDirectoryW(dir);
}

static void scr_path(WCHAR *dst, const WCHAR *rel) {
    wjoin(dst, scrw, rel);
}

static void scr_patha(char *dst, const char *rel) {
    ajoin(dst, scra, rel);
}

static int write_text(const WCHAR *path, const char *text) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w;
    BOOL ok = WriteFile(f, text, (DWORD)strlen(text), &w, NULL);
    CloseHandle(f);
    return ok;
}

// ------------------------------------------------------------ watchdog

static volatile ULONGLONG fam_deadline, probe_deadline;
static const char *volatile fam_name = "start";

static DWORD WINAPI watchdog(void *arg) {
    (void)arg;
    for (;;) {
        Sleep(250);
        ULONGLONG t = GetTickCount64();
        if (t > fam_deadline || t > probe_deadline) {
            char b[160];
            int n = snprintf(b, sizeof b, "observe probe-timeout %s\n", fam_name);
            emit(b, (size_t)n);
            TerminateProcess(GetCurrentProcess(), 0);
        }
    }
}

static DWORD WINAPI child_watchdog(void *arg) {
    (void)arg;
    Sleep(30000);
    TerminateProcess(GetCurrentProcess(), 0x7ffe);
    return 0;
}

/// Run one family; an exception ends only that family (run r1 lost every
/// family after env to one): "observe <family>-crash code=<code>
/// after=<key of the last line>".
static void guarded(const char *name, void (*f)(void)) {
    __try {
        f();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs("%s-crash code=0x%08lx after=%s", name, (unsigned long)GetExceptionCode(), last_key_);
        env_restore();
    }
}

static void family(const char *name) {
    fam_name = name;
    fam_deadline = GetTickCount64() + 60000;
}

/// Wait for a process handle (at most `ms`); "timeout" or its exit code.
static const char *wait_exit(HANDLE h, DWORD ms) {
    char *b = sb();
    DWORD w = WaitForSingleObject(h, ms);
    if (w != WAIT_OBJECT_0) {
        strcpy(b, w == WAIT_TIMEOUT ? "timeout" : "waitfail");
        return b;
    }
    DWORD code = 0;
    GetExitCodeProcess(h, &code);
    snprintf(b, 32, "0x%lx", (unsigned long)code);
    return b;
}

/// CreateProcessW of the probe with `args` after its quoted path, inheriting
/// handles; waits at most 20 s and returns the exit code text.
static const char *run_self(const WCHAR *args) {
    static WCHAR cmd[4096];
    wcscpy(cmd, L"\"");
    wcscat(cmd, selfw);
    wcscat(cmd, L"\" ");
    wcscat(cmd, args);
    STARTUPINFOW si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(selfw, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        char *b = sb();
        snprintf(b, 32, "createfail:%lu", (unsigned long)GetLastError());
        return b;
    }
    const char *r = wait_exit(pi.hProcess, 20000);
    if (!strcmp(r, "timeout"))
        TerminateProcess(pi.hProcess, 0x7ffd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return r;
}

// ============================================================ child roles

static HANDLE child_out(void) {
    int saved = ih_count;
    intptr_t h = _get_osfhandle(1);
    ih_count = saved;
    if (h == -1 || h == -2 || h == 0)
        return GetStdHandle(STD_OUTPUT_HANDLE);
    return (HANDLE)h;
}

static void print_cmdline(const char *key) {
    obs("%s-cmd %s", key, fmt_w(GetCommandLineW(), 1));
    obs("%s-cmdtext %s", key, fmt_w(GetCommandLineW(), 0));
}

static void print_argv(const char *key, int argc, char **argv) {
    obs("%s-argc %d", key, argc);
    for (int i = 0; i < argc; i++)
        obs("%s-a%d %s", key, i, fmt_a(argv[i]));
}

static int role_argv(const char *key, int argc, char **argv) {
    print_cmdline(key);
    print_argv(key, argc, argv);
    int(__cdecl * cfg)(int) = (int(__cdecl *)(int))U("_configure_wide_argv");
    wchar_t ***(__cdecl * wargv)(void) = (wchar_t ***(__cdecl *)(void))U("__p___wargv");
    int *(__cdecl * pargc)(void) = (int *(__cdecl *)(void))U("__p___argc");
    if (!cfg || !wargv || !pargc) {
        obs("%s-wargv absent", key);
        return 0;
    }
    int r = cfg(1);
    wchar_t **w = *wargv();
    int n = *pargc();
    obs("%s-wargc %d cfg=%d", key, n, r);
    for (int i = 0; w && i < n; i++)
        obs("%s-w%d %s", key, i, fmt_w(w[i], 0));
    return 0;
}

static int role_env(const char *key, int nargs, char **args) {
    WCHAR *blk = GetEnvironmentStringsW();
    int count = 0, sorted = 1;
    const WCHAR *prev = NULL;
    static char order[8192];
    size_t ok = 0;
    order[0] = 0;
    for (const WCHAR *e = blk; e && *e; e += wcslen(e) + 1) {
        count++;
        // the name ends at the first '=' after the first unit ("=C:=..." keeps its leading '=')
        const WCHAR *eq = wcschr(e + 1, L'=');
        size_t nl = eq ? (size_t)(eq - e) : wcslen(e);
        if (prev) {
            const WCHAR *peq = wcschr(prev + 1, L'=');
            size_t pl = peq ? (size_t)(peq - prev) : wcslen(prev);
            size_t i = 0;
            while (i < nl && i < pl && towupper(e[i]) == towupper(prev[i]))
                i++;
            WCHAR a = i < pl ? towupper(prev[i]) : 0, b = i < nl ? towupper(e[i]) : 0;
            if (a > b)
                sorted = 0;
        }
        prev = e;
        WCHAR name[260];
        size_t cl = nl < 259 ? nl : 259;
        wmemcpy(name, e, cl);
        name[cl] = 0;
        if (ok < sizeof order - 600) {
            if (ok)
                order[ok++] = ',';
            char *f = fmt_w(name, 0);
            size_t fl = strlen(f);
            if (fl > 500)
                fl = 500;
            memcpy(order + ok, f, fl);
            ok += fl;
            order[ok] = 0;
        }
        if (!_wcsnicmp(name, L"M9P_", 4))
            obs("%s-var %s=%s", key, fmt_w(name, 0), fmt_w(eq ? eq + 1 : L"", 0));
        if (name[0] == L'=') {
            unsigned h = fnv_w(eq ? eq + 1 : L"");
            const char *rel = "new";
            char na[300];
            to_acp(name, na, sizeof na);
            for (int i = 0; i < nargs; i++) {
                const char *bar = strrchr(args[i], '|');
                if (!bar || (size_t)(bar - args[i]) != strlen(na) || _strnicmp(args[i], na, strlen(na)))
                    continue;
                rel = strtoul(bar + 1, NULL, 16) == h ? "same" : "other";
            }
            obs("%s-eq %s %s", key, fmt_w(name, 0), rel);
        }
    }
    // the parent's "=" variables the child lacks
    for (int i = 0; i < nargs; i++) {
        const char *bar = strrchr(args[i], '|');
        if (!bar)
            continue;
        WCHAR nw[300];
        char na[300];
        size_t l = (size_t)(bar - args[i]);
        if (l >= sizeof na)
            continue;
        memcpy(na, args[i], l);
        na[l] = 0;
        MultiByteToWideChar(CP_ACP, 0, na, -1, nw, 300);
        int found = 0;
        for (const WCHAR *e = blk; e && *e; e += wcslen(e) + 1)
            if (!_wcsnicmp(e, nw, wcslen(nw)) && e[wcslen(nw)] == L'=')
                found = 1;
        if (!found)
            obs("%s-eq %s missing", key, fmt_w(nw, 0));
    }
    obs("%s-count %d sorted=%s", key, count, sorted ? "yes" : "no");
    if (count <= 24)
        obs("%s-order %s", key, ok ? order : "-");
    if (blk)
        FreeEnvironmentStringsW(blk);
    return 0;
}

static int role_detach(const char *key, const char *evname) {
    obs("modes-%s-child console=%s stdout=%s", key, console_state(), fdclass(1, NULL));
    HANDLE ev = OpenEventA(EVENT_MODIFY_STATE, FALSE, evname);
    if (ev) {
        SetEvent(ev);
        CloseHandle(ev);
    }
    return 0;
}

static const char *exec_key;
static void __cdecl exec_atexit(void) {
    char b[128];
    int n = snprintf(b, sizeof b, "observe exec-%s-mid-atexit ran\n", exec_key);
    DWORD w;
    WriteFile(out_h, b, (DWORD)n, &w, NULL);
}

static int role_execmid(const char *key, const char *how, const char *evname) {
    exec_key = key;
    atexit(exec_atexit);
    setvbuf(stdout, NULL, _IOFBF, 4096);
    printf("observe exec-%s-mid-buffered printf\n", key);
    obs("exec-%s-mid-before direct", key);
    const char *argv[] = {selfa, "@exectarget", key, evname, NULL};
    res_t x;
    if (!strcmp(how, "overlay")) {
        if (!p_spawnv) {
            obs("exec-%s-mid _spawnv absent", key);
            return 3;
        }
        CALL(x, p_spawnv(_P_OVERLAY, selfa, argv));
    } else {
        if (!p_execv) {
            obs("exec-%s-mid _execv absent", key);
            return 3;
        }
        CALL(x, p_execv(selfa, argv));
    }
    obs("exec-%s-mid-returned %s", key, fmt_res(x));
    return 3;
}

static int role_exectarget(const char *key, const char *evname) {
    obs("exec-%s-target ran stdout=%s console=%s", key, fdclass(1, NULL), console_state());
    HANDLE ev = OpenEventA(EVENT_MODIFY_STATE, FALSE, evname);
    if (ev) {
        SetEvent(ev);
        CloseHandle(ev);
    }
    return 42;
}

static const char *const WHO[] = {"m9cps",     "m9cps.com", "m9cps.exe", "m9cps.bat",    "m9cps.cmd",
                                  "m9cps.m9x", "m9cpw.exe", "m9cpw",     "m9cpp.m9x",    "m9cpq.exe",
                                  "m9cpdirx.exe", "m9_crtproc_probe.exe"};
#define NWHO (sizeof WHO / sizeof WHO[0])

static int role_whoami(const char *key) {
    WCHAR *base = wcsrchr(selfw, L'\\');
    base = base ? base + 1 : selfw;
    char name[MAX_PATH];
    to_acp(base, name, sizeof name);
    for (char *p = name; *p; p++)
        *p = folda(*p);
    obs("%s-ran %s", key, fmt_a(name));
    for (unsigned i = 0; i < NWHO; i++)
        if (!strcmp(name, WHO[i]))
            return 10 + (int)i;
    return 99;
}

#define NFD 11

static int role_fd(const char *key, int nargs, char **args) {
    // args: rfd wfd h0 .. h10 (the parent's handles, hex)
    intptr_t parent[NFD];
    for (int i = 0; i < NFD; i++)
        parent[i] = 2 + i < nargs ? (intptr_t)strtoull(args[2 + i], NULL, 16) : -1;
    int rfd = nargs > 0 ? atoi(args[0]) : -1, wfd = nargs > 1 ? atoi(args[1]) : -1;
    STARTUPINFOW si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    GetStartupInfoW(&si);
    obs("fdinherit-%s-si cb2=%u lp2=%s", key, si.cbReserved2, si.lpReserved2 ? "set" : "null");
    if (si.lpReserved2 && si.cbReserved2 >= 4) {
        unsigned char *lp = si.lpReserved2;
        unsigned cnt;
        memcpy(&cnt, lp, 4);
        unsigned room = (si.cbReserved2 - 4u) / 9u;
        obs("fdinherit-%s-table count=%u cb2-for-count=%u", key, cnt, 4u + 9u * cnt);
        for (unsigned i = 0; i < cnt && i < room && i < 64; i++) {
            unsigned char flag = lp[4 + i];
            unsigned long long hv;
            memcpy(&hv, lp + 4 + cnt + 8 * i, 8);
            intptr_t h = (intptr_t)hv;
            obs("fdinherit-%s-entry-%u flag=0x%02x handle=%s", key, i, flag,
                h == -1 || h == 0 ? "inv" : (i < NFD && h == parent[i]) ? "same" : "other");
        }
    }
    for (int fd = 0; fd < NFD; fd++) {
        intptr_t h;
        const char *cls = fdclass(fd, &h);
        if (!strcmp(cls, "inv")) {
            obs("fdinherit-%s-fd-%d inv", key, fd);
            continue;
        }
        int saved = ih_count;
        int mode = _setmode(fd, _O_BINARY);
        if (mode != -1)
            _setmode(fd, mode);
        ih_count = saved;
        obs("fdinherit-%s-fd-%d %s handle=%s tty=%d mode=0x%x", key, fd, cls, hrel(h, parent[fd]), _isatty(fd), mode);
    }
    DWORD avail = 0;
    const char *pk = peek_fd(rfd, &avail);
    char buf[32] = {0};
    int got = -2;
    if (avail) {
        int saved = ih_count;
        got = _read(rfd, buf, avail < 31 ? avail : 31);
        ih_count = saved;
    }
    obs("fdinherit-%s-pipe-read peek=%s read=%d %s", key, pk, got, got > 0 ? fmt_hex((unsigned char *)buf, (size_t)got) : "-");
    res_t x;
    CALL(x, _write(wfd, "fromC", 5));
    obs("fdinherit-%s-pipe-write %s", key, fmt_res(x));
    return 0;
}

static int role_twin(const char *key);
static int role_q(const char *fam, const char *c, const char *ev);

/// "@interp <key> <status> <mode>" found in the raw command line.
static int role_interp(int argc, char **argv) {
    const WCHAR *cl = GetCommandLineW();
    const WCHAR *p = wcsstr(cl, L"@interp");
    char tok[3][128];
    p += 7;
    for (int t = 0; t < 3; t++) {
        while (*p == ' ' || *p == '\t' || *p == '"')
            p++;
        int n = 0;
        while (*p && *p != ' ' && *p != '\t' && *p != '"' && n < 127)
            tok[t][n++] = (char)*p++;
        tok[t][n] = 0;
    }
    const char *key = tok[0], *mode = tok[2];
    unsigned long status = strtoul(tok[1], NULL, 0);
    int quietcmd = !strcmp(mode, "crlf") || !strcmp(mode, "inhex") || !strcmp(mode, "quiet");
    if (!quietcmd) {
        print_cmdline(key);
        print_argv(key, argc, argv);
        obs("%s-stdin %s stdout %s", key, fdclass(0, NULL), fdclass(1, NULL));
    }
    if (!strcmp(mode, "out")) {
        obs("%s-out line-1", key);
        obs("%s-out line-2", key);
    } else if (!strcmp(mode, "crlf")) {
        DWORD w;
        WriteFile(out_h, "a\r\nb\n", 5, &w, NULL);
    } else if (!strcmp(mode, "in") || !strcmp(mode, "inhex")) {
        int saved = ih_count;
        intptr_t ih = _get_osfhandle(0);
        ih_count = saved;
        HANDLE in = (ih == -1 || ih == -2) ? GetStdHandle(STD_INPUT_HANDLE) : (HANDLE)ih;
        unsigned char buf[256];
        size_t n = 0;
        DWORD got;
        while (n < sizeof buf && ReadFile(in, buf + n, (DWORD)(sizeof buf - n), &got, NULL) && got)
            n += got;
        obs("%s-child-got %s", key, fmt_hex(buf, n));
    }
    return (int)status;
}

static int run_role(const char *role, int ri, int argc, char **argv) {
    const char *key = ri + 1 < argc ? argv[ri + 1] : "nokey";
    int nargs = argc - ri - 2;
    char **args = argv + ri + 2;
    if (nargs < 0)
        nargs = 0;
    if (!strcmp(role, "@argv"))
        return role_argv(key, argc, argv);
    if (!strcmp(role, "@env"))
        return role_env(key, nargs, args);
    if (!strcmp(role, "@exit"))
        return nargs ? (int)strtoul(args[0], NULL, 0) : 0;
    if (!strcmp(role, "@detach"))
        return role_detach(key, nargs ? args[0] : "");
    if (!strcmp(role, "@execmid"))
        return role_execmid(key, nargs ? args[0] : "execv", nargs > 1 ? args[1] : "");
    if (!strcmp(role, "@exectarget"))
        return role_exectarget(key, nargs ? args[0] : "");
    if (!strcmp(role, "@whoami"))
        return role_whoami(key);
    if (!strcmp(role, "@fd"))
        return role_fd(key, nargs, args);
    if (!strcmp(role, "@sleep")) {
        Sleep(nargs ? (DWORD)atoi(args[0]) : 1000);
        return 0;
    }
    if (!strcmp(role, "@twin"))
        return role_twin(key);
    if (!strcmp(role, "@q"))
        return role_q(key, nargs ? args[0] : "", nargs > 1 ? args[1] : "");
    obs("child-unknown-role %s", fmt_a(role));
    return 0x7ff0;
}

// ============================================================ families

#define NEED(fam, ptr, name)                                                                                           \
    if (!(ptr)) {                                                                                                      \
        obs("%s-all %s absent", fam, name);                                                                            \
        return;                                                                                                        \
    }

// ------------------------------------------------------------ exports

static const char *const UCRT_NAMES[] = {
    "_cwait", "_execl", "_execle", "_execlp", "_execlpe", "_execute_onexit_table", "_execv", "_execve", "_execvp",
    "_execvpe", "_getdllprocaddr", "_loaddll", "_o__cwait", "_o__execute_onexit_table", "_o__execv", "_o__execve",
    "_o__execvp", "_o__execvpe", "_o__getdllprocaddr", "_o__loaddll", "_o__pclose", "_o__pipe", "_o__popen",
    "_o__spawnv", "_o__spawnve", "_o__spawnvp", "_o__spawnvpe", "_o__unloaddll", "_o__wexecv", "_o__wexecve",
    "_o__wexecvp", "_o__wexecvpe", "_o__wpopen", "_o__wspawnv", "_o__wspawnve", "_o__wspawnvp", "_o__wspawnvpe",
    "_o__wsystem", "_o_system", "_pclose", "_pipe", "_popen", "_spawnl", "_spawnle", "_spawnlp", "_spawnlpe",
    "_spawnv", "_spawnve", "_spawnvp", "_spawnvpe", "_unloaddll", "_wexecl", "_wexecle", "_wexeclp", "_wexeclpe",
    "_wexecv", "_wexecve", "_wexecvp", "_wexecvpe", "_wpopen", "_wspawnl", "_wspawnle", "_wspawnlp", "_wspawnlpe",
    "_wspawnv", "_wspawnve", "_wspawnvp", "_wspawnvpe", "_wsystem", "system"};

static const struct {
    const char *set;
    const char *names;
} SET_NAMES[] = {
    {"private-l1-1-0",
     "_o__cwait _o__execute_onexit_table _o__execv _o__execve _o__execvp _o__execvpe _o__getdllprocaddr "
     "_o__loaddll _o__pclose _o__pipe _o__popen _o__spawnv _o__spawnve _o__spawnvp _o__spawnvpe _o__unloaddll "
     "_o__wexecv _o__wexecve _o__wexecvp _o__wexecvpe _o__wpopen _o__wspawnv _o__wspawnve _o__wspawnvp "
     "_o__wspawnvpe _o__wsystem _o_system"},
    {"process-l1-1-0",
     "_cwait _execl _execle _execlp _execlpe _execv _execve _execvp _execvpe _loaddll _spawnl _spawnle _spawnlp "
     "_spawnlpe _spawnv _spawnve _spawnvp _spawnvpe _unloaddll _wexecl _wexecle _wexeclp _wexeclpe _wexecv "
     "_wexecve _wexecvp _wexecvpe _wspawnl _wspawnle _wspawnlp _wspawnlpe _wspawnv _wspawnve _wspawnvp "
     "_wspawnvpe"},
    {"runtime-l1-1-0", "_execute_onexit_table _getdllprocaddr _wsystem system"},
    {"stdio-l1-1-0", "_pclose _pipe _popen _wpopen"},
};

static const char *module_of(void *addr) {
    HMODULE m = NULL;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)addr, &m))
        return "unknown";
    WCHAR p[MAX_PATH];
    if (!GetModuleFileNameW(m, p, MAX_PATH))
        return "unknown";
    WCHAR *b = wcsrchr(p, L'\\');
    b = b ? b + 1 : p;
    char *out = sb();
    to_acp(b, out, 260);
    for (char *q = out; *q; q++)
        *q = folda(*q);
    return out;
}

static void fam_exports(void) {
    family("exports");
    int present = 0, absent = 0;
    for (unsigned i = 0; i < sizeof UCRT_NAMES / sizeof UCRT_NAMES[0]; i++) {
        void *f = U(UCRT_NAMES[i]);
        f ? present++ : absent++;
        obs("exports-ucrtbase-%s %s", UCRT_NAMES[i], f ? module_of(f) : "absent");
    }
    obs("exports-ucrtbase-count present=%d absent=%d", present, absent);
    for (unsigned s = 0; s < sizeof SET_NAMES / sizeof SET_NAMES[0]; s++) {
        char dll[96];
        snprintf(dll, sizeof dll, "api-ms-win-crt-%s.dll", SET_NAMES[s].set);
        SetLastError(0);
        HMODULE m = LoadLibraryA(dll);
        DWORD le = GetLastError();
        char names[1024];
        snprintf(names, sizeof names, "%s", SET_NAMES[s].names);
        present = absent = 0;
        for (char *n = strtok(names, " "); n; n = strtok(NULL, " ")) {
            if (!m) {
                obs("exports-%s-%s nomodule e=%lu", SET_NAMES[s].set, n, (unsigned long)le);
                absent++;
                continue;
            }
            void *f = (void *)GetProcAddress(m, n);
            f ? present++ : absent++;
            obs("exports-%s-%s %s", SET_NAMES[s].set, n, f ? module_of(f) : "absent");
        }
        obs("exports-%s-count present=%d absent=%d", SET_NAMES[s].set, present, absent);
    }
}

// ------------------------------------------------------------ argv

static void fam_argv(void) {
    family("argv");
    res_t x;
    if (p_spawnv) {
        const char *a1[] = {selfa,        "@argv",  "argv-v", "two words", "tab\there", "q\"uote", "back\\\"q",
                            "back\\\\\"q", "trail\\", "",       "x\\y",      "\xe9t\xe9", "end",    NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a1));
        obs("argv-v %s", fmt_res(x));
        const char *a2[] = {"my prog", "@argv", "argv-v-arg0space", "x", NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a2));
        obs("argv-v-arg0space %s", fmt_res(x));
        const char *a3[] = {"\"quoted0\"", "@argv", "argv-v-arg0quoted", "x", NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a3));
        obs("argv-v-arg0quoted %s", fmt_res(x));
        const char *a4[] = {"", "@argv", "argv-v-arg0empty", "x", NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a4));
        obs("argv-v-arg0empty %s", fmt_res(x));
    } else
        obs("argv-v _spawnv absent");
    if (p_spawnve) {
        const char *a[] = {selfa, "@argv", "argv-ve", "two words", "q\"uote", "back\\\\\"q", "", "end", NULL};
        CALL(x, p_spawnve(_P_WAIT, selfa, a, NULL));
        obs("argv-ve %s", fmt_res(x));
    } else
        obs("argv-ve _spawnve absent");
    if (p_spawnl) {
        CALL(x, p_spawnl(_P_WAIT, selfa, selfa, "@argv", "argv-l", "two words", "q\"uote", "", "\xe9", "end", NULL));
        obs("argv-l %s", fmt_res(x));
    } else
        obs("argv-l _spawnl absent");
    if (p_wspawnv) {
        const wchar_t *a[] = {selfw,         L"@argv",      L"argv-wv",     L"two words", L"tab\there",
                              L"q\"uote",    L"back\\\\\"q", L"trail\\",     L"",          L"\u00e9t\u00e9",
                              L"\u4e2d\u6587", L"\xd83d\xde00", L"end",       NULL};
        CALL(x, p_wspawnv(_P_WAIT, selfw, a));
        obs("argv-wv %s", fmt_res(x));
    } else
        obs("argv-wv _wspawnv absent");
}

// ------------------------------------------------------------ env

static void fam_env(void) {
    family("env");
    // the parent's "=" variables, as NAME|HASH arguments
    static char eqargs[16][300];
    const char *argv[24];
    int na = 0;
    argv[na++] = selfa;
    argv[na++] = "@env";
    int keyat = na++;
    WCHAR *blk = GetEnvironmentStringsW();
    int neq = 0;
    for (const WCHAR *e = blk; e && *e && neq < 16; e += wcslen(e) + 1) {
        if (e[0] != L'=')
            continue;
        const WCHAR *eq = wcschr(e + 1, L'=');
        if (!eq)
            continue;
        WCHAR name[260];
        size_t nl = (size_t)(eq - e);
        if (nl > 250)
            continue;
        wmemcpy(name, e, nl);
        name[nl] = 0;
        char na8[260];
        to_acp(name, na8, sizeof na8);
        snprintf(eqargs[neq], sizeof eqargs[0], "%s|%08x", na8, fnv_w(eq + 1));
        argv[na++] = eqargs[neq++];
    }
    if (blk)
        FreeEnvironmentStringsW(blk);
    argv[na] = NULL;
    obs("env-parent eqvars=%d", neq);

    _putenv("M9P_PUT=put");
    _wputenv(L"M9P_WPUT=\u00e9\u4e2d");
    SetEnvironmentVariableW(L"M9P_OS", L"os-only");
    _putenv("M9P_DEL=x");
    _putenv("M9P_DEL=");
    res_t x;
    if (p_spawnve) {
        argv[keyat] = "env-null";
        CALL(x, p_spawnve(_P_WAIT, selfa, argv, NULL));
        obs("env-null %s", fmt_res(x));
        const char *ex[] = {"M9P_Z=z", "M9P_A=a", "m9p_lower=l", "M9P_NA=\xe9", "=Q:=Q:\\", "M9P_SP=with space", NULL};
        argv[keyat] = "env-explicit";
        CALL(x, p_spawnve(_P_WAIT, selfa, argv, ex));
        obs("env-explicit %s", fmt_res(x));
        const char *em[] = {NULL};
        argv[keyat] = "env-empty";
        CALL(x, p_spawnve(_P_WAIT, selfa, argv, em));
        obs("env-empty %s", fmt_res(x));
        const char *du[] = {"M9P_D=1", "M9P_D=2", "m9p_d=3", "M9P_E=e", NULL};
        argv[keyat] = "env-dup";
        CALL(x, p_spawnve(_P_WAIT, selfa, argv, du));
        obs("env-dup %s", fmt_res(x));
    } else
        obs("env-all _spawnve absent");
    if (p_wspawnve) {
        const wchar_t *wa[] = {selfw, L"@env", L"env-wide", NULL};
        const wchar_t *we[] = {L"M9P_W=\u4e2d\u00e9", L"M9P_B=b", NULL};
        CALL(x, p_wspawnve(_P_WAIT, selfw, wa, we));
        obs("env-wide %s", fmt_res(x));
    } else
        obs("env-wide _wspawnve absent");
    // Last: r1 ended the probe with an access violation right after this
    // call's line (before env-wide's), so it runs after env-wide.
    if (p_spawnve) {
        const char *na[] = {selfa, "@env", "env-noeq", NULL};
        const char *ne[] = {"M9P_NOEQ", "=", "M9P_OK=ok", NULL};
        CALL(x, p_spawnve(_P_WAIT, selfa, na, ne));
        obs("env-noeq %s", fmt_res(x));
    }
    _putenv("M9P_PUT=");
    _putenv("M9P_WPUT=");
    SetEnvironmentVariableW(L"M9P_OS", NULL);
}

// ------------------------------------------------------------ modes

static void fam_modes(void) {
    family("modes");
    obs("modes-parent console=%s", console_state());
    NEED("modes", p_spawnv, "_spawnv");
    res_t x;
    static const unsigned long codes[] = {0, 1, 255, 256, 0x12345678, 0xC0000005};
    for (unsigned i = 0; i < sizeof codes / sizeof codes[0]; i++) {
        char c[24], key[32];
        snprintf(c, sizeof c, "0x%lx", codes[i]);
        snprintf(key, sizeof key, "wait-%s", c);
        const char *a[] = {selfa, "@exit", key, c, NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a));
        obs("modes-%s %s", key, fmt_res(x));
    }
    // _P_NOWAIT, then _cwait, then _cwait on the handle it closed
    {
        const char *a[] = {selfa, "@exit", "nowait", "7", NULL};
        CALL(x, p_spawnv(_P_NOWAIT, selfa, a));
        intptr_t h = (intptr_t)x.r;
        obs("modes-nowait ret=%s errno=%d ih=%d", hclass(h), x.e, x.ih);
        if (p_cwait && !strcmp(hclass(h), "process")) {
            int ts = -99;
            CALL(x, p_cwait(&ts, h, _WAIT_CHILD));
            obs("modes-nowait-cwait ret=%s termstat=0x%x errno=%d dos=%lu ih=%d handle-after=%s", hrel((intptr_t)x.r, h),
                (unsigned)ts, x.e, x.de, x.ih, hclass(h));
            ts = -99;
            CALL(x, p_cwait(&ts, h, _WAIT_CHILD));
            obs("modes-cwait-closed termstat=0x%x %s", (unsigned)ts, fmt_res(x));
        } else
            obs("modes-nowait-cwait skipped cwait=%s", p_cwait ? "present" : "absent");
    }
    {
        const char *a[] = {selfa, "@exit", "nowaito", "9", NULL};
        CALL(x, p_spawnv(_P_NOWAITO, selfa, a));
        intptr_t h = (intptr_t)x.r;
        const char *cls = hclass(h);
        obs("modes-nowaito ret=%s value=%s errno=%d ih=%d", cls, h == 0 ? "0" : h == -1 ? "-1" : "nonzero", x.e, x.ih);
        if (p_cwait && !strcmp(cls, "process")) {
            int ts = -99;
            CALL(x, p_cwait(&ts, h, _WAIT_CHILD));
            obs("modes-nowaito-cwait ret=%s termstat=0x%x errno=%d ih=%d", hrel((intptr_t)x.r, h), (unsigned)ts, x.e,
                x.ih);
        } else
            Sleep(300);
    }
    // _cwait with action 1 (_WAIT_GRANDCHILD)
    if (p_cwait) {
        const char *a[] = {selfa, "@exit", "nowait-gc", "4", NULL};
        CALL(x, p_spawnv(_P_NOWAIT, selfa, a));
        intptr_t h = (intptr_t)x.r;
        if (!strcmp(hclass(h), "process")) {
            int ts = -99;
            CALL(x, p_cwait(&ts, h, _WAIT_GRANDCHILD));
            obs("modes-cwait-action1 ret=%s termstat=0x%x errno=%d ih=%d", hrel((intptr_t)x.r, h), (unsigned)ts, x.e,
                x.ih);
        }
    }
    // _P_DETACH
    {
        char ev[64];
        snprintf(ev, sizeof ev, "m9cp-%lu-detach", (unsigned long)GetCurrentProcessId());
        HANDLE e = CreateEventA(NULL, TRUE, FALSE, ev);
        const char *a[] = {selfa, "@detach", "detach", ev, NULL};
        CALL(x, p_spawnv(_P_DETACH, selfa, a));
        obs("modes-detach ret=%lld errno=%d ih=%d", x.r, x.e, x.ih);
        DWORD w = WaitForSingleObject(e, 10000);
        obs("modes-detach-child-done %s", w == WAIT_OBJECT_0 ? "yes" : "timeout");
        CloseHandle(e);
    }
    // bad modes
    {
        const char *a[] = {selfa, "@exit", "badmode", "0", NULL};
        CALL(x, p_spawnv(99, selfa, a));
        obs("modes-bad-99 %s", fmt_res(x));
        CALL(x, p_spawnv(-1, selfa, a));
        obs("modes-bad-minus1 %s", fmt_res(x));
        CALL(x, p_spawnv(5, selfa, a));
        obs("modes-bad-5 %s", fmt_res(x));
    }
    if (p_cwait) {
        int ts = -99;
        HANDLE ev = CreateEventA(NULL, TRUE, TRUE, NULL);
        CALL(x, p_cwait(&ts, (intptr_t)ev, _WAIT_CHILD));
        // the return is the handle when the wait succeeds: compared, never printed (r2 printed it)
        obs("modes-cwait-event termstat=0x%x ret=%s errno=%d dos=%lu gle=%lu ih=%d event-after=%s", (unsigned)ts,
            x.r == -1 ? "-1" : hrel((intptr_t)x.r, (intptr_t)ev), x.e, x.de, (unsigned long)x.gle, x.ih,
            hclass((intptr_t)ev));
        ts = -99;
        CALL(x, p_cwait(&ts, 0, _WAIT_CHILD));
        obs("modes-cwait-null termstat=0x%x %s", (unsigned)ts, fmt_res(x));
    } else
        obs("modes-cwait _cwait absent");
}

// ------------------------------------------------------------ exec

static void fam_exec(void) {
    family("exec");
    res_t x;
    if (p_spawnv) {
        static const char *const hows[] = {"execv", "overlay"};
        for (int i = 0; i < 2; i++) {
            char ev[64];
            snprintf(ev, sizeof ev, "m9cp-%lu-exec%d", (unsigned long)GetCurrentProcessId(), i);
            HANDLE e = CreateEventA(NULL, TRUE, FALSE, ev);
            const char *a[] = {selfa, "@execmid", hows[i], hows[i], ev, NULL};
            CALL(x, p_spawnv(_P_WAIT, selfa, a));
            obs("exec-%s-waiter %s", hows[i], fmt_res(x));
            DWORD w = WaitForSingleObject(e, 10000);
            obs("exec-%s-target-done %s", hows[i], w == WAIT_OBJECT_0 ? "yes" : "timeout");
            CloseHandle(e);
            Sleep(200);
        }
    } else
        obs("exec-chain _spawnv absent");
    NEED("exec", p_execv, "_execv");
    char missing[MAX_PATH * 2];
    scr_patha(missing, "m9cp_missing.exe");
    const char *a[] = {"m9cp_missing", NULL};
    CALL(x, p_execv(missing, a));
    obs("exec-missing %s", fmt_res(x));
    // NULL argv of a missing program: EINVAL if checked, else ENOENT; never the probe itself
    CALL(x, p_execv(missing, NULL));
    obs("exec-null-argv %s", fmt_res(x));
}

// ------------------------------------------------------------ search

static WCHAR pathdir[MAX_PATH], cwdir[MAX_PATH];

static void make_search_copies(void) {
    static const WCHAR *const pe[] = {L"m9cps", L"m9cps.com", L"m9cps.exe", L"m9cps.m9x"};
    WCHAR p[MAX_PATH];
    for (unsigned i = 0; i < 4; i++) {
        wjoin(p, pathdir, pe[i]);
        CopyFileW(selfw, p, FALSE);
    }
    // batch files are real batch files (exit codes 13 and 14, as @whoami's)
    wjoin(p, pathdir, L"m9cps.bat");
    write_text(p, "@exit /b 13\r\n");
    wjoin(p, pathdir, L"m9cps.cmd");
    write_text(p, "@exit /b 14\r\n");
}

static void search_vp(const char *key, const char *name) {
    res_t x;
    char k[64];
    snprintf(k, sizeof k, "search-%s", key);
    const char *a[] = {name, "@whoami", k, NULL};
    CALL(x, p_spawnvp(_P_WAIT, name, a));
    obs("search-%s name=%s %s ran=%s", key, fmt_a(name), fmt_res(x),
        x.r >= 10 && x.r < 10 + (long long)NWHO ? WHO[x.r - 10] : "-");
}

static void fam_search(void) {
    family("search");
    NEED("search", p_spawnvp, "_spawnvp");
    res_t x;
    WCHAR p[MAX_PATH];
    scr_path(pathdir, L"path");
    scr_path(cwdir, L"cwd");
    CreateDirectoryW(pathdir, NULL);
    CreateDirectoryW(cwdir, NULL);
    make_search_copies();
    WCHAR oldcwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, oldcwd);
    SetCurrentDirectoryW(cwdir);
    env_set(L"PATH", pathdir);
    // the order of extensions: run "m9cps", remove the copy that ran, again
    for (int round = 0; round < 8; round++) {
        char k[32];
        snprintf(k, sizeof k, "search-order-%d", round);
        const char *a[] = {"m9cps", "@whoami", k, NULL};
        CALL(x, p_spawnvp(_P_WAIT, "m9cps", a));
        int idx = x.r >= 10 && x.r < 16 ? (int)x.r - 10 : -1;
        obs("%s %s ran=%s", k, fmt_res(x), idx >= 0 ? WHO[idx] : "-");
        if (idx < 0)
            break;
        WCHAR wn[64];
        MultiByteToWideChar(CP_ACP, 0, WHO[idx], -1, wn, 64);
        wjoin(p, pathdir, wn);
        if (!DeleteFileW(p)) {
            obs("%s delete-failed %lu", k, (unsigned long)GetLastError());
            break;
        }
    }
    make_search_copies();
    search_vp("explicit-exe", "m9cps.exe");
    search_vp("explicit-com", "m9cps.com");
    search_vp("explicit-m9x", "m9cps.m9x");
    search_vp("explicit-bat", "m9cps.bat");
    search_vp("explicit-cmd", "m9cps.cmd");
    search_vp("trailing-dot", "m9cps.");
    search_vp("upper", "M9CPS.EXE");
    // an extension only PATHEXT names
    wjoin(p, pathdir, L"m9cpp.m9x");
    CopyFileW(selfw, p, FALSE);
    search_vp("pathext-original", "m9cpp");
    env_set(L"PATHEXT", L".COM;.EXE;.M9X");
    search_vp("pathext-changed", "m9cpp");
    env_set(L"PATHEXT", saved_pathext);
    // separators
    WCHAR sub[MAX_PATH];
    wjoin(sub, cwdir, L"sub");
    CreateDirectoryW(sub, NULL);
    wjoin(p, sub, L"m9cpq.exe");
    CopyFileW(selfw, p, FALSE);
    search_vp("sep-noext", "sub\\m9cpq");
    search_vp("sep-exe", "sub\\m9cpq.exe");
    search_vp("sep-slash", "sub/m9cpq.exe");
    search_vp("sep-notfound", "nosuch\\m9cps.exe");
    search_vp("missing", "m9cp_missing");
    // directories
    wjoin(p, pathdir, L"m9cpdir");
    CreateDirectoryW(p, NULL);
    search_vp("dir", "m9cpdir");
    wjoin(p, pathdir, L"m9cpdirx");
    CreateDirectoryW(p, NULL);
    wjoin(p, pathdir, L"m9cpdirx.exe");
    CopyFileW(selfw, p, FALSE);
    search_vp("dir-and-exe", "m9cpdirx");
    // the working directory only
    wjoin(p, cwdir, L"m9cpw.exe");
    CopyFileW(selfw, p, FALSE);
    search_vp("cwd-noext", "m9cpw");
    search_vp("cwd-exe", "m9cpw.exe");
    search_vp("cwd-dot", ".\\m9cpw");
    // no PATH, and an empty one
    env_set(L"PATH", NULL);
    search_vp("nopath-exe", "m9cps.exe");
    search_vp("nopath-cwd", "m9cpw");
    env_set(L"PATH", L";");
    search_vp("semicolon-path-exe", "m9cps.exe");
    env_set(L"PATH", pathdir);
    // _spawnv (no search) of a path without an extension
    if (p_spawnv) {
        char pa[MAX_PATH * 2], k[] = "search-v-noext";
        to_acp(pathdir, pa, sizeof pa);
        strcat(pa, "\\m9cps");
        const char *a[] = {"m9cps", "@whoami", k, NULL};
        CALL(x, p_spawnv(_P_WAIT, pa, a));
        obs("search-v-noext %s ran=%s", fmt_res(x), x.r >= 10 && x.r < 10 + (long long)NWHO ? WHO[x.r - 10] : "-");
        to_acp(pathdir, pa, sizeof pa);
        strcat(pa, "\\m9cpp");
        a[2] = "search-v-pathext";
        CALL(x, p_spawnv(_P_WAIT, pa, a));
        obs("search-v-pathext-only %s", fmt_res(x));
    }
    // real batch files, with and without ComSpec
    wjoin(p, pathdir, L"m9cpb.bat");
    write_text(p, "@exit /b 9\r\n");
    search_vp("batch-noext", "m9cpb");
    search_vp("batch-bat", "m9cpb.bat");
    env_set(L"ComSpec", NULL);
    search_vp("batch-nocomspec", "m9cpb.bat");
    env_set(L"ComSpec", saved_comspec);
    // _spawnvpe: the parent's PATH or the envp's
    if (p_spawnvpe) {
        const char *a[] = {"m9cps.exe", "@whoami", "search-vpe-envpath", NULL};
        const char *e[] = {"PATH=C:\\m9cp_nonexistent", "M9P_X=x", NULL};
        CALL(x, p_spawnvpe(_P_WAIT, "m9cps.exe", a, e));
        obs("search-vpe-envpath %s ran=%s", fmt_res(x), x.r >= 10 && x.r < 10 + (long long)NWHO ? WHO[x.r - 10] : "-");
    } else
        obs("search-vpe _spawnvpe absent");
    if (p_wspawnvp) {
        const wchar_t *a[] = {L"m9cps", L"@whoami", L"search-wide", NULL};
        CALL(x, p_wspawnvp(_P_WAIT, L"m9cps", a));
        obs("search-wide %s ran=%s", fmt_res(x), x.r >= 10 && x.r < 10 + (long long)NWHO ? WHO[x.r - 10] : "-");
    } else
        obs("search-wide _wspawnvp absent");
    env_restore();
    SetCurrentDirectoryW(oldcwd);
}

// ------------------------------------------------------------ errno

static void fam_errno(void) {
    family("errno");
    NEED("errno", p_spawnv, "_spawnv");
    res_t x;
    WCHAR p[MAX_PATH];
    char pa[MAX_PATH * 2];
    scr_path(p, L"notimage.exe");
    write_text(p, "this is not an image\r\n");
    scr_patha(pa, "notimage.exe");
    {
        const char *a[] = {"notimage", NULL};
        CALL(x, p_spawnv(_P_WAIT, pa, a));
        obs("errno-notimage %s", fmt_res(x));
        CALL(x, p_spawnv(_P_WAIT, scra, a));
        obs("errno-directory %s", fmt_res(x));
        scr_patha(pa, "m9cp_missing.exe");
        CALL(x, p_spawnv(_P_WAIT, pa, a));
        obs("errno-missing %s", fmt_res(x));
    }
    // long command lines: <self> @exit errno-long 0 <filler>, joined with spaces
    static const int lens[] = {32766, 32767, 32768};
    for (int i = 0; i < 3; i++) {
        const char *key = "errno-long";
        int fixed = (int)strlen(selfa) + 1 + 5 + 1 + (int)strlen(key) + 1 + 1 + 1;
        int fill = lens[i] - fixed;
        if (fill < 1) {
            obs("errno-long-%d skipped", lens[i]);
            continue;
        }
        char *filler = (char *)malloc((size_t)fill + 1);
        memset(filler, 'a', (size_t)fill);
        filler[fill] = 0;
        const char *a[] = {selfa, "@exit", key, "0", filler, NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a));
        obs("errno-long-%d %s", lens[i], fmt_res(x));
        free(filler);
    }
    CALL(x, p_spawnv(_P_WAIT, selfa, NULL));
    obs("errno-null-argv %s", fmt_res(x));
    {
        const char *a[] = {NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a));
        obs("errno-null-argv0 %s", fmt_res(x));
        const char *b[] = {"x", "@exit", "errno-nullname", "0", NULL};
        CALL(x, p_spawnv(_P_WAIT, NULL, b));
        obs("errno-null-name %s", fmt_res(x));
        CALL(x, p_spawnv(_P_WAIT, "", b));
        obs("errno-empty-name %s", fmt_res(x));
    }
}

// ------------------------------------------------------------ fdinherit

static void fam_fdinherit(void) {
    family("fdinherit");
    WCHAR pa[MAX_PATH], pb[MAX_PATH], px[MAX_PATH];
    scr_path(pa, L"fd-a.txt");
    scr_path(pb, L"fd-b.txt");
    scr_path(px, L"fd-x.txt");
    int fa = _wopen(pa, _O_RDWR | _O_CREAT | _O_TRUNC | _O_APPEND | _O_TEXT, _S_IREAD | _S_IWRITE);
    int fb = _wopen(pb, _O_RDWR | _O_CREAT | _O_TRUNC | _O_BINARY | _O_NOINHERIT, _S_IREAD | _S_IWRITE);
    int fx = _wopen(px, _O_RDWR | _O_CREAT | _O_TRUNC | _O_BINARY, _S_IREAD | _S_IWRITE);
    int pfd[2] = {-1, -1};
    const char *src = "_pipe";
    if (p_pipe) {
        if (p_pipe(pfd, 4096, _O_BINARY) != 0)
            pfd[0] = pfd[1] = -1;
    } else {
        // _pipe is absent: an inheritable CreatePipe pair with _open_osfhandle
        src = "createpipe";
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
        HANDLE r, w;
        if (CreatePipe(&r, &w, &sa, 4096)) {
            pfd[0] = _open_osfhandle((intptr_t)r, _O_RDONLY | _O_BINARY);
            pfd[1] = _open_osfhandle((intptr_t)w, _O_WRONLY | _O_BINARY);
        }
    }
    int fd = _dup(fa);
    int r9 = _dup2(fa, 9);
    int rc5 = _close(fx);
    obs("fdinherit-parent a=%d b=%d x=%d pipe=%d,%d dup=%d dup2-9=%d close-x=%d pipe-source=%s", fa, fb, fx, pfd[0],
        pfd[1], fd, r9, rc5, src);
    intptr_t hs[NFD];
    for (int i = 0; i < NFD; i++) {
        const char *cls = fdclass(i, &hs[i]);
        obs("fdinherit-parent-fd-%d %s", i, cls);
    }
    char rs[8], ws[8], hx[NFD][24];
    snprintf(rs, sizeof rs, "%d", pfd[0]);
    snprintf(ws, sizeof ws, "%d", pfd[1]);
    for (int i = 0; i < NFD; i++)
        snprintf(hx[i], sizeof hx[i], "%llx", (unsigned long long)hs[i]);
    res_t x;
    if (p_spawnv) {
        CALL(x, _write(pfd[1], "fromP", 5));
        obs("fdinherit-spawn-prewrite %s", fmt_res(x));
        const char *a[] = {selfa, "@fd", "spawn", rs, ws, hx[0], hx[1], hx[2], hx[3], hx[4], hx[5], hx[6], hx[7],
                           hx[8], hx[9], hx[10], NULL};
        CALL(x, p_spawnv(_P_WAIT, selfa, a));
        obs("fdinherit-spawn %s", fmt_res(x));
        DWORD avail;
        const char *pk = peek_fd(pfd[0], &avail);
        char buf[32];
        int got = -2;
        if (avail)
            got = _read(pfd[0], buf, avail < 31 ? avail : 31);
        obs("fdinherit-spawn-parent-read peek=%s read=%d %s", pk, got,
            got > 0 ? fmt_hex((unsigned char *)buf, (size_t)got) : "-");
    } else
        obs("fdinherit-spawn _spawnv absent");
    // the same child through the probe's own CreateProcessW: no CRT table
    {
        WCHAR args[1024];
        char ab[1024];
        snprintf(ab, sizeof ab, "@fd createprocess %s %s %s %s %s %s %s %s %s %s %s %s %s", rs, ws, hx[0], hx[1], hx[2],
                 hx[3], hx[4], hx[5], hx[6], hx[7], hx[8], hx[9], hx[10]);
        MultiByteToWideChar(CP_ACP, 0, ab, -1, args, 1024);
        obs("fdinherit-createprocess exit=%s", run_self(args));
        DWORD avail;
        const char *pk = peek_fd(pfd[0], &avail);
        obs("fdinherit-createprocess-parent-peek %s", pk);
    }
    int fds[] = {fa, fb, pfd[0], pfd[1], fd, 9};
    for (unsigned i = 0; i < sizeof fds / sizeof fds[0]; i++)
        if (fds[i] >= 0) {
            int saved = ih_count;
            _close(fds[i]);
            ih_count = saved;
        }
}

// ------------------------------------------------------------ pipe

static void close2(int *f) {
    _close(f[0]);
    _close(f[1]);
}

static unsigned inherit_of(int fd) {
    intptr_t h = _get_osfhandle(fd);
    DWORD fl = 0;
    if (h == -1 || !GetHandleInformation((HANDLE)h, &fl))
        return 0xff;
    return fl & HANDLE_FLAG_INHERIT ? 1 : 0;
}

static unsigned long handle_count(void) {
    DWORD n = 0;
    if (!p_GetProcessHandleCount || !p_GetProcessHandleCount(GetCurrentProcess(), &n))
        return 0;
    return n;
}

static void fam_pipe(void) {
    family("pipe");
    NEED("pipe", p_pipe, "_pipe");
    res_t x;
    static const struct {
        const char *name;
        int mode;
    } modes[] = {{"0", 0},
                 {"binary", _O_BINARY},
                 {"text", _O_TEXT},
                 {"wtext", _O_WTEXT},
                 {"u16text", _O_U16TEXT},
                 {"u8text", _O_U8TEXT},
                 {"noinherit", _O_NOINHERIT},
                 {"binary-noinherit", _O_BINARY | _O_NOINHERIT},
                 {"text-noinherit", _O_TEXT | _O_NOINHERIT},
                 {"wtext-noinherit", _O_WTEXT | _O_NOINHERIT},
                 {"binary-text", _O_BINARY | _O_TEXT},
                 {"unknown-bit", 0x00800000},
                 {"rdwr", _O_RDWR}};
    for (unsigned i = 0; i < sizeof modes / sizeof modes[0]; i++) {
        int f[2] = {-7, -7};
        CALL(x, p_pipe(f, 256, modes[i].mode));
        if (x.r == 0) {
            int m0 = _setmode(f[0], _O_BINARY), m1 = _setmode(f[1], _O_BINARY);
            obs("pipe-mode-%s %s fds=%s inherit=%u,%u mode=0x%x,0x%x", modes[i].name, fmt_res(x),
                f[0] >= 0 && f[1] == f[0] + 1 ? "consecutive" : "other", inherit_of(f[0]), inherit_of(f[1]),
                (unsigned)m0, (unsigned)m1);
            close2(f);
        } else
            obs("pipe-mode-%s %s fds=%d,%d", modes[i].name, fmt_res(x), f[0], f[1]);
    }
    {
        int f[2] = {-7, -7};
        CALL(x, p_pipe(f, 0, _O_BINARY));
        if (x.r == 0) {
            res_t w;
            CALL(w, _write(f[1], "z", 1));
            DWORD avail;
            const char *pk = peek_fd(f[0], &avail);
            obs("pipe-size0 %s write=%lld peek=%s", fmt_res(x), w.r, pk);
            close2(f);
        } else
            obs("pipe-size0 %s", fmt_res(x));
    }
    CALL(x, p_pipe(NULL, 256, _O_BINARY));
    obs("pipe-null %s", fmt_res(x));
    // CR LF: a text-mode write read raw, a raw write read in text mode
    {
        int f[2];
        if (p_pipe(f, 256, _O_TEXT) == 0) {
            res_t w;
            CALL(w, _write(f[1], "a\nb\r\nc", 6));
            unsigned char buf[64];
            DWORD got = 0, avail = 0;
            peek_fd(f[0], &avail);
            if (avail)
                ReadFile((HANDLE)_get_osfhandle(f[0]), buf, avail < 64 ? avail : 64, &got, NULL);
            obs("pipe-text-write ret=%lld raw=%s", w.r, fmt_hex(buf, got));
            DWORD wr;
            WriteFile((HANDLE)_get_osfhandle(f[1]), "x\r\ny\nz\rw\r\n", 10, &wr, NULL);
            int n = _read(f[0], buf, 64);
            obs("pipe-text-read ret=%d bytes=%s", n, n > 0 ? fmt_hex(buf, (size_t)n) : "-");
            close2(f);
        }
    }
    // end of file: the write end closed; a duplicate; a child's copy
    {
        int f[2];
        if (p_pipe(f, 256, _O_BINARY) == 0) {
            _close(f[1]);
            DWORD avail;
            const char *pk = peek_fd(f[0], &avail);
            char buf[8];
            int n = !strcmp(pk, "eof") ? _read(f[0], buf, 8) : -2;
            obs("pipe-eof-closed peek=%s read=%d errno=%d", pk, n, errno);
            _close(f[0]);
        }
        if (p_pipe(f, 256, _O_BINARY) == 0) {
            int d = _dup(f[1]);
            _close(f[1]);
            DWORD avail;
            const char *pk1 = peek_fd(f[0], &avail);
            _close(d);
            const char *pk2 = peek_fd(f[0], &avail);
            obs("pipe-eof-dup after-original=%s after-dup=%s", pk1, pk2);
            _close(f[0]);
        }
        if (p_spawnv && p_cwait && p_pipe(f, 256, _O_BINARY) == 0) {
            const char *a[] = {selfa, "@sleep", "pipe-child", "1500", NULL};
            intptr_t h = p_spawnv(_P_NOWAIT, selfa, a);
            _close(f[1]);
            DWORD avail;
            const char *pk1 = peek_fd(f[0], &avail);
            int ts = 0;
            if (!strcmp(hclass(h), "process"))
                p_cwait(&ts, h, _WAIT_CHILD);
            const char *pk2 = peek_fd(f[0], &avail);
            obs("pipe-eof-child child=%s while-child=%s after-child=%s", hclass(h), pk1, pk2);
            _close(f[0]);
        }
    }
    // a full table
    {
        unsigned long before = handle_count();
        static int fl[8192][2];
        int n = 0;
        res_t last = {0};
        for (; n < 8192; n++) {
            CALL(last, p_pipe(fl[n], 64, _O_BINARY));
            if (last.r != 0)
                break;
        }
        unsigned long atfail = handle_count();
        obs("pipe-full pipes=%d %s handles-delta=%ld expected=%d", n, fmt_res(last), (long)(atfail - before), 2 * n);
        // free descriptors left: 0 or 1
        int spare[4], ns = 0;
        int src = n > 0 ? fl[0][0] : 0;
        while (ns < 4) {
            int saved = ih_count;
            int d = _dup(src);
            ih_count = saved;
            if (d < 0)
                break;
            spare[ns++] = d;
        }
        for (int i = 0; i < ns; i++)
            _close(spare[i]);
        obs("pipe-full-free-after %d", ns);
        // exactly one free descriptor: _pipe must close both handles again
        if (ns == 0 && n > 0) {
            _close(fl[n - 1][0]);
            fl[n - 1][0] = -1;
        }
        unsigned long c1 = handle_count();
        int f[2] = {-7, -7};
        CALL(x, p_pipe(f, 64, _O_BINARY));
        unsigned long c2 = handle_count();
        obs("pipe-full-oneslot %s handles-delta=%ld", fmt_res(x), (long)(c2 - c1));
        if (x.r == 0)
            close2(f);
        for (int i = 0; i < n; i++) {
            if (fl[i][0] >= 0)
                _close(fl[i][0]);
            _close(fl[i][1]);
        }
        unsigned long after = handle_count();
        obs("pipe-full-after handles-delta=%ld counted=%s", (long)(after - before),
            p_GetProcessHandleCount ? "yes" : "no");
    }
}

// ------------------------------------------------------------ interp

static void drain_popen(const char *key, FILE *f) {
    char ln[4096];
    int nl = 0;
    while (nl < 40 && fgets(ln, sizeof ln, f)) {
        obs("%s-read %s", key, fmt_line(ln));
        nl++;
    }
}

static void fam_interp(void) {
    family("interp");
    env_set(L"ComSpec", selfw);
    res_t x;
    if (p_system) {
        CALL(x, p_system(NULL));
        obs("interp-system-null %s", fmt_res(x));
        CALL(x, p_system("@interp interp-sys0 0 cmd \"two words\" a\\\"b c\\\\ d"));
        obs("interp-sys0 %s", fmt_res(x));
        CALL(x, p_system("@interp interp-sys3 3 cmd"));
        obs("interp-sys3 %s", fmt_res(x));
        CALL(x, p_system("@interp interp-sysbig 0x12345678 cmd"));
        obs("interp-sysbig %s", fmt_res(x));
        CALL(x, p_system("\"@interp interp-sysquoted 0 cmd\""));
        obs("interp-sysquoted %s", fmt_res(x));
    } else
        obs("interp-system system absent");
    if (p_wsystem) {
        CALL(x, p_wsystem(L"@interp interp-wsys 5 cmd \u00e9\u4e2d \"q q\""));
        obs("interp-wsys %s", fmt_res(x));
    } else
        obs("interp-wsys _wsystem absent");
    if (p_popen && p_pclose) {
        static const struct {
            const char *key;
            const char *cmd;
        } rs[] = {{"interp-popr0", "@interp interp-popr0 0 out \"a b\""},
                  {"interp-popr3", "@interp interp-popr3 3 out"},
                  {"interp-poprbig", "@interp interp-poprbig 0x12345678 out"}};
        for (unsigned i = 0; i < 3; i++) {
            FILE *f;
            pre_call();
            f = p_popen(rs[i].cmd, "r");
            x = post_call(f ? 0 : -1);
            obs("%s-open %s stream=%s", rs[i].key, fmt_res(x), f ? "ok" : "null");
            if (f) {
                drain_popen(rs[i].key, f);
                CALL(x, p_pclose(f));
                obs("%s-pclose %s", rs[i].key, fmt_res(x));
            }
        }
        FILE *f;
        pre_call();
        f = p_popen("@interp interp-popwbig 0x12345678 in", "w");
        x = post_call(f ? 0 : -1);
        obs("interp-popwbig-open %s stream=%s", fmt_res(x), f ? "ok" : "null");
        if (f) {
            fputs("data line 1\ndata line 2\n", f);
            CALL(x, p_pclose(f));
            obs("interp-popwbig-pclose %s", fmt_res(x));
        }
        FILE *g = fopen("NUL", "w");
        if (g) {
            CALL(x, p_pclose(g));
            obs("interp-pclose-fopen %s", fmt_res(x));
        } else
            obs("interp-pclose-fopen nofile errno=%d", errno);
        CALL(x, p_pclose(NULL));
        obs("interp-pclose-null %s", fmt_res(x));
    } else
        obs("interp-popen _popen or _pclose absent");
    if (p_wpopen && p_pclose) {
        FILE *f;
        pre_call();
        f = p_wpopen(L"@interp interp-wpopr 0 out \u00e9", L"r");
        x = post_call(f ? 0 : -1);
        obs("interp-wpopr-open %s stream=%s", fmt_res(x), f ? "ok" : "null");
        if (f) {
            drain_popen("interp-wpopr", f);
            CALL(x, p_pclose(f));
            obs("interp-wpopr-pclose %s", fmt_res(x));
        }
    } else
        obs("interp-wpopen _wpopen absent");
    env_restore();
}

// ------------------------------------------------------------ popen

static void fam_popen(void) {
    family("popen");
    NEED("popen", p_popen && p_pclose, "_popen");
    env_set(L"ComSpec", selfw);
    static const struct {
        const char *key;
        const char *mode;
    } ms[] = {{"r", "r"}, {"w", "w"}, {"rt", "rt"}, {"rb", "rb"}, {"wt", "wt"},
              {"wb", "wb"}, {"rplus", "r+"}, {"x", "x"}, {"empty", ""}};
    for (unsigned i = 0; i < sizeof ms / sizeof ms[0]; i++) {
        char cmd[128];
        const char *cm = ms[i].mode[0] == 'r' ? "crlf" : ms[i].mode[0] == 'w' ? "inhex" : "quiet";
        snprintf(cmd, sizeof cmd, "@interp popen-%s 0 %s", ms[i].key, cm);
        res_t x;
        FILE *f;
        pre_call();
        f = p_popen(cmd, ms[i].mode);
        x = post_call(f ? 0 : -1);
        obs("popen-%s-open %s stream=%s", ms[i].key, fmt_res(x), f ? "ok" : "null");
        if (!f)
            continue;
        if (ms[i].mode[0] == 'r') {
            unsigned char buf[64];
            size_t n = fread(buf, 1, sizeof buf, f);
            obs("popen-%s-read %s", ms[i].key, fmt_hex(buf, n));
        } else if (ms[i].mode[0] == 'w') {
            fwrite("a\nb\n", 1, 4, f);
        }
        CALL(x, p_pclose(f));
        obs("popen-%s-pclose %s", ms[i].key, fmt_res(x));
    }
    env_restore();
}

// ------------------------------------------------------------ nocomspec

static void fam_nocomspec(void) {
    family("nocomspec");
    WCHAR empty[MAX_PATH];
    scr_path(empty, L"empty");
    CreateDirectoryW(empty, NULL);
    env_set(L"ComSpec", NULL);
    env_set(L"PATH", empty);
    res_t x;
    for (int round = 0; round < 2; round++) {
        const char *k = round ? "nocomspec-missing" : "nocomspec-unset";
        if (p_system) {
            CALL(x, p_system(NULL));
            obs("%s-system-null %s", k, fmt_res(x));
            CALL(x, p_system("x"));
            obs("%s-system-x %s", k, fmt_res(x));
            CALL(x, p_system("exit 7"));
            obs("%s-system-exit7 %s", k, fmt_res(x));
        } else
            obs("%s-system system absent", k);
        if (p_wsystem) {
            CALL(x, p_wsystem(L"x"));
            obs("%s-wsystem-x %s", k, fmt_res(x));
        } else
            obs("%s-wsystem _wsystem absent", k);
        if (p_popen && p_pclose) {
            FILE *f;
            pre_call();
            f = p_popen("exit 7", "r");
            x = post_call(f ? 0 : -1);
            obs("%s-popen %s stream=%s", k, fmt_res(x), f ? "ok" : "null");
            if (f) {
                char tmp[256];
                while (fgets(tmp, sizeof tmp, f)) {
                }
                CALL(x, p_pclose(f));
                obs("%s-popen-pclose %s", k, fmt_res(x));
            }
        } else
            obs("%s-popen _popen absent", k);
        // round 2: ComSpec names a missing file, PATH restored
        WCHAR miss[MAX_PATH];
        scr_path(miss, L"missing\\nocmd.exe");
        env_set(L"ComSpec", miss);
        env_set(L"PATH", saved_path);
    }
    env_restore();
}

// ------------------------------------------------------------ dll

static __declspec(align(4096)) unsigned char zero_page[4096];

static long ordinal_of(HMODULE m, const char *name) {
    const unsigned char *b = (const unsigned char *)m;
    const IMAGE_DOS_HEADER *d = (const IMAGE_DOS_HEADER *)b;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(b + d->e_lfanew);
    IMAGE_DATA_DIRECTORY dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd.VirtualAddress)
        return -1;
    const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(b + dd.VirtualAddress);
    const DWORD *names = (const DWORD *)(b + ed->AddressOfNames);
    const WORD *ords = (const WORD *)(b + ed->AddressOfNameOrdinals);
    for (DWORD i = 0; i < ed->NumberOfNames; i++)
        if (!strcmp((const char *)b + names[i], name))
            return (long)(ed->Base + ords[i]);
    return -1;
}

static const char *prel(void *p, void *want) {
    return !p ? "null" : p == want ? "same" : "other";
}

static void fam_dll(void) {
    family("dll");
    NEED("dll", p_loaddll, "_loaddll");
    res_t x;
    CALL(x, p_loaddll("kernel32.dll"));
    intptr_t h = (intptr_t)x.r;
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    obs("dll-load-kernel32 handle=%s errno=%d gle=%lu ih=%d", prel((void *)h, (void *)k32), x.e, (unsigned long)x.gle,
        x.ih);
    CALL(x, p_loaddll("m9cp_missing.dll"));
    obs("dll-load-missing handle=%s errno=%d dos=%lu gle=%lu ih=%d", x.r ? "nonnull" : "null", x.e, x.de,
        (unsigned long)x.gle, x.ih);
    __try {
        CALL(x, p_loaddll(NULL));
        obs("dll-load-null %s", fmt_res(x));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs("dll-load-null exception=0x%lx", (unsigned long)GetExceptionCode());
    }
    if (p_getdllprocaddr && h) {
        void *want = (void *)GetProcAddress((HMODULE)h, "GetVersion");
        long ord = ordinal_of((HMODULE)h, "GetVersion");
        void *r;
        pre_call();
        r = p_getdllprocaddr(h, "GetVersion", -1);
        x = post_call(0);
        obs("dll-proc-name result=%s errno=%d gle=%lu ih=%d", prel(r, want), x.e, (unsigned long)x.gle, x.ih);
        pre_call();
        r = p_getdllprocaddr(h, NULL, ord);
        x = post_call(0);
        obs("dll-proc-ordinal found=%s result=%s errno=%d gle=%lu ih=%d", ord > 0 ? "yes" : "no", prel(r, want), x.e,
            (unsigned long)x.gle, x.ih);
        pre_call();
        r = p_getdllprocaddr(h, "GetVersion", ord);
        x = post_call(0);
        obs("dll-proc-both result=%s errno=%d gle=%lu ih=%d", prel(r, want), x.e, (unsigned long)x.gle, x.ih);
        pre_call();
        r = p_getdllprocaddr(h, NULL, -1);
        x = post_call(0);
        obs("dll-proc-neither result=%s errno=%d gle=%lu ih=%d", prel(r, want), x.e, (unsigned long)x.gle, x.ih);
        pre_call();
        r = p_getdllprocaddr(h, "M9cpNoSuchFunction", -1);
        x = post_call(0);
        obs("dll-proc-missing result=%s errno=%d gle=%lu ih=%d", prel(r, want), x.e, (unsigned long)x.gle, x.ih);
        __try {
            pre_call();
            r = p_getdllprocaddr((intptr_t)zero_page, "GetVersion", -1);
            x = post_call(0);
            obs("dll-proc-badhandle result=%s errno=%d gle=%lu ih=%d", prel(r, want), x.e, (unsigned long)x.gle, x.ih);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs("dll-proc-badhandle exception=0x%lx", (unsigned long)GetExceptionCode());
        }
    } else
        obs("dll-proc _getdllprocaddr %s", p_getdllprocaddr ? "nohandle" : "absent");
    if (p_unloaddll) {
        if (h) {
            CALL(x, p_unloaddll(h));
            obs("dll-unload-loaded %s", fmt_res(x));
        }
        CALL(x, p_unloaddll(0));
        obs("dll-unload-null %s", fmt_res(x));
        __try {
            CALL(x, p_unloaddll((intptr_t)zero_page));
            obs("dll-unload-bad %s", fmt_res(x));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs("dll-unload-bad exception=0x%lx", (unsigned long)GetExceptionCode());
        }
    } else
        obs("dll-unload _unloaddll absent");
}

// ------------------------------------------------------------ twins

static const char *const TWINS[] = {
    "_o__spawnv",  "_o__spawnve",  "_o__spawnvp",  "_o__spawnvpe",  "_o__wspawnv",  "_o__wspawnve",
    "_o__wspawnvp", "_o__wspawnvpe", "_o__execv",    "_o__execve",    "_o__execvp",   "_o__execvpe",
    "_o__wexecv",  "_o__wexecve",  "_o__wexecvp",  "_o__wexecvpe",  "_o__pipe",     "_o_system",
    "_o__wsystem", "_o__popen",    "_o__wpopen",   "_o__loaddll",   "_o__getdllprocaddr", "_o__unloaddll",
    "_o__execute_onexit_table", "_o__execute_onexit_table:null", "_o__cwait", "_o__pclose"};

static int onexit_ran;
static int __cdecl onexit_fn(void) {
    onexit_ran++;
    return 0;
}

static int role_twin(const char *key) {
    char name[64];
    snprintf(name, sizeof name, "%s", key);
    char *colon = strchr(name, ':');
    const char *variant = colon ? colon + 1 : "";
    if (colon)
        *colon = 0;
    void *f = U(name);
    if (!f) {
        obs("twins-%s absent", key);
        return 0;
    }
    errno_fn_t oerr = (errno_fn_t)U("_o__errno");
    char missing[MAX_PATH * 2];
    WCHAR wmissing[MAX_PATH];
    scr_patha(missing, "m9cp_missing.exe");
    scr_path(wmissing, L"m9cp_missing.exe");
    const char *a[] = {"m9cp_missing", NULL};
    const wchar_t *wa[] = {L"m9cp_missing", NULL};
    const char *vpname = "m9cp_missing_prog";
    const wchar_t *wvpname = L"m9cp_missing_prog";
    // the environment of the interpreter twins: ComSpec missing, PATH empty
    if (strstr(name, "system") || strstr(name, "popen")) {
        WCHAR p[MAX_PATH];
        scr_path(p, L"missing\\nocmd.exe");
        env_set(L"ComSpec", p);
        scr_path(p, L"empty");
        env_set(L"PATH", p);
    }
    // a full descriptor table for _o__pipe
    static int dups[8192];
    int ndup = 0;
    if (!strcmp(name, "_o__pipe")) {
        int fdn = _open("NUL", _O_RDONLY);
        while (ndup < 8192) {
            int saved = ih_count;
            int d = _dup(fdn);
            ih_count = saved;
            if (d < 0)
                break;
            dups[ndup++] = d;
        }
        obs("twins-%s-setup fulltable=%s", key, ndup ? "yes" : "no");
    }
    _onexit_table_t table;
    memset(&table, 0, sizeof table);
    if (!strcmp(name, "_o__execute_onexit_table") && !*variant) {
        _initialize_onexit_table(&table);
        _register_onexit_function(&table, onexit_fn);
    }
    FILE *nulf = !strcmp(name, "_o__pclose") ? fopen("NUL", "r") : NULL;
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    int fds[2] = {-7, -7};
    int ts = -99;
    errno = 77;
    _doserrno = 0;
    int os_before = oerr ? (*oerr() = 66) : -1;
    ih_count = 0;
    SetLastError(0);
    long long r = -1234;
    const char *rs = NULL;
    if (!strcmp(name, "_o__spawnv"))
        r = ((spawnv_t)f)(_P_WAIT, missing, a);
    else if (!strcmp(name, "_o__spawnve"))
        r = ((spawnve_t)f)(_P_WAIT, missing, a, NULL);
    else if (!strcmp(name, "_o__spawnvp"))
        r = ((spawnv_t)f)(_P_WAIT, vpname, a);
    else if (!strcmp(name, "_o__spawnvpe"))
        r = ((spawnve_t)f)(_P_WAIT, vpname, a, NULL);
    else if (!strcmp(name, "_o__wspawnv"))
        r = ((wspawnv_t)f)(_P_WAIT, wmissing, wa);
    else if (!strcmp(name, "_o__wspawnve"))
        r = ((wspawnve_t)f)(_P_WAIT, wmissing, wa, NULL);
    else if (!strcmp(name, "_o__wspawnvp"))
        r = ((wspawnv_t)f)(_P_WAIT, wvpname, wa);
    else if (!strcmp(name, "_o__wspawnvpe"))
        r = ((wspawnve_t)f)(_P_WAIT, wvpname, wa, NULL);
    else if (!strcmp(name, "_o__execv"))
        r = ((execv_t)f)(missing, a);
    else if (!strcmp(name, "_o__execve"))
        r = ((execve_t)f)(missing, a, NULL);
    else if (!strcmp(name, "_o__execvp"))
        r = ((execv_t)f)(vpname, a);
    else if (!strcmp(name, "_o__execvpe"))
        r = ((execve_t)f)(vpname, a, NULL);
    else if (!strcmp(name, "_o__wexecv"))
        r = ((wexecv_t)f)(wmissing, wa);
    else if (!strcmp(name, "_o__wexecve"))
        r = ((wexecve_t)f)(wmissing, wa, NULL);
    else if (!strcmp(name, "_o__wexecvp"))
        r = ((wexecv_t)f)(wvpname, wa);
    else if (!strcmp(name, "_o__wexecvpe"))
        r = ((wexecve_t)f)(wvpname, wa, NULL);
    else if (!strcmp(name, "_o__pipe"))
        r = ((pipe_t)f)(fds, 64, _O_BINARY);
    else if (!strcmp(name, "_o_system"))
        r = ((system_t)f)("exit 7");
    else if (!strcmp(name, "_o__wsystem"))
        r = ((wsystem_t)f)(L"exit 7");
    else if (!strcmp(name, "_o__popen") || !strcmp(name, "_o__wpopen")) {
        FILE *s = !strcmp(name, "_o__popen") ? ((popen_t)f)("exit 7", "r") : ((wpopen_t)f)(L"exit 7", L"r");
        r = s ? 0 : -1;
        rs = s ? "stream" : "null";
    } else if (!strcmp(name, "_o__loaddll")) {
        r = ((loaddll_t)f)("m9cp_missing.dll");
        rs = r ? "nonnull" : "null";
    } else if (!strcmp(name, "_o__getdllprocaddr")) {
        void *p = ((getdllprocaddr_t)f)((intptr_t)k32, "M9cpNoSuchFunction", -1);
        r = p ? 1 : 0;
        rs = p ? "nonnull" : "null";
    } else if (!strcmp(name, "_o__unloaddll"))
        r = ((unloaddll_t)f)(0);
    else if (!strcmp(name, "_o__execute_onexit_table"))
        r = ((onexit_exec_t)f)(*variant ? NULL : &table);
    else if (!strcmp(name, "_o__cwait"))
        r = ((cwait_t)f)(&ts, 0, _WAIT_CHILD);
    else if (!strcmp(name, "_o__pclose"))
        r = nulf ? ((pclose_t)f)(nulf) : -1234;
    DWORD gle = GetLastError();
    int app_after = errno;
    unsigned long dos_after = _doserrno;
    int os_after = oerr ? *oerr() : -1;
    int ih = ih_count;
    char rb[32];
    if (!rs) {
        snprintf(rb, sizeof rb, "%lld", r);
        rs = rb;
    }
    char extra[48] = "";
    if (!strcmp(name, "_o__execute_onexit_table"))
        snprintf(extra, sizeof extra, " onexit=%s", onexit_ran ? "ran" : "not-run");
    else if (!strcmp(name, "_o__cwait"))
        snprintf(extra, sizeof extra, " termstat=0x%x", (unsigned)ts);
    obs("twins-%s ret=%s app-errno=77->%d app-dos=0->%lu os-errno=%d->%d gle=%lu ih=%d%s", key, rs, app_after,
        dos_after, os_before, os_after, (unsigned long)gle, ih, extra);
    if (!strcmp(name, "_o__pipe")) {
        // the application-state _pipe on the same full table, for comparison
        if (p_pipe) {
            errno = 77;
            ih_count = 0;
            int r2 = p_pipe(fds, 64, _O_BINARY);
            obs("twins-%s-plain ret=%d app-errno=77->%d ih=%d", key, r2, errno, ih_count);
        }
        for (int i = 0; i < ndup; i++)
            _close(dups[i]);
    }
    return 0;
}

static void fam_twins(void) {
    family("twins");
    for (unsigned i = 0; i < sizeof TWINS / sizeof TWINS[0]; i++) {
        char name[64];
        snprintf(name, sizeof name, "%s", TWINS[i]);
        char *colon = strchr(name, ':');
        if (colon)
            *colon = 0;
        if (!U(name)) {
            obs("twins-%s absent", TWINS[i]);
            continue;
        }
        family("twins");
        WCHAR args[128];
        char ab[128];
        snprintf(ab, sizeof ab, "@twin %s", TWINS[i]);
        MultiByteToWideChar(CP_ACP, 0, ab, -1, args, 128);
        obs("twins-%s-exit %s", TWINS[i], run_self(args));
    }
}

// ============================================================ r3 families
//
// Run r3 (after r2): six families that settle r2's open questions, each
// case in its own child started with CreateProcessW (role "@q <family>
// <case> [event]"), so a crash shows as "observe <family>-<case>-exit
// <code>". The families before these are unchanged from r2.

/// The class of a ComSpec value: "unset", "empty", "self" (the probe) or "other".
static const char *cls_a(const char *v) {
    if (!v)
        return "unset";
    if (!*v)
        return "empty";
    return !_stricmp(v, selfa) ? "self" : "other";
}

static const char *cls_w(const WCHAR *v) {
    if (!v)
        return "unset";
    if (!*v)
        return "empty";
    return !_wcsicmp(v, selfw) ? "self" : "other";
}

/// ComSpec in the OS environment (GetEnvironmentVariableW).
static const char *cls_os(void) {
    static WCHAR b[MAX_PATH * 2];
    DWORD n = GetEnvironmentVariableW(L"ComSpec", b, MAX_PATH * 2);
    if (!n)
        return GetLastError() == ERROR_ENVVAR_NOT_FOUND ? "unset" : "empty";
    return cls_w(b);
}

/// Start "@q <fam> <case> [ev]"; prints "<fam>-<case>-exit <code>".
static void q_run(const char *fam, const char *c, const char *ev) {
    family(fam);
    char ab[256];
    WCHAR args[256];
    snprintf(ab, sizeof ab, "@q %s %s%s%s", fam, c, ev && *ev ? " " : "", ev ? ev : "");
    MultiByteToWideChar(CP_ACP, 0, ab, -1, args, 256);
    obs("%s-%s-exit %s", fam, c, run_self(args));
}

// ------------------------------------------------------------ wenv (r2: env-crash after env-dup)

static const char *const WENV_CASES[] = {
    "ascii",         "nonascii",         "empty",         "null",         "wspawnv",
    "wgetenv-ascii", "wgetenv-nonascii", "wgetenv-empty", "wgetenv-null", "wgetenv-wspawnv",
    "wputenv-ascii", "wputenv-nonascii", "wputenv-empty", "wputenv-null", "wputenv-wspawnv",
    "narrow-ascii",  "narrow-nonascii",  "wgetenv-narrow-ascii"};

/// The family a wenv case prints under: "wenv", or "wenvdrive" (below).
static const char *wenv_fam = "wenv";

static int q_wenv(const char *c) {
    const char *base = c;
    if (!strncmp(base, "wgetenv-", 8)) {
        const wchar_t *v = _wgetenv(L"PATH");
        obs("%s-%s-pre wgetenv-path=%s", wenv_fam, c, v ? "set" : "unset");
        base += 8;
    } else if (!strncmp(base, "wputenv-", 8)) {
        int r = _wputenv(L"M9P_PRE=pre");
        obs("%s-%s-pre wputenv=%d", wenv_fam, c, r);
        base += 8;
    }
    char key[96];
    WCHAR wkey[96];
    snprintf(key, sizeof key, "%s-%s-gc", wenv_fam, c);
    MultiByteToWideChar(CP_ACP, 0, key, -1, wkey, 96);
    const wchar_t *wa[] = {selfw, L"@env", wkey, NULL};
    const char *na[] = {selfa, "@env", key, NULL};
    res_t x;
    if (!strncmp(base, "narrow-", 7)) {
        if (!p_spawnve) {
            obs("%s-%s _spawnve absent", wenv_fam, c);
            return 0;
        }
        const char *ea[] = {"M9P_W=w", "M9P_B=b", NULL};
        const char *en[] = {"M9P_W=\xe9", "M9P_B=b", NULL};
        CALL(x, p_spawnve(_P_WAIT, selfa, na, !strcmp(base, "narrow-ascii") ? ea : en));
    } else if (!strcmp(base, "wspawnv")) {
        if (!p_wspawnv) {
            obs("%s-%s _wspawnv absent", wenv_fam, c);
            return 0;
        }
        CALL(x, p_wspawnv(_P_WAIT, selfw, wa));
    } else {
        if (!p_wspawnve) {
            obs("%s-%s _wspawnve absent", wenv_fam, c);
            return 0;
        }
        const wchar_t *ea[] = {L"M9P_W=w", L"M9P_B=b", NULL};
        const wchar_t *en[] = {L"M9P_W=中é", L"M9P_B=b", NULL};
        const wchar_t *ee[] = {NULL};
        const wchar_t *const *e = !strcmp(base, "ascii")      ? ea
                                  : !strcmp(base, "nonascii") ? en
                                  : !strcmp(base, "empty")    ? ee
                                                              : NULL;
        CALL(x, p_wspawnve(_P_WAIT, selfw, wa, e));
    }
    obs("%s-%s %s", wenv_fam, c, fmt_res(x));
    return 0;
}

static void fam_wenv(void) {
    family("wenv");
    if (!p_wspawnve && !p_wspawnv && !p_spawnve) {
        obs("wenv-all _wspawnve _wspawnv _spawnve absent");
        return;
    }
    for (unsigned i = 0; i < sizeof WENV_CASES / sizeof WENV_CASES[0]; i++)
        q_run("wenv", WENV_CASES[i], NULL);
}

// ------------------------------------------------------------ sysenv (r2: system ENOMEM with ComSpec set)

static void sys_calls(const char *fam, const char *c) {
    res_t x;
    char cmd[160];
    WCHAR wcmd[160];
    if (p_system) {
        CALL(x, p_system(NULL));
        obs("%s-%s-system-null %s", fam, c, fmt_res(x));
        snprintf(cmd, sizeof cmd, "@interp %s-%s-sys 3 cmd", fam, c);
        CALL(x, p_system(cmd));
        obs("%s-%s-system %s", fam, c, fmt_res(x));
    } else
        obs("%s-%s-system system absent", fam, c);
    if (p_wsystem) {
        snprintf(cmd, sizeof cmd, "@interp %s-%s-wsys 5 cmd", fam, c);
        MultiByteToWideChar(CP_ACP, 0, cmd, -1, wcmd, 160);
        CALL(x, p_wsystem(wcmd));
        obs("%s-%s-wsystem %s", fam, c, fmt_res(x));
    } else
        obs("%s-%s-wsystem _wsystem absent", fam, c);
}

static int q_sysenv(const char *c) {
    char b[MAX_PATH * 2 + 16];
    WCHAR wb[MAX_PATH + 16];
    if (!strcmp(c, "putenv")) {
        snprintf(b, sizeof b, "ComSpec=%s", selfa);
        obs("sysenv-%s-set ret=%d", c, _putenv(b));
    } else if (!strcmp(c, "wputenv")) {
        wcscpy(wb, L"ComSpec=");
        wcscat(wb, selfw);
        obs("sysenv-%s-set ret=%d", c, _wputenv(wb));
    } else if (!strcmp(c, "setenv")) {
        obs("sysenv-%s-set ret=%d", c, (int)SetEnvironmentVariableW(L"ComSpec", selfw));
    } else if (!strcmp(c, "wgetenv-inherited")) {
        const wchar_t *v = _wgetenv(L"PATH");
        obs("sysenv-%s-set wgetenv-path=%s", c, v ? "set" : "unset");
    }
    // _wgetenv only after the calls: it may create the wide environment
    obs("sysenv-%s-before getenv=%s os=%s", c, cls_a(getenv("ComSpec")), cls_os());
    sys_calls("sysenv", c);
    obs("sysenv-%s-after getenv=%s wgetenv=%s os=%s", c, cls_a(getenv("ComSpec")), cls_w(_wgetenv(L"ComSpec")),
        cls_os());
    return 0;
}

static void fam_sysenv(void) {
    family("sysenv");
    if (!p_system && !p_wsystem) {
        obs("sysenv-all system _wsystem absent");
        return;
    }
    // inherited: the OS environment the child starts with names the probe
    SetEnvironmentVariableW(L"ComSpec", selfw);
    q_run("sysenv", "inherited", NULL);
    q_run("sysenv", "wgetenv-inherited", NULL);
    SetEnvironmentVariableW(L"ComSpec", saved_comspec);
    q_run("sysenv", "putenv", NULL);
    q_run("sysenv", "wputenv", NULL);
    q_run("sysenv", "setenv", NULL);
}

// ------------------------------------------------------------ osenv (the OS-mode environment)

static int q_osenv(const char *c) {
    errno_fn_t oerr = (errno_fn_t)U("_o__errno");
    system_t o_system = (system_t)U("_o_system");
    char *(__cdecl * o_getenv)(const char *) = (char *(__cdecl *)(const char *))U("_o_getenv");
    wchar_t *(__cdecl * o_wgetenv)(const wchar_t *) = (wchar_t *(__cdecl *)(const wchar_t *))U("_o__wgetenv");
    if (!strcmp(c, "getenv")) {
        _putenv("M9P_OSV=put");
        SetEnvironmentVariableW(L"M9P_OSV2", L"os");
        static const char *const names[] = {"M9P_OSV", "M9P_OSV2"};
        for (int i = 0; i < 2; i++) {
            WCHAR wn[16], ob[64];
            MultiByteToWideChar(CP_ACP, 0, names[i], -1, wn, 16);
            DWORD on = GetEnvironmentVariableW(wn, ob, 64);
            obs("osenv-getenv-%s getenv=%s o_getenv=%s o_wgetenv=%s wgetenv=%s os=%s", names[i], fmt_a(getenv(names[i])),
                o_getenv ? fmt_a(o_getenv(names[i])) : "absent", o_wgetenv ? fmt_w(o_wgetenv(wn), 0) : "absent",
                fmt_w(_wgetenv(wn), 0), on ? fmt_w(ob, 0) : "(unset)");
        }
        return 0;
    }
    WCHAR wb[MAX_PATH + 16];
    WCHAR *inherited = env_get(L"ComSpec");
    if (!strcmp(c, "wputenv") || !strcmp(c, "crtonly")) {
        wcscpy(wb, L"ComSpec=");
        wcscat(wb, selfw);
        _wputenv(wb);
    }
    if (!strcmp(c, "setenv"))
        SetEnvironmentVariableW(L"ComSpec", selfw);
    if (!strcmp(c, "crtonly"))
        SetEnvironmentVariableW(L"ComSpec", inherited); // the CRT keeps the probe, the OS gets the inherited value back
    obs("osenv-%s-before getenv=%s os=%s", c, cls_a(getenv("ComSpec")), cls_os());
    if (!o_system) {
        obs("osenv-%s _o_system absent", c);
    } else {
        char cmd[96];
        snprintf(cmd, sizeof cmd, "@interp osenv-%s-osys 3 cmd", c);
        const char *const cmds[] = {cmd, "exit 7"};
        static const char *const labels[] = {"o_system-interp", "o_system-exit7"};
        for (int i = 0; i < 2; i++) {
            errno = 77;
            int ob = oerr ? (*oerr() = 66) : -1;
            int r = o_system(cmds[i]);
            obs("osenv-%s-%s ret=%d app-errno=77->%d os-errno=%d->%d", c, labels[i], r, errno, ob,
                oerr ? *oerr() : -1);
        }
    }
    if (p_system) {
        res_t x;
        char cmd[96];
        snprintf(cmd, sizeof cmd, "@interp osenv-%s-psys 3 cmd", c);
        CALL(x, p_system(cmd));
        obs("osenv-%s-system-interp %s", c, fmt_res(x));
        CALL(x, p_system("exit 7"));
        obs("osenv-%s-system-exit7 %s", c, fmt_res(x));
    } else
        obs("osenv-%s-system system absent", c);
    obs("osenv-%s-after getenv=%s wgetenv=%s os=%s", c, cls_a(getenv("ComSpec")), cls_w(_wgetenv(L"ComSpec")),
        cls_os());
    return 0;
}

static void fam_osenv(void) {
    family("osenv");
    static const char *const cases[] = {"wputenv", "setenv", "crtonly", "getenv"};
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++)
        q_run("osenv", cases[i], NULL);
}

// ------------------------------------------------------------ execflush (exec, buffers and exit handlers)

static const char *xf_case = "";
static void __cdecl xf_atexit(void) {
    char b[128];
    int n = snprintf(b, sizeof b, "observe execflush-%s-atexit ran\n", xf_case);
    DWORD w;
    WriteFile(out_h, b, (DWORD)n, &w, NULL);
}
static int __cdecl xf_onexit(void) {
    char b[128];
    int n = snprintf(b, sizeof b, "observe execflush-%s-onexit ran\n", xf_case);
    DWORD w;
    WriteFile(out_h, b, (DWORD)n, &w, NULL);
    return 0;
}

/// The intermediate: a buffered file, buffered stdout, atexit and _onexit
/// handlers, then _execv, _spawnv _P_OVERLAY or (control) a plain return.
static int q_execflush_mid(const char *c, const char *ev) {
    xf_case = c;
    atexit(xf_atexit);
    _onexit(xf_onexit);
    WCHAR fp[MAX_PATH], fn[64];
    MultiByteToWideChar(CP_ACP, 0, c, -1, fn, 48);
    wcscat(fn, L".txt");
    WCHAR rel[96] = L"execflush-";
    wcscat(rel, fn);
    scr_path(fp, rel);
    FILE *f = _wfopen(fp, L"w");
    if (f) {
        setvbuf(f, NULL, _IOFBF, 4096);
        fputs("buffered-file-data\n", f);
    }
    setvbuf(stdout, NULL, _IOFBF, 4096);
    printf("observe execflush-%s-buffered printf\n", c);
    obs("execflush-%s-before direct file=%s", c, f ? "open" : "fail");
    const char *a[] = {selfa, "@q", "execflush-target", c, ev, NULL};
    res_t x;
    if (!strcmp(c, "execv")) {
        if (!p_execv) {
            obs("execflush-%s _execv absent", c);
            return 3;
        }
        CALL(x, p_execv(selfa, a));
    } else if (!strcmp(c, "overlay")) {
        if (!p_spawnv) {
            obs("execflush-%s _spawnv absent", c);
            return 3;
        }
        CALL(x, p_spawnv(_P_OVERLAY, selfa, a));
    } else {
        // control: no exec, the target is not started; the event is set here
        HANDLE e = OpenEventA(EVENT_MODIFY_STATE, FALSE, ev);
        if (e) {
            SetEvent(e);
            CloseHandle(e);
        }
        return 3;
    }
    obs("execflush-%s-returned %s", c, fmt_res(x));
    return 3;
}

static int q_execflush_target(const char *c, const char *ev) {
    obs("execflush-%s-target ran", c);
    HANDLE e = OpenEventA(EVENT_MODIFY_STATE, FALSE, ev);
    if (e) {
        SetEvent(e);
        CloseHandle(e);
    }
    return 42;
}

static void fam_execflush(void) {
    family("execflush");
    static const char *const cases[] = {"exit", "execv", "overlay"};
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        const char *c = cases[i];
        if ((!strcmp(c, "execv") && !p_execv) || (!strcmp(c, "overlay") && !p_spawnv)) {
            obs("execflush-%s %s absent", c, !strcmp(c, "execv") ? "_execv" : "_spawnv");
            continue;
        }
        char ev[64];
        snprintf(ev, sizeof ev, "m9cp-%lu-xf%u", (unsigned long)GetCurrentProcessId(), i);
        HANDLE e = CreateEventA(NULL, TRUE, FALSE, ev);
        // the intermediate's exit code as its CreateProcessW waiter sees it
        q_run("execflush", c, ev);
        DWORD w = WaitForSingleObject(e, 10000);
        obs("execflush-%s-target-done %s", c, w == WAIT_OBJECT_0 ? "yes" : "timeout");
        CloseHandle(e);
        Sleep(200);
        WCHAR fp[MAX_PATH], rel[96] = L"execflush-", fn[64];
        MultiByteToWideChar(CP_ACP, 0, c, -1, fn, 48);
        wcscat(fn, L".txt");
        wcscat(rel, fn);
        scr_path(fp, rel);
        HANDLE h = CreateFileW(fp, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                               OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) {
            obs("execflush-%s-file missing", c);
            continue;
        }
        unsigned char buf[64];
        DWORD got = 0;
        ReadFile(h, buf, sizeof buf, &got, NULL);
        CloseHandle(h);
        obs("execflush-%s-file size=%lu %s", c, (unsigned long)got, fmt_hex(buf, got));
    }
}

// ------------------------------------------------------------ batch (which layer runs a batch file)

static int q_batch(const char *c) {
    WCHAR bw[MAX_PATH];
    char ba[MAX_PATH * 2];
    scr_path(bw, L"bat\\m9cpb.bat");
    to_acp(bw, ba, sizeof ba);
    if (!strcmp(c, "nocomspec")) {
        WCHAR empty[MAX_PATH];
        scr_path(empty, L"empty");
        CreateDirectoryW(empty, NULL);
        env_set(L"ComSpec", NULL);
        env_set(L"PATH", empty);
    }
    obs("batch-%s-env comspec=%s", c, cls_os());
    if (p_spawnl) {
        res_t x;
        CALL(x, p_spawnl(_P_WAIT, ba, "m9cpb.bat", NULL));
        obs("batch-%s-spawnl %s", c, fmt_res(x));
    } else
        obs("batch-%s-spawnl _spawnl absent", c);
    static WCHAR cl[MAX_PATH + 4];
    for (int i = 0; i < 2; i++) {
        STARTUPINFOW si;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        PROCESS_INFORMATION pi;
        wcscpy(cl, L"\"");
        wcscat(cl, bw);
        wcscat(cl, L"\"");
        SetLastError(0);
        BOOL ok = i == 0 ? CreateProcessW(bw, NULL, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)
                         : CreateProcessW(NULL, cl, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
        DWORD gle = GetLastError();
        const char *k = i == 0 ? "createprocess-appname" : "createprocess-cmdline";
        if (!ok) {
            obs("batch-%s-%s ok=0 gle=%lu", c, k, (unsigned long)gle);
            continue;
        }
        const char *r = wait_exit(pi.hProcess, 10000);
        if (!strcmp(r, "timeout"))
            TerminateProcess(pi.hProcess, 0x7ffd);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        obs("batch-%s-%s ok=1 exit=%s", c, k, r);
    }
    return 0;
}

static void fam_batch(void) {
    family("batch");
    WCHAR d[MAX_PATH], p[MAX_PATH];
    scr_path(d, L"bat");
    CreateDirectoryW(d, NULL);
    wjoin(p, d, L"m9cpb.bat");
    write_text(p, "@exit /b 9\r\n");
    q_run("batch", "nocomspec", NULL);
    q_run("batch", "comspec", NULL);
}

// ------------------------------------------------------------ sysroot (who adds SystemRoot)

static int q_sysroot_child(const char *c) {
    char key[64];
    snprintf(key, sizeof key, "sysroot-%s-child", c);
    role_env(key, 0, NULL);
    WCHAR win[MAX_PATH], v[MAX_PATH];
    GetWindowsDirectoryW(win, MAX_PATH);
    DWORD n = GetEnvironmentVariableW(L"SystemRoot", v, MAX_PATH);
    obs("sysroot-%s-child systemroot=%s", c,
        !n ? "unset" : !_wcsicmp(v, win) ? "real" : !wcscmp(v, L"x") ? "given" : "other");
    return 0;
}

/// CreateProcessW (CREATE_UNICODE_ENVIRONMENT) or CreateProcessA (an ANSI
/// block) of "@q sysroot-child <case>" with an explicit environment block.
static void sysroot_case(const char *c, int wide, const char *const *vars) {
    family("sysroot");
    char blk[256];
    size_t k = 0;
    for (int i = 0; vars[i]; i++) {
        size_t l = strlen(vars[i]) + 1;
        memcpy(blk + k, vars[i], l);
        k += l;
    }
    blk[k++] = 0;
    if (k == 1)
        blk[k++] = 0; // an empty block: the double NUL
    WCHAR wblk[256];
    for (size_t i = 0; i < k; i++)
        wblk[i] = (unsigned char)blk[i];
    char cla[MAX_PATH * 2 + 64];
    snprintf(cla, sizeof cla, "\"%s\" @q sysroot-child %s", selfa, c);
    WCHAR clw[MAX_PATH * 2 + 64];
    MultiByteToWideChar(CP_ACP, 0, cla, -1, clw, MAX_PATH * 2 + 64);
    PROCESS_INFORMATION pi;
    BOOL ok;
    SetLastError(0);
    if (wide) {
        STARTUPINFOW si;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        ok = CreateProcessW(selfw, clw, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT, wblk, NULL, &si, &pi);
    } else {
        STARTUPINFOA si;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        ok = CreateProcessA(selfa, cla, NULL, NULL, TRUE, 0, blk, NULL, &si, &pi);
    }
    if (!ok) {
        obs("sysroot-%s-exit createfail:%lu", c, (unsigned long)GetLastError());
        return;
    }
    const char *r = wait_exit(pi.hProcess, 20000);
    if (!strcmp(r, "timeout"))
        TerminateProcess(pi.hProcess, 0x7ffd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    obs("sysroot-%s-exit %s", c, r);
}

static void fam_sysroot(void) {
    family("sysroot");
    static const char *const without[] = {"M9P_A=a", "M9P_B=b", NULL};
    static const char *const given[] = {"M9P_A=a", "SYSTEMROOT=x", NULL};
    static const char *const empty[] = {NULL};
    sysroot_case("w-nosysroot", 1, without);
    sysroot_case("w-sysroot", 1, given);
    sysroot_case("w-empty", 1, empty);
    sysroot_case("a-nosysroot", 0, without);
    sysroot_case("a-sysroot", 0, given);
    sysroot_case("a-empty", 0, empty);
}

// ------------------------------------------------------------ wenvdrive (D676 item 1, the slice-3 case)

/// The wenv cases again, each in a child that first sets "=C:" with
/// SetEnvironmentVariableW: r3's runner had no "=X:" variable, and every
/// explicit envp with a wide environment faulted (D676 item 1). Lines are
/// "wenvdrive-<case>..." as wenv's; "-eq =C: new" lines show the drive
/// variable in the grandchild's block.
static int q_wenvdrive(const char *c) {
    BOOL ok = SetEnvironmentVariableW(L"=C:", L"C:\\");
    obs("wenvdrive-%s-setup eqc=%s", c, ok ? "set" : "failed");
    wenv_fam = "wenvdrive";
    return q_wenv(c);
}

static void fam_wenvdrive(void) {
    family("wenvdrive");
    if (!p_wspawnve && !p_wspawnv && !p_spawnve) {
        obs("wenvdrive-all _wspawnve _wspawnv _spawnve absent");
        return;
    }
    for (unsigned i = 0; i < sizeof WENV_CASES / sizeof WENV_CASES[0]; i++)
        q_run("wenvdrive", WENV_CASES[i], NULL);
}

static int role_q(const char *fam, const char *c, const char *ev) {
    if (!strcmp(fam, "wenv"))
        return q_wenv(c);
    if (!strcmp(fam, "wenvdrive"))
        return q_wenvdrive(c);
    if (!strcmp(fam, "sysenv"))
        return q_sysenv(c);
    if (!strcmp(fam, "osenv"))
        return q_osenv(c);
    if (!strcmp(fam, "execflush"))
        return q_execflush_mid(c, ev);
    if (!strcmp(fam, "execflush-target"))
        return q_execflush_target(c, ev);
    if (!strcmp(fam, "batch"))
        return q_batch(c);
    if (!strcmp(fam, "sysroot-child"))
        return q_sysroot_child(c);
    obs("q-unknown %s %s", fmt_a(fam), fmt_a(c));
    return 0x7ff1;
}

// ============================================================ main

int main(int argc, char **argv) {
    out_h = GetStdHandle(STD_OUTPUT_HANDLE);
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    _set_invalid_parameter_handler(ih_handler);
    resolve_all();
    init_paths();
    int ri = 0;
    for (int i = 1; i < argc; i++)
        if (argv[i][0] == '@') {
            ri = i;
            break;
        }
    int interp = wcsstr(GetCommandLineW(), L"@interp") != NULL;
    if (!ri && !interp && GetEnvironmentVariableW(L"M9CP_ROOT", NULL, 0)) {
        // started by the probe without a role (an unchecked NULL or empty argv): report, never rerun
        out_h = child_out();
        obs("child-norole cmd=%s", fmt_w(GetCommandLineW(), 0));
        return 0;
    }
    if (ri || interp) {
        out_h = child_out();
        CloseHandle(CreateThread(NULL, 0, child_watchdog, NULL, 0, NULL));
        if (interp && (!ri || !strncmp(argv[ri], "@interp", 7)))
            return role_interp(argc, argv);
        return run_role(argv[ri], ri, argc, argv);
    }
    probe_deadline = GetTickCount64() + 270000;
    fam_deadline = probe_deadline;
    CloseHandle(CreateThread(NULL, 0, watchdog, NULL, 0, NULL));
    rmtree(scrw);
    CreateDirectoryW(scrw, NULL);
    env_save();
    _wputenv(L"M9CP_ROOT=1");
    obs("probe-start comspec=%s path=%s pathext=%s console=%s", saved_comspec ? "set" : "unset",
        saved_path ? "set" : "unset", saved_pathext ? "set" : "unset", console_state());
    guarded("exports", fam_exports);
    guarded("argv", fam_argv);
    guarded("env", fam_env);
    guarded("modes", fam_modes);
    guarded("exec", fam_exec);
    guarded("search", fam_search);
    guarded("errno", fam_errno);
    guarded("fdinherit", fam_fdinherit);
    guarded("pipe", fam_pipe);
    guarded("interp", fam_interp);
    guarded("popen", fam_popen);
    guarded("nocomspec", fam_nocomspec);
    guarded("dll", fam_dll);
    guarded("twins", fam_twins);
    guarded("wenv", fam_wenv);
    guarded("sysenv", fam_sysenv);
    guarded("osenv", fam_osenv);
    guarded("execflush", fam_execflush);
    guarded("batch", fam_batch);
    guarded("sysroot", fam_sysroot);
    guarded("wenvdrive", fam_wenvdrive);
    family("cleanup");
    env_restore();
    rmtree(scrw);
    obs("probe-done scratch-removed=%s", GetFileAttributesW(scrw) == INVALID_FILE_ATTRIBUTES ? "yes" : "no");
    return 0;
}
