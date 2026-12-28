// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 08 (D119): msvcrt's streams, descriptors and file functions,
// through the public FILE layout. _iob is __iob_func()'s array with a
// 48-byte stride and the standard streams' initial fields; fopen and
// fclose, fwrite and fputs and fputc, fread and fgets and fgetc, getc as
// the legacy macro over _ptr and _cnt (and _filbuf), ungetc, the buffer
// fields after each step, text and binary mode on disk, update streams
// switching between writing and reading, fseek/ftell/fgetpos/fsetpos, feof,
// ferror and clearerr, setvbuf and setbuf, append mode, freopen, _fdopen,
// tmpfile; the descriptors (_open, _creat, _read, _write, _lseeki64,
// _telli64, _filelengthi64, _dup, _dup2, _setmode, _isatty, _fstat64,
// _get_osfhandle, _open_osfhandle, _close) with their errno and doserrno;
// the file system by name (_stat64, _access, _chmod, rename, _unlink,
// remove, _mkdir, _chdir, _getcwd, _rmdir, _fullpath, _utime64);
// getenv, _putenv and _environ. It ends with a line written to stdout by
// fputs and an atexit function, which only exit's flush makes appear.
// The program's own lines go out through WriteFile. Where Wine and Windows
// differ (native run C11, D1464) nothing is printed: _fmode, an odd size of
// setvbuf and some of what stays in doserrno are m11_msvcrt_repairs' to check.

#include "k32.h"

typedef struct iobuf {
    char *_ptr;
    int _cnt;
    char *_base;
    int _flag;
    int _file;
    int _charbuf;
    int _bufsiz;
    char *_tmpfname;
} MFILE;

struct stat64 {
    unsigned st_dev;
    unsigned short st_ino, st_mode;
    short st_nlink, st_uid, st_gid;
    unsigned st_rdev;
    long long st_size, st_atime, st_mtime, st_ctime;
};

struct utimbuf64 {
    long long actime, modtime;
};

__declspec(dllimport) extern MFILE _iob[];
#undef _environ
__declspec(dllimport) extern char **_environ;
__declspec(dllimport) MFILE *__cdecl __iob_func(void);
__declspec(dllimport) MFILE *__cdecl fopen(const char *, const char *);
__declspec(dllimport) MFILE *__cdecl freopen(const char *, const char *, MFILE *);
__declspec(dllimport) MFILE *__cdecl _fdopen(int, const char *);
__declspec(dllimport) MFILE *__cdecl tmpfile(void);
__declspec(dllimport) int __cdecl fclose(MFILE *);
__declspec(dllimport) int __cdecl fputs(const char *, MFILE *);
__declspec(dllimport) int __cdecl fputc(int, MFILE *);
__declspec(dllimport) int __cdecl putc(int, MFILE *);
__declspec(dllimport) int __cdecl fgetc(MFILE *);
__declspec(dllimport) int __cdecl getc(MFILE *);
__declspec(dllimport) int __cdecl _filbuf(MFILE *);
__declspec(dllimport) int __cdecl ungetc(int, MFILE *);
__declspec(dllimport) char *__cdecl fgets(char *, int, MFILE *);
__declspec(dllimport) size_t __cdecl fread(void *, size_t, size_t, MFILE *);
__declspec(dllimport) size_t __cdecl fwrite(const void *, size_t, size_t, MFILE *);
__declspec(dllimport) int __cdecl fflush(MFILE *);
__declspec(dllimport) int __cdecl fseek(MFILE *, long, int);
__declspec(dllimport) long __cdecl ftell(MFILE *);
__declspec(dllimport) int __cdecl fgetpos(MFILE *, long long *);
__declspec(dllimport) int __cdecl fsetpos(MFILE *, const long long *);
__declspec(dllimport) int __cdecl feof(MFILE *);
__declspec(dllimport) int __cdecl ferror(MFILE *);
__declspec(dllimport) void __cdecl clearerr(MFILE *);
__declspec(dllimport) int __cdecl setvbuf(MFILE *, char *, int, size_t);
__declspec(dllimport) void __cdecl setbuf(MFILE *, char *);
__declspec(dllimport) int __cdecl _fileno(MFILE *);
__declspec(dllimport) int __cdecl _open(const char *, int, ...);
__declspec(dllimport) int __cdecl _creat(const char *, int);
__declspec(dllimport) int __cdecl _read(int, void *, unsigned);
__declspec(dllimport) int __cdecl _write(int, const void *, unsigned);
__declspec(dllimport) int __cdecl _close(int);
__declspec(dllimport) long long __cdecl _lseeki64(int, long long, int);
__declspec(dllimport) long long __cdecl _telli64(int);
__declspec(dllimport) long long __cdecl _filelengthi64(int);
__declspec(dllimport) int __cdecl _dup(int);
__declspec(dllimport) int __cdecl _dup2(int, int);
__declspec(dllimport) int __cdecl _setmode(int, int);
__declspec(dllimport) int __cdecl _isatty(int);
__declspec(dllimport) int __cdecl _fstat64(int, struct stat64 *);
__declspec(dllimport) int __cdecl _stat64(const char *, struct stat64 *);
__declspec(dllimport) intptr_t __cdecl _get_osfhandle(int);
__declspec(dllimport) int __cdecl _open_osfhandle(intptr_t, int);
__declspec(dllimport) int __cdecl _access(const char *, int);
__declspec(dllimport) int __cdecl _chmod(const char *, int);
__declspec(dllimport) int __cdecl _unlink(const char *);
__declspec(dllimport) int __cdecl _mkdir(const char *);
__declspec(dllimport) int __cdecl _rmdir(const char *);
__declspec(dllimport) int __cdecl _chdir(const char *);
__declspec(dllimport) char *__cdecl _getcwd(char *, int);
__declspec(dllimport) char *__cdecl _fullpath(char *, const char *, size_t);
__declspec(dllimport) int __cdecl _utime64(const char *, struct utimbuf64 *);
__declspec(dllimport) int *__cdecl _errno(void);
__declspec(dllimport) unsigned long *__cdecl __doserrno(void);
// remove, rename, getenv, _putenv, exit and atexit come from <windows.h>'s
// <stdlib.h>/<stdio.h> declarations, without dllimport: they bind to
// libmsvcrt_state.a's import thunks.
int __cdecl remove(const char *);
int __cdecl rename(const char *, const char *);

