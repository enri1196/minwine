// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function -Wno-format
//
// The nineteenth round of m11_crt_state_probe (D1464): what is left of msvcrt's typed rework
// after run C34. Where the characters of tmpnam's names come from, scans whose field is
// full, setlocale of code pages there are not, scanf_s from the standard input, the default
// of the twins of ucrtbase, which float functions a 32-bit msvcrt has, and what
// GetFileAttributesW says of names that _tempnam asks for. It judges nothing and prints no
// address, process number or path of the machine.
#define LAST_ENTRY18 the_entry_before
#include "m11_crt_state_probe18.c"

__declspec(dllimport) DWORD __stdcall GetFileAttributesW(const WCHAR *);

/// Whether the name is its letter, the process's number in base 32 and a point.
static void from_the_process(void) {
    F(char *, tmpnam, (char *));
    const char *name = tmpnam(0), *last = name;
    for (; *name; name++)
        if (*name == '\\')
            last = name + 1;
    char digits[8];
    int n = 0;
    for (DWORD pid = GetCurrentProcessId(); pid || !n; pid /= 32)
        digits[n++] = "0123456789abcdefghijklmnopqrstuv"[pid % 32];
    int same = 1, i = 1;
    for (; n--; i++)
        same &= last[i] == digits[n];
    say(dll), say(" tmpnam has the process's number in base 32: "), say(same && last[i] == '.' ? "yes\n" : "no\n");
}

static void full_fields(void) {
    static const char *const formats[] = {"%*2d%hn", "%*2d%n", "%*2d %n", "%*2s%hn", "%*2[0-9]%hn", "%*2f%hn", "%*2x%hn", "%*2p%hn", "%*2c%hn", "%*3c%hn", "%*3c%n", "%*3c %n",
        "%*2d%*d%hn", "%*2d%*c%hn", "%*1d%*1d%hn", "%*i%*0d%hn"};
    static const char *const ins[] = {"12", "123", "12 ", "1"};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++)
        for (int k = 0; k < 4; k++) {
            fill(b, 8), seed();
            int r = scan(ins[k], formats[i], b, 0);
            say(dll), say(" scan "), say(formats[i]), say(" of \""), say(ins[k]), say("\" = "), number(r), say(b[0] == '#' ? " nothing\n" : " a count\n");
        }
}

static void pages_there_are_not(void) {
    F(const char *, setlocale, (int, const char *));
    static const char longer[] = "English_United States.1252                                                                                                            ";
    static const char *const names[] = {".437", ".99999", ".437", ".99999", ".99999", "English.99999", ".437", "Klingon", ".437", ".ACP", ".ACP", ".1252", ".OCP", ".437", ".65001",
        ".437", ".1200", ".x", longer, longer, "English_United States.1252", "C", ".437", "English_United States", "English", "american", "american", "en-US", "en-US", "ENGLISH", "english"};
    setlocale(0, "C");
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        seed();
        const char *r = setlocale(0, names[i]);
        say(dll), say(" setlocale "), say(names[i] == longer ? "a long name" : names[i]), say(" = "), say(r ? r : "NULL"), left();
    }
    setlocale(0, "C");
}

