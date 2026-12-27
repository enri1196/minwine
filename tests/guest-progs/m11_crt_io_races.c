// level: kernel32-only
// cflags: -fno-builtin
//
// One descriptor and one stream used by several threads at once (D1463). Each
// part runs with ucrtbase.dll and with msvcrt.dll, loaded by name. Checked by the
// program itself (D49): each line is `label yes|no`, and the exit code is the
// number of `no` lines. With two arguments, a DLL and a part, only that part runs.
//
//   write     two threads write long texts through one descriptor in text mode
//   length    the length and the end of a file are asked for while it is written
//   read      two threads read a text file through one descriptor
//   setmode   the mode of a descriptor that another thread seeks
//   close     two threads close one descriptor; a handle of somebody else stays
//   unlock    a stream closed under _lock_file is unlocked for its next user
//   order     fopen under _lock_file while another thread reopens that stream
//   reopen    a stream is written while another thread reopens it

typedef unsigned long DWORD;
typedef __SIZE_TYPE__ size_t;
typedef void *HANDLE;
typedef void FILE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) DWORD __stdcall GetTickCount(void);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) DWORD __stdcall GetTempPathA(DWORD, char *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);

#define O_RDONLY 0
#define O_RDWR 2
#define O_CREAT 0x100
#define O_TRUNC 0x200
#define O_TEXT 0x4000
#define O_BINARY 0x8000
/// How long a part runs, in milliseconds.
#define SPAN 400
/// The letters of one text, a line feed after each 49.
#define TEXT 5000

static int(__cdecl *open_)(const char *, int, ...);
static int(__cdecl *close_)(int);
static int(__cdecl *write_)(int, const void *, unsigned);
static int(__cdecl *read_)(int, void *, unsigned);
static long(__cdecl *lseek_)(int, long, int);
static long(__cdecl *filelength)(int);
static int(__cdecl *eof_)(int);
static int(__cdecl *setmode)(int, int);
static FILE *(__cdecl *fopen_)(const char *, const char *);
static FILE *(__cdecl *freopen_)(const char *, const char *, FILE *);
static int(__cdecl *fclose_)(FILE *);
static int(__cdecl *fputs_)(const char *, FILE *);
static void(__cdecl *lock_file)(FILE *);
static void(__cdecl *unlock_file)(FILE *);

static int failures;
static char path[300], other_path[300];

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void check(const char *dll, const char *label, int ok) {
    out(dll);
    out(" ");
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}

static int same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void in_temp(char *to, const char *name) {
    DWORD n = GetTempPathA(260, to);
    while ((to[n++] = *name++))
        ;
}

static volatile long stop;

static HANDLE run(DWORD(__stdcall *f)(void *), void *arg) { return CreateThread(0, 0, f, arg, 0, 0); }

/// Whether the thread ended within five seconds.
static int join(HANDLE thread) {
    int ended = WaitForSingleObject(thread, 5000) == 0;
    CloseHandle(thread);
    return ended;
}

static void __cdecl quiet(const void *a, const void *b, const void *c, unsigned d, __UINTPTR_TYPE__ e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
}

// --------------------------------------------------------------- descriptors

static int fd;
static char texts[2][TEXT];

static void make_texts(void) {
    for (int t = 0; t < 2; t++)
        for (int i = 0; i < TEXT; i++)
            texts[t][i] = i % 50 == 49 ? '\n' : (char)('a' + t);
}

static DWORD __stdcall writes_b(void *arg) {
    (void)arg;
    for (int i = 0; i < 60; i++)
        write_(fd, texts[1], TEXT);
    return 0;
}

/// The file is `count` whole texts, one after the other, each line ended by a
/// carriage return and a line feed. It is read as it is: a text of the
/// descriptor's own mode comes in shorter pieces.
static int whole_texts(int count) {
    static char data[TEXT + TEXT / 50];
    int f = open_(path, O_RDONLY | O_BINARY), ok = f >= 0, seen = 0;
    while (read_(f, data, sizeof data) == sizeof data) {
        for (unsigned i = 0; i < sizeof data; i++)
            ok &= data[i] == (i % 51 == 49 ? '\r' : i % 51 == 50 ? '\n' : data[0]);
        seen++;
    }
    close_(f);
    return ok && seen == count;
}

static int part_write(void) {
    fd = open_(path, O_RDWR | O_CREAT | O_TRUNC | O_TEXT, 0600);
    HANDLE other = run(writes_b, 0);
    for (int i = 0; i < 60; i++)
        write_(fd, texts[0], TEXT);
    int ok = join(other);
    close_(fd);
    return ok && whole_texts(120);
}

