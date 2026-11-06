// D202: observation only, no expected values and no CRT linked into the probe.
#include <windows.h>
#include <winioctl.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <wchar.h>
#include <locale.h>
#include <io.h>
#include <fcntl.h>
#include <share.h>
#include <sys/stat.h>
#include <time.h>

_Static_assert(sizeof(wchar_t) == 2, "Windows UTF-16 wchar_t");
_Static_assert(sizeof(mbstate_t) == 8, "UCRT mbstate_t");
_Static_assert(sizeof(struct _stat64i32) == 48, "x64 stat64i32");
_Static_assert(offsetof(struct _stat64i32, st_size) == 20, "32-bit size");
_Static_assert(offsetof(struct _finddata64i32_t, name) == 36, "find name");

static void text(const char *s) {
    DWORD n = 0, w;
    while (s[n]) ++n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, n, &w, NULL);
}
static void number(unsigned long long v) {
    char b[24]; int n = 24; DWORD w;
    do { b[--n] = (char)('0' + v % 10); v /= 10; } while (v);
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), b + n, (DWORD)(24 - n), &w, NULL);
}
static void value(const char *k, long long v) {
    text(" "); text(k); text("=");
    if (v < 0) { text("-"); number(0ULL - (unsigned long long)v); }
    else number((unsigned long long)v);
}
static void hex(unsigned long long v, unsigned digits) {
    char b[17];
    for (unsigned i = 0; i < digits; ++i) {
        b[digits - i - 1] = "0123456789abcdef"[v & 15]; v >>= 4;
    }
    b[digits] = 0; text(b);
}
static void bytes(const char *k, const void *p, size_t n) {
    const unsigned char *b = (const unsigned char *)p;
    text(" "); text(k); text("=[");
    for (size_t i = 0; i < n; ++i) { if (i) text(" "); hex(b[i], 2); }
    text("]");
}
static void units(const char *k, const wchar_t *p, size_t n) {
    text(" "); text(k); text("=[");
    for (size_t i = 0; i < n; ++i) { if (i) text(" "); hex(p[i], 4); }
    text("]");
}
static size_t alen(const char *s, size_t bound) {
    size_t n = 0; while (n < bound && s[n]) ++n; return n;
}
static size_t wlen(const wchar_t *s, size_t bound) {
    size_t n = 0; while (n < bound && s[n]) ++n; return n;
}
static void fill(void *p, size_t n, unsigned char v) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (size_t i = 0; i < n; ++i) b[i] = v;
}

typedef void (__cdecl *handler_fn)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
#define API(type, name, args) typedef type (__cdecl *name##_fn) args; static name##_fn p_##name
API(int *, err, (void));
API(handler_fn, install, (handler_fn));
API(char *, locale, (int, const char *));
API(int, mkdir, (const char *));
API(int, chmod, (const wchar_t *, int));
API(wchar_t *, cwd, (wchar_t *, int));
API(void, release, (void *));
API(int, stat, (const wchar_t *, struct _stat64i32 *));
API(intptr_t, find, (const char *, struct _finddata64i32_t *));
API(int, findclose, (intptr_t));
API(int, open, (const char *, int, ...));
API(int, close, (int));
API(int, dup, (int));
API(FILE *, fsopen, (const char *, const char *, int));
API(int, fclose, (FILE *));
API(int, reopen, (FILE **, const char *, const char *, FILE *));
API(int, mbtowc, (wchar_t *, const char *, size_t));
API(int, wctomb, (char *, wchar_t));
API(int, mbstowcs_s, (size_t *, wchar_t *, size_t, const char *, size_t));
API(int, wcstombs_s, (size_t *, char *, size_t, const wchar_t *, size_t));
API(size_t, wcrtomb, (char *, wchar_t, mbstate_t *));
API(size_t, mbrtowc, (wchar_t *, const char *, size_t, mbstate_t *));
API(size_t, xfrm, (wchar_t *, const wchar_t *, size_t));
API(size_t, strftime, (char *, size_t, const char *, const struct tm *));