#define IOSETVBUF 0x400
#define O_RDONLY 0
#define O_WRONLY 1
#define O_RDWR 2
#define O_CREAT 0x100
#define O_TRUNC 0x200
#define O_EXCL 0x400
#define O_TEXT 0x4000
#define O_BINARY 0x8000
#define S_IREAD 0x100
#define S_IWRITE 0x80

#define in (&_iob[0])
#define out_ (&_iob[1])

static int differ(const char *a, const char *b, int n) {
    for (int i = 0; i < n; i++)
        if (a[i] != b[i])
            return 1;
    return 0;
}

// The legacy header's getc macro: the fields first, _filbuf when they
// run out.
#define GETC(f) (--(f)->_cnt >= 0 ? 0xff & *(f)->_ptr++ : _filbuf(f))

static void fields(const char *tag, MFILE *f) {
    out(tag);
    out(" flag=");
    hex(f->_flag & ~IOSETVBUF);
    if (!f->_base) {
        // A stream with no buffer yet; its other fields are not compared.
        out(" no buffer\n");
        return;
    }
    out(" cnt=");
    dec(f->_cnt);
    out(" bufsiz=");
    dec(f->_bufsiz);
    out(" pending=");
    dec(f->_ptr - f->_base);
    out("\n");
}

static void num(const char *label, long long v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

// A call's result with errno and doserrno, which are then cleared.
static void err(const char *label, long long r) {
    out(label);
    out(" ");
    dec(r);
    out(" errno=");
    dec(*_errno());
    out(" doserrno=");
    dec(*__doserrno());
    out("\n");
    *_errno() = 0;
    *__doserrno() = 0;
}

// The same for a call that Wine leaves another doserrno behind than Windows.
static void err_alone(const char *label, long long r) {
    out(label);
    out(" ");
    dec(r);
    out(" errno=");
    dec(*_errno());
    out("\n");
    *_errno() = 0;
    *__doserrno() = 0;
}

static void standard_streams(void) {
    check("_iob is __iob_func()", _iob == __iob_func());
    num("stride", (char *)&_iob[1] - (char *)&_iob[0]);
    num("sizeof FILE", sizeof(MFILE));
    for (int i = 0; i < 3; i++) {
        MFILE *f = &_iob[i];
        out("std ");
        dec(i);
        out(" file=");
        dec(f->_file);
        out(" flag=");
        hex(f->_flag);
        check(" empty", !f->_ptr && !f->_base && !f->_cnt && !f->_bufsiz && !f->_tmpfname);
    }
    check("stdin's fileno", _fileno(in) == 0 && _fileno(out_) == 1);
}

static void text_file(void) {
    MFILE *f = fopen("text.txt", "w");
    fields("w open", f);
    num("fputs", fputs("line1\nline2\n", f));
    fields("w after 12", f);
    num("fputc", fputc('x', f));
    num("putc", putc('\n', f));
    num("fwrite", fwrite("end\n", 1, 4, f));
    num("ftell", ftell(f));
    num("fclose", fclose(f));

    f = fopen("text.txt", "rb");
    char raw[64];
    num("binary size", fread(raw, 1, sizeof raw, f));
    check("binary has CR LF", raw[5] == '\r' && raw[6] == '\n');
    num("binary feof", feof(f));
    fclose(f);

    f = fopen("text.txt", "r");
    fields("r open", f);
    num("fgetc", fgetc(f));
    fields("r after fgetc", f);
    num("ftell", ftell(f));
    num("ungetc", ungetc('L', f));
    fields("r after ungetc", f);
    num("ftell", ftell(f));
    char line[32];
    fgets(line, sizeof line, f);
    str("fgets", line);
    // The rest through the getc macro.
    char rest[32];
    int n = 0, c;
    while ((c = GETC(f)) != -1)
        rest[n++] = (char)c;
    rest[n] = 0;
    str("macro getc", rest);
    num("feof", feof(f));
    num("ferror", ferror(f));
    num("fgetc at end", fgetc(f));
    clearerr(f);
    num("feof after clearerr", feof(f));
    num("fseek end", fseek(f, 0, 2));
    num("ftell end", ftell(f));
    num("fseek -4 cur", fseek(f, -4, 1));
    num("ftell", ftell(f));
    fgets(line, sizeof line, f);
    str("fgets", line);
    fclose(f);

    // _filbuf on a fresh stream, as the macro calls it.
    f = fopen("text.txt", "r");
    f->_cnt--;
    num("_filbuf", _filbuf(f));
    fields("after _filbuf", f);
    num("getc", getc(f));
    fclose(f);

    // A write to a read-only stream fails.
    f = fopen("text.txt", "r");
    num("fputc on r", fputc('z', f));
    check("ferror set", ferror(f) != 0);
    fclose(f);
}

static void update_streams(void) {
    MFILE *f = fopen("upd.txt", "w+");
    fields("w+ open", f);
    fputs("abc\ndef\n", f);
    fields("w+ written", f);
    num("ftell", ftell(f));
    fseek(f, 0, 0);
    fields("w+ rewound", f);
    num("fgetc", fgetc(f));
    fields("w+ reading", f);
    num("ftell", ftell(f));
    long long pos;
    num("fgetpos", fgetpos(f, &pos));
    num("pos", pos);
    num("fgetc", fgetc(f));
    num("fsetpos", fsetpos(f, &pos));
    num("fgetc again", fgetc(f));
    fseek(f, 0, 2);
    fields("w+ at end", f);
    num("ftell", ftell(f));
    char line[16];
    check("fgets at end is NULL", fgets(line, sizeof line, f) == 0);
    fields("w+ eof", f);
    fseek(f, 0, 2);
    fputs("ghi\n", f);
    fseek(f, 0, 0);
    char all[32] = {0};
    num("fread all", fread(all, 1, sizeof all - 1, f));
    str("content", all);
    fclose(f);

    f = fopen("upd.txt", "a");
    fputs("x\n", f);
    fields("a written", f);
    num("ftell", ftell(f));
    fclose(f);
    f = fopen("upd.txt", "rb");
    num("size after append", fread(all, 1, sizeof all, f));
    fclose(f);
}

static void buffers(void) {
    MFILE *f = fopen("upd.txt", "r");
    num("setvbuf nbf", setvbuf(f, 0, 4, 0));
    fields("nbf", f);
    check("nbf buffer is _charbuf", f->_base == (char *)&f->_charbuf);
    num("fgetc", fgetc(f));
    fields("nbf read", f);
    fclose(f);

    f = fopen("upd.txt", "r");
    num("setvbuf fbf 100", setvbuf(f, 0, 0, 100));
    fields("fbf", f);
    num("fgetc", fgetc(f));
    fields("fbf read", f);
    num("setvbuf bad mode", setvbuf(f, 0, 3, 100));
    num("setvbuf bad size", setvbuf(f, 0, 0, 1));
    fclose(f);

    static char mine[512];
    f = fopen("buf.txt", "w");
    setbuf(f, mine);
    fields("setbuf", f);
    check("setbuf uses the buffer", f->_base == mine);
    fputs("hello", f);
    check("bytes in my buffer", mine[0] == 'h' && mine[4] == 'o');
    num("fflush", fflush(f));
    fields("flushed", f);
    fclose(f);

    // A write bigger than the buffer, and reading it back in pieces.
    static char big[10000], back[10000];
    for (int i = 0; i < (int)sizeof big; i++)
        big[i] = (char)(i * 7);
    f = fopen("big.bin", "wb");
    fputc('!', f);
    num("fwrite big", fwrite(big, 1, sizeof big, f));
    fields("big written", f);
    num("ftell", ftell(f));
    fclose(f);
    f = fopen("big.bin", "rb");
    num("fgetc", fgetc(f));
    num("fread 3000", fread(back, 1, 3000, f));
    num("fread rest", fread(back + 3000, 1, 9000, f));
    check("same bytes", !differ(big, back, sizeof big));
    num("feof", feof(f));
    num("fread records", fread(back, 100, 5, f));
    fclose(f);
}

static void reopening(void) {
    MFILE *f = fopen("one.txt", "w");
    fputs("one", f);
    MFILE *g = freopen("two.txt", "w", f);
    check("freopen returns the stream", g == f);
    fputs("two", g);
    fclose(g);
    char b[8] = {0};
    f = fopen("one.txt", "r");
    fread(b, 1, 7, f);
    str("one.txt", b);
    fclose(f);

    int fd = _open("two.txt", O_RDONLY);
    f = _fdopen(fd, "r");
    check("_fdopen keeps the fd", _fileno(f) == fd);
    fgets(b, sizeof b, f);
    str("two.txt", b);
    fclose(f);
    err("fd closed with its stream", _close(fd));

    f = tmpfile();
    check("tmpfile", f != 0);
    fputs("temp\n", f);
    fseek(f, 0, 0);
    fgets(b, sizeof b, f);
    str("tmpfile read back", b);
    num("tmpfile fclose", fclose(f));

    err("fopen missing", (long long)(intptr_t)fopen("no/such/file", "r"));
    err("fopen bad mode", (long long)(intptr_t)fopen("one.txt", "q"));
}

static void descriptors(void) {
    int fd = _open("desc.txt", O_CREAT | O_TRUNC | O_RDWR, S_IREAD | S_IWRITE);
    check("_open", fd >= 3);
    num("_write text", _write(fd, "a\nb\n", 4));
    num("_telli64", _telli64(fd));
    num("_filelengthi64", _filelengthi64(fd));
    num("_lseeki64 set", _lseeki64(fd, 0, 0));
    char b[16];
    num("_read text", _read(fd, b, sizeof b));
    num("old mode", _setmode(fd, O_BINARY));
    num("old mode", _setmode(fd, O_BINARY));
    err_alone("bad mode", _setmode(fd, 0x1234));
    _lseeki64(fd, 0, 0);
    num("_read binary", _read(fd, b, sizeof b));
    num("_read at end", _read(fd, b, sizeof b));
    num("_isatty file", _isatty(fd));
    struct stat64 s;
    num("_fstat64", _fstat64(fd, &s));
    out("fstat mode=");
    hex(s.st_mode);
    out(" size=");
    dec(s.st_size);
    out(" nlink=");
    dec(s.st_nlink);
    out("\n");
    check("_get_osfhandle", _get_osfhandle(fd) != -1);
    int d = _dup(fd);
    check("_dup is new", d > fd);
    num("_lseeki64 via dup", _lseeki64(d, 1, 0));
    num("shared position", _telli64(fd));
    num("_dup2", _dup2(fd, 30));
    num("_telli64 30", _telli64(30));
    err("_close 30", _close(30));
    err("_close dup", _close(d));
    err("_close", _close(fd));
    err("_close again", _close(fd));
    err("_read bad", _read(99, b, 1));
    err("_write bad", _write(-1, b, 1));
    err_alone("_lseeki64 bad origin", _lseeki64(0, 0, 7));
    err("_get_osfhandle bad", _get_osfhandle(77));
    err("_open excl", _open("desc.txt", O_CREAT | O_EXCL | O_WRONLY, S_IWRITE));
    err("_open missing", _open("missing.txt", O_RDONLY));

    HANDLE h = CreateFileA("desc.txt", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    fd = _open_osfhandle((intptr_t)h, O_TEXT);
    check("_open_osfhandle", fd >= 3 && _get_osfhandle(fd) == (intptr_t)h);
    num("_read text", _read(fd, b, sizeof b));
    err("_close", _close(fd));

    fd = _creat("ro.txt", S_IREAD);
    num("_write", _write(fd, "ro\n", 3));
    _close(fd);
    num("_access exists", _access("ro.txt", 0));
    *_errno() = 0;
    *__doserrno() = 0;
    err("_access write", _access("ro.txt", 2));
    err("_access missing", _access("missing.txt", 0));
    err("_chmod", _chmod("ro.txt", S_IREAD | S_IWRITE));
    err("_access write", _access("ro.txt", 2));
}

static void file_system(void) {
    struct stat64 s;
    err("_stat64 file", _stat64("desc.txt", &s));
    out("stat mode=");
    hex(s.st_mode);
    out(" size=");
    dec(s.st_size);
    out(" nlink=");
    dec(s.st_nlink);
    out("\n");
    struct utimbuf64 t = {1000000000, 1234567890};
    err("_utime64", _utime64("desc.txt", &t));
    _stat64("desc.txt", &s);
    num("mtime", s.st_mtime);
    err_alone("_stat64 missing", _stat64("missing.txt", &s));
    err_alone("_stat64 wildcard", _stat64("*.txt", &s));
    err("_mkdir", _mkdir("dir"));
    err("_mkdir again", _mkdir("dir"));
    err("_stat64 dir", _stat64("dir", &s));
    out("dir mode=");
    hex(s.st_mode);
    out("\n");
    err("_chdir", _chdir("dir"));
    char cwd[300];
    char *r = _getcwd(cwd, sizeof cwd);
    int n = 0;
    while (r && r[n])
        n++;
    str("cwd ends", r && n > 4 ? r + n - 4 : "?");
    err("_getcwd small", (long long)(intptr_t)_getcwd(cwd, 2));
    err("_chdir up", _chdir(".."));
    err("_rmdir", _rmdir("dir"));
    err("_rmdir again", _rmdir("dir"));
    r = _fullpath(cwd, "a\\..\\b.txt", sizeof cwd);
    n = 0;
    while (r && r[n])
        n++;
    str("_fullpath ends", r && n > 6 ? r + n - 6 : "?");
    err("_fullpath small", (long long)(intptr_t)_fullpath(cwd, "a\\b.txt", 3));
    err("rename", rename("ro.txt", "ro2.txt"));
    err("rename missing", rename("ro.txt", "ro3.txt"));
    err("_unlink", _unlink("ro2.txt"));
    err("_unlink again", _unlink("ro2.txt"));
    const char *names[] = {"text.txt", "upd.txt", "buf.txt", "big.bin", "one.txt", "two.txt", "desc.txt"};
    int removed = 0;
    for (int i = 0; i < 7; i++)
        removed += remove(names[i]) == 0;
    num("removed", removed);
}

static void environment(void) {
    err("_putenv", _putenv("MSVCRT_STDIO_X=one"));
    str("getenv", getenv("msvcrt_stdio_x"));
    int found = 0;
    for (char **e = _environ; *e; e++)
        found += same(*e, "MSVCRT_STDIO_X=one");
    num("in _environ", found);
    char v[16];
    check("in the OS environment", GetEnvironmentVariableA("MSVCRT_STDIO_X", v, sizeof v) == 3 && same(v, "one"));
    err("_putenv again", _putenv("MSVCRT_STDIO_X=two"));
    str("getenv", getenv("MSVCRT_STDIO_X"));
    err("_putenv remove", _putenv("MSVCRT_STDIO_X="));
    check("getenv removed", getenv("MSVCRT_STDIO_X") == 0);
    check("OS removed", GetEnvironmentVariableA("MSVCRT_STDIO_X", v, sizeof v) == 0);
    check("getenv missing", getenv("MSVCRT_STDIO_NONE") == 0);
}

static void __cdecl at_exit(void) { fputs("atexit wrote this through stdout\n", out_); }

void entry(void) {
    standard_streams();
    text_file();
    update_streams();
    buffers();
    reopening();
    descriptors();
    file_system();
    environment();
    atexit(at_exit);
    fputs("buffered on stdout until exit\n", out_);
    exit(0);
}
