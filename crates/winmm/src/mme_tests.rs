//! `mme` and `text`: the answers without a device, each against the native
//! line it comes from (`m9_winmm_probe` r1, identical in r2 and r3; D510).

use nt_types::abi::{MidiHdr, WaveHdr};

use crate::code::*;
use crate::mme::*;
use crate::text::{ERROR_TEXT_OK, Family, MAXERRORLENGTH, Write, error_text, text};

const BOGUS: u64 = 0x1234_5678;

#[test]
fn no_device_answers_every_id_with_baddeviceid() {
    // r1 `wave-caps-<mapper|0|numdevs|numdevs+1|fffffffe> 2` with no wave
    // device; the MIDI side has no device at all (D499).
    for id in [u64::from(MAPPER), 0, 1, 0xFFFF_FFFE, BOGUS, u64::MAX] {
        assert_eq!(device(id, 0), Err(MMSYSERR_BADDEVICEID), "id {id:#x}");
        assert_eq!(device(id, MIDI_DEVICES), Err(MMSYSERR_BADDEVICEID));
    }
    assert_eq!(MIDI_DEVICES, 0);
}

#[test]
fn with_devices_the_ids_below_the_count_and_the_mapper_name_one() {
    // The device slice's case: the first ID past the count still fails (r1
    // `midi-caps-w-numdevs 2` with one synthesizer).
    assert_eq!(device(0, 2), Ok(Device::Index(0)));
    assert_eq!(device(1, 2), Ok(Device::Index(1)));
    assert_eq!(device(2, 2), Err(MMSYSERR_BADDEVICEID));
    assert_eq!(device(u64::from(MAPPER), 1), Ok(Device::Mapper));
    assert_eq!(device(u64::MAX, 1), Err(MMSYSERR_BADDEVICEID), "only (UINT)-1 is the mapper");
    assert_eq!(device(1 << 32, 1), Err(MMSYSERR_BADDEVICEID));
}

#[test]
fn caps_answers_a_zero_size_then_null_before_the_device() {
    // r1 `midi-caps-w-size0-numdevs 0`, `-null-numdevs 11`,
    // `-size4-numdevs 2`.
    assert_eq!(caps_check(false, 0), Some(MMSYSERR_NOERROR));
    assert_eq!(caps_check(true, 0), Some(MMSYSERR_NOERROR), "the size first, as the pages put it");
    assert_eq!(caps_check(true, 84), Some(MMSYSERR_INVALPARAM));
    assert_eq!(caps_check(false, 4), None, "then the device: 2");
    assert_eq!(caps_check(false, 84), None);
}

#[test]
fn headers_are_read_only_when_valid() {
    let mut read = false;
    assert_eq!(
        header(true, WAVEHDR_SIZE, WAVEHDR_SIZE, || {
            read = true;
            HDR_PREPARED
        }),
        Header::Invalid
    );
    assert!(!read, "a NULL header is never read");
    assert_eq!(header(false, WAVEHDR_SIZE - 1, WAVEHDR_SIZE, || unreachable!()), Header::Invalid);
    assert_eq!(header(false, 0, MIDIHDR_SIZE, || unreachable!()), Header::Invalid);
    assert_eq!(header(false, WAVEHDR_SIZE, WAVEHDR_SIZE, || 0), Header::Unprepared);
    assert_eq!(header(false, MIDIHDR_SIZE, MIDIHDR_SIZE, || 0x1 | 0x4), Header::Unprepared, "DONE, INQUEUE");
    assert_eq!(header(false, 120, MIDIHDR_SIZE, || HDR_PREPARED), Header::Prepared, "a larger size");
    assert_eq!((WAVEHDR_SIZE, MIDIHDR_SIZE), (48, 112));
    let flags = (core::mem::offset_of!(WaveHdr, flags), core::mem::offset_of!(MidiHdr, flags));
    assert_eq!(flags, (24, 24), "the header classification reads dwFlags at 24 in both");
}

