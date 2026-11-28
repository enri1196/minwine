// level: kernel32-only
// link: winmm user32
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 33 slice 4 (D513, D514; the fixture's rules are D515): waveOut
// with devices, self-checking (oracle = no: Wine's winmm is not Windows').
// Every expected value is Windows' answer from native run r4 of
// m9_winmm_probe (run 46186161982,
// docs/m9-evidence/task33-winmm-probe-r4-windows/), except the lines marked
// [minwine], which check minwine's recorded differences or choices (D513,
// D514) and are only observed natively.
//
// Case m9_waveout runs it under the audio-loopback profile (D470, D476),
// inside the profile's own PipeWire instance, whose render default is
// `minwine test sink`. xtask records the sink's monitor and checks two
// tones: left 440 Hz at 0.5 from a 44100 Hz 16-bit stereo stream on
// WAVE_MAPPER, then right 770 Hz at 0.25 written at 0.5 by a 48000 Hz
// 16-bit stereo stream on the test sink's device ID with waveOutSetVolume
// 0x80008000; each other channel silent. Then the harness adds `minwine
// hotplug sink` and makes it the default (D491, D495): a WAVE_MAPPER stream
// plays left 330 Hz at 0.5, which must not reach the test sink (the left
// channel's silence outside its one tone checks it), while a stream on the
// test sink's device ID keeps playing (D497); the harness removes the
// hotplug sink and makes the test sink the default again, and both
// streams still return their headers. Every other family plays silence.
//
// Families: devices, formats, tone, follow, header, callbacks, control,
// loops, volume. Each prints "<family>: ok" or one "FAIL <family> <what>
// <got>" line per failed check, then "m9 waveout: pass|fail"; the exit
// code is the failures (at most 255). Names, pointers and times are
// compared, never printed.
//
// Native mode (D496 item 2): without minwine's combase export
// `minwine_com_set_pump` the program prints "observe native yes", takes
// device 0 as the test device, prints every failed check as "differs
// <family> <what> got <x> want <y>", observes the [minwine] lines and skips
// the follow family, which needs the harness. With no wave device every
// family is skipped ("observe no-device").

#include "k32.h"
#include <mmsystem.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>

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

#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define BOGUS_HWND ((HWND)(ULONG_PTR)0x12345678u)
#define DRV_QUERYMAPPABLE_ 0x805
#define DRV_QUERYFUNCTIONINSTANCEID_ 0x811
#define DRV_QUERYFUNCTIONINSTANCEIDSIZE_ 0x812
#define DRVM_MAPPER_PREFERRED_GET_ 0x2015

static int failures, fam_failures, native_;
static const char *fam_;
static UINT ndev_, dev_; // the device count and the test sink's ID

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

static void fill(void *p, unsigned n, unsigned char v) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (unsigned i = 0; i < n; i++)
        b[i] = v;
}

static int untouched(const void *p, unsigned from, unsigned n) {
    const unsigned char *b = (const unsigned char *)p;
    for (unsigned i = from; i < n; i++)
        if (b[i] != 0xcc)
            return 0;
    return 1;
}

static int wsame(const WCHAR *a, const char *b) {
    while (*a && *a == (WCHAR)(unsigned char)*b)
        a++, b++;
    return *a == 0 && *b == 0;
}

static long long now_ms(void) {
    LARGE_INTEGER c, f;
    QueryPerformanceCounter(&c);
    QueryPerformanceFrequency(&f);
    return c.QuadPart * 1000 / f.QuadPart;
}

// ------------------------------------------------------------ signals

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

#define R44 44100
#define R48 48000
#define TONE_MS 600
#define A_FRAMES (R44 * TONE_MS / 1000)
#define B_FRAMES (R48 * TONE_MS / 1000)
#define C_FRAMES (R44 * 500 / 1000)
static short tone_a_[2 * A_FRAMES]; // left 440 Hz at 0.5, 44100 Hz
static short tone_b_[2 * B_FRAMES]; // right 770 Hz at 0.5, 48000 Hz
static short tone_c_[2 * C_FRAMES]; // left 330 Hz at 0.5, 44100 Hz
static short sil_[2 * R44];         // one second of silence at 44100 Hz

