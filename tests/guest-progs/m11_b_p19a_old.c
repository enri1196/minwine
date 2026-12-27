// level: crt
//
// M11 (D1328): the rules msvcrt.dll keeps from the C runtimes before Visual
// Studio 2015, and what its streams and descriptors do with a closed stream, a
// long run of characters and a creator's open files. Each check names the rule;
// the program prints how many it made and those that failed (self-checking,
// tests/conformance/m11_b_p19a_old). "Learn" is what Microsoft documents,
// "Wine" what is known only from the pinned Wine, "ours" what is inferred.
#define MORE \
    X(int, sprintf, (char *, S, ...)) \
    X(int, _sprintf_s_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, swprintf, (wchar_t *, W, ...)) \
    X(int, _snprintf, (char *, size_t, S, ...)) \
    X(int, sscanf, (S, S, ...)) \
    X(int, fscanf, (F *, S, ...)) \
    X(int, fscanf_s, (F *, S, ...)) \
    X(int, fprintf, (F *, S, ...)) \
    X(int, fputc, (int, F *)) \
    X(int, fgetc, (F *)) \
    X(int, fputs, (S, F *)) \
    X(char *, fgets, (char *, int, F *)) \
    X(size_t, fread, (void *, size_t, size_t, F *)) \
    X(size_t, fwrite, (const void *, size_t, size_t, F *)) \
    X(int, _fileno, (F *)) \
    X(int, _fcloseall, (void)) \
    X(int, _flushall, (void)) \
    X(F *, tmpfile, (void)) \
    X(intptr_t, _get_osfhandle, (int)) \
    X(int, _write, (int, const void *, unsigned)) \
    X(int, _read, (int, void *, unsigned)) \
    X(int, _isatty, (int))
#include "m11_b_p19a.h"
#include <process.h>

static int checks, failures;
#define IS(got, want, rule) { \
        long long got_ = (got), want_ = (want); \
        checks++; \
        if (got_ != want_) failures++, printf("WRONG: %s: %lld, not %lld\n", rule, got_, want_); \
    }
#define SAME(got, want, rule) { \
        const char *got_ = (got); \
        checks++; \
        if (strcmp(got_, want)) failures++, printf("WRONG: %s: %s, not %s\n", rule, got_, want); \
    }

static char b[600];
#define TEXT_IS(want, rule, ...) { \
        FILL(b); \
        IS(p_sprintf(b, __VA_ARGS__), sizeof(want) - 1, rule); \
        SAME(b, want, rule); \
    }

