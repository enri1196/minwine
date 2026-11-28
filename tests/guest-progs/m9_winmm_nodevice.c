// level: kernel32-only
// link: winmm
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 33 slice 3 (D510; the native mode is D496 item 2's, as D506 item 3
// gives it): winmm's midiOut, midiStream and waveOut answers without a
// device, and the error texts, checked by the program itself against what
// native runs r1 to r3 of m9_winmm_probe show Windows answering (runs
// 46173802511, 46174330441, 46177838678; docs/m9-evidence/
// task33-winmm-probe-r<N>-windows/, the families midi, wave-nodevice and
// wave-errors, identical in the three runs). winmm is imported statically,
// and only functions minwine's winmm exports are called, so no call reaches
// a fail-closed thunk. Each family prints "<family>: ok" or one "FAIL
// <family> <what> <got>" line per failed check, then "m9 winmm nodevice:
// pass" (or "fail"); the exit code is the number of failures (at most 255).
//
// Self-checking, no goldens: Wine's winmm has devices and its own texts.
// Every check is a Windows answer from those runs (the line named beside
// it), except those marked [minwine]: minwine's MIDI device count of 0
// (D499 item 3), skipped natively.
//
// Device presence: the answers for IDs past the count, bogus handles,
// headers and texts hold whether a device exists or not. The answers for
// device 0, the mappers and NULL handles are Windows' without a device, so
// they are checked only when the family's count is 0 (D510 item 6): always
// for MIDI under minwine, for waveOut until the device slice gives a
// profile a device; natively the runner's synthesizer skips them for MIDI
// (an "observe ... skipped" line says so).
//
// Native mode (D506 item 3): when combase lacks minwine's
// minwine_com_set_pump the program runs on Windows, prints "observe native
// yes" first and every failed check as "differs <family> <what> got <x>
// want <y>". It calls nothing no run has answered without a fault (D507
// item 6): no NULL header, no NULL out pointer the probe did not pass.
//
// - midi: midiOutGetNumDevs is 0 [minwine]; the first ID past the count:
//   capabilities W and A 2, size 0 answers 0 and writes nothing, 4 bytes 2,
//   NULL 11 (midi-caps-*-numdevs); midiOutOpen 2 with the handle NULL
//   (midi-open-numdevs), NULL phmo 11, a bogus window 11, callback type 7
//   2 (midi-open-null-handle, -bad-window, -bad-flag); midiStreamOpen 2
//   with the handle NULL (midi-stream-open-numdevs), cMidi 0 and 2 and a
//   NULL device pointer 11 (-cmidi0, -cmidi2, -null-id); with no device,
//   device 0 and MIDI_MAPPER as the first ID past the count; the handle
//   calls with NULL and bogus handles: 5, midiOutLongMsg with an unprepared
//   header 64, midiOutSetVolume 2 (bogus handle, the count as an ID; NULL
//   with no device) (midi-handle-*, midi-setvolume-id-numdevs).
// - wave: the IDs past the count (count, count + 1, 0xfffffffe): open, open
//   with WAVE_FORMAT_QUERY and capabilities (W) 2, the handle NULL
//   (wave-open-*, wave-caps-*); with no device also WAVE_MAPPER and 0, a
//   NULL format and a NULL phwo 11, the flags of wave-open-flag-* 2, and
//   waveOutGetVolume of the mapper and of 0 2 with the value untouched
//   (wave-getvolume-id-*); bogus handles (and NULL with no device): 5 for
//   every handle call, waveOutWrite of an unprepared header 34,
//   waveOutUnprepareHeader of one 0, waveOutGetVolume, waveOutSetVolume
//   and waveOutMessage 2 (wave-handle-*, wave-getid-null-handle).
// - text: waveOutGetErrorTextW and A and midiOutGetErrorTextW for MMSYSERR
//   0 to 21, WAVERR 32 to 36, MIDIERR 64 to 72, 96 to 98, 255 and 1000:
//   the answer and the exact text (errtext-*-w-<code>; the A text the same
//   characters, errtext-wave-a-* same-as-w); 0 characters answer 0 and
//   write nothing, 1 an empty string, 5 "A de" (errtext-size-*); NULL 11
//   (errtext-null, errtext-midi-null).

#include "k32.h"
#include <mmsystem.h>

#define PAT ((void *)(ULONG_PTR)0xccccccccccccccccull)
#define BOGUS 0x12345678u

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

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

static void skipped(const char *fam, UINT n) {
    out("observe ");
    out(fam);
    out(" devices ");
    dec(n);
    out(": device 0, mapper and NULL-handle checks skipped\n");
}

/// "<a>-<b>" in one of a few rotating buffers.
static const char *J(const char *a, const char *b) {
    static char buf[8][80];
    static unsigned n;
    char *d = buf[n++ % 8];
    int i = 0;
    for (const char *p = a; *p && i < 38; p++)
        d[i++] = *p;
    d[i++] = '-';
    for (const char *p = b; *p && i < 78; p++)
        d[i++] = *p;
    d[i] = 0;
    return d;
}

static void fill(void *p, unsigned n, unsigned char v) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (unsigned i = 0; i < n; i++)
        b[i] = v;
}

