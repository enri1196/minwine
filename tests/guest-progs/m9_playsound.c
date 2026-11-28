// level: kernel32-only
// link: winmm advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
// rc: m9_playsound.rc
//
// M9 Task 33 slice 5 (D518): PlaySound and sndPlaySound over waveOut,
// self-checking (oracle = no: Wine's winmm is not Windows'). Every value
// checked with EQ/YES is Windows' answer in native runs r1 to r4 of
// m9_winmm_probe (r4, run 46186161982, had a wave device;
// docs/m9-evidence/task33-winmm-probe-r<N>-windows/, the `ps-*` lines) or
// the documented rule; the lines marked [minwine] check D518's choices and
// recorded differences, and are only observed natively.
//
// Case m9_playsound runs it under the audio-loopback profile (D470, D476),
// inside the profile's own PipeWire instance, whose render default is
// `minwine test sink`. xtask records the sink's monitor and checks two
// tones: left 550 Hz at 0.5 for 600 ms from PlaySound(SND_MEMORY |
// SND_SYNC), then right 1210 Hz at 0.25 for 600 ms from PlaySound(
// SND_FILENAME | SND_SYNC) of a file written to the temporary directory,
// each other channel silent. Every other sound is digital silence, checked
// by its answers and its timing: a synchronous sound returns once played,
// an asynchronous one at once, SND_NOSTOP yields while one plays.
//
// Families: tone, stop, async, loop, file, resource (an embedded WAVE
// resource, m9_playsound.rc), riff, alias (registry aliases the program
// writes under HKCU\AppEvents\Schemes and deletes), snd, flags, threads.
// Each prints "<family>: ok" or one "FAIL <family> <what> <got>" line per
// failed check, then "m9 playsound: pass|fail"; the exit code is the
// failures (at most 255). Times are compared, never printed.
//
// Native mode (D496 item 2, as m9_waveout's, D515 item 4): without
// minwine's combase export `minwine_com_set_pump` the program prints
// "observe native yes", prints every failed check as "differs <family>
// <what> got <x> want <y>" and the [minwine] values as "observe" lines.
// With no wave device it prints "observe no-device" and passes.

#include "k32.h"
#include <mmsystem.h>
#include <mmreg.h>

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

static int failures, fam_failures, native_;
static const char *fam_;

static void begin(const char *fam) {
    fam_ = fam;
    fam_failures = 0;
}

static void chk(const char *what, long long got, long long want, int ok) {
    if (ok)
        return;
    failures++;
    fam_failures++;
    out(native_ ? "differs " : "FAIL ");
    out(fam_);
    out(" ");
    out(what);
    out(native_ ? " got " : " ");
    dec(got);
    if (native_) {
        out(" want ");
        dec(want);
    }
    out("\n");
}

static void eq(const char *what, long long got, long long want) {
    chk(what, got, want, got == want);
}

#define EQ(what, got, want) eq(what, (long long)(got), (long long)(want))
#define YES(what, cond) eq(what, (cond) ? 1 : 0, 1)

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

/// A [minwine] value: checked under minwine, printed natively.
static void mw(const char *what, long long got, long long want) {
    if (native_) {
        out("observe ");
        out(fam_);
        out(" ");
        out(what);
        out(" ");
        dec(got);
        out("\n");
    } else {
        EQ(what, got, want);
    }
}

static long long now_ms(void) {
    LARGE_INTEGER c, f;
    QueryPerformanceCounter(&c);
    QueryPerformanceFrequency(&f);
    return c.QuadPart * 1000 / f.QuadPart;
}

// ------------------------------------------------------------ one call

/// The last call's result, last error and duration.
static long long r_, ms_;
static DWORD e_;

#define CALL(expr)                                                                                                     \
    do {                                                                                                               \
        long long t0_ = now_ms();                                                                                      \
        SetLastError(0);                                                                                               \
        r_ = (long long)(expr);                                                                                        \
        e_ = GetLastError();                                                                                           \
        ms_ = now_ms() - t0_;                                                                                          \
    } while (0)

