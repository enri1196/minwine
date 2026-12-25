// level: crt
// link: winmm
//
// D1189: the multimedia file functions over a file on disk, memory and the
// program's own I/O procedure, by Microsoft's documentation (Learn,
// "Multimedia file I/O"). The file is this program's, in the temporary
// folder.
#include <windows.h>
#include <mmsystem.h>
#include <mmiscapi.h>
#include <stdio.h>
#include <string.h>

static int bad;
static char path[MAX_PATH];

static void check(const char *name, int ok)
{
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    bad |= !ok;
}

#define WAVE mmioFOURCC('W', 'A', 'V', 'E')
#define FMT mmioFOURCC('f', 'm', 't', ' ')
#define DATA mmioFOURCC('d', 'a', 't', 'a')

static BYTE sound[1001];

/* A WAVE file as the SDK's samples write it. */
static int write_wave(HMMIO h)
{
    PCMWAVEFORMAT f = {{WAVE_FORMAT_PCM, 1, 11025, 11025, 1}, 8};
    MMCKINFO riff = {0}, ck = {0};
    riff.fccType = WAVE;
    int ok = !mmioCreateChunk(h, &riff, MMIO_CREATERIFF) && riff.ckid == FOURCC_RIFF && riff.dwDataOffset == 8;
    ck.ckid = FMT;
    ck.cksize = sizeof f;
    ok &= !mmioCreateChunk(h, &ck, 0);
    ok &= mmioWrite(h, (HPSTR)&f, sizeof f) == sizeof f && !mmioAscend(h, &ck, 0);
    /* The size is not known yet: the ascent puts it right. */
    memset(&ck, 0, sizeof ck);
    ck.ckid = DATA;
    ok &= !mmioCreateChunk(h, &ck, 0);
    ok &= mmioWrite(h, (HPSTR)sound, 500) == 500 && mmioWrite(h, (HPSTR)sound + 500, 501) == 501;
    ok &= !mmioAscend(h, &ck, 0) && !mmioAscend(h, &riff, 0);
    return ok;
}

/* And as they read it. */
static int read_wave(HMMIO h)
{
    PCMWAVEFORMAT f;
    static BYTE got[1001];
    MMCKINFO riff = {0}, ck = {0};
    riff.fccType = WAVE;
    int ok = !mmioDescend(h, &riff, NULL, MMIO_FINDRIFF) && riff.cksize == 4 + 8 + 16 + 8 + 1002 && !riff.dwFlags;
    ck.ckid = FMT;
    ok &= !mmioDescend(h, &ck, &riff, MMIO_FINDCHUNK) && ck.cksize == 16 && ck.dwDataOffset == 20;
    ok &= mmioRead(h, (HPSTR)&f, sizeof f) == sizeof f && f.wf.nSamplesPerSec == 11025 && f.wBitsPerSample == 8;
    ok &= !mmioAscend(h, &ck, 0);
    ck.ckid = DATA;
    ok &= !mmioDescend(h, &ck, &riff, MMIO_FINDCHUNK) && ck.cksize == 1001 && ck.dwDataOffset == 44;
    ok &= mmioRead(h, (HPSTR)got, 1001) == 1001 && !memcmp(got, sound, 1001);
    ok &= !mmioAscend(h, &ck, 0) && mmioSeek(h, 0, SEEK_CUR) == 1046;
    ck.ckid = mmioFOURCC('L', 'I', 'S', 'T');
    ok &= mmioDescend(h, &ck, &riff, MMIO_FINDCHUNK) == MMIOERR_CHUNKNOTFOUND;
    /* Any chunk, and a RIFF chunk of any form. */
    memset(&riff, 0, sizeof riff);
    ok &= mmioSeek(h, 0, SEEK_SET) == 0 && !mmioDescend(h, &riff, NULL, MMIO_FINDRIFF) && riff.fccType == WAVE;
    memset(&ck, 0, sizeof ck);
    ok &= !mmioDescend(h, &ck, &riff, MMIO_FINDCHUNK) && ck.ckid == FMT;
    ok &= mmioSeek(h, 0, SEEK_END) == 1046;
    return ok;
}