static void from_the_input(void) {
    F(void *, fopen, (const char *, const char *));
    F(void *, freopen, (const char *, const char *, void *));
    F(int, fclose, (void *));
    F(int, fputs, (const char *, void *));
    F(int, feof, (void *));
    F(int, scanf, (const char *, ...));
    F(int, scanf_s, (const char *, ...));
    F(int, _scanf_s_l, (const char *, void *, ...));
    F(int, wscanf_s, (const WCHAR *, ...));
    F(int, fscanf_s, (void *, const char *, ...));
    F(char *, __iob_func, (void));
    static const char file[] = "m11_state19.tmp";
    static const WCHAR wide[] = {'%', 'd', 0};
    char *in = __iob_func();
    for (int how = 0; how < 6; how++) {
        void *f = fopen(file, "w");
        fputs("12 34 56", f), fclose(f);
        if (freopen(file, "r", in) != in) {
            say("freopen failed\n");
            break;
        }
        int a = -1, c = -1, r = 0;
        seed();
        r = how == 0 ? scanf_s("%d", &a) : how == 1 ? _scanf_s_l("%d", 0, &a) : how == 2 ? wscanf_s(wide, &a) : how == 3 ? fscanf_s(in, "%d", &a) : how == 4 ? scanf("%d", &a) :
            scanf_s("%d %d", &a, &c);
        say(dll), say(" from the standard input "), number(how), say(" = "), number(r), put(' '), number(a), put(' '), number(c), say(feof(in) ? " at the end" : ""), left();
        a = -1, seed(), r = scanf_s("%d", &a);
        say("  then scanf_s = "), number(r), put(' '), number(a), left();
        a = -1, seed(), r = scanf("%d", &a);
        say("  then scanf = "), number(r), put(' '), number(a), left();
    }
    freopen("NUL", "r", in);
    DeleteFileA(file);
}

static void twins(void) {
    F(void *, _o__get_terminate, (void));
    F(void *, _o_set_terminate, (void *));
    void *twin = _o__get_terminate();
    say(dll), say(" _o__get_terminate at the start: "), say(!twin ? "NULL" : twin == find("abort") ? "abort" : twin == find("_o_abort") ? "_o_abort" : twin == find("terminate") ? "terminate" : "another");
    void *was = _o_set_terminate(0);
    say(", _o_set_terminate(NULL) was "), say(was == twin ? "the same" : "another"), say(", then "), say(_o__get_terminate() == twin ? "the same\n" : "another\n");
}

static void there(void) {
    static const char *const names[] = {"sinf", "cosf", "tanf", "asinf", "acosf", "atanf", "atan2f", "sinhf", "coshf", "tanhf", "sqrtf", "floorf", "ceilf", "powf", "expf", "logf", "log10f",
        "fmodf", "modff", "fabsf", "_hypotf", "_copysignf", "_chgsignf", "_logbf", "_nextafterf", "_finitef", "_isnanf", "_fpclassf"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        say(dll), say(find(names[i]) ? " has " : " has no "), say(names[i]), say("\n");
}

static void attributes(void) {
    static const char *const names[] = {"", " ", "  ", ".", " .", "\"", "\"\"", "C:\\Windows\\a:b1", "C:\\Windows\\a:b:c", "C:\\Windows:b", "C:\\Windows\\*", "C:\\Windows\\a?", "C:\\Windows\\a|b",
        "C:\\Windows\\a<b", "C:\\Windows\\ ", "C:\\Windows\\a\\b", "C:\\Windows;C:\\", "q:", "1:\\a", "C:\\Windows\\System32\\kernel32.dll\\a", "C:\\Windows\\System32\\kernel32.dll\\", "\\\\.\\none",
        "NUL", "NUL:", "C:\\Windows\\NUL", "/", "//", "\\\\", "\\\\a", "\\\\a\\", "::", ":", "C:", "C:x", "a:"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        int n = 0;
        for (; (w[n] = (unsigned char)names[i][n]); n++)
            ;
        // Not whether this machine has a drive or a server of the name.
        SetLastError(77);
        DWORD r = GetFileAttributesW(w), e = GetLastError();
        say("GetFileAttributesW "), say(names[i]), say(" = "), say(r == 0xffffffff ? "nothing" : r & 0x10 ? "a folder" : r & 0x40 ? "a device" : "a file"), put(' '), number(e), say("\n");
    }
}

void entry(void) {
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    for (int i = 0; i < 2; i++) {
        use(dlls[i]);
        from_the_process();
        full_fields();
        if (legacy)
            pages_there_are_not(), from_the_input(), there();
        else
            twins();
    }
    attributes();
    ExitProcess(0);
}