static void output(void) {
    // Learn, "Format specification syntax: printf and wprintf functions": "If
    // the percent sign (%) is followed by a character that has no meaning as a
    // format field, the character is copied to stdout." Wine: the flags, the
    // width and the size before it are not, and it takes no argument.
    TEXT_IS("k|7", "%k", "%k|%d", 7);
    TEXT_IS("k|y|7", "%5k and %-05y", "%5k|%-05y|%d", 7);
    TEXT_IS("I0d|7", "%I0d", "%I0d|%d", 7);
    TEXT_IS("b|z|t|7", "%b, %z and %t", "%b|%z|%t|%d", 7);
    TEXT_IS("$d|7", "%1$d", "%1$d|%d", 7);
    TEXT_IS("a", "a format that ends in a specification", "a%");
    TEXT_IS("a", "a format that ends in a size", "a%5h");
    wchar_t w[16];
    IS(p_swprintf(w, L"%k|%d", 7), 3, "swprintf, %k");
    SAME(units(w, 4), "k|7\\0000", "swprintf, %k");
    // Learn, "printf_s": it "checks the format string for valid formatting
    // characters".
    IS(ERR(p__sprintf_s_l(b, 32, "%k", NULL, 7)), -1, "_sprintf_s_l, %k");
    SAME(errname(), "EINVAL", "_sprintf_s_l, %k");
    IS(b[0], 0, "_sprintf_s_l, %k: empty");
    // Learn, "Visual C++ change history 2003 - 2015": F and N were length
    // modifiers, as in %Fp and %Ns; "%hlhlhld would be treated as %d", but the
    // system's DLL has %hd (run 52106714478).
    TEXT_IS("ab|", "%Ns and %F", "%Ns|%F", "ab");
    TEXT_IS("4464", "%hlhlhld", "%hlhlhld", 70000);
    // Wine: %hhd is %hd.
    TEXT_IS("4464|1ff", "%hhd and %hhx", "%hhd|%hhx", 70000, 0x1ff);
    // The same page: the old algorithms "would generate only a limited number of
    // digits, then would fill the remaining decimal places with zero"; its
    // example is 2 to the 80. Before, %a had a precision of 6.
    TEXT_IS("1208925819614629200000000", "2 to the 80", "%.0f", 1208925819614629174706176.0);
    TEXT_IS("0.10000000000000001000", "%.20f of 0.1", "%.20f", 0.1);
    TEXT_IS("1.00000000000000010000e-001", "%.20e of 0.1", "%.20e", 0.1);
    TEXT_IS("0.10000000000000001", "%.25g of 0.1", "%.25g", 0.1);
    TEXT_IS("0x1.000000p+0", "%a", "%a", 1.0);
    // Wine: 0X before a pointer.
    IS(p_sprintf(b, "%#p", (void *)0x39), 2 + 2 * sizeof(void *), "%#p");
    SAME(b, sizeof(void *) == 8 ? "0X0000000000000039" : "0X00000039", "%#p");
}

static void input(void) {
    int i = 0x55555555;
    void *p = &i;
    // Wine: %hhd stores an int, and a pointer has no "0x".
    IS(p_sscanf("300", "%hhd", &i), 1, "sscanf, %hhd");
    IS(i, 300, "sscanf, %hhd");
    IS(p_sscanf("0x1f", "%px%x", &p, &i), 2, "sscanf, %p of 0x1f");
    IS((INT_PTR)p, 0, "sscanf, %p of 0x1f");
    IS(i, 0x1f, "sscanf, what %p leaves");
    IS(p_sscanf("001F", "%p", &p), 1, "sscanf, %p");
    IS((INT_PTR)p, 0x1f, "sscanf, %p");

    // A field is as long as the input has it.
    static char big[9000];
    memset(big, ' ', sizeof big);
    big[8999] = '7';
    spill("big", big, sizeof big);
    F *f = p_fopen("big", "rb");
    IS(p_fscanf(f, "%d", &i), 1, "fscanf, 8,999 blanks");
    IS(i, 7, "fscanf, 8,999 blanks");
    p_fclose(f);
    memset(big, '0', sizeof big);
    memcpy(big + 6000, "42x", 3);
    spill("big", big, sizeof big);
    f = p_fopen("big", "rb");
    IS(p_fscanf(f, "%d", &i), 1, "fscanf, 6,002 digits");
    IS(i, 42, "fscanf, 6,002 digits");
    IS(p_fgetc(f), 'x', "fscanf, 6,002 digits: the next character");
    p_fclose(f);
    // A text that does not fit is read as far as the buffer goes (run 52106714478).
    char small[8];
    f = p_fopen("big", "rb");
    IS(p_fscanf_s(f, "%s", small, 8u), 0, "fscanf_s, a small buffer");
    int n = 0;
    while (p_fgetc(f) != EOF) n++;
    IS(n, sizeof big - 8, "fscanf_s, a small buffer: what is left");
    p_fclose(f);
    DeleteFileA("big");
}

