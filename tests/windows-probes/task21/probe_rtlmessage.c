// M8b Task 21 (D183) native-Windows observation probe: ntdll's undocumented
// RtlFormatMessage and RtlFormatMessageEx, resolved with GetProcAddress on
// ntdll.dll. No CRT is linked. The probe holds no expected values and makes no
// verdicts. Build instructions and evidence limits are in README.md.
//
// Inputs: every call of tests/guest-progs/ntdll_rtlmessage21.c (the D183 oracle
// case) and the RtlFormatMessage calls of ntdll_rtlmessage21_windows.c, with the
// same strings, widths, flags and buffer sizes, plus width sweeps, more `*`
// insert shapes, buffer-size sweeps that dump the whole buffer, and
// FormatMessageW (kernel32, documented) as a control for the width rule.
// The signature is D183's (the Wine oracle's):
//   NTSTATUS RtlFormatMessage(PCWSTR format, ULONG width, BOOLEAN ignore_inserts,
//       BOOLEAN ansi_args, BOOLEAN args_are_array, va_list *args, PWSTR buffer,
//       ULONG bytes, ULONG *returned);  RtlFormatMessageEx adds a final ULONG flags.
// Every call runs under SEH. The NULL returned-length calls run last, each in a
// child process of its own, so a crash there cannot hide the other results.
#include <windows.h>
#include <stdarg.h>
#include <stddef.h>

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
static char g_line[4096];
static unsigned g_len;
static int g_truncated;
static void ch(char c) {
    if (g_len < sizeof g_line - 32) g_line[g_len++] = c;
    else g_truncated = 1;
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
static void hex(unsigned long long v, unsigned digits) {
    char b[16];
    int n = 16;
    do b[--n] = "0123456789abcdef"[v & 15], v >>= 4;
    while (v || 16 - n < (int)digits);
    while (n < 16) ch(b[n++]);
}
static void endl(void) {
    DWORD w;
    if (g_truncated) str(" TRUNCATED"), g_truncated = 0;
    g_line[g_len++] = '\n';
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), g_line, g_len, &w, NULL);
    g_len = 0;
}
static void kv_dec(const char *k, unsigned long long v) {
    ch(' '), str(k), ch('='), dec(v);
}
static void kv_hex(const char *k, unsigned long long v, unsigned digits) {
    ch(' '), str(k), ch('='), hex(v, digits);
}
// Printable ASCII as is; backslash, CR, LF and TAB escaped; everything else \uXXXX.
static void wunit(WCHAR c) {
    if (c == '\\') str("\\\\");
    else if (c == '\r') str("\\r");
    else if (c == '\n') str("\\n");
    else if (c == '\t') str("\\t");
    else if (c >= 0x20 && c < 0x7f) ch((char)c);
    else str("\\u"), hex(c, 4);
}
static void wtext(const char *k, const WCHAR *s, unsigned max) {
    ch(' '), str(k), str("=[");
    for (unsigned i = 0; i < max && s[i]; i++) wunit(s[i]);
    ch(']');
}
static void wraw(const char *k, const WCHAR *s, unsigned units) {
    ch(' '), str(k), str("=[");
    for (unsigned i = 0; i < units; i++) {
        if (i) ch(',');
        hex(s[i], 4);
    }
    ch(']');
}
static void label(const char *kind, const char *what) {
    str(kind), str(" ["), str(what), ch(']');
}
static void module_path(const char *name, HMODULE m) {
    WCHAR p[MAX_PATH + 1];
    DWORD n = m ? GetModuleFileNameW(m, p, MAX_PATH) : 0;
    p[n < MAX_PATH ? n : MAX_PATH] = 0;
    str("MODULE "), str(name), kv_dec("loaded", m != NULL), wtext("path", p, MAX_PATH), endl();
}

typedef LONG(NTAPI *format_fn)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG, ULONG *);
typedef LONG(NTAPI *format_ex_fn)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG,
                                  ULONG *, ULONG);
static format_fn F;
static format_ex_fn FX;

static DWORD g_exception;
static ULONG_PTR g_fault_pc,g_fault_access,g_fault_target;
static int capture(EXCEPTION_POINTERS *ep) {
    g_exception = ep->ExceptionRecord->ExceptionCode;
    g_fault_pc=(ULONG_PTR)ep->ExceptionRecord->ExceptionAddress;
    g_fault_access=ep->ExceptionRecord->NumberParameters>=2?ep->ExceptionRecord->ExceptionInformation[0]:0;
    g_fault_target=ep->ExceptionRecord->NumberParameters>=2?ep->ExceptionRecord->ExceptionInformation[1]:0;
    return EXCEPTION_EXECUTE_HANDLER;
}