static void tone(short *b, int frames, int rate, int hz, int right) {
    double w = 2 * PI * hz / rate, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < frames; i++) {
        double v = 0.5 * 32767 * y;
        b[2 * i + right] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        b[2 * i + !right] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

/// Bytes of `ms` milliseconds at 44100 Hz 16-bit stereo.
static DWORD ms44(int ms) {
    return (DWORD)(R44 * ms / 1000) * 4;
}

// ------------------------------------------------------------ helpers

static WAVEFORMATEX pcm(DWORD rate, WORD ch, WORD bits) {
    WAVEFORMATEX f;
    fill(&f, sizeof f, 0);
    f.wFormatTag = WAVE_FORMAT_PCM;
    f.nChannels = ch;
    f.nSamplesPerSec = rate;
    f.wBitsPerSample = bits;
    f.nBlockAlign = (WORD)(ch * bits / 8);
    f.nAvgBytesPerSec = rate * f.nBlockAlign;
    return f;
}

static WAVEFORMATEX f44_, f48_;

static HWAVEOUT open_null(UINT id, const WAVEFORMATEX *f) {
    HWAVEOUT h = 0;
    MMRESULT r = waveOutOpen(&h, id, f, 0, 0, CALLBACK_NULL);
    EQ("open", r, MMSYSERR_NOERROR);
    return r == MMSYSERR_NOERROR ? h : 0;
}

static void hdr_init(WAVEHDR *h, void *data, DWORD len) {
    fill(h, sizeof *h, 0);
    h->lpData = data;
    h->dwBufferLength = len;
}

static int wait_done(WAVEHDR *h, int ms) {
    long long end = now_ms() + ms;
    while (!(h->dwFlags & WHDR_DONE)) {
        if (now_ms() > end)
            return 0;
        Sleep(1);
    }
    return 1;
}

static DWORD pos_bytes(HWAVEOUT h) {
    MMTIME t;
    t.wType = TIME_BYTES;
    t.u.cb = 0xcccccccc;
    waveOutGetPosition(h, &t, sizeof t);
    return t.u.cb;
}

static void caps_name(UINT id, WCHAR *name) {
    WAVEOUTCAPSW c;
    fill(&c, sizeof c, 0);
    waveOutGetDevCapsW(id, &c, sizeof c);
    for (int i = 0; i < 32; i++)
        name[i] = c.szPname[i];
}

/// The device ID whose name is `want`, or -1.
static int find_device(const char *want) {
    UINT n = waveOutGetNumDevs();
    for (UINT i = 0; i < n; i++) {
        WCHAR name[32];
        caps_name(i, name);
        if (wsame(name, want))
            return (int)i;
    }
    return -1;
}

/// The default's device ID (DRVM_MAPPER_PREFERRED_GET), or -1.
static int preferred(void) {
    DWORD dev = 0xcccccccc, flags = 0xcccccccc;
    if (waveOutMessage((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, DRVM_MAPPER_PREFERRED_GET_, (DWORD_PTR)&dev,
                       (DWORD_PTR)&flags) != MMSYSERR_NOERROR)
        return -1;
    return (int)dev;
}

// ------------------------------------------------------------ devices

static WAVEOUTCAPSW cw_;
static WAVEOUTCAPSA ca_;

static void family_devices(void) {
    begin("devices");
    YES("devices", ndev_ >= 1);
    // The mapper (r4 caps-w-mapper 0 mid=1 pid=2 ver=0x500 formats=0xfffff
    // ch=2 res1=0 support=0xe namelen=22).
    fill(&cw_, sizeof cw_, 0xcc);
    EQ("caps-mapper", waveOutGetDevCapsW(WAVE_MAPPER, &cw_, sizeof cw_), MMSYSERR_NOERROR);
    EQ("caps-mapper-mid", cw_.wMid, 1);
    EQ("caps-mapper-pid", cw_.wPid, 2);
    EQ("caps-mapper-version", cw_.vDriverVersion, 0x500);
    YES("caps-mapper-name", wsame(cw_.szPname, "Microsoft Sound Mapper"));
    EQ("caps-mapper-formats", cw_.dwFormats, 0xfffff);
    EQ("caps-mapper-channels", cw_.wChannels, 2);
    EQ("caps-mapper-reserved", cw_.wReserved1, 0);
    EQ("caps-mapper-support", cw_.dwSupport, 0xe);
    // The test device (r4 caps-w-0 ... pid=100 ver=0xa00 ... support=0x2e).
    fill(&cw_, sizeof cw_, 0xcc);
    EQ("caps-dev", waveOutGetDevCapsW(dev_, &cw_, sizeof cw_), MMSYSERR_NOERROR);
    EQ("caps-dev-mid", cw_.wMid, 1);
    EQ("caps-dev-pid", cw_.wPid, 100);
    EQ("caps-dev-version", cw_.vDriverVersion, 0xa00);
    EQ("caps-dev-formats", cw_.dwFormats, 0xfffff);
    EQ("caps-dev-channels", cw_.wChannels, 2);
    EQ("caps-dev-support", cw_.dwSupport, 0x2e);
    if (!native_)
        YES("caps-dev-name is minwine test sink", wsame(cw_.szPname, "minwine test sink"));
    // The A form: the same characters (r4 caps-a-* same-as-w).
    fill(&ca_, sizeof ca_, 0xcc);
    EQ("caps-a-dev", waveOutGetDevCapsA(dev_, &ca_, sizeof ca_), MMSYSERR_NOERROR);
    int same = 1;
    for (int i = 0; i < 32 && (cw_.szPname[i] || ca_.szPname[i]); i++)
        same &= cw_.szPname[i] == (WCHAR)(unsigned char)ca_.szPname[i];
    YES("caps-a-same-as-w", same && ca_.dwSupport == cw_.dwSupport && ca_.wPid == cw_.wPid);
    // Sizes (r4 caps-w-size-0 0, -4 0, -132 0) and NULL (caps-w-null 11).
    fill(&cw_, sizeof cw_, 0xcc);
    EQ("caps-size-0", waveOutGetDevCapsW(WAVE_MAPPER, &cw_, 0), MMSYSERR_NOERROR);
    YES("caps-size-0-untouched", untouched(&cw_, 0, sizeof cw_));
    EQ("caps-size-4", waveOutGetDevCapsW(WAVE_MAPPER, &cw_, 4), MMSYSERR_NOERROR);
    YES("caps-size-4-copies-4", cw_.wMid == 1 && cw_.wPid == 2 && untouched(&cw_, 4, sizeof cw_));
    static unsigned char big[160];
    EQ("caps-size-big", waveOutGetDevCapsW(WAVE_MAPPER, (WAVEOUTCAPSW *)big, sizeof big), MMSYSERR_NOERROR);
    EQ("caps-null", waveOutGetDevCapsW(WAVE_MAPPER, 0, sizeof cw_), MMSYSERR_INVALPARAM);
    EQ("caps-numdevs", waveOutGetDevCapsW(ndev_, &cw_, sizeof cw_), MMSYSERR_BADDEVICEID);
    // Messages (r4 msg-*).
    HWAVEOUT d = (HWAVEOUT)(UINT_PTR)dev_, map = (HWAVEOUT)(UINT_PTR)WAVE_MAPPER;
    ULONG size = 0;
    EQ("msg-instance-size", waveOutMessage(d, DRV_QUERYFUNCTIONINSTANCEIDSIZE_, (DWORD_PTR)&size, 0),
       MMSYSERR_NOERROR);
    static WCHAR id[128];
    fill(id, sizeof id, 0xcc);
    EQ("msg-instance", waveOutMessage(d, DRV_QUERYFUNCTIONINSTANCEID_, (DWORD_PTR)id, size), MMSYSERR_NOERROR);
    unsigned len = 0;
    while (len < 127 && id[len] && id[len] != 0xcccc)
        len++;
    EQ("msg-instance-size-is-the-string", size, (len + 1) * 2);
    if (!native_)
        EQ("msg-instance-length", len, 55);
    EQ("msg-instance-size-mapper", waveOutMessage(map, DRV_QUERYFUNCTIONINSTANCEIDSIZE_, (DWORD_PTR)&size, 0),
       MMSYSERR_NOERROR);
    EQ("msg-instance-size-mapper-empty", size, 2);
    DWORD dev = 0xcccccccc, flags = 0xcccccccc;
    EQ("msg-preferred-mapper", waveOutMessage(map, DRVM_MAPPER_PREFERRED_GET_, (DWORD_PTR)&dev, (DWORD_PTR)&flags),
       MMSYSERR_NOERROR);
    YES("msg-preferred-is-a-device", dev < ndev_);
    EQ("msg-preferred-flags", flags, 0);
    if (!native_)
        EQ("msg-preferred-is-the-test-sink", dev, dev_);
    EQ("msg-preferred-dev", waveOutMessage(d, DRVM_MAPPER_PREFERRED_GET_, (DWORD_PTR)&dev, (DWORD_PTR)&flags),
       MMSYSERR_INVALPARAM);
    EQ("msg-mappable", waveOutMessage(d, DRV_QUERYMAPPABLE_, 0, 0), MMSYSERR_NOERROR);
    EQ("msg-unknown", waveOutMessage(d, 0x4321, 0, 0), MMSYSERR_NOTSUPPORTED);
    EQ("msg-unknown-mapper", waveOutMessage(map, DRV_USER, 0, 0), MMSYSERR_NOTSUPPORTED);
    EQ("msg-numdevs", waveOutMessage((HWAVEOUT)(UINT_PTR)ndev_, 0x4321, 0, 0), MMSYSERR_BADDEVICEID);
    end();
}

// ------------------------------------------------------------ formats

static union {
    WAVEFORMATEXTENSIBLE x;
    unsigned char b[64];
} fb_;

/// A format as r4's probe builds it (mkfmt): `sub` 0 none, 1 PCM, 2 float,
/// 3 unknown; `cb` -1 for the default.
static const WAVEFORMATEX *mkfmt(WORD tag, WORD ch, DWORD rate, WORD bits, WORD valid, DWORD mask, int sub, int align,
                                 int cb) {
    static const GUID pcm_ = {0x00000001, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
    static const GUID flt_ = {0x00000003, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
    static const GUID bad_ = {0x12345678, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
    fill(&fb_, sizeof fb_, 0);
    WAVEFORMATEX *f = &fb_.x.Format;
    WORD a = (WORD)(ch * bits / 8);
    f->wFormatTag = sub ? WAVE_FORMAT_EXTENSIBLE : tag;
    f->nChannels = ch;
    f->nSamplesPerSec = rate;
    f->wBitsPerSample = bits;
    f->nBlockAlign = (WORD)(a + align);
    f->nAvgBytesPerSec = rate * a;
    f->cbSize = cb >= 0 ? (WORD)cb : sub ? 22 : 0;
    if (sub) {
        fb_.x.Samples.wValidBitsPerSample = valid;
        fb_.x.dwChannelMask = mask;
        fb_.x.SubFormat = sub == 1 ? pcm_ : sub == 2 ? flt_ : bad_;
    }
    return f;
}

static const WAVEFORMATEX *adpcm(void) {
    // ADPCMWAVEFORMAT, mono 22050 Hz, 512-byte blocks, 7 coefficients.
    static const short coef[14] = {256, 0, 512, -256, 0, 0, 192, 64, 240, 0, 460, -208, 392, -232};
    fill(&fb_, sizeof fb_, 0);
    WAVEFORMATEX *f = &fb_.x.Format;
    f->wFormatTag = WAVE_FORMAT_ADPCM;
    f->nChannels = 1;
    f->nSamplesPerSec = 22050;
    f->nAvgBytesPerSec = 11155;
    f->nBlockAlign = 512;
    f->wBitsPerSample = 4;
    f->cbSize = 32;
    unsigned char *x = fb_.b + 18;
    x[0] = 0xf4, x[1] = 0x03; // wSamplesPerBlock 1012
    x[2] = 7;                 // wNumCoef
    for (int i = 0; i < 14; i++) {
        x[4 + 2 * i] = (unsigned char)coef[i];
        x[5 + 2 * i] = (unsigned char)(coef[i] >> 8);
    }
    return f;
}

static MMRESULT query(UINT id, const WAVEFORMATEX *f, DWORD flags) {
    return waveOutOpen(0, id, f, 0, 0, WAVE_FORMAT_QUERY | flags);
}

static void family_formats(void) {
    begin("formats");
    // r4 fmt-<mapper|dev0>-query[-direct]-*: the same for both IDs.
    UINT ids[2] = {WAVE_MAPPER, dev_};
    for (int i = 0; i < 2; i++) {
        UINT id = ids[i];
        EQ("pcm16-2-44100", query(id, mkfmt(1, 2, 44100, 16, 0, 0, 0, 0, -1), 0), 0);
        EQ("pcm8-1-22050", query(id, mkfmt(1, 1, 22050, 8, 0, 0, 0, 0, -1), 0), 0);
        EQ("pcm16-2-48000-direct", query(id, mkfmt(1, 2, 48000, 16, 0, 0, 0, 0, -1), WAVE_FORMAT_DIRECT), 0);
        EQ("pcm24-2-48000", query(id, mkfmt(1, 2, 48000, 24, 0, 0, 0, 0, -1), 0), 0);
        EQ("float32-2-48000", query(id, mkfmt(3, 2, 48000, 32, 0, 0, 0, 0, -1), 0), 0);
        EQ("pcm16-2-avg-plus1", query(id, mkfmt(1, 2, 44100, 16, 0, 0, 0, 0, 32), 0), 0);
        EQ("pcm16-2-0", query(id, mkfmt(1, 2, 0, 16, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
        EQ("pcm12-2-48000", query(id, mkfmt(1, 2, 48000, 12, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
        EQ("pcm16-3-48000", query(id, mkfmt(1, 3, 48000, 16, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
        EQ("pcm16-2-align3", query(id, mkfmt(1, 2, 44100, 16, 0, 0, 0, -1, -1), 0), WAVERR_BADFORMAT);
        EQ("ext-pcm24in32-2", query(id, mkfmt(0, 2, 48000, 32, 24, 3, 1, 0, -1), 0), 0);
        EQ("ext-pcm16-6", query(id, mkfmt(0, 6, 48000, 16, 16, 0x3f, 1, 0, -1), 0), 0);
        EQ("ext-pcm16-2-mask0", query(id, mkfmt(0, 2, 48000, 16, 16, 0, 1, 0, -1), 0), 0);
        EQ("ext-pcm16-2-badsub", query(id, mkfmt(0, 2, 48000, 16, 16, 3, 3, 0, -1), 0), WAVERR_BADFORMAT);
        EQ("unknown-tag", query(id, mkfmt(0x1234, 2, 44100, 16, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
        // [minwine] what Windows accepts and the audio service cannot carry
        // (D513 item 4): r4 0.
        mw("pcm16-2-768000", query(id, mkfmt(1, 2, 768000, 16, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
        mw("float64-2-48000", query(id, mkfmt(3, 2, 48000, 64, 0, 0, 0, 0, -1), 0), WAVERR_BADFORMAT);
    }
    // r4 fmt-dev0-query-ext-pcm16-2-cb0 11, the mapper's 32.
    EQ("ext-cb0-dev", query(dev_, mkfmt(0, 2, 48000, 16, 16, 3, 1, 0, 0), 0), MMSYSERR_INVALPARAM);
    EQ("ext-cb0-mapper", query(WAVE_MAPPER, mkfmt(0, 2, 48000, 16, 16, 3, 1, 0, 0), 0), WAVERR_BADFORMAT);
    // Compressed: the device refuses; the mapper opens them through ACM
    // natively (r4 fmt-mapper-query-adpcm 0), minwine has none [minwine].
    EQ("adpcm-dev", query(dev_, adpcm(), 0), WAVERR_BADFORMAT);
    EQ("adpcm-mapper-direct", query(WAVE_MAPPER, adpcm(), WAVE_FORMAT_DIRECT), WAVERR_BADFORMAT);
    mw("adpcm-mapper", query(WAVE_MAPPER, adpcm(), 0), WAVERR_BADFORMAT);
    // The communications flag (r4 fmt-dev0-query-comm-pcm16-2-44100 10,
    // fmt-mapper-query-comm 0).
    EQ("comm-dev", query(dev_, &f44_, WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE), MMSYSERR_INVALFLAG);
    EQ("comm-mapper", query(WAVE_MAPPER, &f44_, WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE), 0);
    // Real opens (r4 fmt-open-dev0-pcm16-9-48000 11 null,
    // fmt-open-mapper-pcm16-9-48000 32 null).
    HWAVEOUT h = PAT;
    EQ("open-9ch-dev", waveOutOpen(&h, dev_, mkfmt(1, 9, 48000, 16, 0, 0, 0, 0, -1), 0, 0, 0), MMSYSERR_INVALPARAM);
    YES("open-9ch-dev-null", h == 0);
    h = PAT;
    EQ("open-9ch-mapper", waveOutOpen(&h, WAVE_MAPPER, mkfmt(1, 9, 48000, 16, 0, 0, 0, 0, -1), 0, 0, 0),
       WAVERR_BADFORMAT);
    YES("open-9ch-mapper-null", h == 0);
    // Opens that succeed, and a PCMWAVEFORMAT of 16 bytes.
    for (int i = 0; i < 2; i++) {
        h = PAT;
        EQ("open-float", waveOutOpen(&h, ids[i], mkfmt(3, 2, 48000, 32, 0, 0, 0, 0, -1), 0, 0, CALLBACK_NULL), 0);
        if (h != PAT && h)
            EQ("close-float", waveOutClose(h), 0);
    }
    static PCMWAVEFORMAT pw;
    pw.wf.wFormatTag = WAVE_FORMAT_PCM;
    pw.wf.nChannels = 2;
    pw.wf.nSamplesPerSec = 22050;
    pw.wf.nBlockAlign = 4;
    pw.wf.nAvgBytesPerSec = 88200;
    pw.wBitsPerSample = 16;
    h = PAT;
    EQ("open-pcmwaveformat", waveOutOpen(&h, WAVE_MAPPER, (WAVEFORMATEX *)&pw, 0, 0, CALLBACK_NULL), 0);
    if (h != PAT && h)
        EQ("close-pcmwaveformat", waveOutClose(h), 0);
    // Unknown flags and callback types open (r4 wave-open-flag-0x60000 0,
    // -0x70000 0, -0x80000000 0).
    static const DWORD odd[] = {0x60000, 0x70000, 0x80000000u, 0x8000, 0x20, 0x40};
    for (unsigned i = 0; i < sizeof odd / sizeof odd[0]; i++) {
        h = PAT;
        EQ("open-odd-flag", waveOutOpen(&h, WAVE_MAPPER, &f44_, 0x1234, 0, odd[i]), 0);
        if (h != PAT && h)
            waveOutClose(h);
    }
    end();
}

// ------------------------------------------------------------ tone

static WAVEHDR th_[8];

/// Queue `frames` of `data` as 100 ms headers (`bpf` bytes per frame) and
/// wait for every one.
static int stream_out(HWAVEOUT h, short *data, int frames, int rate) {
    int per = rate / 10, n = 0, ok = 1;
    for (int f = 0; f < frames && n < 8; f += per, n++) {
        int len = frames - f < per ? frames - f : per;
        hdr_init(&th_[n], data + 2 * f, (DWORD)len * 4);
        EQ("tone-prepare", waveOutPrepareHeader(h, &th_[n], sizeof th_[n]), 0);
    }
    for (int i = 0; i < n; i++)
        EQ("tone-write", waveOutWrite(h, &th_[i], sizeof th_[i]), 0);
    for (int i = 0; i < n; i++) {
        ok &= wait_done(&th_[i], 3000);
        waveOutUnprepareHeader(h, &th_[i], sizeof th_[i]);
    }
    return ok;
}

static void family_tone(void) {
    begin("tone");
    // A: left 440 Hz at 0.5, 44100 Hz 16-bit stereo on WAVE_MAPPER.
    HWAVEOUT h = open_null(WAVE_MAPPER, &f44_);
    if (h) {
        YES("tone A played", stream_out(h, tone_a_, A_FRAMES, R44));
        EQ("tone A position", pos_bytes(h), (DWORD)A_FRAMES * 4);
        EQ("close A", waveOutClose(h), 0);
    }
    Sleep(150);
    // B: right 770 Hz written at 0.5 on the test device at 48000 Hz, with
    // the session's volume halved (D513 item 7): 0.25.
    h = open_null(dev_, &f48_);
    if (h) {
        EQ("tone B volume", waveOutSetVolume(h, 0x80008000u), 0);
        DWORD v = 0;
        EQ("tone B volume read", waveOutGetVolume(h, &v), 0);
        EQ("tone B volume value", v, 0x80008000u);
        YES("tone B played", stream_out(h, tone_b_, B_FRAMES, R48));
        EQ("tone B position", pos_bytes(h), (DWORD)B_FRAMES * 4);
        EQ("tone B volume restored", waveOutSetVolume(h, 0xffffffffu), 0);
        EQ("close B", waveOutClose(h), 0);
    }
    end();
}

// ------------------------------------------------------------ follow

/// A stream kept busy by a feeder: headers of 50 ms of `rate` Hz, refilled
/// from the event callback, silence or the left 330 Hz tone.
typedef struct {
    HWAVEOUT h;
    HANDLE ev;
    WAVEHDR hd[3];
    short *buf[3];
    int frames, rate;
    volatile LONG done, stop, tone_left;
    DWORD pos;
} Feed;

static short feedbuf_[2][3][2 * R48 / 20];
static Feed fm_, ff_;

static void feed_fill(Feed *f, int i) {
    WAVEHDR *x = &f->hd[i];
    short *b = f->buf[i];
    for (int k = 0; k < f->frames; k++) {
        short v = 0;
        if (f->tone_left > 0) {
            int at = C_FRAMES - f->tone_left;
            v = tone_c_[2 * at];
            f->tone_left--;
        }
        b[2 * k] = v;
        b[2 * k + 1] = 0;
    }
    x->dwFlags &= ~WHDR_DONE;
    waveOutWrite(f->h, x, sizeof *x);
}

static DWORD WINAPI feeder(void *p) {
    Feed *f = p;
    while (!f->stop) {
        WaitForSingleObject(f->ev, 100);
        for (int i = 0; i < 3; i++)
            if (f->hd[i].dwFlags & WHDR_DONE) {
                InterlockedIncrement(&f->done);
                if (!f->stop)
                    feed_fill(f, i);
            }
    }
    return 0;
}

static int feed_open(Feed *f, int slot, UINT id, const WAVEFORMATEX *fmt) {
    fill(f, sizeof *f, 0);
    f->rate = (int)fmt->nSamplesPerSec;
    f->frames = f->rate / 20;
    f->ev = CreateEventW(0, FALSE, FALSE, 0);
    if (waveOutOpen(&f->h, id, fmt, (DWORD_PTR)f->ev, 0, CALLBACK_EVENT) != MMSYSERR_NOERROR)
        return 0;
    for (int i = 0; i < 3; i++) {
        f->buf[i] = feedbuf_[slot][i];
        hdr_init(&f->hd[i], f->buf[i], (DWORD)f->frames * 4);
        waveOutPrepareHeader(f->h, &f->hd[i], sizeof f->hd[i]);
        feed_fill(f, i);
    }
    CloseHandle(CreateThread(0, 0, feeder, f, 0, 0));
    return 1;
}

static void feed_close(Feed *f) {
    f->stop = 1;
    Sleep(250);
    waveOutReset(f->h);
    for (int i = 0; i < 3; i++)
        waveOutUnprepareHeader(f->h, &f->hd[i], sizeof f->hd[i]);
    EQ("follow-close", waveOutClose(f->h), 0);
}

/// Wait (at most 10 s) until the default is the device named `name`.
static int await_default(const char *name) {
    for (int i = 0; i < 200; i++) {
        int d = preferred();
        if (d >= 0) {
            WCHAR n[32];
            caps_name((UINT)d, n);
            if (wsame(n, name))
                return 1;
        }
        Sleep(50);
    }
    return 0;
}

static void family_follow(void) {
    begin("follow");
    if (native_) {
        out("follow: skipped native (needs the audio-loopback harness)\n");
        return;
    }
    YES("mapper stream", feed_open(&fm_, 0, WAVE_MAPPER, &f44_));
    YES("device stream", feed_open(&ff_, 1, dev_, &f48_));
    YES("the default moved to the hotplug sink within 10 s", await_default("minwine hotplug sink"));
    LONG m0 = fm_.done, f0 = ff_.done;
    DWORD fp0 = pos_bytes(ff_.h), mp0 = pos_bytes(fm_.h);
    // Left 330 Hz on the mapper stream: it plays on the hotplug sink, and
    // must not reach the test sink.
    fm_.tone_left = C_FRAMES;
    Sleep(900);
    YES("the mapper stream returned headers on the hotplug sink", fm_.done - m0 >= 10);
    YES("the mapper stream advanced", pos_bytes(fm_.h) - mp0 >= ms44(500));
    YES("the device stream kept playing (D497)", ff_.done - f0 >= 10 && pos_bytes(ff_.h) != fp0);
    YES("the default came back to the test sink within 10 s", await_default("minwine test sink"));
    m0 = fm_.done, f0 = ff_.done;
    Sleep(500);
    YES("the mapper stream plays after the return", fm_.done - m0 >= 5);
    YES("the device stream plays after the return", ff_.done - f0 >= 5);
    feed_close(&fm_);
    feed_close(&ff_);
    end();
}

// ------------------------------------------------------------ header

static WAVEHDR hd_[4];

static void family_header(void) {
    begin("header");
    HWAVEOUT h = open_null(WAVE_MAPPER, &f44_);
    if (!h)
        return;
    WAVEHDR *a = &hd_[0], *z = &hd_[1];
    hdr_init(a, sil_, ms44(50));
    // r4 hdr-*.
    EQ("write-unprepared", waveOutWrite(h, a, sizeof *a), WAVERR_UNPREPARED);
    EQ("unprepare-never-prepared", waveOutUnprepareHeader(h, a, sizeof *a), 0);
    EQ("prepare-size-small", waveOutPrepareHeader(h, a, sizeof *a - 1), MMSYSERR_INVALPARAM);
    EQ("prepare-size-0", waveOutPrepareHeader(h, a, 0), MMSYSERR_INVALPARAM);
    EQ("flags-after-bad-sizes", a->dwFlags, 0);
    EQ("prepare-null", waveOutPrepareHeader(h, 0, sizeof *a), MMSYSERR_INVALPARAM);
    a->dwFlags = 0x80000000u | WHDR_DONE | WHDR_INQUEUE;
    EQ("prepare-preset-flags", waveOutPrepareHeader(h, a, sizeof *a), MMSYSERR_INVALPARAM);
    EQ("flags-after-prepare-preset", a->dwFlags, 0x80000011u);
    EQ("unprepare-preset", waveOutUnprepareHeader(h, a, sizeof *a), MMSYSERR_INVALPARAM);
    hdr_init(a, sil_, ms44(50));
    a->dwUser = 0x1234;
    a->lpNext = PAT;
    a->reserved = (DWORD_PTR)PAT;
    EQ("prepare", waveOutPrepareHeader(h, a, sizeof *a + 8), 0);
    EQ("flags-after-prepare", a->dwFlags, WHDR_PREPARED);
    YES("reserved-after-prepare-untouched", a->reserved == (DWORD_PTR)PAT && a->lpNext == PAT);
    EQ("prepare-twice", waveOutPrepareHeader(h, a, sizeof *a), 0);
    EQ("flags-after-prepare-twice", a->dwFlags, WHDR_PREPARED);
    EQ("write-size-small", waveOutWrite(h, a, sizeof *a - 1), MMSYSERR_INVALPARAM);
    EQ("write", waveOutWrite(h, a, sizeof *a), 0);
    EQ("flags-after-write", a->dwFlags, WHDR_PREPARED | WHDR_INQUEUE);
    YES("lpnext-after-write-untouched", a->lpNext == PAT);
    EQ("write-while-queued", waveOutWrite(h, a, sizeof *a), WAVERR_STILLPLAYING);
    EQ("unprepare-while-queued", waveOutUnprepareHeader(h, a, sizeof *a), WAVERR_STILLPLAYING);
    EQ("close-while-queued", waveOutClose(h), WAVERR_STILLPLAYING);
    YES("done", wait_done(a, 2000));
    EQ("flags-after-done", a->dwFlags, WHDR_PREPARED | WHDR_DONE);
    EQ("user-after-done", a->dwUser, 0x1234);
    YES("lpnext-after-done-untouched", a->lpNext == PAT);
    EQ("write-done-again", waveOutWrite(h, a, sizeof *a), 0);
    YES("done-again", wait_done(a, 2000));
    EQ("unprepare-after-done", waveOutUnprepareHeader(h, a, sizeof *a), 0);
    EQ("flags-after-unprepare", a->dwFlags, WHDR_DONE);
    EQ("unprepare-not-prepared", waveOutUnprepareHeader(h, a, sizeof *a), 0);
    EQ("write-after-unprepare", waveOutWrite(h, a, sizeof *a), WAVERR_UNPREPARED);
    // A NULL buffer and a zero length (r4 hdr-prepare-null-data 0,
    // hdr-done-zero-length yes, flags 0x3).
    hdr_init(z, 0, ms44(50));
    EQ("prepare-null-data", waveOutPrepareHeader(h, z, sizeof *z), 0);
    waveOutUnprepareHeader(h, z, sizeof *z);
    hdr_init(z, sil_, 0);
    EQ("prepare-zero-length", waveOutPrepareHeader(h, z, sizeof *z), 0);
    EQ("write-zero-length", waveOutWrite(h, z, sizeof *z), 0);
    YES("done-zero-length", wait_done(z, 1000));
    EQ("flags-zero-length", z->dwFlags, WHDR_PREPARED | WHDR_DONE);
    waveOutUnprepareHeader(h, z, sizeof *z);
    // An unaligned length: the partial frame is not played (r4
    // hdr-pos-delta-unaligned-length 8820).
    hdr_init(z, sil_, ms44(50) + 1);
    waveOutPrepareHeader(h, z, sizeof *z);
    DWORD p0 = pos_bytes(h);
    EQ("write-unaligned", waveOutWrite(h, z, sizeof *z), 0);
    YES("done-unaligned", wait_done(z, 2000));
    EQ("pos-delta-unaligned", pos_bytes(h) - p0, ms44(50));
    waveOutUnprepareHeader(h, z, sizeof *z);
    // Reset returns every queued header (r4 hdr-flags-after-reset-* 0x3,
    // hdr-pos-after-reset 0).
    for (int i = 0; i < 3; i++) {
        hdr_init(&hd_[i], sil_, ms44(300));
        waveOutPrepareHeader(h, &hd_[i], sizeof hd_[i]);
        EQ("write-reset-queue", waveOutWrite(h, &hd_[i], sizeof hd_[i]), 0);
    }
    Sleep(20);
    EQ("reset", waveOutReset(h), 0);
    for (int i = 0; i < 3; i++)
        EQ("flags-after-reset", hd_[i].dwFlags, WHDR_PREPARED | WHDR_DONE);
    EQ("pos-after-reset", pos_bytes(h), 0);
    EQ("write-after-reset", waveOutWrite(h, &hd_[0], sizeof hd_[0]), 0);
    YES("done-after-reset", wait_done(&hd_[0], 2000));
    EQ("pos-after-reset-write", pos_bytes(h), ms44(300));
    for (int i = 0; i < 3; i++)
        waveOutUnprepareHeader(h, &hd_[i], sizeof hd_[i]);
    EQ("reset-idle", waveOutReset(h), 0);
    EQ("close", waveOutClose(h), 0);
    hdr_init(a, sil_, ms44(10));
    EQ("prepare-closed-handle", waveOutPrepareHeader(h, a, sizeof *a), MMSYSERR_INVALHANDLE);
    EQ("close-twice", waveOutClose(h), MMSYSERR_INVALHANDLE);
    end();
}

// ------------------------------------------------------------ callbacks

typedef struct {
    UINT msg;
    HWAVEOUT h;
    DWORD_PTR inst, p1, p2;
    DWORD tid;
    LONG open_returned, reset_returned, close_returned;
} Ev;

static Ev ev_[32];
static volatile LONG nev_, open_returned_, reset_returned_, close_returned_;
static DWORD caller_;
static WAVEHDR cbh_[4];

static void record(UINT msg, HWAVEOUT h, DWORD_PTR inst, DWORD_PTR p1, DWORD_PTR p2) {
    LONG i = InterlockedIncrement(&nev_) - 1;
    if (i >= 32)
        return;
    ev_[i].msg = msg;
    ev_[i].h = h;
    ev_[i].inst = inst;
    ev_[i].p1 = p1;
    ev_[i].p2 = p2;
    ev_[i].tid = GetCurrentThreadId();
    ev_[i].open_returned = open_returned_;
    ev_[i].reset_returned = reset_returned_;
    ev_[i].close_returned = close_returned_;
}

static void CALLBACK wave_cb(HWAVEOUT h, UINT msg, DWORD_PTR inst, DWORD_PTR p1, DWORD_PTR p2) {
    record(msg, h, inst, p1, p2);
}

static LRESULT CALLBACK wnd_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg >= MM_WOM_OPEN && msg <= MM_WOM_DONE) {
        record(msg, (HWAVEOUT)wp, 0, (DWORD_PTR)lp, 0);
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static void pump(int ms) {
    long long end = now_ms() + ms;
    MSG m;
    do {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
        Sleep(1);
    } while (now_ms() < end);
}

static HANDLE thq_ready_;
static volatile LONG thq_stop_;
static DWORD thq_id_;

static DWORD WINAPI thq_main(void *p) {
    (void)p;
    MSG m;
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    SetEvent(thq_ready_);
    while (!thq_stop_) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            if (m.message >= MM_WOM_OPEN && m.message <= MM_WOM_DONE && !m.hwnd)
                record(m.message, (HWAVEOUT)m.wParam, 0, (DWORD_PTR)m.lParam, 0);
        Sleep(1);
    }
    return 0;
}

enum { M_NULL, M_FUNCTION, M_EVENT, M_WINDOW, M_THREAD };

/// One mode: open, two short headers played, two long ones reset, close;
/// the messages recorded in order.
static void one_mode(int mode, const char *name, HWND hwnd, HANDLE ev) {
    static const DWORD types[] = {CALLBACK_NULL, CALLBACK_FUNCTION, CALLBACK_EVENT, CALLBACK_WINDOW, CALLBACK_THREAD};
    DWORD_PTR target = mode == M_FUNCTION ? (DWORD_PTR)wave_cb
                       : mode == M_EVENT  ? (DWORD_PTR)ev
                       : mode == M_WINDOW ? (DWORD_PTR)hwnd
                       : mode == M_THREAD ? (DWORD_PTR)thq_id_
                                          : 0;
    DWORD_PTR inst = 0x5a5a0000u + (DWORD_PTR)mode;
    nev_ = 0;
    open_returned_ = reset_returned_ = close_returned_ = 0;
    caller_ = GetCurrentThreadId();
    HWAVEOUT h = 0;
    EQ(name, waveOutOpen(&h, WAVE_MAPPER, &f44_, target, inst, types[mode]), 0);
    open_returned_ = 1;
    if (!h)
        return;
    if (mode == M_EVENT)
        YES("event-after-open", WaitForSingleObject(ev, 0) == WAIT_OBJECT_0);
    for (int i = 0; i < 4; i++) {
        hdr_init(&cbh_[i], sil_, ms44(i < 2 ? 40 : 400));
        waveOutPrepareHeader(h, &cbh_[i], sizeof cbh_[i]);
    }
    waveOutWrite(h, &cbh_[0], sizeof cbh_[0]);
    waveOutWrite(h, &cbh_[1], sizeof cbh_[1]);
    int wakes = 0;
    if (mode == M_EVENT) {
        while (!(cbh_[1].dwFlags & WHDR_DONE) && WaitForSingleObject(ev, 2000) == WAIT_OBJECT_0)
            wakes++;
        YES("event-done-wakes", wakes >= 1 && wakes <= 2);
    }
    YES("h0 done", wait_done(&cbh_[0], 2000));
    YES("h1 done", wait_done(&cbh_[1], 2000));
    if (mode == M_WINDOW)
        pump(50);
    else
        Sleep(50);
    waveOutWrite(h, &cbh_[2], sizeof cbh_[2]);
    waveOutWrite(h, &cbh_[3], sizeof cbh_[3]);
    Sleep(30);
    EQ("reset", waveOutReset(h), 0);
    reset_returned_ = 1;
    EQ("h2 flags after reset", cbh_[2].dwFlags, WHDR_PREPARED | WHDR_DONE);
    EQ("h3 flags after reset", cbh_[3].dwFlags, WHDR_PREPARED | WHDR_DONE);
    if (mode == M_EVENT)
        YES("event-after-reset", WaitForSingleObject(ev, 0) == WAIT_OBJECT_0);
    for (int i = 0; i < 4; i++)
        waveOutUnprepareHeader(h, &cbh_[i], sizeof cbh_[i]);
    EQ("close", waveOutClose(h), 0);
    close_returned_ = 1;
    if (mode == M_EVENT)
        YES("event-after-close", WaitForSingleObject(ev, 0) == WAIT_OBJECT_0);
    if (mode == M_WINDOW)
        pump(200);
    else
        Sleep(200);
    LONG n = nev_;
    if (mode == M_NULL || mode == M_EVENT) {
        EQ("no messages", n, 0);
        return;
    }
    // WOM_OPEN, WOM_DONE h0 h1 h2 h3 in order, WOM_CLOSE (r4
    // cb-<mode>-trace).
    UINT base = mode == M_FUNCTION ? WOM_OPEN : MM_WOM_OPEN;
    UINT want[6] = {base, base + 2, base + 2, base + 2, base + 2, base + 1};
    DWORD_PTR p1[6] = {0, (DWORD_PTR)&cbh_[0], (DWORD_PTR)&cbh_[1], (DWORD_PTR)&cbh_[2], (DWORD_PTR)&cbh_[3], 0};
    EQ("messages", n, 6);
    for (int i = 0; i < 6 && i < n; i++) {
        EQ("message order", ev_[i].msg, want[i]);
        YES("message handle", ev_[i].h == h);
        YES("message header", ev_[i].p1 == p1[i]);
        EQ("message param2", ev_[i].p2, 0);
        if (mode == M_FUNCTION)
            YES("message instance", ev_[i].inst == inst);
    }
    if (mode == M_FUNCTION && n >= 6) {
        // r4 cb-function-trace open:inst:0:0:caller:in-open ... done:...:other
        // ... done h2 h3 before |reset-returned, close:inst:0:0:caller
        // before |close-returned.
        YES("open on the caller inside waveOutOpen", ev_[0].tid == caller_ && !ev_[0].open_returned);
        YES("done on another thread", ev_[1].tid != caller_ && ev_[2].tid != caller_);
        YES("reset's done before reset returned", !ev_[3].reset_returned && !ev_[4].reset_returned);
        YES("close on the caller inside waveOutClose", ev_[5].tid == caller_ && !ev_[5].close_returned);
    }
}

static void family_callbacks(void) {
    begin("callbacks");
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    one_mode(M_NULL, "open-null", 0, 0);
    one_mode(M_FUNCTION, "open-function", 0, 0);
    one_mode(M_EVENT, "open-event", 0, ev);
    WNDCLASSW wc;
    fill(&wc, sizeof wc, 0);
    wc.lpfnWndProc = wnd_proc;
    wc.lpszClassName = L"m9waveout";
    wc.hInstance = GetModuleHandleW(0);
    RegisterClassW(&wc);
    HWND hwnd = CreateWindowExW(0, L"m9waveout", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, wc.hInstance, 0);
    if (hwnd)
        one_mode(M_WINDOW, "open-window", hwnd, 0);
    else
        out("observe callbacks window skipped: no window can be made here\n");
    thq_ready_ = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, thq_main, 0, 0, &thq_id_);
    WaitForSingleObject(thq_ready_, 5000);
    one_mode(M_THREAD, "open-thread", 0, 0);
    thq_stop_ = 1;
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    // Targets nothing refuses but a window that is none (r4 cb-bad-*).
    HWAVEOUT h = PAT;
    EQ("bad-window-bogus", waveOutOpen(&h, WAVE_MAPPER, &f44_, (DWORD_PTR)BOGUS_HWND, 0, CALLBACK_WINDOW),
       MMSYSERR_INVALPARAM);
    YES("bad-window-bogus-untouched", h == PAT);
    static const struct {
        const char *n;
        DWORD_PTR cb;
        DWORD fl;
    } ok[] = {{"bad-window-null", 0, CALLBACK_WINDOW},     {"bad-function-null", 0, CALLBACK_FUNCTION},
              {"bad-event-null", 0, CALLBACK_EVENT},       {"bad-thread-0", 0, CALLBACK_THREAD},
              {"bad-thread-bogus", 0x7fffff, CALLBACK_THREAD}, {"bad-null-with-pointer", 0x1234, CALLBACK_NULL}};
    for (unsigned i = 0; i < sizeof ok / sizeof ok[0]; i++) {
        h = PAT;
        EQ(ok[i].n, waveOutOpen(&h, WAVE_MAPPER, &f44_, ok[i].cb, 0, ok[i].fl), 0);
        if (h != PAT && h) {
            hdr_init(&cbh_[0], sil_, ms44(20));
            waveOutPrepareHeader(h, &cbh_[0], sizeof cbh_[0]);
            waveOutWrite(h, &cbh_[0], sizeof cbh_[0]);
            YES("bad-target done", wait_done(&cbh_[0], 2000));
            waveOutUnprepareHeader(h, &cbh_[0], sizeof cbh_[0]);
            EQ("bad-target close", waveOutClose(h), 0);
        }
    }
    if (hwnd)
        DestroyWindow(hwnd);
    CloseHandle(ev);
    end();
}

// ------------------------------------------------------------ control

static void family_control(void) {
    begin("control");
    HWAVEOUT h = open_null(WAVE_MAPPER, &f44_);
    if (!h)
        return;
    WAVEHDR *a = &hd_[0];
    // Paused before the write: nothing plays (r4 pause-*).
    EQ("pause", waveOutPause(h), 0);
    EQ("pause-again", waveOutPause(h), 0);
    hdr_init(a, sil_, ms44(100));
    waveOutPrepareHeader(h, a, sizeof *a);
    EQ("write-paused", waveOutWrite(h, a, sizeof *a), 0);
    Sleep(200);
    EQ("flags-while-paused", a->dwFlags, WHDR_PREPARED | WHDR_INQUEUE);
    EQ("pos-while-paused", pos_bytes(h), 0);
    EQ("restart", waveOutRestart(h), 0);
    YES("done-after-restart", wait_done(a, 2000));
    EQ("pos-after-restart-done", pos_bytes(h), ms44(100));
    EQ("restart-not-paused", waveOutRestart(h), 0);
    // Formats (r4 pos-<type>).
    static const DWORD asked[] = {TIME_MS, TIME_SAMPLES, TIME_BYTES, TIME_SMPTE, TIME_MIDI, TIME_TICKS, 0, 64};
    for (unsigned i = 0; i < sizeof asked / sizeof asked[0]; i++) {
        MMTIME t;
        t.wType = asked[i];
        t.u.cb = 0xcccccccc;
        EQ("pos", waveOutGetPosition(h, &t, sizeof t), 0);
        EQ("pos-type", t.wType, asked[i] == TIME_SAMPLES ? TIME_SAMPLES : TIME_BYTES);
        EQ("pos-value", t.u.cb, asked[i] == TIME_SAMPLES ? ms44(100) / 4 : ms44(100));
    }
    MMTIME t;
    t.wType = TIME_BYTES;
    t.u.cb = 0xcccccccc;
    EQ("pos-size4", waveOutGetPosition(h, &t, 4), MMSYSERR_ERROR);
    EQ("pos-size4-untouched", t.u.cb, 0xcccccccc);
    EQ("pos-null", waveOutGetPosition(h, 0, sizeof t), MMSYSERR_INVALPARAM);
    // Monotonic, advancing, exact once done (r4 pos-granularity ...
    // backwards=0, pos-after-done-delta 88200).
    DWORD p0 = pos_bytes(h), last = p0;
    int distinct = 0, back = 0;
    hdr_init(a, sil_, ms44(500));
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutWrite(h, a, sizeof *a);
    long long endt = now_ms() + 3000;
    while (!(a->dwFlags & WHDR_DONE) && now_ms() < endt) {
        DWORD p = pos_bytes(h);
        back += p < last;
        distinct += p != last;
        last = p;
        Sleep(5);
    }
    YES("done-500ms", a->dwFlags & WHDR_DONE);
    EQ("pos-backwards", back, 0);
    YES("pos-advances", distinct >= 5);
    EQ("pos-after-done-delta", pos_bytes(h) - p0, ms44(500));
    waveOutUnprepareHeader(h, a, sizeof *a);
    // Paused in the middle: the position holds (r4 pause-mid-position
    // stable).
    p0 = pos_bytes(h);
    hdr_init(a, sil_, ms44(500));
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutWrite(h, a, sizeof *a);
    Sleep(150);
    EQ("pause-mid", waveOutPause(h), 0);
    Sleep(30);
    DWORD m1 = pos_bytes(h);
    Sleep(150);
    EQ("pause-mid-stable", pos_bytes(h), m1);
    YES("pause-mid-moved", m1 > p0);
    EQ("restart-mid", waveOutRestart(h), 0);
    YES("done-after-mid-pause", wait_done(a, 3000));
    EQ("pos-after-mid-pause", pos_bytes(h) - p0, ms44(500));
    waveOutUnprepareHeader(h, a, sizeof *a);
    // Reset while paused: done, position 0, unpaused (r4 reset-while-paused
    // 0, reset-unpauses yes).
    EQ("pause-before-reset", waveOutPause(h), 0);
    hdr_init(a, sil_, ms44(100));
    waveOutPrepareHeader(h, a, sizeof *a);
    waveOutWrite(h, a, sizeof *a);
    EQ("reset-while-paused", waveOutReset(h), 0);
    EQ("reset-flags", a->dwFlags, WHDR_PREPARED | WHDR_DONE);
    EQ("reset-pos", pos_bytes(h), 0);
    waveOutWrite(h, a, sizeof *a);
    YES("reset-unpauses", wait_done(a, 2000));
    waveOutUnprepareHeader(h, a, sizeof *a);
    // IDs, messages and capabilities through a handle, pitch, rate (r4
    // getid-*, msg-handle-*, caps-handle-mapper, pitch-*, rate-*).
    UINT id = 0xcccccccc;
    EQ("getid-mapper-handle", waveOutGetID(h, &id), 0);
    EQ("getid-mapper-value", id, WAVE_MAPPER);
    EQ("getid-null", waveOutGetID(h, 0), MMSYSERR_INVALPARAM);
    ULONG size = 0;
    EQ("msg-handle", waveOutMessage(h, DRV_QUERYFUNCTIONINSTANCEIDSIZE_, (DWORD_PTR)&size, 0),
       MMSYSERR_NOTSUPPORTED);
    EQ("msg-handle-untouched", size, 0);
    fill(&cw_, sizeof cw_, 0);
    EQ("caps-handle-mapper", waveOutGetDevCapsW((UINT_PTR)h, &cw_, sizeof cw_), 0);
    EQ("caps-handle-mapper-pid", cw_.wPid, 2);
    DWORD v = 0xcccccccc;
    EQ("pitch-get", waveOutGetPitch(h, &v), MMSYSERR_NOTSUPPORTED);
    EQ("pitch-get-untouched", v, 0xcccccccc);
    EQ("pitch-set", waveOutSetPitch(h, 0x10000), MMSYSERR_NOTSUPPORTED);
    EQ("rate-get", waveOutGetPlaybackRate(h, &v), 0);
    EQ("rate-get-value", v, 0x10000);
    EQ("rate-set", waveOutSetPlaybackRate(h, 0x10000), 0);
    EQ("breakloop-idle", waveOutBreakLoop(h), 0);
    EQ("close", waveOutClose(h), 0);
    h = open_null(dev_, &f48_);
    if (h) {
        EQ("getid-dev-handle", waveOutGetID(h, &id), 0);
        EQ("getid-dev-value", id, dev_);
        EQ("close-dev", waveOutClose(h), 0);
    }
    end();
}

// ------------------------------------------------------------ loops

/// Play `n` headers (`flags`, `loops` on the first) of 50 ms each; the
/// bytes played until all are done (or `wait` ms), and whether they were.
static DWORD loop_run(HWAVEOUT h, int n, DWORD f0, DWORD f1, DWORD loops, int wait, int *ok) {
    DWORD p0 = pos_bytes(h);
    for (int i = 0; i < n; i++) {
        hdr_init(&hd_[i], sil_, ms44(50));
        hd_[i].dwFlags = i == 0 ? f0 : f1;
        hd_[i].dwLoops = i == 0 ? loops : 0;
        waveOutPrepareHeader(h, &hd_[i], sizeof hd_[i]);
    }
    for (int i = 0; i < n; i++)
        waveOutWrite(h, &hd_[i], sizeof hd_[i]);
    *ok = 1;
    for (int i = 0; i < n; i++)
        *ok &= wait_done(&hd_[i], wait);
    Sleep(*ok ? 0 : 100);
    return pos_bytes(h) - p0;
}

static void loops_end(HWAVEOUT h, int n) {
    for (int i = 0; i < n; i++)
        waveOutUnprepareHeader(h, &hd_[i], sizeof hd_[i]);
}

static void family_loops(void) {
    begin("loops");
    HWAVEOUT h = open_null(WAVE_MAPPER, &f44_);
    if (!h)
        return;
    DWORD L = ms44(50);
    int ok;
    // r4 loop-flags-after-prepare 0xe.
    hdr_init(&hd_[0], sil_, L);
    hd_[0].dwFlags = WHDR_BEGINLOOP | WHDR_ENDLOOP;
    waveOutPrepareHeader(h, &hd_[0], sizeof hd_[0]);
    EQ("flags-after-prepare", hd_[0].dwFlags, 0xe);
    waveOutUnprepareHeader(h, &hd_[0], sizeof hd_[0]);
    // r4 loop-begin-end-3 done plays=3.
    EQ("begin-end-3", loop_run(h, 1, WHDR_BEGINLOOP | WHDR_ENDLOOP, 0, 3, 3000, &ok), 3 * L);
    YES("begin-end-3-done", ok);
    loops_end(h, 1);
    // r4 loop-two-headers-plays 4.
    EQ("two-headers", loop_run(h, 2, WHDR_BEGINLOOP, WHDR_ENDLOOP, 2, 3000, &ok), 4 * L);
    YES("two-headers-done", ok);
    loops_end(h, 2);
    // r4 loop-loops0 done plays=1, loop-end-only-5 done plays=1.
    EQ("loops0", loop_run(h, 1, WHDR_BEGINLOOP | WHDR_ENDLOOP, 0, 0, 2000, &ok), L);
    YES("loops0-done", ok);
    loops_end(h, 1);
    EQ("end-only", loop_run(h, 1, WHDR_ENDLOOP, 0, 5, 2000, &ok), L);
    YES("end-only-done", ok);
    loops_end(h, 1);
    // r4 loop-begin-only-5 missing plays=1: the header stays until a reset.
    EQ("begin-only", loop_run(h, 1, WHDR_BEGINLOOP, 0, 5, 500, &ok), L);
    YES("begin-only-not-returned", !ok);
    EQ("begin-only-reset", waveOutReset(h), 0);
    YES("begin-only-returned-by-reset", hd_[0].dwFlags & WHDR_DONE);
    loops_end(h, 1);
    // r4 breakloop-to-done: a loop of 1000 passes ends soon after.
    hdr_init(&hd_[0], sil_, L);
    hd_[0].dwFlags = WHDR_BEGINLOOP | WHDR_ENDLOOP;
    hd_[0].dwLoops = 1000;
    waveOutPrepareHeader(h, &hd_[0], sizeof hd_[0]);
    waveOutWrite(h, &hd_[0], sizeof hd_[0]);
    Sleep(120);
    EQ("breakloop", waveOutBreakLoop(h), 0);
    YES("breakloop-to-done", wait_done(&hd_[0], 1000));
    loops_end(h, 1);
    EQ("close", waveOutClose(h), 0);
    end();
}

// ------------------------------------------------------------ volume

static void family_volume(void) {
    begin("volume");
    DWORD v = 0;
    // r4 wave-getvolume-id-0 0 0xffffffff before any set.
    EQ("get-id-initial", waveOutGetVolume((HWAVEOUT)(UINT_PTR)dev_, &v), 0);
    EQ("get-id-initial-value", v, 0xffffffffu);
    HWAVEOUT h = open_null(dev_, &f48_);
    if (!h)
        return;
    // r4 vol-after-set-h wave=0,0x4000c000.
    EQ("set-h", waveOutSetVolume(h, 0x4000c000u), 0);
    EQ("get-h", waveOutGetVolume(h, &v), 0);
    EQ("get-h-value", v, 0x4000c000u);
    // r4 vol-second-handle: the session's.
    HWAVEOUT h2 = open_null(dev_, &f44_);
    if (h2) {
        v = 0;
        EQ("get-second", waveOutGetVolume(h2, &v), 0);
        EQ("get-second-value", v, 0x4000c000u);
        EQ("close-second", waveOutClose(h2), 0);
    }
    // r4 vol-after-set-id0 wave=0,0x80008000.
    EQ("set-id", waveOutSetVolume((HWAVEOUT)(UINT_PTR)dev_, 0x80008000u), 0);
    EQ("get-after-set-id", waveOutGetVolume(h, &v), 0);
    EQ("get-after-set-id-value", v, 0x80008000u);
    EQ("get-id", waveOutGetVolume((HWAVEOUT)(UINT_PTR)dev_, &v), 0);
    EQ("get-id-value", v, 0x80008000u);
    // r4 vol-after-set-mapper wave=0,0x20002000, when the test device is
    // the default.
    if ((UINT)preferred() == dev_) {
        EQ("set-mapper", waveOutSetVolume((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, 0x20002000u), 0);
        EQ("get-after-set-mapper", waveOutGetVolume(h, &v), 0);
        EQ("get-after-set-mapper-value", v, 0x20002000u);
    }
    EQ("get-null", waveOutGetVolume(h, 0), MMSYSERR_INVALPARAM);
    EQ("restore-id", waveOutSetVolume((HWAVEOUT)(UINT_PTR)dev_, 0xffffffffu), 0);
    EQ("restore-mapper", waveOutSetVolume((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, 0xffffffffu), 0);
    EQ("get-restored", waveOutGetVolume(h, &v), 0);
    EQ("get-restored-value", v, 0xffffffffu);
    EQ("close", waveOutClose(h), 0);
    end();
}

// ------------------------------------------------------------ main

void entry(void) {
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    f44_ = pcm(R44, 2, 16);
    f48_ = pcm(R48, 2, 16);
    tone(tone_a_, A_FRAMES, R44, 440, 0);
    tone(tone_b_, B_FRAMES, R48, 770, 1);
    tone(tone_c_, C_FRAMES, R44, 330, 0);
    ndev_ = waveOutGetNumDevs();
    if (!ndev_) {
        out("observe no-device\n");
        out(native_ ? "m9 waveout: pass\n" : "FAIL devices none\nm9 waveout: fail\n");
        ExitProcess(native_ ? 0 : 1);
    }
    int ts = native_ ? 0 : find_device("minwine test sink");
    if (ts < 0) {
        out("FAIL devices no minwine test sink\nm9 waveout: fail\n");
        ExitProcess(1);
    }
    dev_ = (UINT)ts;
    family_devices();
    family_formats();
    family_tone();
    family_follow();
    family_header();
    family_callbacks();
    family_control();
    family_loops();
    family_volume();
    out(failures ? "m9 waveout: fail\n" : "m9 waveout: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
