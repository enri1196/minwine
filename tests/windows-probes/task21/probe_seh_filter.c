// M8b Task 21 (D183) native-Windows observation probe: ucrtbase's undocumented
// _seh_filter_dll. No CRT is linked; ucrtbase.dll is loaded by name and its
// exports are found with GetProcAddress. The probe holds no expected values and
// makes no verdicts. Build instructions and evidence limits are in README.md.
//
// Inputs: the codes, signal modes and NULL-pointer call of
// tests/guest-progs/crt_seh_filter_dll.c (the D183 oracle case), plus the
// remaining STATUS_FLOAT_* codes and STATUS_INTEGER_OVERFLOW, and two calls whose
// code argument differs from the record's code. _seh_filter_exe runs the same
// inputs as a control (it is the filter that does call handlers), in a child
// process so that anything it does cannot hide the _seh_filter_dll lines.
#include <windows.h>
#include <stddef.h>
#include <intrin.h>

void *__cdecl memset(void *d, int c, size_t n);
void *__cdecl memcpy(void *d, const void *s, size_t n);
#if defined(_MSC_VER)
#pragma function(memset, memcpy)
#endif
void *__cdecl memset(void *d, int c, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    while (n--) *p++ = (unsigned char)c;
    return d;
}
void *__cdecl memcpy(void *d, const void *s, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    const unsigned char *q = (const unsigned char *)s;
    while (n--) *p++ = *q++;
    return d;
}

// ---- line output: one WriteFile per line, so parent and child lines stay whole.
static char g_line[1024];
static unsigned g_len;
static void ch(char c) {
    if (g_len < sizeof g_line - 16) g_line[g_len++] = c;
}
static void str(const char *s) {
    while (*s) ch(*s++);
}
static void dec(unsigned long long v) {
    char b[24];
    int n = 24;
    do b[--n] = (char)('0' + v % 10), v /= 10;
    while (v);
    while (n < 24) ch(b[n++]);
}
static void sdec(long long v) {
    if (v < 0) ch('-'), v = -v;
    dec((unsigned long long)v);
}
static void hex(unsigned long long v, unsigned digits) {
    char b[16];
    int n = 16;
    do b[--n] = "0123456789abcdef"[v & 15], v >>= 4;
    while (v || 16 - n < (int)digits);
    while (n < 16) ch(b[n++]);
}
static void endl(void) {
    DWORD w;
    g_line[g_len++] = '\n';
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), g_line, g_len, &w, NULL);
    g_len = 0;
}
static void kv_dec(const char *k, long long v) {
    ch(' '), str(k), ch('='), sdec(v);
}
static void kv_hex(const char *k, unsigned long long v, unsigned digits) {
    ch(' '), str(k), ch('='), hex(v, digits);
}
static void module_path(const char *label, HMODULE m) {
    WCHAR p[MAX_PATH + 1];
    DWORD n = m ? GetModuleFileNameW(m, p, MAX_PATH) : 0;
    str("MODULE "), str(label), kv_dec("loaded", m != NULL), str(" path=[");
    for (DWORD i = 0; i < n && i < MAX_PATH; i++) {
        if (p[i] >= 0x20 && p[i] < 0x7f) ch((char)p[i]);
        else str("\\u"), hex(p[i], 4);
    }
    ch(']'), endl();
}

// ---- ucrtbase entry points (x64: __cdecl is the only convention).
typedef void(__cdecl *sig_handler)(int);
typedef sig_handler(__cdecl *signal_fn)(int, sig_handler);
typedef int(__cdecl *filter_fn)(unsigned long, EXCEPTION_POINTERS *);
#define P_SIG_DFL ((sig_handler)0)
#define P_SIG_IGN ((sig_handler)1)
#define P_SIG_ERR ((sig_handler)(LONG_PTR)-1)
// UCRT's <signal.h> numbers.
enum { P_SIGILL = 4, P_SIGFPE = 8, P_SIGSEGV = 11 };
static const int k_signals[] = {P_SIGSEGV, P_SIGFPE, P_SIGILL};
static const char *const k_signal_names[] = {"segv", "fpe", "ill"};

static signal_fn g_signal;
static volatile LONG g_calls, g_last_signal;
static void __cdecl on_signal(int s) {
    g_calls++;
    g_last_signal = s;
}