#define FILL 0x2a2a
#define BUF_UNITS 256
static WCHAR g_buf[BUF_UNITS + 8];
static void fill(void) {
    for (unsigned i = 0; i < BUF_UNITS + 8; i++) g_buf[i] = FILL;
}

// One result line: status, returned length (initialised to 12345), exception,
// the text up to the terminator, and the first units of the buffer when the
// status is not success (to show what an error or overflow wrote).
static void result(LONG st, ULONG ret, ULONG bytes) {
    kv_hex("status", (ULONG)st, 8), kv_dec("length", ret), kv_hex("exception", g_exception, 8);
    if (st == 0) wtext("text", g_buf, BUF_UNITS);
    else {
        unsigned units = bytes / 2 + 2;
        wraw("raw", g_buf, units < 16 ? units : 16);
    }
    endl();
}

static void call(const char *what, const WCHAR *f, ULONG width, BOOLEAN ignore, BOOLEAN ansi, BOOLEAN array,
                 const ULONG_PTR *args, ULONG bytes) {
    ULONG ret = 12345;
    LONG st = 0x7fffffff;
    fill();
    g_exception = 0;
    __try {
        st = F(f, width, ignore, ansi, array, (va_list *)args, g_buf, bytes, &ret);
    } __except (capture(GetExceptionInformation())) {
    }
    label("FMT", what), wtext("format", f, 200), kv_dec("width", width), kv_dec("ignore", ignore),
        kv_dec("ansi", ansi), kv_dec("array", array), kv_dec("args", args != NULL), kv_dec("bytes", bytes);
    result(st, ret, bytes);
}

// The oracle program's arr(): args_are_array is "args != NULL".
static void arr(const char *what, const WCHAR *f, ULONG width, BOOLEAN ignore, BOOLEAN ansi, const ULONG_PTR *a,
                ULONG bytes) {
    call(what, f, width, ignore, ansi, a != NULL, a, bytes);
}

static void va(const char *what, const WCHAR *f, ...) {
    ULONG ret = 12345;
    LONG st = 0x7fffffff;
    va_list ap;
    fill();
    g_exception = 0;
    va_start(ap, f);
    __try {
        st = F(f, 0, 0, 0, 0, &ap, g_buf, BUF_UNITS * 2, &ret);
    } __except (capture(GetExceptionInformation())) {
    }
    va_end(ap);
    label("FMT", what), wtext("format", f, 200), str(" va_list=1"), kv_dec("bytes", BUF_UNITS * 2);
    result(st, ret, BUF_UNITS * 2);
}

static void ex(const char *what, const WCHAR *f, const ULONG_PTR *a, ULONG flags) {
    ULONG ret = 12345;
    LONG st = 0x7fffffff;
    fill();
    g_exception = 0;
    __try {
        st = FX(f, 0, 0, 0, 1, (va_list *)a, g_buf, BUF_UNITS * 2, &ret, flags);
    } __except (capture(GetExceptionInformation())) {
    }
    label("FMTEX", what), wtext("format", f, 200), kv_hex("flags", flags, 8), kv_dec("bytes", BUF_UNITS * 2);
    result(st, ret, BUF_UNITS * 2);
}

// Buffer-size sweep: the whole buffer is dumped after each call, so the units
// written on STATUS_BUFFER_OVERFLOW and any terminator are visible.
static void sizes(const WCHAR *f, const ULONG_PTR *a, ULONG max_bytes) {
    for (ULONG bytes = 0; bytes <= max_bytes; bytes++) {
        ULONG ret = 77;
        LONG st = 0x7fffffff;
        fill();
        g_exception = 0;
        __try {
            st = F(f, 0, 0, 0, 1, (va_list *)a, g_buf, bytes, &ret);
        } __except (capture(GetExceptionInformation())) {
        }
        label("SIZE", "sweep"), wtext("format", f, 64), kv_dec("bytes", bytes), kv_hex("status", (ULONG)st, 8),
            kv_dec("length", ret), kv_hex("exception", g_exception, 8), wraw("raw", g_buf, max_bytes / 2 + 2);
        endl();
    }
}