static DWORD __stdcall asks_length(void *arg) {
    (void)arg;
    while (!stop) {
        filelength(fd);
        eof_(fd);
    }
    return 0;
}

static int part_length(void) {
    int count = 0;
    stop = 0;
    fd = open_(path, O_RDWR | O_CREAT | O_TRUNC | O_TEXT, 0600);
    HANDLE other = run(asks_length, 0);
    for (; count < 400; count++)
        write_(fd, texts[count % 2], TEXT);
    // Somewhere before the end, where a position that is put back shows.
    lseek_(fd, 0, 0);
    for (int i = 0; i < 400; i++)
        write_(fd, texts[i % 2], TEXT);
    stop = 1;
    int ok = join(other);
    close_(fd);
    return ok && whole_texts(count);
}

static volatile long total, bad;

static DWORD __stdcall reads(void *arg) {
    char data[777];
    int n;
    (void)arg;
    while ((n = read_(fd, data, sizeof data)) > 0) {
        for (int i = 0; i < n; i++)
            if (data[i] == '\r')
                __sync_fetch_and_add(&bad, 1);
        __sync_fetch_and_add(&total, n);
    }
    return 0;
}

static int part_read(void) {
    // Many line ends, so that one is often cut by the end of what was read.
    static char lines[1000];
    for (int i = 0; i < 1000; i++)
        lines[i] = i % 3 == 2 ? '\n' : 'x';
    fd = open_(path, O_RDWR | O_CREAT | O_TRUNC | O_TEXT, 0600);
    for (int i = 0; i < 300; i++)
        write_(fd, lines, 999);
    // Three times, for the readers meet at a cut line end by chance.
    int ok = 1;
    for (int times = 0; times < 3; times++) {
        HANDLE readers[4];
        lseek_(fd, 0, 0);
        total = bad = 0;
        for (int i = 0; i < 4; i++)
            readers[i] = run(reads, 0);
        for (int i = 0; i < 4; i++)
            ok &= join(readers[i]);
        ok &= total == 300 * 999 && !bad;
    }
    close_(fd);
    return ok;
}

static DWORD __stdcall seeks(void *arg) {
    (void)arg;
    while (!stop)
        lseek_(fd, 0, 0);
    return 0;
}

static int part_setmode(void) {
    int ok = 1;
    stop = 0;
    fd = open_(path, O_RDWR | O_CREAT | O_TRUNC | O_TEXT, 0600);
    HANDLE seekers[3];
    for (int i = 0; i < 3; i++)
        seekers[i] = run(seeks, 0);
    DWORD start = GetTickCount();
    while (ok && GetTickCount() - start < 5 * SPAN) {
        ok &= setmode(fd, O_BINARY) == O_TEXT;
        ok &= setmode(fd, O_TEXT) == O_BINARY;
    }
    stop = 1;
    for (int i = 0; i < 3; i++)
        ok &= join(seekers[i]);
    close_(fd);
    return ok;
}

static volatile long round_, closed;

static DWORD __stdcall closes(void *arg) {
    long seen = 0;
    (void)arg;
    for (;;) {
        while (round_ == seen)
            if (stop)
                return 0;
        seen = round_;
        if (close_(fd) == 0)
            __sync_fetch_and_add(&closed, 1);
        __sync_fetch_and_add(&bad, 1);
    }
}

/// One of the two closes succeeds, and the event made in between is still there.
static int part_close(void) {
    int ok = 1;
    HANDLE a, b;
    stop = round_ = bad = 0;
    a = run(closes, 0), b = run(closes, 0);
    DWORD start = GetTickCount();
    for (int i = 1; ok && GetTickCount() - start < 4 * SPAN; i++) {
        HANDLE events[4];
        fd = open_(path, O_RDWR | O_CREAT | O_BINARY, 0600);
        closed = 0;
        __sync_synchronize();
        round_ = i;
        for (int k = 0; k < 4; k++)
            events[k] = CreateEventA(0, 0, 0, 0);
        while (bad != 2 * i)
            ;
        ok &= closed == 1;
        for (int k = 0; k < 4; k++)
            ok &= SetEvent(events[k]) && CloseHandle(events[k]);
    }
    stop = 1;
    return join(a) & join(b) & ok;
}

// --------------------------------------------------------------- streams

static FILE *shared;