static void a_file_on_disk(void)
{
    HMMIO h = mmioOpenA(path, NULL, MMIO_CREATE | MMIO_WRITE | MMIO_ALLOCBUF);
    check("create", h != NULL);
    if (!h)
        return;
    check("write a WAVE file", write_wave(h));
    check("close", mmioClose(h, 0) == MMSYSERR_NOERROR);
    WCHAR wide[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, path, -1, wide, MAX_PATH);
    h = mmioOpenW(wide, NULL, MMIO_READ | MMIO_ALLOCBUF | MMIO_DENYWRITE);
    check("read it buffered", h && read_wave(h) && !mmioClose(h, 0));
    h = mmioOpenA(path, NULL, MMIO_READ);
    check("read it unbuffered", h && read_wave(h));
    check("no buffer to advance", mmioAdvance(h, NULL, MMIO_READ) == MMIOERR_UNBUFFERED);
    char b[4];
    check("seek", mmioSeek(h, 1046, SEEK_END) == 0 && mmioRead(h, b, 4) == 4 && !memcmp(b, "RIFF", 4) &&
                      mmioSeek(h, 0, SEEK_END) == 1046 && mmioRead(h, b, 4) == 0 &&
                      mmioSeek(h, 1047, SEEK_END) == -1);
    check("a buffer later", !mmioSetBuffer(h, NULL, 100, 0) && mmioSeek(h, 8, SEEK_SET) == 8 &&
                                mmioRead(h, b, 4) == 4 && !memcmp(b, "WAVE", 4));

    /* The documented loop over the buffer itself. */
    MMIOINFO i;
    unsigned sum = 0, n = 0, want = 0;
    mmioSeek(h, 44, SEEK_SET);
    int ok = !mmioGetInfo(h, &i, 0) && i.cchBuffer == 100 && i.hmmio == h &&
             (i.dwFlags & MMIO_ALLOCBUF);
    for (; ok && n < 1001; n++) {
        if (i.pchNext == i.pchEndRead) {
            ok &= !mmioAdvance(h, &i, MMIO_READ);
            if (i.pchNext == i.pchEndRead)
                break;
        }
        sum += (BYTE)*i.pchNext++;
    }
    ok &= !mmioSetInfo(h, &i, 0);
    for (int k = 0; k < 1001; k++)
        want += sound[k];
    check("direct reads", ok && n == 1001 && sum == want && mmioSeek(h, 0, SEEK_CUR) == 1045);
    mmioClose(h, 0);

    /* A buffer of the program's, and one of no size: kept, not used. */
    static char mine[64];
    memset(&i, 0, sizeof i);
    i.pchBuffer = mine;
    i.cchBuffer = sizeof mine;
    h = mmioOpenA(path, &i, MMIO_READ);
    MMIOINFO now;
    check("the program's buffer", h && mmioRead(h, b, 4) == 4 && !memcmp(mine, "RIFF", 4) && !mmioGetInfo(h, &now, 0) &&
                                      now.pchBuffer == mine && !(now.dwFlags & MMIO_ALLOCBUF));
    check("of no size", !mmioSetBuffer(h, mine, 0, 0) && !mmioGetInfo(h, &now, 0) && now.pchBuffer == mine &&
                            now.pchEndWrite == mine && mmioRead(h, b, 4) == 4 && mmioRead(h, b, 4) == 4 &&
                            !memcmp(b, "WAVE", 4) && mmioAdvance(h, NULL, MMIO_READ) == MMIOERR_UNBUFFERED);
    mmioClose(h, 0);
}