static void oracle_cases(void) {
    // tests/guest-progs/ntdll_rtlmessage21.c, call for call.
    ULONG_PTR a[] = {(ULONG_PTR)L"one", 42, (ULONG_PTR) "ansi", 300, 0x41};
    arr("plain", L"hello", 0, 0, 0, NULL, 512);
    arr("default insert", L"<%1>", 0, 0, 0, a, 512);
    arr("printf inserts", L"<%2!d!> <%2!04x!> <%1!-6s!|> <%4!5.4u!> <%4!-5d!|>", 0, 0, 0, a, 512);
    arr("sizes", L"<%4!hd!> <%4!lu!> <%4!I64u!> <%4!+d!> <%4!#x!> <%4!X!> <%4!o!> <%4!p!>", 0, 0, 0, a, 512);
    arr("strings", L"<%3!hs!> <%1!ls!> <%1!ws!> <%1!.0s!> <%1!5s!> <%1!-020.10ls!|>", 0, 0, 0, a, 512);
    arr("character", L"<%5!c!> <%5!C!>", 0, 0, 0, a, 512);
    arr("ANSI arguments", L"<%3> <%1!S!> <%5!c!>", 0, 0, 1, a, 512);
    ULONG_PTR null_arg[] = {0};
    arr("NULL string", L"<%1>", 0, 0, 0, null_arg, 512);
    arr("escapes", L"a%%b%nc%td%rz%.%!%\\ e%0rest", 0, 0, 0, a, 512);
    arr("other character after %", L"a%qb", 0, 0, 0, a, 512);
    arr("%0 in the middle", L"ab%0cd", 0, 0, 0, a, 512);
    arr("%n at the end", L"line%n", 0, 0, 0, a, 512);
    arr("ignore inserts", L"<%1> <%2!d!> %n", 0, 1, 0, a, 512);
    arr("ignore inserts without arguments", L"<%1>", 0, 1, 0, NULL, 512);
    arr("inserts without arguments", L"<%1>", 0, 0, 0, NULL, 512);
    arr("trailing %", L"abc%", 0, 0, 0, a, 512);
    arr("unterminated !", L"<%1!d>", 0, 0, 0, a, 512);
    arr("width 0 keeps line breaks", L"a\r\nb\nc\rd", 0, 0, 0, a, 512);
    arr("width 0 CR CR LF", L"a\r\r\nb", 0, 0, 0, a, 512);
    arr("width ff joins lines", L"a\r\nb\nc %n d", 0xff, 0, 0, a, 512);
    arr("width ff keeps tabs", L"a\tb", 0xff, 0, 0, a, 512);
    ULONG_PTR learn[] = {4, 2, (ULONG_PTR)L"Bill", (ULONG_PTR)L"Bob", 6, (ULONG_PTR)L"Bill"};
    arr("Learn's argument array", L"%1!*.*s! %4 %5!*s!", 0, 0, 0, learn, 512);
    va("Learn's va_list", L"%1!*.*s! %3 %4!*s!", 4, 2, L"Bill", L"Bob", 6, L"Bill");
    va("va_list repeated", L"%1 %2 %1", L"Bill", L"Bob");
    va("va_list out of order", L"%2 %1", L"a", L"b");
    va("va_list numbers", L"<%1> <%2!d!> <%1>", L"x", 5);
    arr("size exact", L"abc", 0, 0, 0, a, 8);
    arr("size odd", L"abc", 0, 0, 0, a, 9);
    arr("size one short", L"abc", 0, 0, 0, a, 7);
    arr("size 0", L"abc", 0, 0, 0, a, 0);
    // The oracle's "overflow writes what fits": args_are_array 1, 6 bytes, length 77.
    {
        ULONG ret = 77;
        LONG st = 0x7fffffff;
        fill();
        g_exception = 0;
        __try {
            st = F(L"abcdef", 0, 0, 0, 1, (va_list *)a, g_buf, 6, &ret);
        } __except (capture(GetExceptionInformation())) {
        }
        label("FMT", "overflow writes what fits"), str(" format=[abcdef] bytes=6"), kv_hex("status", (ULONG)st, 8),
            kv_dec("length", ret), kv_hex("exception", g_exception, 8), wraw("raw", g_buf, 8);
        endl();
    }
    ex("Ex flags 0", L"x%1y", a, 0);
    ex("Ex flags 1", L"x%1y", a, 1);
    ex("Ex flags ffffffff", L"x%1y", a, 0xffffffff);
    ex("Ex flags 100", L"x%1y", a, 0x100);
}

static void windows_cases(void) {
    // tests/guest-progs/ntdll_rtlmessage21_windows.c's RtlFormatMessage calls
    // (args_are_array 1 with a NULL list, 256 bytes there; 512 here).
    call("width 7", L"aaa bbb ccc", 7, 0, 0, 1, NULL, 512);
    call("width 5 long word", L"aaa bbb ccc ddddddd e", 5, 0, 0, 1, NULL, 512);
    call("width 5 line breaks and %n", L"ab\r\ncd ef%ngh", 5, 0, 0, 1, NULL, 512);
    call("width 20 short", L"one two", 20, 0, 0, 1, NULL, 512);
    ULONG_PTR one[] = {1};
    arr("floating-point insert f", L"%1!f!", 0, 0, 0, one, 512);
    arr("floating-point insert e", L"%1!e!", 0, 0, 0, one, 512);
    arr("floating-point insert g", L"%1!g!", 0, 0, 0, one, 512);
    // %n inside an insert, with a valid pointer in the slot so a printf-style
    // store cannot fault; the variable is printed afterwards.
    static int store = 0x5555;
    ULONG_PTR pn[] = {(ULONG_PTR)&store};
    arr("%n in an insert", L"<%1!n!>", 0, 0, 0, pn, 512);
    str("STORE after %n insert"), kv_hex("value", (unsigned)store, 8), endl();
}

