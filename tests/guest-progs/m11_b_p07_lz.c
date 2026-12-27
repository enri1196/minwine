// level: crt
//
// M11, D1304: kernel32's LZ functions, which Windows' lz32.dll takes from it.
// Learn says what they return; its rules checked here:
// - a compressed file is read expanded, any other as it is;
// - LZCopy tells the size of what it wrote; LZOpenFile finds "NAME.EX_" for
//   "NAME.EXE"; at most 16 compressed files are open;
// - GetExpandedName puts the character back that COMPRESS /R replaced.
// The compressed files are made here from the format's description (rtl::szdd):
// the program's own data, literals and references. Native run 52106714478 ran
// all of this; what it answers against Learn or D1304 says so (D1416).
#include "m11_b_p07.h"
#include <lzexpand.h>
#include <setjmp.h>

typedef INT(WINAPI *Init)(INT);
typedef void(WINAPI *Close)(INT);
typedef INT(WINAPI *Read)(INT, LPSTR, INT);
typedef LONG(WINAPI *Seek)(INT, LONG, INT);
typedef LONG(WINAPI *Copy)(INT, INT);
typedef INT(WINAPI *OpenA)(LPSTR, LPOFSTRUCT, WORD);
typedef INT(WINAPI *OpenW)(LPWSTR, LPOFSTRUCT, WORD);
typedef INT(WINAPI *NameA)(LPSTR, LPSTR);
typedef INT(WINAPI *NameW)(LPWSTR, LPWSTR);
typedef INT(WINAPI *Start)(void);

#define SIZE 9000
static unsigned char plain[SIZE], packed[2 * SIZE + 100], got[SIZE + 10];
static int packed_size;

// "SZDD" of `plain`: a reference to the byte 26 before where 18 bytes repeat.
static void pack(char last, unsigned size) {
    static const unsigned char head[] = {'S', 'Z', 'D', 'D', 0x88, 0xF0, 0x27, 0x33, 'A'};
    unsigned char *p = packed, *flags = NULL;
    int bit = 8;
    memcpy(p, head, 9);
    p += 9;
    *p++ = last;
    memcpy(p, &size, 4);
    p += 4;
    for (int i = 0; i < SIZE;) {
        if (bit == 8) flags = p++, *flags = 0, bit = 0;
        if (i >= 26 && i + 18 <= SIZE && !memcmp(plain + i, plain + i - 26, 18)) {
            int from = (i - 26 + 4080) & 4095;
            *p++ = from;
            *p++ = (from >> 4 & 0xF0) | 15;
            i += 18;
        } else {
            *flags |= 1 << bit;
            *p++ = plain[i++];
        }
        bit++;
    }
    packed_size = p - packed;
}

static INT file(const wchar_t *name, DWORD access, DWORD how) {
    return (INT)(INT_PTR)CreateFileW(name, access, 7, NULL, how, 0, NULL);
}