static void a_direct_write(void)
{
    MMIOINFO i;
    HMMIO h = mmioOpenA(path, NULL, MMIO_CREATE | MMIO_READWRITE | MMIO_ALLOCBUF);
    int ok = h && !mmioSetBuffer(h, NULL, 64, 0) && !mmioGetInfo(h, &i, 0);
    for (int k = 0; ok && k < 1001; k++) {
        if (i.pchNext == i.pchEndWrite) {
            i.dwFlags |= MMIO_DIRTY;
            ok &= !mmioAdvance(h, &i, MMIO_WRITE);
        }
        *i.pchNext++ = (char)sound[k];
    }
    i.dwFlags |= MMIO_DIRTY;
    static BYTE got[1002];
    ok = ok && !mmioSetInfo(h, &i, 0) && !mmioFlush(h, 0) && mmioSeek(h, 0, SEEK_SET) == 0 &&
         mmioRead(h, (HPSTR)got, 1002) == 1001 && !memcmp(got, sound, 1001);
    check("direct writes", ok && !mmioClose(h, 0));
}

static void files_in_memory(void)
{
    static char file[2048];
    MMIOINFO i = {0};
    i.fccIOProc = FOURCC_MEM;
    i.pchBuffer = file;
    i.cchBuffer = sizeof file;
    HMMIO h = mmioOpenA(NULL, &i, MMIO_CREATE | MMIO_READWRITE);
    check("write into the program's memory", h && write_wave(h));
    check("read it back", mmioSeek(h, 0, SEEK_SET) == 0 && read_wave(h) && !mmioClose(h, 0));
    check("the memory is the file", !memcmp(file, "RIFF", 4) && !memcmp(file + 8, "WAVEfmt ", 8));
    i.cchBuffer = 1046;
    h = mmioOpenA(NULL, &i, MMIO_READ);
    char b[8];
    check("open a file already there", h && read_wave(h) && mmioRead(h, b, 8) == 0);
    mmioClose(h, 0);

    memset(&i, 0, sizeof i);
    i.fccIOProc = FOURCC_MEM;
    i.cchBuffer = 16;
    i.adwInfo[0] = 256;
    h = mmioOpenA(NULL, &i, MMIO_CREATE | MMIO_READWRITE);
    check("memory that grows", h && write_wave(h) && mmioSeek(h, 0, SEEK_SET) == 0 && read_wave(h));
    mmioClose(h, 0);
}

/* A procedure of the program's: the file `sound`, read and seen upside
   down, so that nothing else can have answered. */
static int opened, closed;
static char seen[MAX_PATH];

static LRESULT CALLBACK upside_down(LPSTR p, UINT msg, LPARAM a, LPARAM b)
{
    MMIOINFO *i = (MMIOINFO *)p;
    switch (msg) {
    case MMIOM_OPEN:
        opened++;
        lstrcpynA(seen, (char *)a, MAX_PATH);
        i->adwInfo[1] = 0xFF;
        i->lDiskOffset = 0;
        return 0;
    case MMIOM_CLOSE:
        closed++;
        return 0;
    case MMIOM_READ: {
        LONG n = min((LONG)b, (LONG)sizeof sound - i->lDiskOffset);
        for (LONG k = 0; k < n; k++)
            ((BYTE *)a)[k] = sound[i->lDiskOffset + k] ^ (BYTE)i->adwInfo[1];
        i->lDiskOffset += n;
        return n;
    }
    case MMIOM_SEEK:
        i->lDiskOffset = (LONG)a + (b == SEEK_CUR ? i->lDiskOffset : b == SEEK_END ? (LONG)sizeof sound : 0);
        return i->lDiskOffset;
    case MMIOM_USER + 3:
        return a * 2 + b;
    }
    return -1;
}