static const WCHAR *const k_wrap[] = {
    L"aaa bbb ccc", L"aaa bbb ccc ddddddd e", L"ab\r\ncd ef%ngh", L"one two", L"a  b   c", L"abcdefghij klm",
    L"x\ty z", L"aaa\r\nbbb ccc", L"aa bb%n%ncc dd",
};
static const ULONG k_widths[] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 20, 0xfe, 0xff};

static void wrap_sweep(void) {
    for (unsigned s = 0; s < sizeof k_wrap / sizeof k_wrap[0]; s++)
        for (unsigned w = 0; w < sizeof k_widths / sizeof k_widths[0]; w++)
            call("wrap", k_wrap[s], k_widths[w], 0, 0, 1, NULL, 512);
    // FormatMessageW (documented) as a control: FROM_STRING | ARGUMENT_ARRAY | width.
    for (unsigned s = 0; s < sizeof k_wrap / sizeof k_wrap[0]; s++)
        for (unsigned w = 0; w < sizeof k_widths / sizeof k_widths[0]; w++) {
            DWORD flags = FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ARGUMENT_ARRAY | (k_widths[w] & 0xff);
            ULONG_PTR none[1] = {0};
            DWORD r = 0;
            fill();
            g_exception = 0;
            SetLastError(0);
            __try {
                r = FormatMessageW(flags, k_wrap[s], 0, 0, g_buf, BUF_UNITS, (va_list *)none);
            } __except (capture(GetExceptionInformation())) {
            }
            DWORD e = GetLastError();
            label("FMW", "wrap control"), wtext("format", k_wrap[s], 200), kv_dec("width", k_widths[w] & 0xff),
                kv_dec("ret", r), kv_dec("error", r ? 0 : e), kv_hex("exception", g_exception, 8);
            if (r) wtext("text", g_buf, BUF_UNITS);
            endl();
        }
}

static void star_cases(void) {
    ULONG_PTR a1[] = {4, (ULONG_PTR)L"ab", (ULONG_PTR)L"cd"};
    arr("* array then %2", L"%1!*s! %2", 0, 0, 0, a1, 512);
    arr("* array then %3", L"%1!*s! %3", 0, 0, 0, a1, 512);
    va("* va_list then %2", L"%1!*s! %2", 4, L"ab", L"cd");
    // Native star-slot shifting makes %3 read slot 4 (D187).
    // Keep that slot valid so the probe measures indexing, not missing args.
    va("* va_list then %3", L"%1!*s! %3", 4, L"ab", L"cd", L"ef");
    ULONG_PTR a2[] = {6, (ULONG_PTR)L"ab"};
    arr("left-justified *", L"<%1!-*s!>", 0, 0, 0, a2, 512);
    ULONG_PTR a3[] = {1, (ULONG_PTR)L"abc"};
    arr(".* precision", L"<%1!.*s!>", 0, 0, 0, a3, 512);
    ULONG_PTR a4[] = {5, 42, (ULONG_PTR)L"z"};
    arr("* integer array then %3", L"<%1!*d!> %3", 0, 0, 0, a4, 512);
    va("* integer va_list then %2", L"<%1!*d!> %2", 5, 42, L"z");
    va("* va_list out of order", L"%2!*s! %1", L"a", 3, L"b");
    ULONG_PTR a5[] = {(ULONG_PTR)-3, (ULONG_PTR)L"ab"};
    arr("negative * width", L"<%1!*s!>", 0, 0, 0, a5, 512);
    ULONG_PTR a6[] = {3, 2, (ULONG_PTR)L"abcd", (ULONG_PTR)L"next"};
    arr("*.* array then %4", L"<%1!*.*s!> %4", 0, 0, 0, a6, 512);
    va("*.* va_list then %2", L"<%1!*.*s!> %2", 3, 2, L"abcd", L"next");
}