/// The call's result and last error against r1 to r4's.
#define WANT(what, expr, ret, err)                                                                                     \
    do {                                                                                                               \
        CALL(expr);                                                                                                    \
        EQ(what, r_, ret);                                                                                             \
        EQ(what "-error", e_, err);                                                                                    \
    } while (0)

/// A [minwine] result and last error.
#define MW(what, expr, ret, err)                                                                                       \
    do {                                                                                                               \
        CALL(expr);                                                                                                    \
        mw(what, r_, ret);                                                                                             \
        mw(what "-error", e_, err);                                                                                    \
    } while (0)

// ------------------------------------------------------------ images

#define PI 3.14159265358979323846

static double cosine(double x) {
    double term = 1, sum = 1;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k - 1) * (2 * k));
        sum += term;
    }
    return sum;
}
static double sine(double x) {
    double term = x, sum = x;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k) * (2 * k + 1));
        sum += term;
    }
    return sum;
}

static void put16(unsigned char *b, unsigned v) {
    b[0] = (unsigned char)v, b[1] = (unsigned char)(v >> 8);
}
static void put32(unsigned char *b, DWORD v) {
    put16(b, v & 0xffff), put16(b + 2, v >> 16);
}
static void tag4(unsigned char *b, const char *t) {
    b[0] = t[0], b[1] = t[1], b[2] = t[2], b[3] = t[3];
}

/// A 44-byte RIFF/WAVE header for `len` data bytes; the data follows.
static void wav_header(unsigned char *b, WORD tag, WORD ch, DWORD rate, WORD bits, DWORD len) {
    WORD align = (WORD)(ch * (bits / 8));
    tag4(b, "RIFF");
    put32(b + 4, 36 + len);
    tag4(b + 8, "WAVE");
    tag4(b + 12, "fmt ");
    put32(b + 16, 16);
    put16(b + 20, tag);
    put16(b + 22, ch);
    put32(b + 24, rate);
    put32(b + 28, rate * align);
    put16(b + 32, align);
    put16(b + 34, bits);
    tag4(b + 36, "data");
    put32(b + 40, len);
}

#define R44 44100
#define TONE_FRAMES (R44 * 600 / 1000)
#define TONE_BYTES (TONE_FRAMES * 4)
#define LONG_BYTES (R44 * 2 * 4)    // 2 s of 44100 Hz 16-bit stereo
#define SHORT_BYTES (R44 / 5 * 4)   // 200 ms
#define P_BYTES 4410                // the probe's 100 ms of 22050 Hz mono 16-bit

static unsigned char tone_l_[44 + TONE_BYTES]; // left 550 Hz at 0.5
static unsigned char tone_r_[44 + TONE_BYTES]; // right 1210 Hz at 0.25
static unsigned char long_[44 + LONG_BYTES];   // silence
static unsigned char short_[44 + SHORT_BYTES]; // silence
static unsigned char probe_[44 + P_BYTES];     // silence, as r1 to r4's `wav_`
static unsigned char img_[2048];               // the riff family's images