#[test]
fn sends_check_the_header_before_the_handle() {
    // r1 `midi-handle-null-long 64`, `wave-handle-bogus-write 34`.
    assert_eq!(send_check(Header::Unprepared, MIDIERR_UNPREPARED), Some(64));
    assert_eq!(send_check(Header::Unprepared, WAVERR_UNPREPARED), Some(34));
    assert_eq!(send_check(Header::Invalid, WAVERR_UNPREPARED), Some(MMSYSERR_INVALPARAM));
    assert_eq!(send_check(Header::Prepared, WAVERR_UNPREPARED), None, "then the handle: 5");
}

#[test]
fn unpreparing_an_unprepared_wave_header_succeeds_before_the_handle() {
    // r1 `wave-handle-null-unprepare 0`, `-bogus-unprepare 0`.
    assert_eq!(wave_unprepare_check(Header::Unprepared), Some(MMSYSERR_NOERROR));
    assert_eq!(wave_unprepare_check(Header::Invalid), Some(MMSYSERR_INVALPARAM));
    assert_eq!(wave_unprepare_check(Header::Prepared), None);
}

#[test]
fn wave_open_refuses_null_pointers_before_the_device() {
    // r1 `wave-open-null-format 11`, `-null-handle 11`, `-query-* 2`.
    assert_eq!(wave_open_check(false, true, 0), Some(MMSYSERR_INVALPARAM));
    assert_eq!(wave_open_check(true, false, 0), Some(MMSYSERR_INVALPARAM));
    assert_eq!(wave_open_check(true, false, WAVE_FORMAT_QUERY), None, "a query needs no handle");
    assert_eq!(wave_open_check(true, true, WAVE_FORMAT_QUERY), Some(MMSYSERR_INVALPARAM));
    // r1 `wave-open-flag-*`: no flag is refused before the device.
    for flags in [0x20, 0x40, 0x8000, 0x6_0000, 0x7_0000, 0x8000_0000] {
        assert_eq!(wave_open_check(false, false, flags), None, "flags {flags:#x}");
        assert_eq!(wave_open_check(true, false, flags | WAVE_FORMAT_QUERY), None);
    }
}

#[test]
fn midi_open_refuses_null_and_a_bad_window_before_the_device() {
    // r1 `midi-open-null-handle 11`, `-bad-window 11`, `-bad-flag 2`.
    assert_eq!(midi_open_check(true, 0, || unreachable!()), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_open_check(false, CALLBACK_WINDOW, || false), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_open_check(false, CALLBACK_WINDOW, || true), None);
    assert_eq!(midi_open_check(false, 0x7_0000, || unreachable!()), None, "an unknown type: the device answers");
    assert_eq!(midi_open_check(false, 0x3_0000, || unreachable!()), None, "a function is not checked");
    assert_eq!(midi_open_check(false, 0, || unreachable!()), None);
    assert!(window_callback(CALLBACK_WINDOW | 0x20));
    assert!(!window_callback(0x5_0000));
}

#[test]
fn midi_stream_open_refuses_its_arguments_before_the_device() {
    // r1 `midi-stream-open-null-id 11`, `-cmidi0 11`, `-cmidi2 11`.
    let never = || unreachable!();
    assert_eq!(midi_stream_open_check(false, true, 1, 0, never), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_stream_open_check(false, false, 0, 0, never), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_stream_open_check(false, false, 2, 0, never), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_stream_open_check(true, false, 1, 0, never), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_stream_open_check(false, false, 1, CALLBACK_WINDOW, || false), Some(MMSYSERR_INVALPARAM));
    assert_eq!(midi_stream_open_check(false, false, 1, 0, never), None, "then the device: 2");
}