static int untouched(const void *p, unsigned n) {
    const unsigned char *b = (const unsigned char *)p;
    for (unsigned i = 0; i < n; i++)
        if (b[i] != 0xcc)
            return 0;
    return 1;
}


// ------------------------------------------------------------ midi

static MIDIOUTCAPSW mcw_;
static MIDIOUTCAPSA mca_;
static MIDIHDR mh_;
static char mdata_[16];

/// Capabilities, opens and stream opens for an ID that names no device.
static void midi_id(const char *b, UINT id) {
    EQ(J("caps-w", b), midiOutGetDevCapsW(id, &mcw_, sizeof mcw_), MMSYSERR_BADDEVICEID);
    EQ(J("caps-a", b), midiOutGetDevCapsA(id, &mca_, sizeof mca_), MMSYSERR_BADDEVICEID);
    fill(&mcw_, sizeof mcw_, 0xcc);
    EQ(J("caps-w-size0", b), midiOutGetDevCapsW(id, &mcw_, 0), MMSYSERR_NOERROR);
    EQ(J("caps-w-size0-untouched", b), untouched(&mcw_, sizeof mcw_), 1);
    EQ(J("caps-w-size4", b), midiOutGetDevCapsW(id, &mcw_, 4), MMSYSERR_BADDEVICEID);
    EQ(J("caps-w-null", b), midiOutGetDevCapsW(id, 0, sizeof mcw_), MMSYSERR_INVALPARAM);
    HMIDIOUT h = PAT;
    EQ(J("open", b), midiOutOpen(&h, id, 0, 0, CALLBACK_NULL), MMSYSERR_BADDEVICEID);
    EQ(J("open-handle-null", b), h == 0, 1);
    HMIDISTRM s = PAT;
    UINT dev = id;
    EQ(J("stream-open", b), midiStreamOpen(&s, &dev, 1, 0, 0, CALLBACK_NULL), MMSYSERR_BADDEVICEID);
    EQ(J("stream-open-handle-null", b), s == 0, 1);
}