static void tone(unsigned char *b, int hz, double peak, int right) {
    wav_header(b, WAVE_FORMAT_PCM, 2, R44, 16, TONE_BYTES);
    short *s = (short *)(b + 44);
    double w = 2 * PI * hz / R44, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < TONE_FRAMES; i++) {
        double v = peak * 32767 * y;
        s[2 * i + right] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        s[2 * i + !right] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

// ------------------------------------------------------------ files

static WCHAR tmp_[MAX_PATH], path_r_[MAX_PATH], path_s_[MAX_PATH], path_t_[MAX_PATH], path_x_[MAX_PATH];
static char path_a_[MAX_PATH];

static void wcat(WCHAR *d, const WCHAR *a, const WCHAR *b) {
    int n = 0;
    for (; *a; a++)
        d[n++] = *a;
    for (; *b; b++)
        d[n++] = *b;
    d[n] = 0;
}

static int write_file(const WCHAR *path, const void *data, DWORD n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w = 0;
    BOOL ok = WriteFile(f, data, n, &w, 0);
    CloseHandle(f);
    return ok && w == n;
}

static void paths(void) {
    GetTempPathW(MAX_PATH, tmp_);
    wcat(path_r_, tmp_, L"m9_playsound_r.wav");
    wcat(path_s_, tmp_, L"m9_playsound_s.wav");
    wcat(path_t_, tmp_, L"m9_playsound_t.wav");
    wcat(path_x_, tmp_, L"m9_playsound_s");
    int n = (int)GetTempPathA(MAX_PATH, path_a_);
    const char *f = "m9_playsound_s.wav";
    while (*f)
        path_a_[n++] = *f++;
    path_a_[n] = 0;
}

// ------------------------------------------------------------ tone

static void family_tone(void) {
    begin("tone");
    // Left 550 Hz at 0.5 from memory (r4 `ps-mem-sync 1 0`: TRUE once played).
    WANT("mem-sync", PlaySoundW((LPCWSTR)tone_l_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("mem-sync waited for the tone", ms_ >= 550);
    Sleep(150);
    // Right 1210 Hz at 0.25 from a file (r4 `ps-file-sync 1 0`).
    YES("tone file written", write_file(path_r_, tone_r_, sizeof tone_r_));
    WANT("file-sync", PlaySoundW(path_r_, 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("file-sync waited for the tone", ms_ >= 550);
    DeleteFileW(path_r_);
    Sleep(150);
    end();
}

// ------------------------------------------------------------ stop

static void family_stop(void) {
    begin("stop");
    // r4 `ps-null 1 0`, `ps-purge 1 0`, `ps-snd-null 1 0`.
    WANT("null", PlaySoundW(0, 0, 0), 1, 0);
    WANT("purge", PlaySoundW(0, 0, SND_PURGE), 1, 0);
    WANT("snd-null", sndPlaySoundW(0, 0), 1, 0);
    WANT("null-a", PlaySoundA(0, 0, 0), 1, 0);
    // [minwine] A success leaves the last error as it was.
    SetLastError(1234);
    PlaySoundW(0, 0, 0);
    mw("null-keeps-last-error", GetLastError(), 1234);
    end();
}

// ------------------------------------------------------------ async

static void family_async(void) {
    begin("async");
    // r4 `ps-mem-async 1 0 6.3` ms.
    WANT("long", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 1, 0);
    YES("long returned at once", ms_ < 300);
    Sleep(100);
    // r4 `ps-mem-nostop-while-looping 0 0`: NOSTOP yields to a playing sound.
    WANT("nostop-while-playing",
         PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT), 0, 0);
    // A NULL name stops it (r4 `ps-stop-loop 1 0 11.2` ms).
    WANT("purge", PlaySoundW(0, 0, SND_PURGE), 1, 0);
    YES("purge returned soon", ms_ < 600);
    // Nothing plays now: NOSTOP plays, synchronously.
    WANT("nostop-after", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_SYNC | SND_NOSTOP | SND_NODEFAULT), 1, 0);
    YES("nostop-after played", ms_ >= 150);
    // A synchronous sound stops the asynchronous one rather than waiting.
    WANT("long-again", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 1, 0);
    Sleep(100);
    WANT("sync-replaces", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("sync-replaces played", ms_ >= 150);
    YES("sync-replaces did not wait for the long one", ms_ < 1500);
    end();
}

// ------------------------------------------------------------ loop

static long long th_r_, th_ms_;

static DWORD WINAPI loop_sync_thread(LPVOID p) {
    (void)p;
    long long t0 = now_ms();
    th_r_ = PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_LOOP | SND_NODEFAULT);
    th_ms_ = now_ms() - t0;
    return 0;
}

static void family_loop(void) {
    begin("loop");
    // r4 `ps-mem-async-loop 1 0`.
    WANT("loop", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT), 1, 0);
    YES("loop returned at once", ms_ < 300);
    // Past three passes it still plays (r4 `ps-mem-nostop-while-looping 0 0`).
    Sleep(700);
    WANT("nostop-while-looping",
         PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT), 0, 0);
    // A new sound replaces the loop: once it ended, nothing plays.
    WANT("replace", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 1, 0);
    Sleep(500);
    WANT("nostop-after-replace", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_SYNC | SND_NOSTOP | SND_NODEFAULT),
         1, 0);
    YES("nostop-after-replace played", ms_ >= 150);
    // A NULL name stops a loop (r4 `ps-stop-loop 1 0 11.2` ms).
    WANT("loop-again", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT), 1, 0);
    Sleep(300);
    WANT("stop-loop", PlaySoundW(0, 0, 0), 1, 0);
    YES("stop-loop returned soon", ms_ < 600);
    WANT("nostop-after-stop", PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_SYNC | SND_NOSTOP | SND_NODEFAULT), 1,
         0);
    // [minwine] SND_LOOP without SND_ASYNC plays once, synchronously (D518
    // item 4, to check); a helper thread, stopped after 1.5 s if needed.
    HANDLE t = CreateThread(0, 0, loop_sync_thread, 0, 0, 0);
    int by_itself = WaitForSingleObject(t, 1500) == WAIT_OBJECT_0;
    if (!by_itself) {
        PlaySoundW(0, 0, 0);
        WaitForSingleObject(t, 5000);
    }
    CloseHandle(t);
    mw("loop-sync-returned-by-itself", by_itself, 1);
    mw("loop-sync-result", th_r_, 1);
    mw("loop-sync-one-pass", th_ms_ >= 150 && th_ms_ < 1000, 1);
    end();
}