static const char *handler_name(sig_handler h) {
    if (h == P_SIG_DFL) return "dfl";
    if (h == P_SIG_IGN) return "ign";
    if (h == P_SIG_ERR) return "err";
    if (h == on_signal) return "probe";
    return "other";
}

static sig_handler mode_handler(int mode) {
    return mode == 0 ? P_SIG_DFL : mode == 1 ? on_signal : P_SIG_IGN;
}
static const char *const k_modes[] = {"default", "handler", "ignore"};

static void install(int mode) {
    for (unsigned i = 0; i < 3; i++) g_signal(k_signals[i], mode_handler(mode));
}

// Reads each signal's current handler (by reinstalling the mode's handler) and
// prints it, so a filter that resets a handler shows up.
static void after_state(int mode) {
    for (unsigned i = 0; i < 3; i++) {
        sig_handler old = g_signal(k_signals[i], mode_handler(mode));
        ch(' '), str("after_"), str(k_signal_names[i]), ch('='), str(handler_name(old));
    }
}

static DWORD g_exception;
static int capture(EXCEPTION_POINTERS *ep) {
    g_exception = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_EXECUTE_HANDLER;
}

static void call(const char *which, filter_fn f, int mode, unsigned long code, unsigned long record_code,
                 int null_info) {
    EXCEPTION_RECORD record;
    CONTEXT context;
    EXCEPTION_POINTERS info;
    memset(&record, 0, sizeof record);
    memset(&context, 0, sizeof context);
    record.ExceptionCode = record_code;
    info.ExceptionRecord = &record;
    info.ContextRecord = &context;
    install(mode);
    g_calls = 0, g_last_signal = 0, g_exception = 0;
    int ret = 0x7fffffff;
    __try {
        ret = f(code, null_info ? NULL : &info);
    } __except (capture(GetExceptionInformation())) {
    }
    str("FILTER "), str(which), str(" mode="), str(k_modes[mode]);
    kv_hex("code", code, 8), kv_hex("record_code", record_code, 8), kv_dec("null_pointers", null_info);
    kv_dec("ret", ret), kv_hex("exception", g_exception, 8), kv_dec("handler_calls", g_calls),
        kv_dec("last_signal", g_last_signal);
    after_state(mode);
    endl();
}

static const unsigned long k_codes[] = {
    // tests/guest-progs/crt_seh_filter_dll.c (D183's oracle inputs)
    0xC0000005, 0xE06D7363, 0xC0000094, 0xC000008E, 0xC000001D, 0xC0000096, 0x80000003, 0xC00000FD, 0x40010005,
    // the remaining documented STATUS_FLOAT_* codes and STATUS_INTEGER_OVERFLOW
    0xC000008D, 0xC000008F, 0xC0000090, 0xC0000091, 0xC0000092, 0xC0000093, 0xC0000095,
    // codes outside every table
    0x00000000, 0xE0000001,
};

static void run(const char *which, filter_fn f) {
    for (int mode = 0; mode < 3; mode++) {
        // The previous handlers, as signal() reports them when the mode starts.
        for (unsigned i = 0; i < 3; i++) {
            sig_handler old = g_signal(k_signals[i], mode_handler(mode));
            str("MODE "), str(which), str(" mode="), str(k_modes[mode]), str(" signal="), str(k_signal_names[i]);
            str(" previous="), str(handler_name(old)), endl();
        }
        for (unsigned i = 0; i < sizeof k_codes / sizeof k_codes[0]; i++) call(which, f, mode, k_codes[i], k_codes[i], 0);
        call(which, f, mode, 0xC0000005, 0xC0000005, 1);
        call(which, f, mode, 0xE06D7363, 0xE06D7363, 1);
        call(which, f, mode, 0xE06D7363, 0xC0000005, 0);
        call(which, f, mode, 0xC0000005, 0xE06D7363, 0);
    }
    install(0);
}

static int child_flag(void) {
    const WCHAR *c = GetCommandLineW();
    static const WCHAR flag[] = L"--exe-control";
    for (; *c; c++) {
        unsigned i = 0;
        while (flag[i] && c[i] == flag[i]) i++;
        if (!flag[i]) return 1;
    }
    return 0;
}