// fgets: Learn, "fgets, fgetws".
static void lines(void) {
    static char big[5000], line[5000];
    memset(big, 'a', sizeof big);
    big[4095] = '\n', big[4097] = 0, big[4100] = '\n';
    spill("lines", big, sizeof big);
    F *f = p_fopen("lines", "rb");
    IS(p_fgets(line, sizeof line, f) == line, 1, "fgets, a line that fills the buffer");
    IS(strlen(line), 4096, "fgets, a line that fills the buffer");
    FILL(line);
    IS(p_fgets(line, 1, f) == line, 1, "fgets, room for the terminator (ours)");
    IS(line[0], 0, "fgets, room for the terminator (ours)");
    FILL(line);
    IS(p_fgets(line, 3, f) == line, 1, "fgets, two characters");
    SAME(bytes(line, 4), "a\\00\\00#", "fgets, a zero is a character");
    IS(p_fgets(line, 100, f) == line, 1, "fgets, the rest of the line");
    SAME(line, "aa\n", "fgets, the rest of the line");
    IS(p_fgets(line, sizeof line, f) == line, 1, "fgets, no newline at the end");
    IS(strlen(line), 5000 - 4101, "fgets, no newline at the end");
    line[0] = 'k';
    IS(p_fgets(line, sizeof line, f) == NULL, 1, "fgets, the end");
    IS(line[0], 'k', "fgets, the end: the buffer is as it was");
    p_fclose(f);
    DeleteFileA("lines");
}

// A stream that fclose closed is one that is not open, whatever is done with it.
// C and Learn leave it undefined; that no call hangs or crashes is ours.
static void closed(void) {
    int base = p__flushall();
    F *f = p_fopen("file", "w+");
    IS(p_fputs("abc", f), 0, "fputs");
    IS(p_fclose(f), 0, "fclose");
    IS(p_fclose(f), EOF, "fclose again");
    IS(p_fputc('x', f), EOF, "fputc, closed");
    IS(p_fgetc(f), EOF, "fgetc, closed");
    IS(p_fwrite("x", 1, 1, f), 0, "fwrite, closed");
    IS(p_fread(b, 1, 1, f), 0, "fread, closed");
    IS(p_fgets(b, 8, f) == NULL, 1, "fgets, closed");
    IS(p_fprintf(f, "x") < 0, 1, "fprintf, closed");
    IS(p_fflush(f), 0, "fflush, closed");
    IS(p__flushall(), base, "closed streams are not open");
    IS(p_fclose(f), EOF, "fclose after that");
    IS(slurp("file", b, 9), 3, "the file");
    // Its place serves the next stream, and no more than one.
    F *all[40];
    for (int i = 0; i < 40; i++) all[i] = p_fopen("file", "r");
    int same = 0, opened = 0;
    for (int i = 0; i < 40; i++) {
        opened += all[i] && p_fgetc(all[i]) == 'a';
        for (int k = 0; k < i; k++) same += all[i] == all[k];
    }
    IS(opened, 40, "40 streams");
    IS(same, 0, "40 streams are different ones");
    IS(p__flushall(), base + 40, "40 open streams");
    for (int i = 0; i < 40; i += 2) p_fclose(all[i]);
    IS(p__fcloseall(), 20, "_fcloseall");
    // One that is opened again is the program's.
    f = p_fopen("file", "r");
    p_fclose(f);
    IS(p_freopen("file", "r", f) == f, 1, "freopen, closed");
    F *g = p_fopen("file", "r");
    IS(g != f, 1, "freopen, closed: no other stream's");
    IS(p_fgetc(f), 'a', "freopen, closed: open");
    p_fclose(g), p_fclose(f);
    // A temporary file's place, too.
    f = p_tmpfile();
    IS(f != NULL, 1, "tmpfile");
    p_fclose(f);
    IS(p_fputc('x', f), EOF, "fputc, a closed temporary file");
    DeleteFileA("file");
}

static int inherits(F *f) {
    DWORD flags = 9;
    GetHandleInformation((HANDLE)p__get_osfhandle(p__fileno(f)), &flags);
    return flags & HANDLE_FLAG_INHERIT;
}