// ---- NULL returned-length calls: child processes, run last.
static int child_case(void) {
    const WCHAR *c = GetCommandLineW();
    static const WCHAR flag[] = L"--null-length ";
    for (; *c; c++) {
        unsigned i = 0;
        while (flag[i] && c[i] == flag[i]) i++;
        if (!flag[i]) return c[i] >= L'0' && c[i] <= L'9' ? c[i] - L'0' : -1;
    }
    return -1;
}

static const char *const k_null_cases[] = {
    "RtlFormatMessage success, NULL length",
    "RtlFormatMessage overflow, NULL length",
    "RtlFormatMessageEx success, NULL length",
};
#define NULL_CASES 3

static void null_length(int which) {
    LONG st = 0x7fffffff;
    ULONG bytes = which == 1 ? 6 : BUF_UNITS * 2;
    fill();
    g_exception = 0;
    str("NULLLEN case="), dec((unsigned)which), str(" started"), endl();
    __try {
        if (which == 0) st = F(L"abc", 0, 0, 0, 1, NULL, g_buf, bytes, NULL);
        else if (which == 1) st = F(L"abcdef", 0, 0, 0, 1, NULL, g_buf, bytes, NULL);
        else st = FX(L"abc", 0, 0, 0, 1, NULL, g_buf, bytes, NULL, 0);
    } __except (capture(GetExceptionInformation())) {
    }
    label("NULLLEN", k_null_cases[which]), kv_dec("bytes", bytes), kv_hex("status", (ULONG)st, 8),
        kv_hex("exception", g_exception, 8), wraw("raw", g_buf, 8);
    if (st == 0) wtext("text", g_buf, BUF_UNITS);
    endl();
}

static void spawn_null_cases(void) {
    static WCHAR self[MAX_PATH + 1], cmd[MAX_PATH + 40];
    DWORD n = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        str("CHILD spawned=0"), kv_dec("error", GetLastError()), endl();
        return;
    }
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE), err = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(out, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (err && err != INVALID_HANDLE_VALUE) SetHandleInformation(err, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    for (int which = 0; which < NULL_CASES; which++) {
        unsigned k = 0;
        cmd[k++] = L'"';
        for (DWORD i = 0; i < n; i++) cmd[k++] = self[i];
        static const WCHAR tail[] = L"\" --null-length ";
        for (unsigned i = 0; tail[i]; i++) cmd[k++] = tail[i];
        cmd[k++] = (WCHAR)(L'0' + which);
        cmd[k] = 0;
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        memset(&si, 0, sizeof si);
        memset(&pi, 0, sizeof pi);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = out;
        si.hStdError = err;
        if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            str("CHILD null_length case="), dec((unsigned)which), str(" spawned=0"), kv_dec("error", GetLastError()),
                endl();
            continue;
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
        // A child exit other than 0 (for example c0000005) is the observation for that case.
        str("CHILD null_length case="), dec((unsigned)which), str(" spawned=1"), kv_hex("exit", code, 8),
            kv_dec("timed_out", timed_out), endl();
    }
}


// D188 candidate Ex context ABI: final machine word is a pointer, not a
// verified ULONG flags field. Compare NULL with readable, writable contexts;
// report bytes rather than treating any successful candidate as established.
typedef LONG(NTAPI *format_context_fn)(const WCHAR *,ULONG,BOOLEAN,BOOLEAN,BOOLEAN,va_list *,WCHAR *,ULONG,ULONG *,ULONG_PTR);
static void next_ex_fault(const ULONG_PTR *context) {
    HMODULE owner=NULL;
    if(g_fault_pc)GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS|GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        (PCWSTR)g_fault_pc,&owner);
    label("NEXT_EX_FAULT","candidate ABI");kv_hex("exception",g_exception,8);
    kv_hex("pc_rva",owner?g_fault_pc-(ULONG_PTR)owner:g_fault_pc,16);
    kv_hex("access",g_fault_access,16);kv_hex("target",g_fault_target,16);
    ULONG_PTR base=(ULONG_PTR)context;
    kv_dec("target_in_context",g_fault_target>=base&&g_fault_target-base<128*sizeof(ULONG_PTR));
    base=(ULONG_PTR)g_buf;
    kv_dec("target_in_output",g_fault_target>=base&&g_fault_target-base<sizeof g_buf);endl();
    if(owner)module_path("NEXT_EX_fault_owner",owner);
}
static void next_ex_contexts(void) {
    static ULONG_PTR context[128];
    ULONG_PTR args[]={(ULONG_PTR)L"one",42};
    for(unsigned init=0;init<3;init++)
        for(unsigned array=0;array<2;array++) {
            memset(context,0,sizeof context);g_fault_pc=g_fault_access=g_fault_target=0;
            if(init==2)context[0]=sizeof context;
            ULONG_PTR *slots=args;ULONG ret=12345;LONG status=0x7fffffff;fill();g_exception=0;
            __try {status=((format_context_fn)(void *)FX)(L"x%1y %2!d!",0,0,0,(BOOLEAN)array,
                array?(va_list *)args:(va_list *)&slots,g_buf,BUF_UNITS*2,&ret,init?(ULONG_PTR)context:0);}
            __except(capture(GetExceptionInformation())) {}
            label("NEXT_EX_CONTEXT","D188 insert"),kv_dec("init",init),kv_dec("array",array);
            result(status,ret,BUF_UNITS*2);next_ex_fault(context);
            label("NEXT_EX_CONTEXT_BYTES","after"),kv_dec("init",init),kv_dec("array",array),str(" words=[");
            for(unsigned j=0;j<16;j++){if(j)ch(',');hex(context[j],16);}ch(']');endl();
        }
    // Isolate ignore-inserts/plain text from actual insert access.
    for(unsigned mode=0;mode<2;mode++) {
        memset(context,0,sizeof context);g_fault_pc=g_fault_access=g_fault_target=0;ULONG ret=12345;LONG status=0x7fffffff;fill();g_exception=0;
        __try {status=((format_context_fn)(void *)FX)(mode?L"plain":L"x%1y",7,(BOOLEAN)!mode,0,1,
            (va_list *)args,g_buf,BUF_UNITS*2,&ret,(ULONG_PTR)context);}
        __except(capture(GetExceptionInformation())) {}
        label("NEXT_EX_CONTEXT","plain/ignore"),kv_dec("mode",mode);result(status,ret,BUF_UNITS*2);next_ex_fault(context);
    }
    // Recheck truncation with a longer insert and with explicit precision.
    ULONG_PTR longer[]={(ULONG_PTR)L"abcdef"};
    sizes(L"x%1y",longer,22);sizes(L"x%1!.2s!y",longer,14);
}