/// The calls on a handle that is none (r1 midi-handle-<null|bogus>-*).
static void midi_handles(const char *b, HMIDIOUT h, HMIDISTRM s, int volume) {
    fill(&mh_, sizeof mh_, 0);
    mh_.lpData = mdata_;
    mh_.dwBufferLength = sizeof mdata_;
    static BYTE prop[8];
    prop[0] = sizeof prop;
    EQ(J("short", b), midiOutShortMsg(h, 0x00007f90), MMSYSERR_INVALHANDLE);
    EQ(J("long-unprepared", b), midiOutLongMsg(h, &mh_, sizeof mh_), MIDIERR_UNPREPARED);
    EQ(J("prepare", b), midiOutPrepareHeader(h, &mh_, sizeof mh_), MMSYSERR_INVALHANDLE);
    EQ(J("unprepare", b), midiOutUnprepareHeader(h, &mh_, sizeof mh_), MMSYSERR_INVALHANDLE);
    EQ(J("reset", b), midiOutReset(h), MMSYSERR_INVALHANDLE);
    if (volume)
        EQ(J("setvolume", b), midiOutSetVolume(h, 0xffffffffu), MMSYSERR_BADDEVICEID);
    EQ(J("close", b), midiOutClose(h), MMSYSERR_INVALHANDLE);
    EQ(J("stream-out", b), midiStreamOut(s, &mh_, sizeof mh_), MMSYSERR_INVALHANDLE);
    EQ(J("stream-pause", b), midiStreamPause(s), MMSYSERR_INVALHANDLE);
    EQ(J("stream-restart", b), midiStreamRestart(s), MMSYSERR_INVALHANDLE);
    EQ(J("stream-stop", b), midiStreamStop(s), MMSYSERR_INVALHANDLE);
    EQ(J("stream-property", b), midiStreamProperty(s, prop, MIDIPROP_GET | MIDIPROP_TEMPO), MMSYSERR_INVALHANDLE);
    EQ(J("stream-close", b), midiStreamClose(s), MMSYSERR_INVALHANDLE);
}

