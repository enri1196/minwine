// level: crt
//
// M11, D1304: BackupRead, BackupWrite and BackupSeek. The stream header, that
// zero bytes read end a file, that a seek stops at the next header and that
// `BACKUP_LINK` makes another name are Learn's. The order of the streams, a
// sparse file's blocks and the codes are those of native run 52106714478
// (D1416), here "the run"; it ended behind `no context for no file`.
#include "m11_b_p07.h"
#include <winioctl.h>

#define HEAD 20 // WIN32_STREAM_ID without its name
#define SIZE 100000
static unsigned char want[SIZE], all[SIZE + 65536], back[SIZE + 16];

static HANDLE at(const wchar_t *name, DWORD access, DWORD how) {
    HANDLE h = CreateFileW(name, access, 7, NULL, how, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) check("a handle for the test", 0);
    return h;
}

// Everything BackupRead gives for `name`, in pieces of `piece` bytes.
static DWORD pull(const wchar_t *name, DWORD piece, BOOL security) {
    HANDLE h = at(name, GENERIC_READ, OPEN_EXISTING);
    void *ctx = NULL;
    DWORD n = 0, got = 0;
    BOOL ok;
    while ((ok = BackupRead(h, all + n, piece, &got, FALSE, security, &ctx)) && got) n += got;
    if (!ok) printf("BackupRead: error %lu\n", GetLastError()), fails++;
    DOES(BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &ctx));
    check("the pointer stays", ctx != NULL); // the run
    CloseHandle(h);
    return n;
}
// The kinds of the streams in the `n` bytes, one digit each.
static unsigned long long kinds(DWORD n) {
    unsigned long long all_kinds = 0;
    for (DWORD i = 0; i + HEAD <= n;) {
        WIN32_STREAM_ID s;
        memcpy(&s, all + i, HEAD);
        all_kinds = all_kinds * 10 + s.dwStreamId;
        i += HEAD + s.dwStreamNameSize + (DWORD)s.Size.QuadPart;
    }
    return all_kinds;
}
// Give `n` bytes of a backup to `name`, in pieces.
static BOOL push(const wchar_t *name, const void *from, DWORD n, DWORD piece, DWORD access, BOOL security) {
    HANDLE h = at(name, access, OPEN_ALWAYS);
    void *ctx = NULL;
    DWORD done = 0, put = 0;
    BOOL ok = TRUE;
    for (; ok && done < n; done += put)
        ok = BackupWrite(h, (BYTE *)from + done, min(piece, n - done), &put, FALSE, security, &ctx);
    DWORD e = GetLastError();
    BackupWrite(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
    CloseHandle(h);
    SetLastError(e);
    return ok;
}
// The first stream of `kind` in the `n` bytes: its header, or NULL.
static unsigned char *find(DWORD kind, DWORD n) {
    for (DWORD i = 0; i + HEAD <= n;) {
        WIN32_STREAM_ID s;
        memcpy(&s, all + i, HEAD);
        if (s.dwStreamId == kind) return all + i;
        i += HEAD + s.dwStreamNameSize + (DWORD)s.Size.QuadPart;
    }
    return NULL;
}
static DWORD header(void *to, DWORD kind, DWORD attributes, ULONGLONG size) {
    WIN32_STREAM_ID s = {kind, attributes, {{0}}, 0, {0}};
    s.Size.QuadPart = (LONGLONG)size;
    memcpy(to, &s, HEAD);
    return HEAD;
}

static void round(void) {
    for (int i = 0; i < SIZE; i++) want[i] = (unsigned char)(i * 7 + i / 251);
    spill(L"f", want, SIZE);
    DWORD n = pull(L"f", 4096, FALSE);
    unsigned char *d = find(BACKUP_DATA, n);
    check("the data", d && ((WIN32_STREAM_ID *)(void *)d)->dwStreamNameSize == 0 && !memcmp(d + HEAD, want, SIZE));
    check("no security unless asked for", !find(BACKUP_SECURITY_DATA, n));
    SAME(n, HEAD + SIZE);
    SAME(pull(L"f", 21, FALSE), n);
    check("written back", push(L"g", all, n, 777, GENERIC_ALL, FALSE));
    SAME(slurp(L"g", back, sizeof back), SIZE);
    check("the same bytes", !memcmp(back, want, SIZE));

    n = pull(L"f", 4096, TRUE);
    unsigned char *s = find(BACKUP_SECURITY_DATA, n);
    check("the security", s && ((WIN32_STREAM_ID *)(void *)s)->dwStreamAttributes == STREAM_CONTAINS_SECURITY);
    check("a security descriptor", s && IsValidSecurityDescriptor(memcpy(back, s + HEAD, 4096)));
    SAME(kinds(n), 31); // the security first (the run)
    check("passed over", push(L"i", all, n, 4096, GENERIC_WRITE, FALSE) && slurp(L"i", back, sizeof back) == SIZE);
    check("restored", push(L"j", all, n, 4096, GENERIC_ALL | WRITE_DAC | WRITE_OWNER, TRUE) && slurp(L"j", back, sizeof back) == SIZE);

    CreateDirectoryW(L"dir", NULL);
    n = pull(L"dir", 4096, TRUE);
    SAME(kinds(n), 3);
    spill(L"empty", "", 0);
    SAME(pull(L"empty", 4096, FALSE), 0); // the run
}

static void seeking(void) {
    HANDLE h = at(L"f", GENERIC_READ, OPEN_EXISTING);
    void *ctx = NULL;
    DWORD got = 0, low = 9, high = 9;
    // Without a context the last error stays (the run).
    FAILS(BackupSeek(h, 1, 0, &low, &high, &ctx), 0xDEAD);
    DOES(BackupRead(h, all, HEAD, &got, FALSE, FALSE, &ctx));
    check("only the header", got == HEAD && ((WIN32_STREAM_ID *)(void *)all)->Size.QuadPart == SIZE);
    DOES(BackupSeek(h, 50000, 0, &low, &high, &ctx));
    check("it went there", low == 50000 && high == 0);
    DOES(BackupRead(h, back, 100, &got, FALSE, FALSE, &ctx));
    check("and reads from there", got == 100 && !memcmp(back, want + 50000, 100));
    FAILS(BackupSeek(h, 0, 1, &low, &high, &ctx), ERROR_SEEK); // the run
    check("as far as it goes", low == SIZE - 50100 && high == 0);
    DOES(BackupRead(h, back, 100, &got, FALSE, FALSE, &ctx));
    SAME(got, 0);
    DOES(BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &ctx));
    CloseHandle(h);
}

