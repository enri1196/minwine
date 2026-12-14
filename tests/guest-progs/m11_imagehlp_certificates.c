// level: crt
// link: imagehlp
//
// M11 (D884): imagehlp's certificate table functions, statically imported
// (ImageEnumerateCertificates, ImageGetCertificateHeader,
// ImageGetCertificateData), on fixtures made here from this program's own
// file: as built (no certificate table), with a two-entry table appended
// (a PKCS #7 entry, then an X.509 one), the same with 8 bytes after the
// table, and with an entry whose dwLength runs past the table.
//
//   un.*    the file as built
//   two.*   the two-entry table: counts per type filter, indices, header,
//           data and its size protocol, bad indices and NULL pointers
//   tail.*  the table no longer ends the file
//   long.*  an entry longer than the table
//   closed  a closed handle
//
// "check" lines are Learn's rules or what Windows answered in native runs
// 48995863837 and 49113584341 (m11_signature_probe, D884); "observe" lines
// print what D884 marks inferred without failing. No addresses or paths
// are printed.
#include <windows.h>
#include <imagehlp.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static unsigned char *self_;
static DWORD self_size_;
static unsigned char fixture_[1 << 22];
static const WCHAR *const PATH = L"m11_imagehlp_fixture.bin";

/// This program's file in self_, or 0.
static int load_self(void) {
    WCHAR me[MAX_PATH];
    if (!GetModuleFileNameW(0, me, MAX_PATH))
        return 0;
    HANDLE h = CreateFileW(me, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    LARGE_INTEGER sz;
    if (!GetFileSizeEx(h, &sz) || sz.QuadPart <= 0 || sz.QuadPart > (1 << 21)) {
        CloseHandle(h);
        return 0;
    }
    self_size_ = (DWORD)sz.QuadPart;
    self_ = (unsigned char *)HeapAlloc(GetProcessHeap(), 0, self_size_);
    DWORD got = 0, at = 0;
    while (self_ && at < self_size_ && ReadFile(h, self_ + at, self_size_ - at, &got, 0) && got)
        at += got;
    CloseHandle(h);
    return self_ && at == self_size_;
}

/// The file offset of this image's IMAGE_DIRECTORY_ENTRY_SECURITY entry.
static DWORD security_entry(void) {
    IMAGE_DOS_HEADER *dos = (IMAGE_DOS_HEADER *)fixture_;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(fixture_ + dos->e_lfanew);
    return (DWORD)((unsigned char *)&nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_SECURITY] - fixture_);
}

/// Append one entry of type `type` with `body` bytes at *n, padded to 8.
static void put_entry(DWORD *n, WORD type, const unsigned char *body, DWORD len) {
    WIN_CERTIFICATE *w = (WIN_CERTIFICATE *)(fixture_ + *n);
    DWORD total = (8 + len + 7) & ~7u;
    memset(fixture_ + *n, 0, total);
    w->dwLength = total;
    w->wRevision = WIN_CERT_REVISION_2_0;
    w->wCertificateType = type;
    memcpy(w->bCertificate, body, len);
    *n += total;
}

static const unsigned char PKCS_BODY[] = {0x30, 0x03, 0x02, 0x01, 0x07};
static const unsigned char X509_BODY[] = {0x30, 0x07, 0x02, 0x01, 0x01, 0x02, 0x02, 0x01, 0x00};

/// The fixture: this file, zeros to 8 bytes, then the two entries, the
/// security directory naming them; `extra` zero bytes after the table;
/// `long_entry` makes the first entry's dwLength run past the table.
static DWORD make(DWORD extra, int long_entry, DWORD *table_at) {
    DWORD n = self_size_;
    memcpy(fixture_, self_, n);
    while (n % 8)
        fixture_[n++] = 0;
    *table_at = n;
    put_entry(&n, WIN_CERT_TYPE_PKCS_SIGNED_DATA, PKCS_BODY, sizeof PKCS_BODY);
    put_entry(&n, WIN_CERT_TYPE_X509, X509_BODY, sizeof X509_BODY);
    if (long_entry)
        ((WIN_CERTIFICATE *)(fixture_ + *table_at))->dwLength = n - *table_at + 8;
    IMAGE_DATA_DIRECTORY *d = (IMAGE_DATA_DIRECTORY *)(fixture_ + security_entry());
    d->VirtualAddress = *table_at;
    d->Size = n - *table_at;
    memset(fixture_ + n, 0, extra);
    return n + extra;
}