static unsigned char sf_file[4096];
static unsigned sf_next;
static void sf16(unsigned p, unsigned v) {sf_file[p]=(unsigned char)v;sf_file[p+1]=(unsigned char)(v>>8);}
static void sf32(unsigned p, unsigned v) {sf16(p,v);sf16(p+2,v>>16);}
static unsigned sf_alloc(unsigned n) {unsigned p=sf_next;sf_next=(p+n+3)&~3u;return p;}
static unsigned sf_dir(unsigned ids) {unsigned p=sf_alloc(16+8*ids);sf16(p+14,ids);return p;}
static void sf_edge(unsigned d,unsigned i,unsigned id,unsigned child,int directory) {
    sf32(d+16+8*i,id);sf32(d+20+8*i,(child-0x200)|(directory?0x80000000u:0));
}
/* A block of sixteen strings; NULL entries are empty. */
static unsigned sf_block(const WCHAR *const s[16]) {
    unsigned n=0;
    for(unsigned k=0;k<16;k++){unsigned l=0;if(s[k])while(s[k][l])l++;n+=2+2*l;}
    unsigned e=sf_alloc(16),p=sf_alloc(n),at=p;
    for(unsigned k=0;k<16;k++){
        unsigned l=0;if(s[k])while(s[k][l])l++;
        sf16(at,l);for(unsigned j=0;j<l;j++)sf16(at+2+2*j,s[k][j]);at+=2+2*l;
    }
    sf32(e,0x1000+p-0x200);sf32(e+4,n);sf32(e+8,1200);
    unsigned lang=sf_dir(1);sf_edge(lang,0,0x409,e,0);return lang;
}
static void sf_make(void) {
    for(unsigned i=0;i<sizeof sf_file;i++)sf_file[i]=0;
    sf16(0,0x5a4d);sf32(0x3c,0x80);sf32(0x80,0x4550);
    sf16(0x84,0x8664);sf16(0x86,1);sf16(0x94,240);sf16(0x96,0x2023);
    unsigned o=0x98;
    sf16(o,0x20b);sf32(o+8,0xe00);
    sf32(o+24,0);sf32(o+28,0x00000005); /* ImageBase 0x500000000 */
    sf32(o+32,4096);sf32(o+36,512);sf16(o+40,6);sf16(o+48,6);
    sf32(o+56,8192);sf32(o+60,512);sf16(o+68,3);
    sf32(o+72,0x100000);sf32(o+80,0x1000);sf32(o+88,0x100000);sf32(o+96,0x1000);sf32(o+108,16);
    unsigned sec=o+240;sf_file[sec]='.';sf_file[sec+1]='r';sf_file[sec+2]='s';sf_file[sec+3]='r';sf_file[sec+4]='c';
    sf32(sec+8,0xe00);sf32(sec+12,0x1000);sf32(sec+16,0xe00);sf32(sec+20,0x200);sf32(sec+36,0x40000040);
    sf_next=0x200;
    unsigned root=sf_dir(2),names=sf_dir(2);
    sf_edge(root,0,6,names,1);
    static const WCHAR *const first[16]={0,L"Hello",0,L"World!"};
    static const WCHAR *const second[16]={0,L"seventeen"};
    sf_edge(names,0,1,sf_block(first),1);sf_edge(names,1,2,sf_block(second),1);

    // RT_MESSAGETABLE11/name1/lang0409. Two IDs: Unicode42, ANSI43.
    unsigned mt_names=sf_dir(1),mt_lang=sf_dir(1),entry=sf_alloc(16),data=sf_alloc(64);
    sf_edge(root,1,11,mt_names,1);sf_edge(mt_names,0,1,mt_lang,1);sf_edge(mt_lang,0,0x409,entry,0);
    sf32(data,1);sf32(data+4,42);sf32(data+8,43);sf32(data+12,16);
    static const WCHAR message[]=L"probe message";
    unsigned unicode_len=(unsigned)sizeof message+4;
    sf16(data+16,unicode_len);sf16(data+18,1);
    for(unsigned j=0;j<sizeof message/sizeof message[0];j++)sf16(data+20+2*j,message[j]);
    unsigned ansi=data+16+unicode_len;sf16(ansi,12);sf16(ansi+2,0);
    static const char a[]="ansi";for(unsigned j=0;j<sizeof a;j++)sf_file[ansi+4+j]=(unsigned char)a[j];
    sf32(entry,0x1000+data-0x200);sf32(entry+4,unicode_len+28);sf32(entry+8,1200);
    sf32(o+112+16,0x1000);sf32(o+112+20,sf_next-0x200);
}
static int sf_write(const WCHAR *path) {
    sf_make();DWORD n=0;HANDLE f=CreateFileW(path,GENERIC_WRITE,0,0,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,0);
    if(f==INVALID_HANDLE_VALUE)return 0;
    int ok=WriteFile(f,sf_file,sizeof sf_file,&n,0)&&n==sizeof sf_file;CloseHandle(f);return ok;
}