static void other_streams(void) {
    unsigned char b[2048] = {0};
    wchar_t path[MAX_PATH];
    // Another name of the file.
    GetFullPathNameW(L"linked", MAX_PATH, path, NULL);
    DWORD size = (DWORD)(wcslen(path) + 1) * 2, n = header(b, BACKUP_LINK, 0, size);
    memcpy(b + n, path, size);
    check("a link", push(L"f", b, n + size, 1000, GENERIC_ALL, FALSE));
    BY_HANDLE_FILE_INFORMATION one, two;
    HANDLE h = at(L"f", GENERIC_READ, OPEN_EXISTING), l = at(L"linked", GENERIC_READ, OPEN_EXISTING);
    GetFileInformationByHandle(h, &one);
    GetFileInformationByHandle(l, &two);
    check("one file, two names", one.nNumberOfLinks == 2 && one.nFileIndexLow == two.nFileIndexLow && one.nFileIndexHigh == two.nFileIndexHigh);
    CloseHandle(h);
    CloseHandle(l);

    // A sparse file of three blocks: 4 bytes at 0x20000, then the end.
    ULONGLONG off = 0x20000;
    n = header(b, BACKUP_DATA, STREAM_SPARSE_ATTRIBUTE, 0);
    n += header(b + n, BACKUP_SPARSE_BLOCK, STREAM_SPARSE_ATTRIBUTE, 12);
    memcpy(b + n, &off, 8);
    memcpy(b + n + 8, "tail", 4);
    n += 12;
    off = 0x30000;
    n += header(b + n, BACKUP_SPARSE_BLOCK, STREAM_SPARSE_ATTRIBUTE, 8);
    memcpy(b + n, &off, 8);
    n += 8;
    // In pieces of 5 bytes the run's BackupWrite fails, with an error it does
    // not tell.
    check("sparse blocks", push(L"sparse", b, n, 95, GENERIC_ALL, FALSE));
    h = at(L"sparse", GENERIC_READ, OPEN_EXISTING);
    DWORD got = 0, put = 0, low, high;
    char tail[4];
    SetFilePointer(h, 0x20000, NULL, FILE_BEGIN);
    check("the block's bytes", ReadFile(h, tail, 4, &got, NULL) && got == 4 && !memcmp(tail, "tail", 4));
    SAME(GetFileSize(h, NULL), 0x30000);
    check("it is sparse", (GetFileAttributesW(L"sparse") & FILE_ATTRIBUTE_SPARSE_FILE) != 0);
    CloseHandle(h);
    // Read again: the blocks that are kept, in units of 64 KiB, then the size
    // (the run's m11_waves_open_probe [streams]).
    for (DWORD piece = 7; piece < 5000; piece += 4000) {
        SAME(pull(L"sparse", piece, FALSE), 3 * HEAD + 8 + 0x10000 + 8);
        WIN32_STREAM_ID s[3];
        ULONGLONG from[2];
        memcpy(&s[0], all, HEAD);
        memcpy(&s[1], all + HEAD, HEAD);
        memcpy(&from[0], all + 2 * HEAD, 8);
        memcpy(&s[2], all + 2 * HEAD + 8 + 0x10000, HEAD);
        memcpy(&from[1], all + 3 * HEAD + 8 + 0x10000, 8);
        check("no data but its attribute", s[0].dwStreamId == BACKUP_DATA && s[0].dwStreamAttributes == STREAM_SPARSE_ATTRIBUTE && !s[0].Size.QuadPart);
        check("the block", s[1].dwStreamId == BACKUP_SPARSE_BLOCK && s[1].dwStreamAttributes == STREAM_SPARSE_ATTRIBUTE &&
              s[1].Size.QuadPart == 0x10008 && from[0] == 0x20000 && !memcmp(all + 2 * HEAD + 8, "tail", 5));
        check("the end", s[2].dwStreamId == BACKUP_SPARSE_BLOCK && s[2].Size.QuadPart == 8 && from[1] == 0x30000);
    }
    h = at(L"none", GENERIC_ALL, CREATE_ALWAYS);
    DOES(DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &put, NULL));
    CloseHandle(h);
    check("an empty sparse file", pull(L"none", 4096, FALSE) == HEAD && kinds(HEAD) == 1);
    // A seek goes only behind a block's offset.
    for (DWORD in = 0; in < 12; in += 2) {
        void *c = NULL;
        h = at(L"sparse", GENERIC_READ, OPEN_EXISTING);
        BackupRead(h, all, 2 * HEAD + in, &got, FALSE, FALSE, &c);
        if (in < 8) {
            low = high = 9;
            FAILS(BackupSeek(h, 4, 0, &low, &high, &c), 0xDEAD);
            check("it went nowhere", !low && !high);
        } else {
            DOES(BackupSeek(h, 4, 0, &low, &high, &c));
            SAME(low, 4);
        }
        DOES(BackupRead(h, all, 16, &got, FALSE, FALSE, &c));
        // The rest of the offset and the data; behind the seek, zeroes.
        check("the bytes that follow", in < 8 ? !memcmp(all + 8 - in, "tail", 5) : !all[0] && !all[15]);
        FAILS(BackupSeek(h, 0, 1, &low, &high, &c), ERROR_SEEK);
        DOES(BackupRead(h, all, HEAD, &got, FALSE, FALSE, &c));
        check("the next header", got == HEAD && ((WIN32_STREAM_ID *)(void *)all)->Size.QuadPart == 8);
        BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &c);
        CloseHandle(h);
    }

    // A seek into a block that is written goes nowhere, and the block goes on.
    void *ctx = NULL;
    h = at(L"nowhere", GENERIC_ALL, CREATE_ALWAYS);
    DWORD m = header(b, BACKUP_SPARSE_BLOCK, STREAM_SPARSE_ATTRIBUTE, 12);
    memset(b + m, 0, 2);
    DOES(BackupWrite(h, b, m + 2, &put, FALSE, FALSE, &ctx));
    low = high = 9;
    FAILS(BackupSeek(h, 4, 0, &low, &high, &ctx), 0xDEAD);
    check("it went nowhere", !low && !high);
    DOES(BackupWrite(h, (BYTE *)"\0\0\0\0\0\0tail", 10, &put, FALSE, FALSE, &ctx));
    BackupWrite(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
    SAME(GetFileSize(h, NULL), 4);
    CloseHandle(h);

    // A stream nobody knows is no error (the run); one seeked over is not
    // applied.
    n = header(b, 0x77, 0, 0);
    check("an unknown stream", push(L"k", b, n, 100, GENERIC_ALL, FALSE));
    ctx = NULL;
    h = at(L"k", GENERIC_ALL, OPEN_ALWAYS);
    n = header(b, BACKUP_DATA, 0, 10);
    DOES(BackupWrite(h, b, n, &put, FALSE, FALSE, &ctx));
    SAME(put, HEAD);
    DOES(BackupWrite(h, (BYTE *)"ab", 2, &put, FALSE, FALSE, &ctx));
    DOES(BackupSeek(h, 6, 0, &low, &high, &ctx));
    DOES(BackupWrite(h, (BYTE *)"yz", 2, &put, FALSE, FALSE, &ctx));
    DOES(BackupWrite(h, NULL, 0, NULL, TRUE, FALSE, &ctx));
    CloseHandle(h);
    check("the bytes around the seek", slurp(L"k", back, 20) == 10 && !memcmp(back, "ab", 2) && !memcmp(back + 8, "yz", 2));
}