static HANDLE open_bytes(const unsigned char *b, DWORD n) {
    HANDLE h = CreateFileW(PATH, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, 0, 0);
    DWORD w = 0;
    if (h == INVALID_HANDLE_VALUE)
        return h;
    if (!WriteFile(h, b, n, &w, 0) || w != n) {
        CloseHandle(h);
        return INVALID_HANDLE_VALUE;
    }
    SetFilePointer(h, 0, 0, FILE_BEGIN);
    return h;
}

static void unsigned_file(void) {
    HANDLE h = open_bytes(self_, self_size_);
    check(h != INVALID_HANDLE_VALUE, "un.open");
    if (h == INVALID_HANDLE_VALUE)
        return;
    DWORD count = 0xcccc, idx[4] = {0xcccccccc, 0xcccccccc, 0xcccccccc, 0xcccccccc};
    BOOL r = ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, idx, 4);
    check(r && count == 0 && idx[0] == 0xcccccccc, "un.enum-none");
    SetLastError(12345);
    check(!ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, 0, 0, 0) && GetLastError() == ERROR_INVALID_PARAMETER,
          "un.enum-null-count");
    WIN_CERTIFICATE hdr;
    SetLastError(12345);
    check(!ImageGetCertificateHeader(h, 0, &hdr) && GetLastError() == ERROR_INVALID_PARAMETER, "un.header-0");
    DWORD need = 4096;
    static unsigned char buf[4096];
    SetLastError(12345);
    check(!ImageGetCertificateData(h, 0, (LPWIN_CERTIFICATE)buf, &need) && GetLastError() == ERROR_INVALID_PARAMETER,
          "un.data-0");
    CloseHandle(h);
}

static void two_entries(void) {
    DWORD table = 0, n = make(0, 0, &table);
    HANDLE h = open_bytes(fixture_, n);
    check(h != INVALID_HANDLE_VALUE, "two.open");
    if (h == INVALID_HANDLE_VALUE)
        return;
    DWORD count = 0xcccc, idx[4] = {0xcccccccc, 0xcccccccc, 0xcccccccc, 0xcccccccc};
    BOOL r = ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, idx, 4);
    check(r && count == 2 && idx[0] == 0 && idx[1] == 1 && idx[2] == 0xcccccccc, "two.enum-any");
    count = 0xcccc, idx[0] = 0xcccccccc;
    r = ImageEnumerateCertificates(h, WIN_CERT_TYPE_PKCS_SIGNED_DATA, &count, idx, 4);
    check(r && count == 1 && idx[0] == 0, "two.enum-pkcs");
    count = 0xcccc, idx[0] = 0xcccccccc;
    r = ImageEnumerateCertificates(h, WIN_CERT_TYPE_X509, &count, idx, 4);
    check(r && count == 1 && idx[0] == 1, "two.enum-x509");
    count = 0xcccc;
    check(ImageEnumerateCertificates(h, WIN_CERT_TYPE_TS_STACK_SIGNED, &count, 0, 0) && count == 0, "two.enum-ts-none");
    count = 0xcccc, idx[0] = idx[1] = 0xcccccccc;
    r = ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, idx, 1);
    check(r && count == 2 && idx[0] == 0 && idx[1] == 0xcccccccc, "two.enum-index-count-1");
    count = 0xcccc;
    check(ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, 0, 0) && count == 2, "two.enum-no-indices");
    SetLastError(12345);
    check(!ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, 0, idx, 4) && GetLastError() == ERROR_INVALID_PARAMETER,
          "two.enum-null-count");

    unsigned char hb[16];
    memset(hb, 0xcc, sizeof hb);
    WIN_CERTIFICATE *hdr = (WIN_CERTIFICATE *)hb;
    r = ImageGetCertificateHeader(h, 1, hdr);
    check(r && hdr->dwLength == 24 && hdr->wRevision == WIN_CERT_REVISION_2_0 &&
              hdr->wCertificateType == WIN_CERT_TYPE_X509,
          "two.header-1");
    check(r && hb[8] == X509_BODY[0], "two.header-writes-past-8");
    printf("observe two.header-bytes-written %d\n", hb[12] == 0xcc && hb[11] != 0xcc ? 12 : -1);
    SetLastError(12345);
    check(!ImageGetCertificateHeader(h, 2, hdr) && GetLastError() == ERROR_INVALID_PARAMETER, "two.header-past-count");
    SetLastError(12345);
    check(!ImageGetCertificateHeader(h, 0, 0) && GetLastError() == ERROR_INVALID_PARAMETER, "two.header-null");

    static unsigned char buf[64];
    DWORD need = 0;
    SetLastError(12345);
    r = ImageGetCertificateData(h, 0, 0, &need);
    check(!r && GetLastError() == ERROR_INSUFFICIENT_BUFFER && need == 16, "two.data-size");
    DWORD len = 23;
    memset(buf, 0xcc, sizeof buf);
    SetLastError(12345);
    r = ImageGetCertificateData(h, 1, (LPWIN_CERTIFICATE)buf, &len);
    check(!r && GetLastError() == ERROR_INSUFFICIENT_BUFFER && len == 24 && buf[0] == 0xcc, "two.data-one-short");
    len = sizeof buf;
    r = ImageGetCertificateData(h, 1, (LPWIN_CERTIFICATE)buf, &len);
    check(r && len == 24 && memcmp(buf, fixture_ + table + 16, 24) == 0, "two.data-1");
    len = 16;
    r = ImageGetCertificateData(h, 0, (LPWIN_CERTIFICATE)buf, &len);
    check(r && len == 16 && memcmp(buf, fixture_ + table, 16) == 0, "two.data-0-exact");
    len = sizeof buf;
    SetLastError(12345);
    check(!ImageGetCertificateData(h, 2, (LPWIN_CERTIFICATE)buf, &len) && GetLastError() == ERROR_INVALID_PARAMETER,
          "two.data-past-count");
    SetLastError(12345);
    check(!ImageGetCertificateData(h, 0, (LPWIN_CERTIFICATE)buf, 0) && GetLastError() == ERROR_INVALID_PARAMETER,
          "two.data-null-length");

    LARGE_INTEGER at = {.QuadPart = 5}, now;
    SetFilePointerEx(h, at, 0, FILE_BEGIN);
    count = 0;
    ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, 0, 0);
    at.QuadPart = 0;
    SetFilePointerEx(h, at, &now, FILE_CURRENT);
    printf("observe two.file-pointer-kept %s\n", now.QuadPart == 5 ? "yes" : "no");

    CloseHandle(h);
    SetLastError(12345);
    count = 0xcccc;
    check(!ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, 0, 0) &&
              GetLastError() == ERROR_INVALID_PARAMETER && count == 0xcccc,
          "closed.enum");
}

