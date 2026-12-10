// level: crt
//
// M10 (D766): what vkd3d-proton 3.2's d3d12core.dll imports that minwine
// gained: ReplaceFileA, and ReplaceFileW under it, through Learn's
// contract. vkd3d-proton's pipeline cache renames its files with
// MoveFileA and, when the target exists (ERROR_ALREADY_EXISTS), with
// ReplaceFileA(target, source, NULL, 0, NULL, NULL); this program follows
// that sequence first. Needs no vkd3d-proton.
//
//   check G-move      MoveFileA onto an existing file fails with
//                     ERROR_ALREADY_EXISTS and moves nothing
//   check G-replace   ReplaceFileA(replaced, replacement, NULL, 0, NULL, NULL):
//                     the replaced name holds the replacement's data, the
//                     replacement's name is gone
//   check G-backup    with a backup name: the backup holds the replaced
//                     file's data, the replaced name the replacement's
//   check G-wide      ReplaceFileW does the same as ReplaceFileA
//
// "observe" lines print what D766 infers (Learn does not give it): the
// errors for a missing replaced or replacement file, a non-NULL lpExclude,
// a backup name that exists already, and whether the replaced file's
// attributes (here FILE_ATTRIBUTE_HIDDEN) carry over. They also print
// whether the result keeps the replaced file's creation time: Learn says
// it does; under minwine it is the host's birth time, which no call can
// set, so it stays the replacement's (D766, partial).
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

static int put(const char *name, const char *text) {
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD n = 0;
    BOOL ok = WriteFile(h, text, (DWORD)strlen(text), &n, NULL);
    CloseHandle(h);
    return ok && n == strlen(text);
}

// The file's text, or "" when it cannot be read; `buf` holds 64 bytes.
static const char *get(const char *name, char *buf) {
    buf[0] = 0;
    HANDLE h = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE)
        return buf;
    DWORD n = 0;
    if (ReadFile(h, buf, 63, &n, NULL))
        buf[n] = 0;
    CloseHandle(h);
    return buf;
}

static int exists(const char *name) {
    return GetFileAttributesA(name) != INVALID_FILE_ATTRIBUTES;
}

// Set the file's creation time to 2001-02-03 04:05:06 UTC.
static int set_creation(const char *name, FILETIME *out) {
    SYSTEMTIME st = {2001, 2, 6, 3, 4, 5, 6, 0};
    FILETIME ft;
    SystemTimeToFileTime(&st, &ft);
    HANDLE h = CreateFileA(name, FILE_WRITE_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0,
                           NULL);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    BOOL ok = SetFileTime(h, &ft, NULL, NULL);
    CloseHandle(h);
    *out = ft;
    return ok;
}

static int creation(const char *name, FILETIME *out) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExA(name, GetFileExInfoStandard, &d))
        return 0;
    *out = d.ftCreationTime;
    return 1;
}