typedef LONG(NTAPI *find_message_fn)(PVOID,ULONG,ULONG,ULONG,PVOID *);
typedef LONG(NTAPI *load_string_fn)(PVOID,ULONG,PCWSTR,ULONG,PCWSTR *,PUSHORT,PWSTR,PULONG);
static int next_readable(const void *p,SIZE_T n) {
    MEMORY_BASIC_INFORMATION m;
    if(!p || !VirtualQuery(p,&m,sizeof m) || m.State!=MEM_COMMIT || (m.Protect&(PAGE_NOACCESS|PAGE_GUARD)))return 0;
    ULONG_PTR start=(ULONG_PTR)p,end=(ULONG_PTR)m.BaseAddress+m.RegionSize;
    return start<=end && n<=end-start;
}
static void next_resources(HMODULE ntdll) {
    static const WCHAR path[]=L"task21-observation-fixture.dll";
    int wrote=sf_write(path);HMODULE m=wrote?LoadLibraryW(path):NULL;
    label("NEXT_FIXTURE","strings/messages"),kv_dec("wrote",wrote),kv_dec("loaded",m!=NULL);
    kv_dec("error",m?0:GetLastError()),endl();
    if(!m)return;
    find_message_fn find=(find_message_fn)(void *)GetProcAddress(ntdll,"RtlFindMessage");
    load_string_fn load=(load_string_fn)(void *)GetProcAddress(ntdll,"RtlLoadString");
    label("NEXT_RESOURCE_EXPORTS","candidate signatures"),kv_dec("find",find!=NULL),kv_dec("load",load!=NULL),endl();
    static const ULONG ids[]={42,43,44};static const ULONG languages[]={0x409,0,0x407};
    if(find)for(unsigned lang=0;lang<3;lang++)for(unsigned id=0;id<3;id++) {
        PVOID entry=NULL;LONG status=0x7fffffff;g_exception=0;
        __try {status=find(m,11,languages[lang],ids[id],&entry);}
        __except(capture(GetExceptionInformation())) {}
        label("NEXT_FIND_MESSAGE","fixture"),kv_dec("id",ids[id]),kv_hex("language",languages[lang],4);
        kv_hex("status",(ULONG)status,8),kv_hex("exception",g_exception,8),kv_dec("pointer",entry!=NULL);
        if(status==0 && next_readable(entry,4)) {
            __try {
                const unsigned char *e=(const unsigned char *)entry;unsigned len=e[0]|((unsigned)e[1]<<8);
                kv_dec("entry_length",len),kv_dec("entry_flags",e[2]|((unsigned)e[3]<<8));
                if(len<=64&&next_readable(entry,len)){str(" bytes=");for(unsigned j=0;j<len;j++)hex(e[j],2);}
            } __except(capture(GetExceptionInformation())) {kv_hex("read_exception",g_exception,8);}
        }
        endl();
    }
    if(find) {
        LONG st=0x7fffffff;g_exception=0;
        __try {st=find(m,11,0x409,42,NULL);}__except(capture(GetExceptionInformation())) {}
        label("NEXT_FIND_MESSAGE","NULL out"),kv_hex("status",(ULONG)st,8),kv_hex("exception",g_exception,8),endl();
        PVOID entry=NULL;g_exception=0;st=0x7fffffff;
        __try {st=find(m,99,0x409,42,&entry);}__except(capture(GetExceptionInformation())) {}
        label("NEXT_FIND_MESSAGE","missing type"),kv_hex("status",(ULONG)st,8),kv_hex("exception",g_exception,8),endl();
    }
    static const ULONG strings[]={1,3,17,2,40};
    if(load)for(unsigned i=0;i<sizeof strings/sizeof strings[0];i++)for(unsigned variant=0;variant<5;variant++) {
        // The length/output-width ABI is a candidate too. Give each output
        // a separate aligned static cell with guards, not a two-byte local
        // that a possible ULONG write could overwrite on the stack.
        static ULONG_PTR pointer_cell[64],length_cell[4];
        memset(pointer_cell,0,sizeof pointer_cell);memset(length_cell,0x55,sizeof length_cell);
        PCWSTR text=NULL;USHORT len=0x5555;ULONG langlen=16;WCHAR lang[16];
        for(unsigned j=0;j<16;j++)lang[j]=FILL;
        LONG st=0x7fffffff;g_exception=0;
        __try {st=load(m,strings[i],variant==2?L"en-US":NULL,variant==3?1:0,(PCWSTR *)pointer_cell,
            variant==1?NULL:(PUSHORT)length_cell,variant==4?lang:NULL,variant==4?&langlen:NULL);}
        __except(capture(GetExceptionInformation())) {}
        memcpy(&text,pointer_cell,sizeof text);memcpy(&len,length_cell,sizeof len);
        label("NEXT_LOAD_STRING","fixture candidate"),kv_dec("id",strings[i]),kv_dec("variant",variant);
        kv_hex("status",(ULONG)st,8),kv_hex("exception",g_exception,8),kv_dec("length",len),kv_dec("pointer",text!=NULL);
        if(st==0 && len<=64 && next_readable(text,2*(SIZE_T)len)) {
            __try {wraw("raw",text,len);}__except(capture(GetExceptionInformation())) {kv_hex("read_exception",g_exception,8);}
        }
        kv_dec("language_length",langlen),wraw("language_raw",lang,16);
        str(" length_cell=[");for(unsigned j=0;j<4;j++){if(j)ch(',');hex(length_cell[j],16);}ch(']');
        str(" pointer_cell=[");for(unsigned j=0;j<4;j++){if(j)ch(',');hex(pointer_cell[j],16);}ch(']');endl();
    }
    FreeLibrary(m);DeleteFileW(path);
}