// ------------------------------------------------------------ file

static void family_file(void) {
    begin("file");
    YES("file written", write_file(path_s_, short_, sizeof short_));
    // r4 `ps-file-sync 1 0`, `ps-file-async 1 0`, `ps-file-noflag 1 0`.
    WANT("sync", PlaySoundW(path_s_, 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("sync played", ms_ >= 150);
    WANT("async", PlaySoundW(path_s_, 0, SND_FILENAME | SND_ASYNC | SND_NODEFAULT), 1, 0);
    YES("async returned at once", ms_ < 300);
    Sleep(400);
    WANT("noflag", PlaySoundW(path_s_, 0, SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("noflag played", ms_ >= 150);
    WANT("a", PlaySoundA(path_a_, 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("a played", ms_ >= 150);
    // r1 to r4 `ps-file-missing-nodefault 0 2`.
    WANT("missing-nodefault", PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 0,
         2);
    // [minwine] Without a sound scheme there is no default sound (r4
    // `ps-file-missing-default 1 0` played Windows' default).
    MW("missing-default", PlaySoundW(L"minwine-no-such-file.wav", 0, SND_FILENAME | SND_SYNC), 0, 2);
    // [minwine] No extension is added (D518 item 2, to check).
    MW("no-extension-added", PlaySoundW(path_x_, 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 0, 2);
    // [minwine] SND_ALIAS with SND_FILENAME is the alias only (to check).
    MW("alias-and-existing-file", PlaySoundW(path_s_, 0, SND_ALIAS | SND_FILENAME | SND_SYNC | SND_NODEFAULT), 0, 2);
    // [minwine] A file cut inside its data chunk is refused (to check).
    YES("cut file written", write_file(path_t_, short_, 44 + 100));
    MW("cut", PlaySoundW(path_t_, 0, SND_FILENAME | SND_SYNC | SND_NODEFAULT), 0, 0);
    DeleteFileW(path_t_);
    end();
}

// ------------------------------------------------------------ resource

static void family_resource(void) {
    begin("resource");
    HMODULE self = GetModuleHandleW(0);
    // m9_playsound.rc: TONE, type WAVE, 300 ms of 8-bit silence.
    WANT("sync", PlaySoundW(L"TONE", self, SND_RESOURCE | SND_SYNC | SND_NODEFAULT), 1, 0);
    YES("sync played", ms_ >= 250);
    WANT("a", PlaySoundA("TONE", self, SND_RESOURCE | SND_SYNC | SND_NODEFAULT), 1, 0);
    // [minwine] A NULL module is the executable.
    MW("null-module", PlaySoundW(L"TONE", 0, SND_RESOURCE | SND_SYNC | SND_NODEFAULT), 1, 0);
    // FindResource's error (r1 to r4 `ps-resource-missing 0 1812`, a
    // program without resources; this one has some).
    CALL(PlaySoundW(L"NOSUCH", self, SND_RESOURCE | SND_SYNC | SND_NODEFAULT));
    EQ("missing", r_, 0);
    YES("missing-error is a resource error", e_ == 1812 || e_ == 1813 || e_ == 1814);
    // "Playing WAVE Resources": sndPlaySound of the locked resource.
    HRSRC r = FindResourceW(self, L"TONE", L"WAVE");
    void *p = r ? LockResource(LoadResource(self, r)) : 0;
    YES("resource found", p != 0);
    if (p) {
        WANT("snd-locked", sndPlaySoundW((LPCWSTR)p, SND_MEMORY | SND_SYNC | SND_NODEFAULT), 1, 0);
        YES("snd-locked played", ms_ >= 250);
    }
    end();
}

// ------------------------------------------------------------ riff

/// An image in img_: a RIFF/WAVE header, then `n` chunk bytes from `c`.
static const void *image(const unsigned char *c, DWORD n) {
    tag4(img_, "RIFF");
    put32(img_ + 4, 4 + n);
    tag4(img_ + 8, "WAVE");
    for (DWORD i = 0; i < n; i++)
        img_[12 + i] = c[i];
    return img_;
}

static unsigned char chunks_[1024];
static DWORD nc_;

static void chunk(const char *t, const void *body, DWORD n) {
    tag4(chunks_ + nc_, t);
    put32(chunks_ + nc_ + 4, n);
    for (DWORD i = 0; i < n; i++)
        chunks_[nc_ + 8 + i] = body ? ((const unsigned char *)body)[i] : 0;
    nc_ += 8 + n + (n & 1);
}

static void fmt_chunk(WORD tag, WORD ch, DWORD rate, WORD bits, int extra) {
    unsigned char f[40];
    for (int i = 0; i < 40; i++)
        f[i] = 0;
    WORD align = (WORD)(ch * (bits / 8));
    put16(f, tag);
    put16(f + 2, ch);
    put32(f + 4, rate);
    put32(f + 8, rate * align);
    put16(f + 12, align);
    put16(f + 14, bits);
    chunk("fmt ", f, 16 + (DWORD)extra);
}

static BOOL mem(void) {
    return PlaySoundW((LPCWSTR)image(chunks_, nc_), 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT);
}

static void family_riff(void) {
    begin("riff");
    static unsigned char junk[64];
    for (int i = 0; i < 64; i++)
        junk[i] = 'J';
    // r1 to r4 `ps-mem-junk 0 0`.
    WANT("junk", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT), 0, 0);
    // [minwine] The rest (D518 item 6): each to check natively.
    MW("junk-async", PlaySoundW((LPCWSTR)junk, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 0, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, 0);
    chunk("data", 0, 400);
    MW("plain", mem(), 1, 0);
    tag4(img_ + 8, "AVI ");
    MW("avi", PlaySoundW((LPCWSTR)img_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT), 0, 0);
    // Chunks in any order, a LIST and an odd chunk with its pad byte.
    nc_ = 0;
    chunk("LIST", "INFOISFT\x05\0\0\0abcd\0\0", 18);
    chunk("data", 0, 400);
    chunk("junk", "abc", 3);
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, 0);
    MW("list-and-order", mem(), 1, 0);
    nc_ = 0;
    chunk("data", 0, 400);
    MW("no-fmt", mem(), 0, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, 0);
    MW("no-data", mem(), 0, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, -2);
    chunk("data", 0, 400);
    MW("short-fmt", mem(), 0, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 1, 8000, 12, 0);
    chunk("data", 0, 400);
    MW("bits-12", mem(), 0, 0);
    // The data chunk's size runs past the RIFF size.
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, 0);
    chunk("data", 0, 400);
    put32(chunks_ + 24 + 4, 401);
    MW("data-past-riff", mem(), 0, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 2, R44, 16, 0);
    chunk("data", 0, 0);
    MW("empty-data", mem(), 1, 0);
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32, 0);
    chunk("data", 0, 800);
    MW("float", mem(), 1, 0);
    nc_ = 0;
    {
        unsigned char f[40];
        for (int i = 0; i < 40; i++)
            f[i] = 0;
        put16(f, WAVE_FORMAT_EXTENSIBLE);
        put16(f + 2, 2);
        put32(f + 4, 48000);
        put32(f + 8, 48000 * 4);
        put16(f + 12, 4);
        put16(f + 14, 16);
        put16(f + 16, 22);
        put16(f + 18, 16);
        put32(f + 20, 3);
        static const unsigned char sub[16] = {1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71};
        for (int i = 0; i < 16; i++)
            f[24 + i] = sub[i];
        chunk("fmt ", f, 40);
        chunk("data", 0, 400);
    }
    MW("extensible", mem(), 1, 0);
    // Compressed: Windows plays it through ACM; minwine refuses it with a
    // logged restriction (D501, D518).
    nc_ = 0;
    {
        unsigned char f[20];
        for (int i = 0; i < 20; i++)
            f[i] = 0;
        put16(f, WAVE_FORMAT_ADPCM);
        put16(f + 2, 1);
        put32(f + 4, 22050);
        put32(f + 8, 11155);
        put16(f + 12, 256);
        put16(f + 14, 4);
        put16(f + 16, 2);
        put16(f + 18, 500);
        chunk("fmt ", f, 20);
        chunk("data", 0, 256);
    }
    MW("adpcm", mem(), 0, 0);
    // A rate the audio service cannot carry (D468): logged.
    nc_ = 0;
    fmt_chunk(WAVE_FORMAT_PCM, 1, 999, 16, 0);
    chunk("data", 0, 200);
    MW("rate-999", mem(), 0, 0);
    end();
}

// ------------------------------------------------------------ alias

static const WCHAR *const K_DEF = L"AppEvents\\Schemes\\Apps\\.Default\\MinwineFixtureAlias";
static const WCHAR *const K_EXP = L"AppEvents\\Schemes\\Apps\\.Default\\MinwineFixtureExpand";
static const WCHAR *const K_APP = L"AppEvents\\Schemes\\Apps\\m9_playsound";

static int set_alias(const WCHAR *key, DWORD type, const WCHAR *value) {
    WCHAR sub[300];
    wcat(sub, key, L"\\.Current");
    HKEY k = 0;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, sub, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0))
        return 0;
    DWORD n = 0;
    while (value[n])
        n++;
    LONG r = RegSetValueExW(k, 0, 0, type, (const BYTE *)value, 2 * (n + 1));
    RegCloseKey(k);
    return r == 0;
}

static void family_alias(void) {
    begin("alias");
    // r1 to r4 `ps-alias-missing-nodefault 0 2`, `ps-noflag-missing-nodefault
    // 0 2`, `ps-alias-and-file 0 2`, `ps-snd-missing-nodefault 0 2`,
    // `ps-snd-bad-flag 0 1814`.
    WANT("missing-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 0, 2);
    WANT("noflag-missing-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_SYNC | SND_NODEFAULT), 0, 2);
    WANT("alias-and-file", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_FILENAME | SND_SYNC | SND_NODEFAULT),
         0, 2);
    WANT("snd-missing-nodefault", sndPlaySoundW(L"MinwineNoSuchAlias", SND_NODEFAULT), 0, 2);
    WANT("snd-bad-flag", sndPlaySoundW(L"MinwineNoSuchAlias", SND_NODEFAULT | SND_ALIAS_ID), 0, 1814);
    // [minwine] minwine seeds no sound scheme (D518 item 3): Windows plays
    // its sounds here (r4 `ps-alias-missing-default 1 0`, `ps-alias-asterisk
    // 1 0`, `ps-alias-id-asterisk 1 0`).
    MW("missing-default", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC), 0, 2);
    MW("asterisk", PlaySoundW(L"SystemAsterisk", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 0, 2);
    MW("asterisk-id",
       PlaySoundW((LPCWSTR)(ULONG_PTR)SND_ALIAS_SYSTEMASTERISK, 0, SND_ALIAS_ID | SND_SYNC | SND_NODEFAULT), 0, 2);
    MW("unknown-id", PlaySoundW((LPCWSTR)(ULONG_PTR)0x1234, 0, SND_ALIAS_ID | SND_SYNC | SND_NODEFAULT), 0, 1814);
    // Aliases the program writes (D518 item 2), each naming the silent file.
    YES("file written", write_file(path_s_, short_, sizeof short_));
    YES("alias written", set_alias(K_DEF, REG_SZ, path_s_));
    MW("own-alias", PlaySoundW(L"MinwineFixtureAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 1, 0);
    mw("own-alias-played", ms_ >= 150, 1);
    MW("own-alias-noflag", PlaySoundW(L"MinwineFixtureAlias", 0, SND_SYNC | SND_NODEFAULT), 1, 0);
    MW("own-alias-a", PlaySoundA("MinwineFixtureAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 1, 0);
    // REG_EXPAND_SZ with a variable of the program's.
    WCHAR dir[MAX_PATH];
    int n = 0;
    while (tmp_[n])
        dir[n] = tmp_[n], n++;
    if (n > 0 && dir[n - 1] == L'\\')
        n--;
    dir[n] = 0;
    SetEnvironmentVariableW(L"MINWINE_PS_DIR", dir);
    YES("expand alias written", set_alias(K_EXP, REG_EXPAND_SZ, L"%MINWINE_PS_DIR%\\m9_playsound_s.wav"));
    MW("expand-alias", PlaySoundW(L"MinwineFixtureExpand", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 1, 0);
    // SND_APPLICATION: the executable's name without its extension (to check).
    WCHAR app[300];
    wcat(app, K_APP, L"\\MinwineFixtureAppAlias");
    YES("application alias written", set_alias(app, REG_SZ, path_s_));
    MW("application-alias",
       PlaySoundW(L"MinwineFixtureAppAlias", 0, SND_ALIAS | SND_APPLICATION | SND_SYNC | SND_NODEFAULT), 1, 0);
    MW("application-alias-without-flag", PlaySoundW(L"MinwineFixtureAppAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT),
       0, 2);
    RegDeleteTreeW(HKEY_CURRENT_USER, K_DEF);
    RegDeleteTreeW(HKEY_CURRENT_USER, K_EXP);
    RegDeleteTreeW(HKEY_CURRENT_USER, K_APP);
    WANT("deleted-alias", PlaySoundW(L"MinwineFixtureAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 0, 2);
    end();
}

// ------------------------------------------------------------ snd

static void family_snd(void) {
    begin("snd");
    // r4 `ps-snd-mem 1 0`, `ps-snd-mem-a 1 0`.
    WANT("mem", sndPlaySoundW((LPCWSTR)probe_, SND_MEMORY | SND_NODEFAULT), 1, 0);
    YES("mem played", ms_ >= 80);
    WANT("mem-a", sndPlaySoundA((LPCSTR)probe_, SND_MEMORY | SND_NODEFAULT), 1, 0);
    WANT("async", sndPlaySoundW((LPCWSTR)long_, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 1, 0);
    YES("async returned at once", ms_ < 300);
    Sleep(100);
    WANT("nostop", sndPlaySoundW((LPCWSTR)short_, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT), 0, 0);
    WANT("null", sndPlaySoundW(0, 0), 1, 0);
    YES("null returned soon", ms_ < 600);
    // "If the function does not find the entry, the parameter is treated as
    // a file name."
    WANT("file", sndPlaySoundW(path_s_, SND_NODEFAULT), 1, 0);
    YES("file played", ms_ >= 150);
    end();
}

// ------------------------------------------------------------ flags

static void family_flags(void) {
    begin("flags");
    // SND_NOWAIT: "The function ignores this flag."
    WANT("nowait", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_SYNC | SND_NOWAIT | SND_NODEFAULT), 1, 0);
    // [minwine] D518 item 4.
    MW("sentry", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_SYNC | SND_SENTRY | SND_NODEFAULT), 1, 0);
    MW("system", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_SYNC | SND_SYSTEM | SND_NODEFAULT), 1, 0);
    MW("ring", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_SYNC | SND_RING | SND_NODEFAULT), 1, 0);
    MW("purge-name", PlaySoundW((LPCWSTR)probe_, 0, SND_MEMORY | SND_SYNC | SND_PURGE | SND_NODEFAULT), 1, 0);
    mw("purge-name-played", ms_ >= 80, 1);
    MW("purge-missing-nodefault", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_PURGE | SND_NODEFAULT), 0, 2);
    HMODULE w = GetModuleHandleW(L"winmm.dll");
    mw("bare-export-is-a", GetProcAddress(w, "PlaySound") == GetProcAddress(w, "PlaySoundA"), 1);
    // A long name: 300 characters (the documented maximum is 256).
    static WCHAR longname[301];
    for (int i = 0; i < 300; i++)
        longname[i] = L'a';
    MW("long-name-nodefault", PlaySoundW(longname, 0, SND_SYNC | SND_NODEFAULT), 0, 2);
    end();
}

// ------------------------------------------------------------ threads

static DWORD WINAPI sync_long_thread(LPVOID p) {
    (void)p;
    long long t0 = now_ms();
    th_r_ = PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_SYNC | SND_NODEFAULT);
    th_ms_ = now_ms() - t0;
    return 0;
}

static void family_threads(void) {
    begin("threads");
    // A synchronous sound on another thread stops at PlaySound(NULL).
    th_r_ = -1;
    HANDLE t = CreateThread(0, 0, sync_long_thread, 0, 0, 0);
    Sleep(400);
    WANT("stop-other-thread", PlaySoundW(0, 0, 0), 1, 0);
    YES("the other thread returned", WaitForSingleObject(t, 3000) == WAIT_OBJECT_0);
    CloseHandle(t);
    YES("it stopped early", th_ms_ < 1700);
    mw("sync-stopped-result", th_r_, 1);
    // [minwine] A call whose sound is not found still stops the playing one
    // first (D518 item 4, to check).
    WANT("long", PlaySoundW((LPCWSTR)long_, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT), 1, 0);
    Sleep(100);
    WANT("missing", PlaySoundW(L"MinwineNoSuchAlias", 0, SND_ALIAS | SND_SYNC | SND_NODEFAULT), 0, 2);
    MW("nostop-after-missing",
       PlaySoundW((LPCWSTR)short_, 0, SND_MEMORY | SND_ASYNC | SND_NOSTOP | SND_NODEFAULT), 1, 0);
    PlaySoundW(0, 0, 0);
    end();
}

// ------------------------------------------------------------ main

void entry(void) {
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    tone(tone_l_, 550, 0.5, 0);
    tone(tone_r_, 1210, 0.25, 1);
    wav_header(long_, WAVE_FORMAT_PCM, 2, R44, 16, LONG_BYTES);
    wav_header(short_, WAVE_FORMAT_PCM, 2, R44, 16, SHORT_BYTES);
    wav_header(probe_, WAVE_FORMAT_PCM, 1, 22050, 16, P_BYTES);
    paths();
    if (!waveOutGetNumDevs()) {
        out("observe no-device\n");
        out(native_ ? "m9 playsound: pass\n" : "FAIL devices none\nm9 playsound: fail\n");
        ExitProcess(native_ ? 0 : 1);
    }
    family_tone();
    family_stop();
    family_async();
    family_loop();
    family_file();
    family_resource();
    family_riff();
    family_alias();
    family_snd();
    family_flags();
    family_threads();
    DeleteFileW(path_s_);
    out(failures ? "m9 playsound: fail\n" : "m9 playsound: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
