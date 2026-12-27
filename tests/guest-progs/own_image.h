// The running program's own file, with an attribute certificate table of two
// entries after it (D1442): an image that Windows' imagehlp takes, which refuses
// bare headers (native run L1).
#pragma once
#include <windows.h>
#include <stdlib.h>
#include <string.h>

#define CERT_A 40
#define CERT_B 4096

static BYTE *image;
// Its size, and where the table and the second entry start.
static DWORD image_size, table_at, second_at;

static void make_image(void) {
    WCHAR self[MAX_PATH];
    DWORD n = 0;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE h = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    DWORD size = GetFileSize(h, NULL);
    table_at = (size + 7) & ~7u;
    second_at = table_at + CERT_A;
    image_size = second_at + CERT_B;
    image = calloc(1, image_size);
    ReadFile(h, image, size, &n, NULL);
    CloseHandle(h);
    IMAGE_NT_HEADERS *nt = (void *)(image + ((IMAGE_DOS_HEADER *)image)->e_lfanew);
    IMAGE_DATA_DIRECTORY *d = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_SECURITY];
    d->VirtualAddress = table_at;
    d->Size = CERT_A + CERT_B;
    for (DWORD i = table_at; i < image_size; i++)
        image[i] = (BYTE)(i * 7 + i / 256);
    WIN_CERTIFICATE *a = (void *)(image + table_at), *b = (void *)(image + second_at);
    a->dwLength = CERT_A, b->dwLength = CERT_B;
    a->wRevision = b->wRevision = WIN_CERT_REVISION_2_0;
    a->wCertificateType = b->wCertificateType = WIN_CERT_TYPE_PKCS_SIGNED_DATA;
}