static void spawn_control(void) {
    static WCHAR self[MAX_PATH + 1], cmd[MAX_PATH + 40];
    DWORD n = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        str("CHILD exe_control spawned=0"), kv_dec("error", GetLastError()), endl();
        return;
    }
    unsigned k = 0;
    cmd[k++] = L'"';
    for (DWORD i = 0; i < n; i++) cmd[k++] = self[i];
    static const WCHAR tail[] = L"\" --exe-control";
    for (unsigned i = 0; tail[i]; i++) cmd[k++] = tail[i];
    cmd[k] = 0;
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE), err = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(out, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (err && err != INVALID_HANDLE_VALUE) SetHandleInformation(err, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    memset(&pi, 0, sizeof pi);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = out;
    si.hStdError = err;
    if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        str("CHILD exe_control spawned=0"), kv_dec("error", GetLastError()), endl();
        return;
    }
    int timed_out = 0;
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 0xDEAD);
        WaitForSingleObject(pi.hProcess, 10000);
        timed_out = 1;
    }
    DWORD code = 0xFFFFFFFF;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    str("CHILD exe_control spawned=1"), kv_hex("exit", code, 8), kv_dec("timed_out", timed_out), endl();
}


static filter_fn g_control;
static int g_dispatch_result;
static int next_dispatch_filter(EXCEPTION_POINTERS *ep) {
    g_exception=ep->ExceptionRecord->ExceptionCode;
    g_dispatch_result=g_control(g_exception,ep);
    // Always unwind the faulting instruction: continuing at __readcr0 would
    // repeat it. Record the CRT's decision without applying that decision.
    return EXCEPTION_EXECUTE_HANDLER;
}
static void next_seh(filter_fn f) {
    EXCEPTION_RECORD r;CONTEXT c;EXCEPTION_POINTERS ep;
    memset(&r,0,sizeof r);memset(&c,0,sizeof c);r.ExceptionCode=0xc0000096;
    ep.ExceptionRecord=&r;ep.ContextRecord=&c;g_control=f;
    for(int dispatch=0;dispatch<2;dispatch++) {
        install(1);g_calls=0;
        for(int repeat=0;repeat<2;repeat++) {
            g_exception=0;g_dispatch_result=0x7fffffff;
            __try {
                if(dispatch) {volatile unsigned __int64 v=__readcr0();(void)v;}
                else g_dispatch_result=f(0xc0000096,&ep);
            } __except(next_dispatch_filter(GetExceptionInformation())) {}
            str("NEXT_PRIVILEGED"),kv_dec("real_instruction",dispatch),kv_dec("repeat",repeat);
            kv_dec("ret",g_dispatch_result),kv_hex("exception",g_exception,8),kv_dec("handler_calls",g_calls);
            // Query then restore exactly the returned handler; no reset between
            // repeat0 and repeat1, unlike the original independent call matrix.
            sig_handler old=g_signal(P_SIGILL,P_SIG_DFL);g_signal(P_SIGILL,old);
            str(" after_ill="),str(handler_name(old)),endl();
        }
    }
    install(0);
}

void probe_entry(void) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    int control = child_flag();
    str("INFO format=1 probe=task21_seh_filter part="), str(control ? "exe_control" : "dll"), endl();
    HMODULE m = LoadLibraryW(L"ucrtbase.dll");
    module_path("ucrtbase", m);
    if (!m) {
        str("END part=none reason=ucrtbase_not_loaded"), endl();
        ExitProcess(2);
    }
    filter_fn dll = (filter_fn)(void *)GetProcAddress(m, "_seh_filter_dll");
    filter_fn exe = (filter_fn)(void *)GetProcAddress(m, "_seh_filter_exe");
    g_signal = (signal_fn)(void *)GetProcAddress(m, "signal");
    str("EXPORTS"), kv_dec("_seh_filter_dll", dll != NULL), kv_dec("_seh_filter_exe", exe != NULL),
        kv_dec("signal", g_signal != NULL), endl();
    if (!g_signal || (control ? !exe : !dll)) {
        str("END part=none reason=export_missing"), endl();
        ExitProcess(3);
    }
    if (control) {
        run("exe", exe);
        next_seh(exe);
        str("END part=exe_control"), endl();
        ExitProcess(0);
    }
    run("dll", dll);
    // Leave ucrtbase loaded: its teardown need not define probe observations.
    if (exe) spawn_control();
    else str("CHILD exe_control spawned=0 reason=export_missing"), endl();
    str("END part=dll"), endl();
    ExitProcess(0);
}