int main(void) {
    char buf[64];

    // vkd3d-proton's sequence: MoveFileA, then ReplaceFileA.
    if (!put("cache.bin", "old") || !put("cache.bin.write", "new")) {
        FAIL("setup: cannot write the files (%lu)", GetLastError());
        return failures;
    }
    FILETIME born, kept;
    if (!set_creation("cache.bin", &born))
        FAIL("setup: SetFileTime %lu", GetLastError());
    SetLastError(0);
    BOOL moved = MoveFileA("cache.bin.write", "cache.bin");
    DWORD e = GetLastError();
    if (moved || e != ERROR_ALREADY_EXISTS)
        FAIL("G-move: MoveFileA onto an existing file gives %d, error %lu", moved, e);
    else if (strcmp(get("cache.bin", buf), "old") || !exists("cache.bin.write"))
        FAIL("G-move: the failed move changed a file");
    else
        printf("check G-move: ERROR_ALREADY_EXISTS, nothing moved\n");

    SetLastError(0);
    BOOL replaced = ReplaceFileA("cache.bin", "cache.bin.write", NULL, 0, NULL, NULL);
    e = GetLastError();
    if (!replaced)
        FAIL("G-replace: ReplaceFileA error %lu", e);
    else if (strcmp(get("cache.bin", buf), "new") || exists("cache.bin.write"))
        FAIL("G-replace: cache.bin holds \"%s\", cache.bin.write %s", buf,
             exists("cache.bin.write") ? "exists" : "is gone");
    else
        printf("check G-replace: the replaced name holds the new data, the replacement's name is gone\n");

    if (!creation("cache.bin", &kept))
        FAIL("G-creation: GetFileAttributesExA %lu", GetLastError());
    else
        printf("observe G-creation: the replaced file's creation time kept %s\n",
               CompareFileTime(&born, &kept) ? "no" : "yes");

    // A backup name.
    put("data.txt", "first");
    put("data.new", "second");
    BOOL ok = ReplaceFileA("data.txt", "data.new", "data.bak", 0, NULL, NULL);
    e = GetLastError();
    if (!ok)
        FAIL("G-backup: ReplaceFileA error %lu", e);
    else if (strcmp(get("data.txt", buf), "second"))
        FAIL("G-backup: data.txt holds \"%s\"", buf);
    else if (strcmp(get("data.bak", buf), "first"))
        FAIL("G-backup: data.bak holds \"%s\"", buf);
    else if (exists("data.new"))
        FAIL("G-backup: data.new still exists");
    else
        printf("check G-backup: the backup holds the old data, the replaced name the new\n");

    // The wide form.
    put("wide.txt", "one");
    put("wide.new", "two");
    ok = ReplaceFileW(L"wide.txt", L"wide.new", NULL, 0, NULL, NULL);
    e = GetLastError();
    if (!ok)
        FAIL("G-wide: ReplaceFileW error %lu", e);
    else if (strcmp(get("wide.txt", buf), "two") || exists("wide.new"))
        FAIL("G-wide: wide.txt holds \"%s\"", buf);
    else
        printf("check G-wide: as ReplaceFileA\n");

    // What Learn does not say (inferred, D766).
    put("only.txt", "x");
    SetLastError(0);
    ok = ReplaceFileA("only.txt", "absent.new", NULL, 0, NULL, NULL);
    printf("observe G-missing-replacement: %d, error %lu, only.txt %s\n", ok, GetLastError(),
           strcmp(get("only.txt", buf), "x") ? "changed" : "kept");
    put("lone.new", "y");
    SetLastError(0);
    ok = ReplaceFileA("absent.txt", "lone.new", NULL, 0, NULL, NULL);
    printf("observe G-missing-replaced: %d, error %lu, lone.new %s\n", ok, GetLastError(),
           exists("lone.new") ? "kept" : "gone");
    put("ex.txt", "a");
    put("ex.new", "b");
    SetLastError(0);
    ok = ReplaceFileA("ex.txt", "ex.new", NULL, 0, (void *)buf, NULL);
    printf("observe G-exclude: %d, error %lu\n", ok, GetLastError());
    put("bk.txt", "p");
    put("bk.new", "q");
    put("bk.bak", "r");
    SetLastError(0);
    ok = ReplaceFileA("bk.txt", "bk.new", "bk.bak", 0, NULL, NULL);
    printf("observe G-backup-exists: %d, error %lu, bk.bak holds \"%s\"\n", ok, GetLastError(), get("bk.bak", buf));
    put("hid.txt", "h");
    put("hid.new", "i");
    SetFileAttributesA("hid.txt", FILE_ATTRIBUTE_HIDDEN);
    ok = ReplaceFileA("hid.txt", "hid.new", NULL, 0, NULL, NULL);
    DWORD a = GetFileAttributesA("hid.txt");
    printf("observe G-attributes: %d, hidden %s\n", ok,
           a == INVALID_FILE_ATTRIBUTES ? "?" : (a & FILE_ATTRIBUTE_HIDDEN) ? "kept" : "not kept");

    printf("%d failure(s)\n", failures);
    return failures;
}