static jmp_buf after;
static int armed;
static LONG CALLBACK caught(EXCEPTION_POINTERS *e) {
    if (!armed || e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
    armed = 0;
    longjmp(after, 1);
}

int main(void) {
    PROC(Init, LZInit);
    PROC(Close, LZClose);
    PROC(Read, LZRead);
    PROC(Seek, LZSeek);
    PROC(Copy, LZCopy);
    PROC(Copy, CopyLZFile);
    PROC(OpenA, LZOpenFileA);
    PROC(OpenW, LZOpenFileW);
    PROC(NameA, GetExpandedNameA);
    PROC(NameW, GetExpandedNameW);
    PROC(Start, LZStart);
    PROC(Start, LZDone);
    enter(L"lz");
    for (int i = 0; i < SIZE; i++) plain[i] = i % 700 < 26 ? i * 37 >> 3 : 'a' + i % 26;
    pack('e', SIZE);
    check("the compressed file is smaller", packed_size < SIZE / 4);
    spill(L"packed.ex_", packed, packed_size);
    spill(L"plain.txt", plain, SIZE);
    check("LZStart", p_LZStart());
    SetLastError(4711);

    // Expanded, in pieces, forwards and back.
    INT f = file(L"packed.ex_", GENERIC_READ, OPEN_EXISTING);
    INT z = p_LZInit(f);
    check("another handle for a compressed file", z >= 0 && z != f);
    SAME(p_LZRead(z, (char *)got, 1000), 1000);
    SAME(p_LZRead(z, (char *)got + 1000, SIZE), SIZE - 1000);
    check("expanded", !memcmp(got, plain, SIZE));
    SAME(p_LZRead(z, (char *)got, 10), 0);
    SAME(p_LZSeek(z, 5000, 0), 5000);
    SAME(p_LZSeek(z, 100, 1), 5100);
    SAME(p_LZRead(z, (char *)got, 300), 300);
    check("from a position", !memcmp(got, plain + 5100, 300));
    SAME(p_LZSeek(z, -5400, 1), 0);
    SAME(p_LZRead(z, (char *)got, 300), 300);
    check("from the start again", !memcmp(got, plain, 300));
    SAME(p_LZSeek(z, 0, 2), SIZE);
    SAME(p_LZSeek(z, -1, 0), LZERROR_BADVALUE);
    SAME(p_LZSeek(z, SIZE + 1, 0), SIZE + 1); // the run's
    SAME(p_LZSeek(z, 0, 3), LZERROR_BADVALUE);
    SAME(p_LZRead(z, (char *)got, -1), LZERROR_BADVALUE);

    // Copied: expanded, and as it is.
    INT to = file(L"copy1", GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS);
    SAME(p_LZCopy(z, to), SIZE);
    CloseHandle((HANDLE)(INT_PTR)to);
    check("the expanded copy", slurp(L"copy1", got, sizeof got) == SIZE && !memcmp(got, plain, SIZE));
    p_LZClose(z);
    SAME(p_LZRead(z, (char *)got, 10), LZERROR_GLOBLOCK); // the run's

    f = file(L"plain.txt", GENERIC_READ, OPEN_EXISTING);
    z = p_LZInit(f);
    check("a handle for a plain file", z >= 0);
    SAME(p_LZSeek(z, 20, 0), 20);
    SAME(p_LZRead(z, (char *)got, 50), 50);
    check("a plain file as it is", !memcmp(got, plain + 20, 50));
    to = file(L"copy2", GENERIC_WRITE, CREATE_ALWAYS);
    p_LZSeek(z, 0, 0);
    SAME(p_CopyLZFile(z, to), SIZE);
    CloseHandle((HANDLE)(INT_PTR)to);
    p_LZClose(z);
    check("the plain copy", slurp(L"copy2", got, sizeof got) == SIZE && !memcmp(got, plain, SIZE));

    // By name, with the underscore for the last character.
    OFSTRUCT of;
    z = p_LZOpenFileA("packed.exe", &of, OF_READ | OF_SHARE_DENY_WRITE);
    check("opened as packed.exe", z >= 0);
    check("szPathName names the file opened", strlen(of.szPathName) > 10
          && !_stricmp(of.szPathName + strlen(of.szPathName) - 10, "packed.ex_"));
    SAME(p_LZRead(z, (char *)got, SIZE), SIZE);
    p_LZClose(z);
    z = p_LZOpenFileW(L"packed.ex_", &of, OF_READ);
    SAME(p_LZRead(z, (char *)got, SIZE), SIZE);
    p_LZClose(z);
    SAME(p_LZOpenFileA("nothing.here", &of, OF_READ), LZERROR_BADINHANDLE);
    SAME(p_LZOpenFileW(L"nothing.here", &of, OF_READ), LZERROR_BADINHANDLE);
    z = p_LZOpenFileA("made", &of, OF_CREATE);
    check("created", z >= 0);
    p_LZClose(z);
    check("the created file is there", GetFileAttributesW(L"made") != INVALID_FILE_ATTRIBUTES);

    // A buffer that cannot be written, more often than there are handles: an
    // exception or an error, and the handle still works and is closed.
    char *none = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READONLY);
    void *handler = AddVectoredExceptionHandler(1, caught);
    volatile int good = 0;
    for (volatile int i = 0; i < 20; i++) {
        volatile INT bad = p_LZOpenFileA("packed.ex_", &of, OF_READ);
        armed = 1;
        if (!setjmp(after)) p_LZRead(bad, none, 100);
        armed = 0;
        good += p_LZSeek(bad, 0, 0) == 0 && p_LZRead(bad, (char *)got, SIZE) == SIZE && !memcmp(got, plain, SIZE);
        p_LZClose(bad);
    }
    RemoveVectoredExceptionHandler(handler);
    SAME(good, 20);
    // One handle to read and to write: an end, whatever is in the file.
    f = file(L"plain.txt", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING);
    p_LZCopy(f, f);
    check("a copy of a file to itself ends", GetFileSize((HANDLE)(INT_PTR)f, NULL) <= 3 * SIZE);
    CloseHandle((HANDLE)(INT_PTR)f);
    spill(L"plain.txt", plain, SIZE);

    // Names.
    char name[MAX_PATH];
    wchar_t wide[MAX_PATH];
    SAME(p_GetExpandedNameA("packed.ex_", name), 1);
    check("the name in full", !strcmp(name, "packed.exe"));
    SAME(p_GetExpandedNameW(L".\\packed.ex_", wide), 0); // always (the run)
    check("the wide name in full", !wcscmp(wide, L".\\packed.exe"));
    SAME(p_GetExpandedNameA("plain.txt", name), 1);
    check("a plain file's name", !strcmp(name, "plain.txt"));
    SAME(p_GetExpandedNameA("nothing.here", name), LZERROR_BADVALUE);
    // The last errors, from the run's m11_waves_open_probe [expanded].
    static const struct { const char *name; DWORD error; } bad[] = {
        {"none.tx_", ERROR_FILE_NOT_FOUND}, {"", ERROR_INVALID_DATA}, {"no folder\\none.tx_", ERROR_PATH_NOT_FOUND},
        {".", ERROR_ACCESS_DENIED}, {"plain.txt", 0}};
    for (int i = 0; i < 5; i++) {
        SetLastError(4711);
        INT r = p_GetExpandedNameA((LPSTR)bad[i].name, name);
        check(bad[i].name, r == (bad[i].error ? LZERROR_BADVALUE : 1) && GetLastError() == bad[i].error);
        MultiByteToWideChar(CP_ACP, 0, bad[i].name, -1, wide, MAX_PATH);
        SetLastError(4711);
        r = p_GetExpandedNameW(wide, wide);
        check("and wide", r == 0 && GetLastError() == bad[i].error);
    }
    SetLastError(4711);

    // Files that are not right.
    packed[8] = 'B';
    spill(L"mode", packed, packed_size);
    f = file(L"mode", GENERIC_READ, OPEN_EXISTING);
    SAME(p_LZInit(f), LZERROR_UNKNOWNALG);
    CloseHandle((HANDLE)(INT_PTR)f);
    pack(0, 0x7FFFFFFF);
    spill(L"short", packed, packed_size);
    z = p_LZOpenFileA("short", &of, OF_READ);
    check("opened a file that says too much", z >= 0);
    to = file(L"copy3", GENERIC_WRITE, CREATE_ALWAYS);
    SAME(p_LZCopy(z, to), LZERROR_READ);
    CloseHandle((HANDLE)(INT_PTR)to);
    p_LZClose(z);
    SAME(p_LZInit(0x7770), LZERROR_BADINHANDLE);
    SAME(p_LZRead(0x7770, (char *)got, 1), LZERROR_BADINHANDLE);
    SAME(p_LZSeek(0x7770, 0, 0), LZERROR_BADINHANDLE);

    // Sixteen, and no more.
    INT all[17];
    int n = 0;
    while (n < 17 && (all[n] = p_LZOpenFileA("packed.ex_", &of, OF_READ)) >= 0) n++;
    SAME(n, 16);
    SAME(all[n], LZERROR_GLOBALLOC);
    to = file(L"copy4", GENERIC_WRITE, CREATE_ALWAYS);
    SAME(p_LZCopy(all[3], 0x7770), LZERROR_BADOUTHANDLE);
    SAME(p_LZInit(all[3]), LZERROR_BADINHANDLE);
    CloseHandle((HANDLE)(INT_PTR)to);
    while (n--) p_LZClose(all[n]);
    p_LZDone();
    return leave();
}