// In the child: write the descriptor number to each descriptor given.
static int child(int argc, char **argv) {
    load();
    for (int i = 2; i < argc; i++) {
        int fd = atoi(argv[i]);
        char line[16];
        int n = sprintf(line, "fd %d\n", fd);
        if (p__write(fd, line, n) != n) return i;
    }
    return 0;
}

static int run(STARTUPINFOA *si, const char *arguments) {
    char exe[MAX_PATH], line[MAX_PATH + 40];
    PROCESS_INFORMATION pi;
    DWORD code = 1000;
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    sprintf(line, "\"%s\" child %s", exe, arguments);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, si, &pi)) return -1;
    WaitForSingleObject(pi.hProcess, 30000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    return (int)code;
}

static void inheritance(void) {
    // Learn, "fopen": N "specifies that the file isn't inherited by child
    // processes".
    F *f = p_fopen("file", "w");
    IS(inherits(f), HANDLE_FLAG_INHERIT, "fopen, w");
    p_fclose(f);
    f = p_fopen("file", "wN");
    IS(inherits(f), 0, "fopen, wN");
    p_fclose(f);
    f = p_fopen("file", "wbN");
    IS(inherits(f), 0, "fopen, wbN");
    p_fclose(f);

    // Learn, "_spawn, _wspawn functions": "Files that are open when a _spawn
    // call is made remain open in the new process". The creator here is
    // ucrtbase; that msvcrt.dll reads its table is known only from Wine.
    char exe[MAX_PATH], quoted[MAX_PATH + 2], number[8];
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    sprintf(quoted, "\"%s\"", exe);
    int text = _open("spawned", _O_CREAT | _O_TRUNC | _O_WRONLY | _O_TEXT, _S_IREAD | _S_IWRITE);
    sprintf(number, "%d", text);
    IS(_spawnl(_P_WAIT, exe, quoted, "child", number, NULL), 0, "a spawned child");
    _close(text);
    char want[32];
    sprintf(want, "fd %d\\0d\\0a", text);
    SAME(file("spawned"), want, "a spawned child writes text to the file");
    DeleteFileA("spawned");

    // The table by hand, with more descriptors than msvcrt starts with: 70 is
    // open and binary, 40 closed; and 2,100, more than there can be.
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE h = CreateFileA("table", GENERIC_WRITE, 7, &sa, CREATE_ALWAYS, 0, NULL);
    enum { COUNT = 2100 };
    static unsigned char table[4 + COUNT * (1 + sizeof(HANDLE))];
    HANDLE none = INVALID_HANDLE_VALUE;
    *(DWORD *)table = COUNT;
    for (int i = 0; i < COUNT; i++) {
        BOOL open = i == 70 || i == COUNT - 1;
        table[4 + i] = open ? 0x01 : 0; // FOPEN
        memcpy(table + 4 + COUNT + i * sizeof h, open ? &h : &none, sizeof h);
    }
    STARTUPINFOA si = {sizeof si};
    si.cbReserved2 = sizeof table, si.lpReserved2 = table;
    IS(run(&si, "70"), 0, "a child with descriptor 70");
    IS(run(&si, "70 40"), 3, "a child without descriptor 40");
    IS(run(&si, "2099"), 2, "a child without descriptor 2099");
    // Not a table: more descriptors than bytes. Windows ends such a child with
    // 0xC0000409 (run 52106714478); minwine's starts without descriptors.
    *(DWORD *)table = 0x7fffffff;
    printf("observe a child of no table: %d\n", run(&si, "70"));
    CloseHandle(h);
    SAME(file("table"), "fd 70\\0afd 70\\0a", "the children write to the file");
    DeleteFileA("table");
    DeleteFileA("file");
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) return child(argc, argv);
    if (!begin(L"old")) return end(1);
    output();
    input();
    lines();
    closed();
    inheritance();
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