static void procedures(void)
{
    FOURCC code = mmioStringToFOURCCA("abc", MMIO_TOUPPER);
    check("a code from text", code == mmioFOURCC('A', 'B', 'C', ' ') && mmioStringToFOURCCW(L"abcd", 0) == mmioFOURCC('a', 'b', 'c', 'd'));
    check("not installed", !mmioInstallIOProcA(code, NULL, MMIO_FINDPROC));
    check("install", mmioInstallIOProcA(code, upside_down, MMIO_INSTALLPROC) == upside_down &&
                         mmioInstallIOProcA(code, NULL, MMIO_FINDPROC) == upside_down);
    HMMIO h = mmioOpenA("some.abc+part", NULL, MMIO_READ | MMIO_ALLOCBUF);
    BYTE b[10];
    int ok = h && mmioSeek(h, 100, SEEK_SET) == 100 && mmioRead(h, (HPSTR)b, 10) == 10;
    for (int k = 0; ok && k < 10; k++)
        ok &= (b[k] ^ 0xFF) == sound[100 + k];
    check("found by the name", ok && opened == 1 && !strcmp(seen, "some.abc+part"));
    check("a message of its own", mmioSendMessage(h, MMIOM_USER + 3, 20, 2) == 42);
    check("closed", !mmioClose(h, 0) && closed == 1);
    check("remove", mmioInstallIOProcA(code, NULL, MMIO_REMOVEPROC) == upside_down &&
                        !mmioInstallIOProcA(code, NULL, MMIO_FINDPROC));
    MMIOINFO i = {0};
    i.pIOProc = upside_down;
    h = mmioOpenW(L"another", &i, MMIO_READ);
    check("given to the open", h && opened == 2 && mmioRead(h, (HPSTR)b, 1) == 1 && (b[0] ^ 0xFF) == sound[0]);
    mmioClose(h, 0);
    check("the built-in ones", mmioInstallIOProcA(FOURCC_DOS, NULL, MMIO_FINDPROC) && mmioInstallIOProcW(FOURCC_MEM, NULL, MMIO_FINDPROC));
}

static void names_and_errors(void)
{
    MMIOINFO i = {0};
    char other[MAX_PATH], name[MAX_PATH];
    lstrcpyA(other, path);
    lstrcatA(other, ".x");
    lstrcpyA(name, other);
    check("a missing file", !mmioOpenA(other, &i, MMIO_READ) && i.wErrorRet == MMIOERR_FILENOTFOUND);
    check("does not exist", !mmioOpenA(name, NULL, MMIO_EXIST));
    check("rename", mmioRenameA(path, other, NULL, 0) == MMSYSERR_NOERROR && mmioOpenA(name, NULL, MMIO_EXIST) &&
                        !lstrcmpiA(name, other));
    check("delete", mmioOpenA(other, NULL, MMIO_DELETE) && GetFileAttributesA(other) == INVALID_FILE_ATTRIBUTES);
    lstrcpyA(name, "c:\\windows\\..\\a.wav");
    check("a full name", mmioOpenA(name, NULL, MMIO_PARSE) && !lstrcmpiA(name, "c:\\a.wav"));
    lstrcpyA(name, "m11");
    check("a temporary name", mmioOpenA(name, NULL, MMIO_GETTEMP) == (HMMIO)MMSYSERR_NOERROR && strlen(name) > 3 &&
                                  mmioOpenA(name, NULL, MMIO_DELETE));
    char b[4];
    check("not a file", mmioRead(NULL, b, 4) == -1 && mmioSeek(NULL, 0, SEEK_SET) == -1 &&
                            mmioClose(NULL, 0) == MMSYSERR_INVALHANDLE);
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(f, "0123456789", 10, &n, NULL);
    SetFilePointer(f, 3, NULL, FILE_BEGIN);
    memset(&i, 0, sizeof i);
    i.adwInfo[0] = (DWORD)(ULONG_PTR)f;
    HMMIO h = mmioOpenA(NULL, &i, MMIO_READ | MMIO_ALLOCBUF);
    check("a file handle, where it stands", h && mmioRead(h, b, 4) == 4 && !memcmp(b, "3456", 4));
    check("left open", !mmioClose(h, MMIO_FHOPEN) && CloseHandle(f));
    DeleteFileA(path);
}

int main(void)
{
    for (int k = 0; k < 1001; k++)
        sound[k] = (BYTE)(k * 31 + k / 256);
    GetTempPathA(MAX_PATH, path);
    lstrcatA(path, "m11_mmio.wav");
    a_file_on_disk();
    a_direct_write();
    files_in_memory();
    procedures();
    names_and_errors();
    printf("m11 mmio: %s\n", bad ? "FAIL" : "pass");
    return bad;
}