static void tail(void) {
    DWORD table = 0, n = make(8, 0, &table);
    HANDLE h = open_bytes(fixture_, n);
    check(h != INVALID_HANDLE_VALUE, "tail.open");
    if (h == INVALID_HANDLE_VALUE)
        return;
    DWORD count = 0xcccc;
    SetLastError(12345);
    check(!ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, 0, 0) &&
              GetLastError() == ERROR_BAD_EXE_FORMAT && count == 0xcccc,
          "tail.enum-any");
    SetLastError(12345);
    check(!ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, 0, 0, 0) && GetLastError() == ERROR_BAD_EXE_FORMAT,
          "tail.enum-null-count");
    WIN_CERTIFICATE hdr;
    SetLastError(12345);
    check(!ImageGetCertificateHeader(h, 0, &hdr) && GetLastError() == ERROR_INVALID_PARAMETER, "tail.header-0");
    CloseHandle(h);
}

static void long_entry(void) {
    DWORD table = 0, n = make(0, 1, &table);
    HANDLE h = open_bytes(fixture_, n);
    check(h != INVALID_HANDLE_VALUE, "long.open");
    if (h == INVALID_HANDLE_VALUE)
        return;
    DWORD count = 0xcccc;
    SetLastError(12345);
    BOOL r = ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, 0, 0);
    printf("observe long.enum-any %d %lu\n", r, r ? 0 : GetLastError());
    WIN_CERTIFICATE hdr;
    SetLastError(12345);
    r = ImageGetCertificateHeader(h, 0, &hdr);
    printf("observe long.header-0 %d %lu\n", r, r ? 0 : GetLastError());
    CloseHandle(h);
}

int main(void) {
    check(load_self(), "self");
    if (self_) {
        unsigned_file();
        two_entries();
        tail();
        long_entry();
        DeleteFileW(PATH);
    }
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