/// Opens more streams than one, so that the slot closed last is among them.
static DWORD __stdcall opens(void *arg) {
    FILE *f[4];
    (void)arg;
    for (int i = 0; i < 4; i++) {
        f[i] = fopen_(other_path, "w");
        fputs_("text", f[i]);
    }
    for (int i = 0; i < 4; i++)
        fclose_(f[i]);
    return 0;
}

static int part_unlock(void) {
    FILE *f = fopen_(path, "w");
    lock_file(f);
    fclose_(f);
    unlock_file(f);
    return join(run(opens, 0));
}

static DWORD __stdcall reopens_once(void *arg) {
    (void)arg;
    freopen_(path, "w", shared);
    return 0;
}

static DWORD __stdcall opens_locked(void *arg) {
    lock_file(shared);
    SetEvent(arg);
    Sleep(100);
    fclose_(fopen_(other_path, "w"));
    unlock_file(shared);
    return 0;
}

static int part_order(void) {
    HANDLE locked = CreateEventA(0, 0, 0, 0);
    shared = fopen_(path, "w");
    HANDLE a = run(opens_locked, locked);
    WaitForSingleObject(locked, 0xFFFFFFFF);
    HANDLE b = run(reopens_once, 0);
    int ok = join(a) & join(b);
    CloseHandle(locked);
    if (ok)
        fclose_(shared);
    return ok;
}

static DWORD __stdcall reopens(void *arg) {
    (void)arg;
    while (!stop)
        freopen_(path, "a", shared);
    return 0;
}

static int part_reopen(void) {
    int ok = 1;
    stop = 0;
    shared = fopen_(path, "w");
    HANDLE other = run(reopens, 0);
    DWORD start = GetTickCount();
    while (ok && GetTickCount() - start < 4 * SPAN)
        ok &= fputs_("text", shared) >= 0;
    stop = 1;
    ok &= join(other);
    fclose_(shared);
    return ok;
}

static const struct {
    const char *name;
    int (*run)(void);
    /// Needs `_lock_file`.
    int locks;
} parts[] = {
    {"write", part_write},     {"length", part_length}, {"read", part_read},
    {"setmode", part_setmode}, {"close", part_close},   {"unlock", part_unlock, 1},
    {"reopen", part_reopen},   {"order", part_order, 1},
};

/// The next word of the command line.
static const char *word(char **line) {
    char *p = *line;
    while (*p == ' ')
        p++;
    char *start = p;
    while (*p && *p != ' ')
        p++;
    if (*p)
        *p++ = 0;
    *line = p;
    return start;
}

static void with(const char *dll, const char *only) {
    HANDLE h = LoadLibraryA(dll);
    int all = 1;
#define GET(name, export) all &= (name = (void *)GetProcAddress(h, export)) != 0
    GET(open_, "_open");
    GET(close_, "_close");
    GET(write_, "_write");
    GET(read_, "_read");
    GET(lseek_, "_lseek");
    GET(filelength, "_filelength");
    GET(eof_, "_eof");
    GET(setmode, "_setmode");
    GET(fopen_, "fopen");
    GET(freopen_, "freopen");
    GET(fclose_, "fclose");
    GET(fputs_, "fputs");
    int locks = 1;
    if (!GetProcAddress(h, "_lock_file"))
        locks = 0; // not in msvcrt.dll
    else {
        GET(lock_file, "_lock_file");
        GET(unlock_file, "_unlock_file");
    }
    if (!all) {
        check(dll, "has the functions", 0);
        return;
    }
    void *(__cdecl *set_handler)(void *) = (void *)GetProcAddress(h, "_set_invalid_parameter_handler");
    if (set_handler)
        set_handler(quiet);
    for (unsigned i = 0; i < sizeof parts / sizeof *parts; i++)
        if ((!*only || same(only, parts[i].name)) && (locks || !parts[i].locks))
            check(dll, parts[i].name, parts[i].run());
    DeleteFileA(path);
    DeleteFileA(other_path);
}

void entry(void) {
    char *line = GetCommandLineA();
    // The program's own name, in quotes or not.
    if (*line == '"')
        for (line++; *line && *line != '"'; line++)
            ;
    while (*line && *line != ' ')
        line++;
    const char *dll = word(&line), *only = word(&line);
    in_temp(path, "crtraces.txt");
    in_temp(other_path, "crtraces2.txt");
    make_texts();
    if (*dll) {
        with(dll, only);
    } else {
        with("ucrtbase.dll", "");
        with("msvcrt.dll", "");
    }
    out("done\n");
    ExitProcess((unsigned)failures);
}