void probe_entry(void) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    int child = child_case();
    HMODULE n = GetModuleHandleW(L"ntdll.dll");
    F = (format_fn)(void *)GetProcAddress(n, "RtlFormatMessage");
    FX = (format_ex_fn)(void *)GetProcAddress(n, "RtlFormatMessageEx");
    if (child >= 0) {
        if (child >= NULL_CASES || !F || !FX) ExitProcess(0xBAD);
        null_length(child);
        ExitProcess(0);
    }
    str("INFO format=1 probe=task21_rtlmessage"), endl();
    module_path("ntdll", n);
    // Original export-presence observation; D188 adds candidate fixture calls
    // after all original groups, without treating export presence as behavior.
    str("EXPORTS"), kv_dec("RtlFormatMessage", F != NULL), kv_dec("RtlFormatMessageEx", FX != NULL),
        kv_dec("RtlLoadString", GetProcAddress(n, "RtlLoadString") != NULL), endl();
    if (!F || !FX) {
        str("END reason=export_missing"), endl();
        ExitProcess(3);
    }
    oracle_cases();
    windows_cases();
    star_cases();
    ULONG_PTR a[] = {(ULONG_PTR)L"one"};
    sizes(L"abcdef", a, 16);
    sizes(L"x%1y", a, 14);
    wrap_sweep();
    spawn_null_cases();
    next_ex_contexts();
    next_resources(n);
    str("END"), endl();
    ExitProcess(0);
}