static int *crt_errno;
static DWORD exception;
static unsigned handler_calls;
static long long result;
static int capture(EXCEPTION_POINTERS *ep) {
    exception = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_EXECUTE_HANDLER;
}
static void __cdecl handler(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a; (void)b; (void)c; (void)d; (void)e; ++handler_calls;
}
static void begin(void) {
    *crt_errno = 0; handler_calls = 0; exception = 0; result = -777;
    SetLastError(0x1234);
}
static void observation(const char *label) {
    // Snapshot before any output helper can change LastError.
    DWORD error = GetLastError(); int err = *crt_errno;
    text(label); value("ret", result); text(" ret_bits=0x"); hex((unsigned long long)result, 16); value("errno", err);
    value("last_error", error); text(" exception=0x"); hex(exception, 8);
    value("invalid_calls", handler_calls);
}
// Both individual calls and complete groups recover through the locale probe's
// capture helper. A bad argument must not hide later cases in the same group.
#define OBS(label, expression) do { \
    begin(); \
    __try { expression; } __except(capture(GetExceptionInformation())) {} \
    observation(label); \
} while (0)
static void pointer(const char *k, const void *p) {
    text(" "); text(k); text("=0x"); hex((uintptr_t)p, 16);
}
static void skip(const char *label, const char *reason) {
    text(label); text(" skipped: "); text(reason); text("\n");
}
static int locale(const char *name) {
    char *r = NULL;
    OBS("SETLOCALE", r = p_locale(LC_ALL, name); result = (long long)(uintptr_t)r);
    text(" input=["); text(name); text("]");
    if (r) bytes("name_bytes", r, alen(r, 256));
    text("\n"); return r != NULL;
}
static HANDLE create(const wchar_t *name) {
    HANDLE h = INVALID_HANDLE_VALUE;
    OBS("SETUP CreateFileW", h = CreateFileW(name, GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_NEW,
        FILE_ATTRIBUTE_NORMAL, NULL); result = (long long)(intptr_t)h);
    text("\n"); return h;
}
static void close_handle(HANDLE h) {
    OBS("CLEANUP CloseHandle", result = CloseHandle(h)); text("\n");
}
static void delete_file(const wchar_t *name) {
    OBS("CLEANUP DeleteFileW", result = DeleteFileW(name)); text("\n");
}
static wchar_t cwd_buffer[32768];
static int work_ready;