typedef struct {
    ULONG next;
    BYTE flags, name;
    USHORT value;
    char text[8];
} Ea; // FILE_FULL_EA_INFORMATION with the name "P07" and 4 bytes
typedef LONG(NTAPI *SetEa)(HANDLE, void *, void *, ULONG);
typedef LONG(NTAPI *QueryEa)(HANDLE, void *, void *, ULONG, BOOLEAN, void *, ULONG, ULONG *, BOOLEAN);

static void attributes_and_links(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    SetEa set = (SetEa)(void *)GetProcAddress(nt, "NtSetEaFile");
    QueryEa query = (QueryEa)(void *)GetProcAddress(nt, "NtQueryEaFile");
    Ea ea = {0, 0, 3, 4, "P07\0abcd"}, got = {0};
    void *io[2];
    HANDLE h = at(L"f", GENERIC_ALL, OPEN_EXISTING);
    BOOL kept = set(h, io, &ea, sizeof ea) == 0;
    CloseHandle(h);
    observe("extended attributes are kept", kept); // not on every file system
    DWORD n = pull(L"f", 50, FALSE);
    if (kept) {
        SAME(kinds(n), 12); // behind the data (the run)
        check("written back with the data", push(L"with", all, n, 33, GENERIC_ALL, FALSE));
        h = at(L"with", GENERIC_READ, OPEN_EXISTING);
        check("the attribute is there", !query(h, io, &got, sizeof got, FALSE, NULL, 0, NULL, TRUE) && !memcmp(&got, &ea, sizeof ea));
        CloseHandle(h);
    }

    // A junction, opened as itself.
    wchar_t dir[MAX_PATH], full[MAX_PATH + 8];
    BYTE b[4 * MAX_PATH] = {0};
    DWORD put = 0;
    GetFullPathNameW(L"dir", MAX_PATH, dir, NULL);
    swprintf(full, MAX_PATH + 8, L"\\??\\%ls", dir);
    USHORT a = (USHORT)(wcslen(full) * 2), c = (USHORT)(wcslen(dir) * 2);
    USHORT head[] = {(USHORT)(a + c + 12), 0, 0, a, (USHORT)(a + 2), c};
    DWORD tag = IO_REPARSE_TAG_MOUNT_POINT;
    memcpy(b, &tag, 4);
    memcpy(b + 4, head, sizeof head);
    memcpy(b + 16, full, a);
    memcpy(b + 18 + a, dir, c);
    CreateDirectoryW(L"one", NULL);
    CreateDirectoryW(L"two", NULL);
    DWORD as_link = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    h = CreateFileW(L"one", GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, as_link, NULL);
    DOES(DeviceIoControl(h, FSCTL_SET_REPARSE_POINT, b, head[0] + 8, NULL, 0, &put, NULL));
    CloseHandle(h);
    h = CreateFileW(L"one", GENERIC_READ, 7, NULL, OPEN_EXISTING, as_link, NULL);
    void *ctx = NULL;
    DOES(BackupRead(h, all, 4096, &n, FALSE, FALSE, &ctx));
    BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
    CloseHandle(h);
    check("a reparse point", find(BACKUP_REPARSE_DATA, n) && !find(BACKUP_DATA, n));
    spill(L"dir\\in", "i", 1);
    h = CreateFileW(L"two", GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, as_link, NULL);
    ctx = NULL;
    DOES(BackupWrite(h, all, n, &put, FALSE, FALSE, &ctx));
    SAME(put, n);
    BackupWrite(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
    CloseHandle(h);
    check("written back it leads there", GetFileAttributesW(L"two\\in") != INVALID_FILE_ATTRIBUTES);
}

int main(void) {
    enter(L"backup");
    round();
    seeking();
    other_streams();
    attributes_and_links();
    void *ctx = NULL;
    DWORD got = 9;
    HANDLE h = at(L"f", GENERIC_READ, OPEN_EXISTING);
    FAILS(BackupRead((HANDLE)0x7ff0, all, 100, &got, FALSE, FALSE, &ctx), ERROR_INVALID_HANDLE);
    check("no context for no file", !ctx);
    CloseHandle(h); // No context pointer, or no buffer: the run crashed here.
    return leave();
}