#[test]
fn the_texts_are_windows_for_each_family() {
    // r1 `errtext-wave-w-0`, `-2`, `-midi-w-5`, `-wave-w-34`, `-midi-w-64`.
    assert_eq!(text(Family::Wave, 0), Some("The specified command was carried out."));
    assert_eq!(text(Family::Midi, 2), Some("A device ID has been used that is out of range for your system."));
    assert_eq!(text(Family::Midi, 5), Some("The specified device handle is invalid."));
    assert_eq!(
        text(Family::Wave, 34),
        Some("The wave header was not prepared.  Use the Prepare function to prepare the header, and then try again.")
    );
    assert_eq!(
        text(Family::Midi, 64),
        Some("The MIDI header was not prepared.  Use the Prepare function to prepare the header, and then try again.")
    );
    assert_eq!(text(Family::Midi, 71), Some("Driver condition - do not callback this input event"));
    // r1: MMSYSERR 0 to 20 are both families'; 21, WAVERR 36, MIDIERR 72,
    // the timer codes and the other family's have none.
    for code in 0..=20 {
        assert!(text(Family::Wave, code).is_some() && text(Family::Wave, code) == text(Family::Midi, code));
    }
    for code in 32..=35 {
        assert!(text(Family::Wave, code).is_some(), "wave {code}");
        assert_eq!(text(Family::Midi, code), None, "midi {code}");
    }
    for code in 64..=71 {
        assert!(text(Family::Midi, code).is_some(), "midi {code}");
        assert_eq!(text(Family::Wave, code), None, "wave {code}");
    }
    for code in [21, 31, 36, 63, 72, 96, 97, 98, 255, 1000, u32::MAX] {
        assert_eq!(text(Family::Wave, code), None, "wave {code}");
        assert_eq!(text(Family::Midi, code), None, "midi {code}");
    }
    // MIDIERR_STILLPLAYING has WAVERR_STILLPLAYING's text (r1
    // `errtext-midi-w-65`, `errtext-wave-w-33`).
    assert_eq!(text(Family::Midi, 65), text(Family::Wave, 33));
    // Every text is ASCII and shorter than MAXERRORLENGTH (documented).
    for code in 0..=100 {
        for f in [Family::Wave, Family::Midi] {
            if let Some(t) = text(f, code) {
                assert!(t.is_ascii() && t.len() < MAXERRORLENGTH && !t.is_empty(), "{code}");
            }
        }
    }
}

#[test]
fn error_text_answers_size_null_and_code_in_that_order() {
    let two = text(Family::Wave, 2).unwrap();
    assert_eq!(error_text(Family::Wave, 2, false, 256), Ok(Write::Text { text: two, units: two.len() }));
    // r1 `errtext-size-0 0 untouched`, `-size-1 0` empty, `-size-5 0 A de`.
    assert_eq!(error_text(Family::Wave, 2, false, 0), Ok(Write::Nothing));
    assert_eq!(error_text(Family::Wave, 2, false, 1), Ok(Write::Text { text: two, units: 0 }));
    assert_eq!(error_text(Family::Wave, 2, false, 5), Ok(Write::Text { text: two, units: 4 }));
    assert_eq!(&two[..4], "A de");
    let exact = two.len() as u32 + 1;
    assert_eq!(error_text(Family::Wave, 2, false, exact), Ok(Write::Text { text: two, units: two.len() }));
    assert_eq!(error_text(Family::Wave, 2, false, exact - 1), Ok(Write::Text { text: two, units: two.len() - 1 }));
    // r1 `errtext-null 11`, `errtext-midi-null 11`.
    assert_eq!(error_text(Family::Wave, 2, true, 256), Err(MMSYSERR_INVALPARAM));
    assert_eq!(error_text(Family::Midi, 2, true, 256), Err(MMSYSERR_INVALPARAM));
    assert_eq!(error_text(Family::Wave, 2, true, 0), Ok(Write::Nothing), "documented: size 0 copies nothing");
    // r1 `errtext-wave-w-21 9`, `-midi-w-32 9`.
    assert_eq!(error_text(Family::Wave, 21, false, 256), Err(MMSYSERR_BADERRNUM));
    assert_eq!(error_text(Family::Midi, 32, false, 256), Err(MMSYSERR_BADERRNUM));
    assert_eq!(error_text(Family::Midi, 32, true, 256), Err(MMSYSERR_INVALPARAM));
    assert_eq!(error_text(Family::Wave, u32::MAX, false, u32::MAX), Err(MMSYSERR_BADERRNUM));
    assert_eq!(ERROR_TEXT_OK, MMSYSERR_NOERROR);
}