static void directories(void) {
    OBS("A mkdir NULL", result = p_mkdir(NULL)); text("\n");
    OBS("A mkdir existing", result = p_mkdir(".")); text("\n");
    OBS("A mkdir missing_parent", result = p_mkdir("absent-parent\\child")); text("\n");
    static const int modes[] = {_S_IWRITE, 0444, 0777, -1};
    HANDLE h = create(L"chmod.bin");
    if (h != INVALID_HANDLE_VALUE) {
        close_handle(h);
        for (unsigned i = 0; i < sizeof modes / sizeof modes[0]; ++i) {
            OBS("SETUP readonly", result = SetFileAttributesW(L"chmod.bin", FILE_ATTRIBUTE_READONLY)); text("\n");
            OBS("A wchmod", result = p_chmod(L"chmod.bin", modes[i])); value("pmode", modes[i]); text("\n");
            DWORD attrs = INVALID_FILE_ATTRIBUTES;
            OBS("A GetFileAttributesW", attrs = GetFileAttributesW(L"chmod.bin"); result = attrs);
            value("pmode", modes[i]); value("readonly", attrs == INVALID_FILE_ATTRIBUTES ? -1 : (attrs & FILE_ATTRIBUTE_READONLY) != 0); text("\n");
        }
        OBS("CLEANUP attributes", result = SetFileAttributesW(L"chmod.bin", FILE_ATTRIBUTE_NORMAL)); text("\n");
        delete_file(L"chmod.bin");
    } else skip("A wchmod", "fixture creation failed");
    DWORD exact = 0;
    OBS("SETUP cwd required_units", result = exact = GetCurrentDirectoryW(0, NULL)); text("\n");
    int counts[3]; counts[0] = 1; counts[1] = 0; counts[2] = (int)exact;
    for (unsigned i = 0; i < 3; ++i) {
        if (i == 2 && (!exact || exact > 32768)) { skip("A wgetcwd exact", "cwd size unavailable"); continue; }
        fill(cwd_buffer, sizeof cwd_buffer, 0xa5); wchar_t *r = NULL;
        OBS("A wgetcwd buffer", r = p_cwd(cwd_buffer, counts[i]); result = (long long)(uintptr_t)r);
        value("maxlen", counts[i]); units("prefix", cwd_buffer, i == 2 ? exact : 4); text("\n");
    }
    for (unsigned i = 0; i < 2; ++i) {
        wchar_t *r = NULL; int count = i ? 0 : (int)exact;
        OBS("A wgetcwd NULL", r = p_cwd(NULL, count); result = (long long)(uintptr_t)r);
        value("maxlen", count);
        if (r) units("cwd", r, wlen(r, 32767) + 1);
        text("\n");
        if (r) { OBS("CLEANUP free cwd", p_release(r); result = 0); text("\n"); }
    }
}
static void large_stat(void) {
    struct _stat64i32 st; fill(&st, sizeof st, 0xa5);
    OBS("A wstat64i32 missing", result = p_stat(L"missing.bin", &st)); value("st_size", st.st_size); text("\n");
    HANDLE h = create(L"large.bin");
    if (h == INVALID_HANDLE_VALUE) { skip("A wstat64i32 large", "size (file creation failed)"); return; }
    DWORD returned = 0; BOOL sparse = FALSE, seek = FALSE, eof = FALSE;
    OBS("SETUP FSCTL_SET_SPARSE", result = sparse = DeviceIoControl(h, FSCTL_SET_SPARSE,
        NULL, 0, NULL, 0, &returned, NULL)); text("\n");
    if (sparse) {
        LARGE_INTEGER size; size.QuadPart = 3221225472LL;
        OBS("SETUP sparse seek 3GiB", result = seek = SetFilePointerEx(h, size, NULL, FILE_BEGIN)); text("\n");
        if (seek) { OBS("SETUP sparse SetEndOfFile", result = eof = SetEndOfFile(h)); text("\n"); }
        if (eof) {
            LARGE_INTEGER actual; actual.QuadPart = -1;
            OBS("SETUP GetFileSizeEx", result = GetFileSizeEx(h, &actual));
            value("size", actual.QuadPart); text("\n");
        }
    }
    close_handle(h);
    if (sparse && seek && eof) {
        fill(&st, sizeof st, 0xa5);
        OBS("A wstat64i32 3GiB", result = p_stat(L"large.bin", &st));
        value("st_size", st.st_size); bytes("stat_bytes", &st, sizeof st); text("\n");
    } else skip("A wstat64i32 large", "size (sparse setup unavailable; will not write 3 GiB)");
    delete_file(L"large.bin");
}
static void find_file(void) {
    static const wchar_t name[] = L"name-\x00e9-\x4e2d.bin";
    HANDLE h = create(name);
    if (h == INVALID_HANDLE_VALUE) { skip("A findfirst64i32", "Unicode fixture creation failed"); return; }
    // Fresh file: no explicit timestamps. A zero SetFileTime request is also
    // recorded, but means 'leave unchanged', not proof of absent timestamps.
    for (unsigned i = 0; i < 2; ++i) {
        FILETIME c, a, w, zero; fill(&zero, sizeof zero, 0);
        if (i) { OBS("SETUP SetFileTime zero-request", result = SetFileTime(h, &zero, &zero, &zero)); text("\n"); }
        fill(&c, sizeof c, 0xa5); fill(&a, sizeof a, 0xa5); fill(&w, sizeof w, 0xa5);
        OBS("A GetFileTime", result = GetFileTime(h, &c, &a, &w)); value("zero_request", i);
        bytes("creation", &c, sizeof c); bytes("access", &a, sizeof a); bytes("write", &w, sizeof w); text("\n");
        struct _finddata64i32_t fd; fill(&fd, sizeof fd, 0xa5); intptr_t found = -1;
        OBS("A findfirst64i32", found = p_find("name-*", &fd); result = (long long)found);
        value("zero_request", i);
        if (found != -1) {
            bytes("name_bytes", fd.name, alen(fd.name, sizeof fd.name));
            value("time_create", fd.time_create); value("time_access", fd.time_access); value("time_write", fd.time_write);
        }
        text("\n");
        if (found != -1) { OBS("CLEANUP findclose", result = p_findclose(found)); text("\n"); }
    }
    close_handle(h); delete_file(name);
}
static void descriptors(void) {
    int fd = -1, copy = -1;
    OBS("SETUP open", result = fd = p_open("descriptor.bin", _O_CREAT | _O_EXCL | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE)); text("\n");
    if (fd >= 0) {
        OBS("A dup valid", result = copy = p_dup(fd)); value("original", fd); text("\n");
        if (copy >= 0) { OBS("CLEANUP close duplicate", result = p_close(copy)); text("\n"); }
        OBS("CLEANUP close original", result = p_close(fd)); text("\n");
        delete_file(L"descriptor.bin");
    } else skip("A dup valid", "descriptor creation failed");
    OBS("A dup minus_one", result = p_dup(-1)); text("\n");
}
static void streams(void) {
    HANDLE h = create(L"share.bin");
    if (h == INVALID_HANDLE_VALUE) { skip("A fsopen", "fixture creation failed"); return; }
    close_handle(h);
    static const int shares[] = {_SH_DENYNO, _SH_DENYRW, _SH_DENYWR, _SH_DENYRD, _SH_SECURE};
    static const char *names[] = {"DENYNO", "DENYRW", "DENYWR", "DENYRD", "SECURE"};
    static const char *modes[] = {"rb", "r+b"};
    for (unsigned i = 0; i < 5; ++i) for (unsigned m = 0; m < 2; ++m) {
        FILE *f = NULL;
        OBS("A fsopen", f = p_fsopen("share.bin", modes[m], shares[i]); result = (long long)(uintptr_t)f);
        text(" share="); text(names[i]); text(" mode="); text(modes[m]); text("\n");
        if (f) {
            // Independent handles show the observable sharing effect, too.
            for (unsigned access = 0; access < 2; ++access) {
                HANDLE second = INVALID_HANDLE_VALUE;
                OBS("A fsopen second_CreateFileW", second = CreateFileW(L"share.bin", access ? GENERIC_WRITE : GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
                    result = (long long)(intptr_t)second);
                text(" share="); text(names[i]); text(" mode="); text(modes[m]); value("write", access); text("\n");
                if (second != INVALID_HANDLE_VALUE) close_handle(second);
            }
            OBS("CLEANUP fclose", result = p_fclose(f)); text("\n");
        }
    }
    FILE *bad = NULL;
    OBS("A fsopen unknown_flag", bad = p_fsopen("share.bin", "rb?", _SH_DENYNO); result = (long long)(uintptr_t)bad); text(" mode=rb?\n");
    if (bad) { OBS("CLEANUP fclose unknown", result = p_fclose(bad)); text("\n"); }
    FILE *f = NULL;
    OBS("SETUP freopen stream", f = p_fsopen("share.bin", "r+b", _SH_DENYNO); result = (long long)(uintptr_t)f); text("\n");
    if (f) {
        FILE *out = (FILE *)(uintptr_t)0x1234;
        OBS("A freopen_s NULL_path", result = p_reopen(&out, NULL, "rb", f));
        pointer("original", f); pointer("FILE_after", out); text(" mode=rb\n");
        // On error the original may have been closed. Never close that stale pointer.
        if (!exception && result == 0 && out) { OBS("CLEANUP fclose reopened", result = p_fclose(out)); text("\n"); }
    } else skip("A freopen_s", "stream creation failed");
    delete_file(L"share.bin");
}
static void group_a(void) {
    if (!work_ready) { skip("A", "working directory setup failed"); return; }
    if (!locale("C")) { skip("A", "C locale unavailable"); return; }
    directories(); large_stat(); find_file(); descriptors(); streams();
}

static const char utf8[] = "A\xc3\xa9\xf0\x9f\x98\x80" "B";
static const wchar_t utf16[] = {'A', 0x00e9, 0xd83d, 0xde00, 'B', 0};
static void basic_conversions(void) {
    wchar_t w[2]; char b[8];
    OBS("B mbtowc NULL_output ASCII", result = p_mbtowc(NULL, "A", 1)); text("\n");
    OBS("B mbtowc NULL_output U1F600", result = p_mbtowc(NULL, "\xf0\x9f\x98\x80", 4)); text("\n");
    fill(w, sizeof w, 0xa5);
    OBS("B mbtowc U1F600", result = p_mbtowc(w, "\xf0\x9f\x98\x80", 4)); units("output", w, 2); text("\n");
    OBS("B wctomb NULL_output ASCII", result = p_wctomb(NULL, L'A')); text("\n");
    OBS("B wctomb NULL_output high_surrogate", result = p_wctomb(NULL, 0xd83d)); text("\n");
    for (unsigned i = 0; i < 2; ++i) {
        fill(b, sizeof b, 0xa5);
        OBS("B wctomb U1F600_unit", result = p_wctomb(b, utf16[2 + i]));
        value("unit_index", i); units("input", utf16 + 2 + i, 1); bytes("output", b, sizeof b); text("\n");
    }
}
static void secure_conversions(void) {
    static const char *labels[] = {"NULL_zero", "NULL_nonzero", "zero_size", "too_small", "invalid_sequence", "TRUNCATE_pair_boundary", "TRUNCATE_accent_boundary", "full_capacity"};
    for (unsigned i = 0; i < 8; ++i) {
        wchar_t w[8]; char b[12]; size_t count = (size_t)-777;
        fill(w, sizeof w, 0xa5);
        wchar_t *dst = i < 2 ? NULL : w;
        size_t cap = i == 0 || i == 2 ? 0 : i == 4 || i == 7 ? 8 : i == 5 ? 3 : i == 6 ? 2 : 1;
        size_t limit = i == 5 || i == 6 ? (size_t)-1 : 32;
        OBS("B mbstowcs_s", result = p_mbstowcs_s(&count, dst, cap, i == 4 ? "\xff" : utf8, limit));
        text(" case="); text(labels[i]); value("count", (long long)count); value("capacity", (long long)cap);
        units("destination_all", w, 8); bytes("destination_bytes", w, sizeof w); text("\n");
        count = (size_t)-777; fill(b, sizeof b, 0xa5);
        char *bdst = i < 2 ? NULL : b;
        cap = i == 0 || i == 2 ? 0 : i == 4 || i == 7 ? 12 : i == 5 ? 6 : i == 6 ? 3 : 1;
        OBS("B wcstombs_s", result = p_wcstombs_s(&count, bdst, cap, i == 4 ? L"\xd800" : utf16, limit));
        text(" case="); text(labels[i]); value("count", (long long)count); value("capacity", (long long)cap);
        bytes("destination_all", b, sizeof b); text("\n");
    }
}
static void restartable(void) {
    mbstate_t state; char b[8]; wchar_t w[2];
    fill(&state, sizeof state, 0); fill(b, sizeof b, 0xa5);
    OBS("B wcrtomb lone_high_surrogate", result = (long long)p_wcrtomb(b, 0xd83d, &state));
    bytes("state", &state, sizeof state); bytes("output", b, sizeof b); text("\n");
    fill(&state, sizeof state, 0);
    for (unsigned i = 0; i < 2; ++i) {
        fill(w, sizeof w, 0xa5);
        OBS("B mbrtowc U1F600_split", result = (long long)p_mbrtowc(w, i ? "\x98\x80" : "\xf0\x9f", 2, &state));
        value("call", i + 1); bytes("state", &state, sizeof state); units("output", w, 2); text("\n");
    }
}
static void transform(void) {
    if (!locale("English_United States.1252")) { skip("B wcsxfrm", "explicit English-US locale unavailable"); return; }
    static const wchar_t *inputs[] = {L"apple", L"Banana", L"caf\x00e9"};
    for (unsigned i = 0; i < 3; ++i) {
        wchar_t w[256]; fill(w, sizeof w, 0xa5);
        OBS("B wcsxfrm", result = (long long)p_xfrm(w, inputs[i], 256));
        units("input", inputs[i], wlen(inputs[i], 32));
        // Include the terminator when it fits, and two guard units. The full
        // backing buffer is dumped on failure/insufficient capacity.
        size_t n = !exception && result >= 0 && result < 254 ? (size_t)result + 3 : 256;
        units("output", w, n); bytes("output_bytes", w, n * sizeof *w); text("\n");
    }
}
static void group_b(void) {
    if (locale("English_United States.utf8")) {
        basic_conversions(); secure_conversions(); restartable();
    } else skip("B UTF8 conversions", "explicit UTF-8 locale unavailable");
    transform();
}
static void group_c(void) {
    static const char *names[] = {"C", "English_United States.1252"};
    static const char *formats[] = {"%c", "%x", "%X"};
    struct tm t; fill(&t, sizeof t, 0);
    t.tm_year = 95; t.tm_mon = 2; t.tm_mday = 14;
    t.tm_hour = 12; t.tm_min = 41; t.tm_sec = 29;
    t.tm_wday = 2; t.tm_yday = 72; t.tm_isdst = 0;
    for (unsigned i = 0; i < 2; ++i) {
        if (!locale(names[i])) { skip("C strftime", "explicit locale unavailable"); continue; }
        for (unsigned f = 0; f < 3; ++f) {
            char out[256]; fill(out, sizeof out, 0xa5);
            OBS("C strftime", result = (long long)p_strftime(out, sizeof out, formats[f], &t));
            text(" locale=["); text(names[i]); text("] format="); text(formats[f]);
            if (!exception && result > 0 && result < (long long)sizeof out) {
                text(" output=[");
                DWORD written; WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), out, (DWORD)result, &written, NULL);
                text("]"); bytes("output_bytes_with_NUL", out, (size_t)result + 1);
            } else bytes("output_buffer", out, sizeof out);
            text("\n");
        }
    }
}
static void run_group(const char *name, void (*fn)(void)) {
    text("GROUP "); text(name); text("\n"); begin();
    __try { fn(); }
    __except(capture(GetExceptionInformation())) { observation("GROUP_EXCEPTION"); text(" group="); text(name); text("\n"); }
}
static int load_apis(HMODULE m) {
    int ok = 1;
#define LOAD(name, symbol) do { \
    p_##name = (name##_fn)(void *)GetProcAddress(m, symbol); \
    if (!p_##name) { text("MISSING export="); text(symbol); text("\n"); ok = 0; } \
} while (0)
    LOAD(err, "_errno"); LOAD(install, "_set_invalid_parameter_handler"); LOAD(locale, "setlocale");
    LOAD(mkdir, "_mkdir"); LOAD(chmod, "_wchmod"); LOAD(cwd, "_wgetcwd"); LOAD(release, "free");
    LOAD(stat, "_wstat64i32"); LOAD(find, "_findfirst64i32"); LOAD(findclose, "_findclose");
    LOAD(open, "_open"); LOAD(close, "_close"); LOAD(dup, "_dup"); LOAD(fsopen, "_fsopen");
    LOAD(fclose, "fclose"); LOAD(reopen, "freopen_s"); LOAD(mbtowc, "mbtowc"); LOAD(wctomb, "wctomb");
    LOAD(mbstowcs_s, "mbstowcs_s"); LOAD(wcstombs_s, "wcstombs_s");
    LOAD(wcrtomb, "wcrtomb"); LOAD(mbrtowc, "mbrtowc"); LOAD(xfrm, "wcsxfrm"); LOAD(strftime, "strftime");
#undef LOAD
    return ok;
}
static wchar_t old_directory[32768];
static void setup_work(void) {
    // Relative to the launch directory, including capture/ in the workflow.
    static const char *parents[] = {"target", "target\\m8b", "target\\m8b\\task18", "target\\m8b\\task18\\crt-probe"};
    DWORD count = GetCurrentDirectoryW(32768, old_directory);
    if (!count || count >= 32768) return;
    for (unsigned i = 0; i < 4; ++i) {
        OBS("SETUP directory", result = CreateDirectoryA(parents[i], NULL)); text("\n");
    }
    char path[96]; const char *prefix = "target\\m8b\\task18\\crt-probe\\run-";
    size_t n = 0; while (prefix[n]) { path[n] = prefix[n]; ++n; }
    DWORD pid = GetCurrentProcessId(); char digits[10]; unsigned d = 0;
    do { digits[d++] = (char)('0' + pid % 10); pid /= 10; } while (pid);
    while (d) path[n++] = digits[--d]; path[n] = 0;
    BOOL made = FALSE;
    OBS("SETUP unique_directory", result = made = CreateDirectoryA(path, NULL)); text("\n");
    if (made) { OBS("SETUP enter_directory", result = work_ready = SetCurrentDirectoryA(path)); text("\n"); }
}
void probe_entry(void) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    text("INFO format=1 crt-unverified observation-only no-expected-values\n");
    value("ACP", GetACP()); value("OEMCP", GetOEMCP()); value("file_apis_ANSI", AreFileApisANSI());
    text(" errno_initial=0 last_error_initial=4660 output_fill=a5 ret_unset=-777\n");
    HMODULE m = LoadLibraryW(L"ucrtbase.dll");
    if (!m || !load_apis(m)) {
        skip("A/B/C", "ucrtbase or required export unavailable"); text("END\n"); ExitProcess(0);
    }
    crt_errno = p_err(); handler_fn old = p_install(handler);
    run_group("SETUP", setup_work);
    run_group("A", group_a); run_group("B", group_b); run_group("C", group_c);
    if (work_ready) { OBS("CLEANUP restore_directory", result = SetCurrentDirectoryW(old_directory)); text("\n"); }
    p_install(old);
    text("END\n"); ExitProcess(0);
}