static void midi(void) {
    begin("midi");
    UINT n = midiOutGetNumDevs();
    if (!native_)
        EQ("numdevs", n, 0);
    midi_id("numdevs", n);
    EQ("open-null-handle", midiOutOpen(0, n, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
    HMIDIOUT h = PAT;
    EQ("open-bad-window", midiOutOpen(&h, n, (DWORD_PTR)BOGUS, 0, CALLBACK_WINDOW), MMSYSERR_INVALPARAM);
    h = PAT;
    EQ("open-bad-flag", midiOutOpen(&h, n, 0, 0, 0x00070000), MMSYSERR_BADDEVICEID);
    HMIDISTRM s = PAT;
    UINT dev = MIDI_MAPPER;
    EQ("stream-open-cmidi0", midiStreamOpen(&s, &dev, 0, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
    s = PAT;
    dev = MIDI_MAPPER;
    EQ("stream-open-cmidi2", midiStreamOpen(&s, &dev, 2, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
    s = PAT;
    EQ("stream-open-null-id", midiStreamOpen(&s, 0, 1, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
    EQ("setvolume-id-numdevs", midiOutSetVolume((HMIDIOUT)(UINT_PTR)n, 0xffffffffu), MMSYSERR_BADDEVICEID);
    midi_handles("bogus", (HMIDIOUT)(UINT_PTR)BOGUS, (HMIDISTRM)(UINT_PTR)BOGUS, 1);
    if (n == 0) {
        midi_id("0", 0);
        midi_id("mapper", MIDI_MAPPER);
        midi_handles("null", 0, 0, 1);
    } else {
        skipped("midi", n);
        midi_handles("null", 0, 0, 0);
    }
    end();
}

// ------------------------------------------------------------ wave

static WAVEFORMATEX f16_;
static WAVEOUTCAPSW wcw_;
static WAVEHDR wh_;
static short wdata_[32];

static void wave_id(const char *b, UINT id) {
    HWAVEOUT h = PAT;
    EQ(J("open", b), waveOutOpen(&h, id, &f16_, 0, 0, CALLBACK_NULL), MMSYSERR_BADDEVICEID);
    EQ(J("open-handle-null", b), h == 0, 1);
    EQ(J("open-query", b), waveOutOpen(0, id, &f16_, 0, 0, WAVE_FORMAT_QUERY), MMSYSERR_BADDEVICEID);
    EQ(J("caps-w", b), waveOutGetDevCapsW(id, &wcw_, sizeof wcw_), MMSYSERR_BADDEVICEID);
}

/// The calls on a handle that is none (r1 wave-handle-<null|bogus>-*).
static void wave_handles(const char *b, HWAVEOUT h) {
    DWORD v = 0;
    UINT id = 0;
    MMTIME mt;
    fill(&wh_, sizeof wh_, 0);
    wh_.lpData = (LPSTR)wdata_;
    wh_.dwBufferLength = sizeof wdata_;
    fill(&mt, sizeof mt, 0);
    mt.wType = TIME_BYTES;
    EQ(J("prepare", b), waveOutPrepareHeader(h, &wh_, sizeof wh_), MMSYSERR_INVALHANDLE);
    EQ(J("write-unprepared", b), waveOutWrite(h, &wh_, sizeof wh_), WAVERR_UNPREPARED);
    EQ(J("unprepare-unprepared", b), waveOutUnprepareHeader(h, &wh_, sizeof wh_), MMSYSERR_NOERROR);
    EQ(J("reset", b), waveOutReset(h), MMSYSERR_INVALHANDLE);
    EQ(J("pause", b), waveOutPause(h), MMSYSERR_INVALHANDLE);
    EQ(J("restart", b), waveOutRestart(h), MMSYSERR_INVALHANDLE);
    EQ(J("breakloop", b), waveOutBreakLoop(h), MMSYSERR_INVALHANDLE);
    EQ(J("position", b), waveOutGetPosition(h, &mt, sizeof mt), MMSYSERR_INVALHANDLE);
    EQ(J("getpitch", b), waveOutGetPitch(h, &v), MMSYSERR_INVALHANDLE);
    EQ(J("setpitch", b), waveOutSetPitch(h, 0x10000), MMSYSERR_INVALHANDLE);
    EQ(J("getrate", b), waveOutGetPlaybackRate(h, &v), MMSYSERR_INVALHANDLE);
    EQ(J("setrate", b), waveOutSetPlaybackRate(h, 0x10000), MMSYSERR_INVALHANDLE);
    EQ(J("getvolume", b), waveOutGetVolume(h, &v), MMSYSERR_BADDEVICEID);
    EQ(J("setvolume", b), waveOutSetVolume(h, 0xffffffffu), MMSYSERR_BADDEVICEID);
    EQ(J("getid", b), waveOutGetID(h, &id), MMSYSERR_INVALHANDLE);
    EQ(J("message", b), waveOutMessage(h, 0x4321, 0, 0), MMSYSERR_BADDEVICEID);
    EQ(J("close", b), waveOutClose(h), MMSYSERR_INVALHANDLE);
}

static void wave(void) {
    begin("wave");
    f16_.wFormatTag = WAVE_FORMAT_PCM;
    f16_.nChannels = 2;
    f16_.nSamplesPerSec = 44100;
    f16_.wBitsPerSample = 16;
    f16_.nBlockAlign = 4;
    f16_.nAvgBytesPerSec = 44100 * 4;
    f16_.cbSize = 0;
    UINT n = waveOutGetNumDevs();
    wave_id("numdevs", n);
    wave_id("numdevs+1", n + 1);
    wave_id("fffffffe", 0xfffffffeu);
    wave_handles("bogus", (HWAVEOUT)(UINT_PTR)BOGUS);
    if (n == 0) {
        wave_id("mapper", WAVE_MAPPER);
        wave_id("0", 0);
        HWAVEOUT h = PAT;
        EQ("open-null-format", waveOutOpen(&h, WAVE_MAPPER, 0, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
        EQ("open-null-handle", waveOutOpen(0, WAVE_MAPPER, &f16_, 0, 0, CALLBACK_NULL), MMSYSERR_INVALPARAM);
        static const DWORD flags[] = {0x0020, 0x0040, 0x8000, 0x00060000, 0x00070000, 0x80000000u};
        for (unsigned i = 0; i < sizeof flags / sizeof flags[0]; i++) {
            h = PAT;
            EQ("open-flag", waveOutOpen(&h, WAVE_MAPPER, &f16_, 0, 0, flags[i]), MMSYSERR_BADDEVICEID);
            EQ("open-flag-query", waveOutOpen(0, WAVE_MAPPER, &f16_, 0, 0, flags[i] | WAVE_FORMAT_QUERY),
               MMSYSERR_BADDEVICEID);
        }
        DWORD v = 0xcccccccc;
        EQ("getvolume-id-mapper", waveOutGetVolume((HWAVEOUT)(UINT_PTR)WAVE_MAPPER, &v), MMSYSERR_BADDEVICEID);
        EQ("getvolume-id-mapper-untouched", v, 0xcccccccc);
        EQ("getvolume-id-0", waveOutGetVolume((HWAVEOUT)(UINT_PTR)0, &v), MMSYSERR_BADDEVICEID);
        EQ("getvolume-id-0-untouched", v, 0xcccccccc);
        UINT id = 0xcccccccc;
        EQ("getid-null-handle", waveOutGetID(0, &id), MMSYSERR_INVALHANDLE);
        wave_handles("null", 0);
    } else
        skipped("wave", n);
    end();
}

// ------------------------------------------------------------ text

// r1's errtext-wave-w-<code> and errtext-midi-w-<code> lines: the answer and
// the text (NULL with no text). Generated from the evidence, not typed.
struct tx {
    UINT code;
    MMRESULT wave_r, midi_r;
    const char *wave, *midi;
};
static const struct tx tx_[] = {
    {0, 0, 0, "The specified command was carried out.", "The specified command was carried out."},
    {1, 0, 0, "Undefined external error.", "Undefined external error."},
    {2, 0, 0, "A device ID has been used that is out of range for your system.", "A device ID has been used that is out of range for your system."},
    {3, 0, 0, "The driver was not enabled.", "The driver was not enabled."},
    {4, 0, 0, "The specified device is already in use.  Wait until it is free, and then try again.", "The specified device is already in use.  Wait until it is free, and then try again."},
    {5, 0, 0, "The specified device handle is invalid.", "The specified device handle is invalid."},
    {6, 0, 0, "There is no driver installed on your system.", "There is no driver installed on your system."},
    {7, 0, 0, "There is not enough memory available for this task.  Quit one or more applications to increase available memory, and then try again.", "There is not enough memory available for this task.  Quit one or more applications to increase available memory, and then try again."},
    {8, 0, 0, "This function is not supported.  Use the Capabilities function to determine which functions and messages the driver supports.", "This function is not supported.  Use the Capabilities function to determine which functions and messages the driver supports."},
    {9, 0, 0, "An error number was specified that is not defined in the system.", "An error number was specified that is not defined in the system."},
    {10, 0, 0, "An invalid flag was passed to a system function.", "An invalid flag was passed to a system function."},
    {11, 0, 0, "An invalid parameter was passed to a system function.", "An invalid parameter was passed to a system function."},
    {12, 0, 0, "Handle being used simultaneously on another thread (eg callback).", "Handle being used simultaneously on another thread (eg callback)."},
    {13, 0, 0, "Specified alias not found in WIN.INI.", "Specified alias not found in WIN.INI."},
    {14, 0, 0, "The registry database is corrupt.", "The registry database is corrupt."},
    {15, 0, 0, "The specified registry key was not found.", "The specified registry key was not found."},
    {16, 0, 0, "The registry could not be opened or could not be read.", "The registry could not be opened or could not be read."},
    {17, 0, 0, "The registry could not be written to.", "The registry could not be written to."},
    {18, 0, 0, "The specified registry key could not be deleted.", "The specified registry key could not be deleted."},
    {19, 0, 0, "The specified registry key value could not be found.", "The specified registry key value could not be found."},
    {20, 0, 0, "The driver did not generate a valid OPEN callback.", "The driver did not generate a valid OPEN callback."},
    {21, 9, 9, NULL, NULL},
    {32, 0, 9, "The specified format is not supported or cannot be translated.  Use the Capabilities function to determine the supported formats.", NULL},
    {33, 0, 9, "Cannot perform this operation while media data is still playing.  Reset the device, or wait until the data is finished playing.", NULL},
    {34, 0, 9, "The wave header was not prepared.  Use the Prepare function to prepare the header, and then try again.", NULL},
    {35, 0, 9, "Cannot open the device without using the WAVE_ALLOWSYNC flag.  Use the flag, and then try again.", NULL},
    {36, 9, 9, NULL, NULL},
    {64, 9, 0, NULL, "The MIDI header was not prepared.  Use the Prepare function to prepare the header, and then try again."},
    {65, 9, 0, NULL, "Cannot perform this operation while media data is still playing.  Reset the device, or wait until the data is finished playing."},
    {66, 9, 0, NULL, "A MIDI map was not found.  There may be a problem with the driver, or the MIDIMAP.CFG file may be corrupt or missing."},
    {67, 9, 0, NULL, "The port is transmitting data to the device.  Wait until the data has been transmitted, and then try again."},
    {68, 9, 0, NULL, "The current MIDI Mapper setup refers to a MIDI device that is not installed on the system.  Use MIDI Mapper to edit the setup."},
    {69, 9, 0, NULL, "The current MIDI setup is damaged.  Copy the original MIDIMAP.CFG file to the Windows SYSTEM directory, and then try again."},
    {70, 9, 0, NULL, "A MIDI call was made which is invalid with the current open mode. Reopen the device with the correct mode."},
    {71, 9, 0, NULL, "Driver condition - do not callback this input event"},
    {72, 9, 9, NULL, NULL},
    {96, 9, 9, NULL, NULL},
    {97, 9, 9, NULL, NULL},
    {98, 9, 9, NULL, NULL},
    {255, 9, 9, NULL, NULL},
    {1000, 9, 9, NULL, NULL},
};

static WCHAR tw_[300];
static char ta_[300];

/// Is `w` exactly `want` (NULL: an untouched zero buffer)?
static int same_w(const WCHAR *w, const char *want) {
    if (!want)
        return w[0] == 0;
    unsigned i = 0;
    for (; want[i]; i++)
        if (w[i] != (WCHAR)(unsigned char)want[i])
            return 0;
    return w[i] == 0;
}

static int same_a(const char *a, const char *want) {
    if (!want)
        return a[0] == 0;
    unsigned i = 0;
    for (; want[i]; i++)
        if (a[i] != want[i])
            return 0;
    return a[i] == 0;
}

static void text(void) {
    begin("text");
    char num[12];
    for (unsigned i = 0; i < sizeof tx_ / sizeof tx_[0]; i++) {
        const struct tx *t = &tx_[i];
        unsigned v = t->code, k = 11;
        num[k] = 0;
        do
            num[--k] = '0' + v % 10;
        while (v /= 10);
        const char *c = num + k;
        fill(tw_, sizeof tw_, 0);
        EQ(J("wave-w", c), waveOutGetErrorTextW(t->code, tw_, MAXERRORLENGTH), t->wave_r);
        EQ(J("wave-w-text", c), same_w(tw_, t->wave), 1);
        fill(ta_, sizeof ta_, 0);
        EQ(J("wave-a", c), waveOutGetErrorTextA(t->code, ta_, MAXERRORLENGTH), t->wave_r);
        EQ(J("wave-a-text", c), same_a(ta_, t->wave), 1);
        fill(tw_, sizeof tw_, 0);
        EQ(J("midi-w", c), midiOutGetErrorTextW(t->code, tw_, MAXERRORLENGTH), t->midi_r);
        EQ(J("midi-w-text", c), same_w(tw_, t->midi), 1);
    }
    fill(tw_, sizeof tw_, 0xcc);
    EQ("size-0", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, tw_, 0), MMSYSERR_NOERROR);
    EQ("size-0-untouched", tw_[0], 0xcccc);
    fill(tw_, sizeof tw_, 0xcc);
    EQ("size-1", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, tw_, 1), MMSYSERR_NOERROR);
    EQ("size-1-empty", tw_[0], 0);
    fill(tw_, sizeof tw_, 0xcc);
    EQ("size-5", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, tw_, 5), MMSYSERR_NOERROR);
    EQ("size-5-text", same_w(tw_, "A de"), 1);
    EQ("null", waveOutGetErrorTextW(MMSYSERR_BADDEVICEID, 0, MAXERRORLENGTH), MMSYSERR_INVALPARAM);
    EQ("midi-null", midiOutGetErrorTextW(MMSYSERR_BADDEVICEID, 0, MAXERRORLENGTH), MMSYSERR_INVALPARAM);
    end();
}

void entry(void) {
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    midi();
    wave();
    text();
    out(failures ? "m9 winmm nodevice: fail\n" : "m9 winmm nodevice: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
