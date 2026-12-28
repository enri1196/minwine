// level: kernel32-only
// cflags: -fno-builtin
//
// The eleventh round of m11_crt_state_probe (D1463): which units of three pages are letters,
// `_searchenv_s` for every size of the buffer, and which environment lists `_spawnve`
// takes. It judges nothing and prints no address.
#define ELEVENTH_ROUND
#include "m11_crt_state_probe10.c"

__declspec(dllimport) int __stdcall GetStringTypeW(DWORD, const WCHAR *, int, unsigned short *);

static int __cdecl system_letter(int c) {
    WCHAR one = (WCHAR)c;
    unsigned short type = 0;
    GetStringTypeW(1, &one, 1, &type);
    return type & 0x100;
}

static void runs_of(const char *what, Class f, int from, int to) {
    say(what), say(":");
    int first = -1;
    for (int c = from; c <= to; c++) {
        int in = c < to && f(c) != 0;
        if (in && first < 0)
            first = c;
        if (!in && first >= 0) {
            put(' '), unit((unsigned)first);
            if (c - 1 > first)
                put('-'), unit((unsigned)c - 1);
            first = -1;
        }
    }
    say("\n");
}

static void three_pages(void) {
    *(void **)&wide_type = GetProcAddress(module, "iswctype");
    mask = 0x100;
    runs_of("letters", masked, 0x300, 0x1000);
    runs_of("letters", masked, 0x2000, 0x3000);
    runs_of("letters", masked, 0xA000, 0xB000);
    runs_of("letters of GetStringTypeW", system_letter, 0x300, 0x1000);
    runs_of("letters of GetStringTypeW", system_letter, 0x2000, 0x3000);
    runs_of("letters of GetStringTypeW", system_letter, 0xA000, 0xB000);
    mask = 0x200;
    runs_of("defined", masked, 0x2000, 0x3000);
    runs_of("defined", masked, 0xA000, 0xB000);
    runs_of("defined", masked, 0xD000, 0xE000);
}

static char found[400];
static WCHAR found_wide[400];

/// Each answer of `_searchenv_s` and `_wsearchenv_s`, once for all the sizes that have it.
static void every_size(const char *what, const char *file, const WCHAR *wide_file, int end) {
    F(int, _searchenv_s, (const char *, const char *, char *, size_t));
    F(int, _wsearchenv_s, (const WCHAR *, const WCHAR *, WCHAR *, size_t));
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    for (int wide = 0; wide < 2; wide++) {
        long long before = -1;
        say(wide ? "_wsearchenv_s " : "_searchenv_s "), say(what), say("\n");
        for (int size = 0; size <= end; size++) {
            for (int i = 0; i < 400; i++)
                found[i] = '#', found_wide[i] = '#';
            seed();
            int r = wide ? _wsearchenv_s(wide_file, L"TENTH_PATH", found_wide, (size_t)size)
                         : _searchenv_s(file, "TENTH_PATH", found, (size_t)size);
            int first = wide ? found_wide[0] : found[0], second = wide ? found_wide[1] : found[1];
            // Only whether there is a text, a NUL or nothing.
            first = first == 0 ? 0 : first == '#' ? 1 : 2, second = second == '#' ? 1 : 2;
            long long now = r + 1000ll * *_errno() + 1000000ll * (long long)*__doserrno() + 1000000000ll * (calls != 0) +
                            10000000000ll * first + 100000000000ll * second;
            if (now != before) {
                say("  from the end "), number(size - end), say(" or size "), number(size < 12 ? size : -1), say(" = "), number(r);
                say(" ("), number(*_errno()), put(' '), number((long long)*__doserrno()), say(calls ? " handler) " : ") ");
                number(first), put(' '), number(second), say("\n");
            }
            before = now;
        }
    }
}

static int put_text(char *to, const char *s) {
    int n = 0;
    while ((to[n] = s[n]))
        n++;
    return n;
}

static void sizes_of_a_search(void) {
    F(int, _putenv, (const char *));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, remove, (const char *));
    char folder[300], line[900], path[320];
    GetTempPathA(sizeof folder, folder);
    int n = put_text(path, folder);
    int whole = n + put_text(path + n, "tenth.dat") + 1;
    void *made = fopen(path, "w");
    if (made)
        fclose(made);
    static const char *const before[] = {"", "C:\\none;", "C:\\none\\deep;C:\\;", ";;"};
    static const char *const behind[] = {"", ";C:\\none"};
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 2; j++) {
            int k = put_text(line, "TENTH_PATH=");
            k += put_text(line + k, before[i]);
            k += put_text(line + k, folder);
            put_text(line + k, behind[j]);
            _putenv(line);
            say("list "), number(i), put(' '), number(j), say("\n");
            every_size("of a file", "tenth.dat", L"tenth.dat", whole + 1);
            every_size("of no file", "none.dat", L"none.dat", whole + 1);
        }
    remove(path);
    made = fopen("eleventh.dat", "w");
    if (made)
        fclose(made);
    // The current directory comes first; its length is not said.
    say("in the current directory\n");
    for (int wide = 0; wide < 2; wide++) {
        F(int, _searchenv_s, (const char *, const char *, char *, size_t));
        F(int, _wsearchenv_s, (const WCHAR *, const WCHAR *, WCHAR *, size_t));
        for (int size = 1; size < 400; size += size < 4 ? 1 : 390) {
            found[0] = '#', found_wide[0] = '#';
            if (wide)
                ASK("_wsearchenv_s", _wsearchenv_s(L"eleventh.dat", L"TENTH_PATH", found_wide, (size_t)size));
            else
                ASK("_searchenv_s", _searchenv_s("eleventh.dat", "TENTH_PATH", found, (size_t)size));
            say("   starts with "), number((wide ? found_wide[0] : found[0]) == 0 ? 0 : (wide ? found_wide[0] : found[0]) == '#' ? 1 : 2), say("\n");
        }
    }
    remove("eleventh.dat");
}

static void spawn_with(const char *const *list) {
    F(intptr_t, _spawnve, (int, const char *, const char *const *, const char *const *));
    char self[512];
    GetModuleFileNameA(0, self, sizeof self);
    static const char *const args[] = {"arg0", "tenth-child", 0};
    ASK("_spawnve", (int)_spawnve(0, self, args, list));
}

// Each in a process of its own, as one that Windows does not take ends it.
static void with_the_system_root(void) {
    static const char *const list[] = {"SystemRoot=C:\\Windows", "TENTH=here", 0};
    spawn_with(list);
}
static void with_the_system_root_last(void) {
    static const char *const list[] = {"TENTH=here", "SystemRoot=C:\\Windows", 0};
    spawn_with(list);
}
static void with_an_empty_list(void) {
    static const char *const list[] = {0};
    spawn_with(list);
}
static void with_two(void) {
    static const char *const list[] = {"TENTH=here", "A=1", 0};
    spawn_with(list);
}
static void without_a_list(void) { spawn_with(0); }

#ifndef TWELFTH_ROUND
void entry(void) {
    be_the_child();
    static const PART parts[] = {three_pages,        sizes_of_a_search, with_the_system_root, with_the_system_root_last,
                                 with_an_empty_list, with_two,          without_a_list};
    in_children(parts, 7, 9);
}
#endif
