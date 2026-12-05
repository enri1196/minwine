//! `sound`: PlaySound's flags, sources, aliases, the RIFF/WAVE parser with
//! hostile images, and the one-sound slot (D518 and D520; native lines from
//! `m9_winmm_probe` r1 to r5).

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::code::{MMSYSERR_INVALPARAM, WAVERR_BADFORMAT};
use crate::sound::*;
use crate::wave::{Refusal, WAVE_FORMAT_ADPCM, WAVE_FORMAT_EXTENSIBLE, WAVE_FORMAT_IEEE_FLOAT, WAVE_FORMAT_PCM};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// ------------------------------------------------------------ images

fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut c = Vec::new();
    c.extend_from_slice(tag);
    c.extend_from_slice(&(body.len() as u32).to_le_bytes());
    c.extend_from_slice(body);
    if body.len() % 2 == 1 {
        c.push(0);
    }
    c
}

fn fmt_body(tag: u16, ch: u16, rate: u32, bits: u16) -> Vec<u8> {
    let align = ch * (bits / 8);
    let mut b = Vec::new();
    b.extend_from_slice(&tag.to_le_bytes());
    b.extend_from_slice(&ch.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    b
}

fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = chunks.concat();
    let mut r = Vec::new();
    r.extend_from_slice(b"RIFF");
    r.extend_from_slice(&(body.len() as u32 + 4).to_le_bytes());
    r.extend_from_slice(b"WAVE");
    r.extend_from_slice(&body);
    r
}

/// The probe's image: 22050 Hz mono 16-bit, 4410 bytes of data (r1 to r4
/// `ps-mem-sync`).
fn probe_wav() -> Vec<u8> {
    riff(&[chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 1, 22050, 16)), chunk(b"data", &[0u8; 4410])])
}

// ------------------------------------------------------------ sources and flags

#[test]
fn null_stops_whatever_the_flags() {
    // r4 `ps-null 1 0`, `ps-purge 1 0`, `ps-snd-null 1 0`.
    for f in [0, SND_PURGE, SND_ASYNC | SND_LOOP, SND_MEMORY, SND_ALIAS_ID, SND_RESOURCE] {
        assert_eq!(source(true, f), Source::Stop, "{f:#x}");
    }
}

#[test]
fn sources_in_order() {
    assert_eq!(source(false, SND_ALIAS_ID), Source::AliasId);
    // SND_RING alone is not SND_ALIAS_ID; SND_ALIAS with it is.
    assert_eq!(source(false, SND_RING), Source::Search);
    assert_eq!(source(false, SND_RESOURCE), Source::Resource);
    assert_eq!(source(false, SND_MEMORY), Source::Memory);
    assert_eq!(source(false, SND_RESOURCE & !SND_MEMORY), Source::Search, "half of SND_RESOURCE");
    // D520: r5 `ps-alias-and-file-existing 1 0`: the alias, then the file.
    assert_eq!(source(false, SND_ALIAS | SND_FILENAME), Source::Search);
    assert_eq!(source(false, SND_FILENAME), Source::File);
    assert_eq!(source(false, SND_SYNC | SND_NODEFAULT), Source::Search);
    // sndPlaySound with SND_ALIAS_ID (r1 to r4 `ps-snd-bad-flag 0 1814`).
    assert_eq!(source(false, SND_NODEFAULT | SND_ALIAS_ID), Source::AliasId);
}

#[test]
fn the_a_forms_convert_only_strings() {
    assert!(passes_through(SND_MEMORY, 0x1234_5678));
    assert!(passes_through(SND_ALIAS_ID, 0x2A53));
    assert!(passes_through(SND_RESOURCE, 101));
    assert!(!passes_through(SND_RESOURCE, 0x1_0000));
    assert!(!passes_through(SND_FILENAME, 0x1_0000));
    assert!(!passes_through(0, 0x1_0000));
    assert!(passes_through(0, 0));
}

#[test]
fn plans() {
    let p = plan(SND_ASYNC | SND_LOOP | SND_NOSTOP | SND_NODEFAULT | SND_APPLICATION | SND_SYSTEM);
    assert_eq!(
        p,
        Plan { asynchronous: true, looped: true, nostop: true, nodefault: true, application: true, system: true }
    );
    // SND_LOOP needs SND_ASYNC: once, synchronously (to check).
    let p = plan(SND_LOOP);
    assert!(!p.asynchronous && !p.looped);
    // Ignored bits.
    assert_eq!(plan(SND_PURGE | SND_NOWAIT | SND_SENTRY | SND_RING | 0x8000_0000), plan(0));
}

#[test]
fn alias_ids() {
    // SND_ALIAS_SYSTEMASTERISK is sndAlias('S', '*') = 0x2A53 (r4
    // `ps-alias-id-asterisk`).
    assert_eq!(snd_alias(b'S', b'*'), 0x2A53);
    assert_eq!(alias_of_id(0x2A53), Some("SystemAsterisk"));
    assert_eq!(alias_of_id(snd_alias(b'S', b'D')), Some("SystemDefault"));
    assert_eq!(alias_of_id(snd_alias(b'S', b'!')), Some("SystemExclamation"));
    for bad in [0, 0x53, 0x2A54, 0x1_2A53, u64::MAX, 0x7FF6_1234_5678] {
        assert_eq!(alias_of_id(bad), None, "{bad:#x}");
    }
}

#[test]
fn alias_keys() {
    let mut out = [0xFFFFu16; 128];
    let n = alias_key(&w(".Default"), &w("SystemAsterisk"), &mut out).unwrap();
    let want = w("AppEvents\\Schemes\\Apps\\.Default\\SystemAsterisk\\.Current");
    assert_eq!(&out[..n], &want[..]);
    assert_eq!(out[n], 0);
    // Exactly fitting, one short.
    let mut exact = vec![0u16; want.len() + 1];
    assert_eq!(alias_key(&w(".Default"), &w("SystemAsterisk"), &mut exact), Some(want.len()));
    let mut short = vec![0u16; want.len()];
    assert_eq!(alias_key(&w(".Default"), &w("SystemAsterisk"), &mut short), None);
    // Empty parts, backslashes and NULs inside are refused.
    for (app, alias) in [("", "x"), (".Default", ""), ("a\\b", "x"), (".Default", "..\\x")] {
        assert_eq!(alias_key(&w(app), &w(alias), &mut out), None, "{app} {alias}");
    }
    assert_eq!(alias_key(&w("app"), &[u16::from(b'a'), 0, u16::from(b'b')], &mut out), None);
    // A huge alias does not fit.
    let long = vec![u16::from(b'a'); 1000];
    assert_eq!(alias_key(&w(".Default"), &long, &mut out), None);
}

#[test]
fn application_names() {
    assert_eq!(app_name(&w("C:\\games\\doom\\chocolate-doom.exe")), &w("chocolate-doom")[..]);
    assert_eq!(app_name(&w("m9_playsound.exe")), &w("m9_playsound")[..]);
    assert_eq!(app_name(&w("C:\\a.b\\noext")), &w("noext")[..]);
    assert_eq!(app_name(&w("C:/x/two.dots.exe")), &w("two.dots")[..]);
    assert_eq!(app_name(&w("C:\\x\\.hidden")), &w(".hidden")[..]);
    assert_eq!(app_name(&[]), &[] as &[u16]);
}

// ------------------------------------------------------------ the parser

#[test]
fn the_probe_image_parses() {
    let b = probe_wav();
    let v = parse(&b).unwrap();
    assert_eq!((v.format.channels, v.format.rate, v.format.bits, v.format.float), (1, 22050, 16, false));
    assert_eq!((v.data, v.len), (44, 4410));
    assert_eq!(image_len(&b), Some(b.len() as u64));
}

#[test]
fn junk_and_other_forms_are_not_wave() {
    // r1 to r4 `ps-mem-junk 0 0`: 64 bytes of 'J'.
    assert_eq!(parse(&[b'J'; 64]), Err(Bad::NotWave));
    assert_eq!(image_len(&[b'J'; 64]), None);
    let mut avi = probe_wav();
    avi[8..12].copy_from_slice(b"AVI ");
    assert_eq!(parse(&avi), Err(Bad::NotWave));
    let mut rifx = probe_wav();
    rifx[..4].copy_from_slice(b"RIFX");
    assert_eq!(parse(&rifx), Err(Bad::NotWave));
    for n in 0..12 {
        assert_eq!(parse(&probe_wav()[..n]), Err(Bad::NotWave), "{n} bytes");
        assert_eq!(image_len(&probe_wav()[..n]), None);
    }
}

#[test]
fn every_truncation_of_a_valid_image_is_refused_or_short() {
    let b = probe_wav();
    for n in 12..b.len() {
        let r = parse(&b[..n]);
        assert!(r.is_err(), "{n} bytes parsed: {r:?}");
    }
    assert!(parse(&b).is_ok());
}

#[test]
fn chunks_in_any_order_padding_and_list() {
    let fmt = chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 2, 44100, 16));
    let data = chunk(b"data", &[0u8; 400]);
    let list = chunk(b"LIST", b"INFOISFT\x05\0\0\0abcd\0\0");
    let odd = chunk(b"junk", &[1, 2, 3]);
    // A data chunk before the fmt chunk is not found (D520: r5
    // `ps-mem-list-order 0 0`, this image).
    let b = riff(&[list.clone(), data.clone(), odd.clone(), fmt.clone()]);
    assert_eq!(parse(&b), Err(Bad::NoData));
    assert_eq!(parse_memory(&b), Err(Bad::NoData));
    // LIST and other chunks before and between them are skipped (D523: r6
    // `ps-mem-list-first 1 0`).
    let b = riff(&[list.clone(), fmt.clone(), odd.clone(), data.clone()]);
    let v = parse(&b).unwrap();
    assert_eq!(v.len, 400);
    assert_eq!(v.data as usize, 12 + list.len() + fmt.len() + odd.len() + 8);
    assert_eq!(v.format.channels, 2);
    // The data after fmt counts, an earlier one does not.
    let early = chunk(b"data", &[0u8; 6]);
    assert_eq!(parse(&riff(&[early, fmt.clone(), data.clone()])).unwrap().len, 400);
    // The first fmt and data count.
    let fmt2 = chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 1, 8000, 8));
    let data2 = chunk(b"data", &[0u8; 10]);
    let v = parse(&riff(&[fmt.clone(), odd, data.clone(), fmt2, data2])).unwrap();
    assert_eq!((v.format.rate, v.len), (44100, 400));
    // Missing chunks.
    assert_eq!(parse(&riff(core::slice::from_ref(&data))), Err(Bad::NoFormat));
    assert_eq!(parse(&riff(core::slice::from_ref(&fmt))), Err(Bad::NoData));
    assert_eq!(parse(&riff(&[])), Err(Bad::NoFormat));
    // Empty data plays nothing.
    assert_eq!(parse(&riff(&[fmt, chunk(b"data", &[])])).unwrap().len, 0);
}

#[test]
fn chunks_past_the_end() {
    let fmt = chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 2, 44100, 16));
    // A data chunk whose size runs past the RIFF size: in a file
    // truncated (r5 `ps-file-cut 0 0`); in memory it keeps its own size,
    // which the DLL reads past the image (D523: r5 `ps-mem-data-past-riff 1
    // 0`, this image; r6's 40,000 bytes past faulted in the call).
    let mut b = riff(&[fmt.clone(), chunk(b"data", &[0u8; 400])]);
    let at = b.len() - 400 - 4;
    b[at..at + 4].copy_from_slice(&401u32.to_le_bytes());
    assert_eq!(parse(&b), Err(Bad::Truncated));
    let v = parse_memory(&b).unwrap();
    assert_eq!((v.data as usize, v.len), (at + 4, 401));
    let mut far = b.clone();
    far[at..at + 4].copy_from_slice(&40_400u32.to_le_bytes());
    assert_eq!(parse_memory(&far).unwrap().len, 40_400, "r6 `mem-data-far-past-riff`");
    // The RIFF size shorter than the bytes: the walk stops there, the data
    // chunk keeps its size in memory.
    let mut b = riff(&[fmt.clone(), chunk(b"data", &[0u8; 400])]);
    let riff_size = (b.len() - 8 - 100) as u32;
    b[4..8].copy_from_slice(&riff_size.to_le_bytes());
    assert_eq!(parse(&b), Err(Bad::Truncated));
    assert_eq!(parse_memory(&b).unwrap().len, 400, "not clipped at the RIFF size");
    // A data chunk claiming u32::MAX bytes in memory: its size, never read
    // here (the parser reads only the chunk headers and the fmt body).
    let mut b = riff(&[fmt.clone(), chunk(b"data", &[0u8; 8])]);
    let at = b.len() - 8 - 4;
    b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse_memory(&b).unwrap().len, u32::MAX);
    // A fmt chunk past the end stays refused in memory too.
    let mut b = riff(core::slice::from_ref(&fmt));
    b[16..20].copy_from_slice(&40u32.to_le_bytes());
    assert_eq!(parse_memory(&b), Err(Bad::Truncated));
    // The RIFF size past the bytes: the bytes bound the walk.
    let mut b = riff(&[fmt.clone(), chunk(b"data", &[0u8; 400])]);
    b[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse(&b).unwrap().len, 400);
    // A huge chunk after both: never reached.
    let mut tail = riff(&[fmt.clone(), chunk(b"data", &[0u8; 4])]);
    tail.extend_from_slice(b"huge\xff\xff\xff\xff");
    assert!(parse(&tail).is_ok());
    // A huge unknown chunk before them ends the walk.
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF\0\0\0\0WAVEhuge\xff\xff\xff\xff");
    b.extend_from_slice(&fmt);
    let n = (b.len() - 8) as u32;
    b[4..8].copy_from_slice(&n.to_le_bytes());
    assert_eq!(parse(&b), Err(Bad::NoFormat));
    // A fmt chunk claiming u32::MAX bytes.
    let mut b = riff(&[fmt]);
    b[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse(&b), Err(Bad::Truncated));
}

#[test]
fn many_tiny_chunks_end() {
    let mut chunks: Vec<Vec<u8>> = (0..10_000).map(|_| chunk(b"pad ", &[])).collect();
    chunks.push(chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 1, 8000, 8)));
    chunks.push(chunk(b"data", &[0x80; 8]));
    assert_eq!(parse(&riff(&chunks)).unwrap().len, 8);
}

#[test]
fn formats_as_waveout_reads_them() {
    let data = chunk(b"data", &[0u8; 64]);
    let with = |body: Vec<u8>| parse(&riff(&[chunk(b"fmt ", &body), data.clone()]));
    // A short fmt chunk.
    assert_eq!(with(fmt_body(WAVE_FORMAT_PCM, 1, 8000, 8)[..14].to_vec()), Err(Bad::NoFormat));
    // A 16-byte float chunk (cbSize absent: 0) is float.
    let v = with(fmt_body(WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32)).unwrap();
    assert!(v.format.float);
    // An 18-byte PCM chunk with cbSize: PCM reads 16.
    let mut b = fmt_body(WAVE_FORMAT_PCM, 2, 44100, 16);
    b.extend_from_slice(&7u16.to_le_bytes());
    assert!(with(b).is_ok());
    // Bad PCM: 12 bits, 3 channels, a wrong block align, rate 0.
    assert_eq!(with(fmt_body(WAVE_FORMAT_PCM, 1, 8000, 12)), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
    assert_eq!(with(fmt_body(WAVE_FORMAT_PCM, 3, 8000, 16)), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
    let mut b = fmt_body(WAVE_FORMAT_PCM, 2, 8000, 16);
    b[12] = 3;
    assert_eq!(with(b), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
    assert_eq!(with(fmt_body(WAVE_FORMAT_PCM, 2, 0, 16)), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
    // Compressed: the ACM refusal, logged by the DLL.
    let mut b = fmt_body(WAVE_FORMAT_ADPCM, 1, 22050, 4);
    b[12..14].copy_from_slice(&256u16.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    assert_eq!(with(b), Err(Bad::Format(Refusal::Acm)));
    // Beyond the audio service: 999 Hz.
    assert_eq!(with(fmt_body(WAVE_FORMAT_PCM, 1, 999, 16)), Err(Bad::Format(Refusal::Beyond)));
    // An unknown tag.
    assert_eq!(with(fmt_body(0x1234, 1, 8000, 8)), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
}

#[test]
fn extensible_needs_its_40_bytes() {
    let data = chunk(b"data", &[0u8; 64]);
    let mut b = fmt_body(WAVE_FORMAT_EXTENSIBLE, 2, 48000, 16);
    b.extend_from_slice(&22u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&[1, 0, 0, 0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    assert_eq!(b.len(), 40);
    let v = parse(&riff(&[chunk(b"fmt ", &b), data.clone()])).unwrap();
    assert_eq!(v.format.mask, Some(3));
    // Cut to 30 bytes: refused (WAVE_MAPPER's answer).
    assert_eq!(
        parse(&riff(&[chunk(b"fmt ", &b[..30]), data.clone()])),
        Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT)))
    );
    // cbSize under 22.
    let mut c = b.clone();
    c[16..18].copy_from_slice(&10u16.to_le_bytes());
    assert_eq!(parse(&riff(&[chunk(b"fmt ", &c), data])), Err(Bad::Format(Refusal::Windows(WAVERR_BADFORMAT))));
    // INVALPARAM only for a numbered device: never here.
    assert_ne!(WAVERR_BADFORMAT, MMSYSERR_INVALPARAM);
}

#[test]
fn hostile_sizes_never_panic() {
    // Every 4-byte value at every size field of a small image.
    let base = probe_wav();
    for at in [4usize, 16, 40] {
        for v in [0u32, 1, 2, 7, 8, 15, 16, 17, 40, 4409, 4410, 4411, 0x7FFF_FFFF, 0xFFFF_FFF7, u32::MAX] {
            let mut b = base.clone();
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            let _ = parse(&b);
            for n in [0, 11, 12, 20, 36, 43, 44, 100] {
                let _ = parse(&b[..n.min(b.len())]);
            }
        }
    }
    // Pseudo-random bytes after a RIFF/WAVE header.
    let mut x = 0x1234_5678u32;
    for _ in 0..2000 {
        let mut b = vec![0u8; 12 + (x as usize % 200)];
        b[..12].copy_from_slice(b"RIFF\xff\xff\xff\xffWAVE");
        for v in b[12..].iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *v = if x.is_multiple_of(5) { b"fmt data"[x as usize % 8] } else { x as u8 };
        }
        let _ = parse(&b);
    }
}

// ------------------------------------------------------------ the slot

#[test]
fn the_slot_plays_one_sound_at_a_time() {
    let mut s = Slot::new();
    assert!(!s.playing());
    assert!(!s.stop(), "nothing to stop (r4 `ps-null 1 0`)");
    let Admit::Claimed(a) = s.admit(false, false, false) else { panic!() };
    assert!(s.playing());
    // SND_NOSTOP while it plays: FALSE (r4 `ps-mem-nostop-while-looping 0
    // 0`).
    assert_eq!(s.admit(true, false, false), Admit::Busy);
    assert!(!s.stop_asked(a), "a NOSTOP call does not stop it");
    // Another sound asks it to stop and waits.
    assert_eq!(s.admit(false, false, false), Admit::Wait);
    assert!(s.stop_asked(a));
    assert_eq!(s.admit(false, true, false), Admit::Wait);
    s.finish(a);
    assert!(!s.playing());
    let Admit::Claimed(b) = s.admit(true, false, false) else { panic!() };
    assert_ne!(a, b);
    assert!(!s.stop_asked(b), "a new claim starts unasked");
    // A stale finish changes nothing.
    s.finish(a);
    assert!(s.playing());
    assert!(s.stop());
    assert!(s.stop_asked(b));
    s.finish(b);
    assert!(!s.playing() && !s.stop_asked(b));
}

#[test]
fn generations_wrap() {
    let mut s = Slot::new();
    let mut last = 0;
    for _ in 0..5 {
        let Admit::Claimed(g) = s.admit(false, false, false) else { panic!() };
        assert_ne!(g, last);
        last = g;
        s.finish(g);
    }
}

#[test]
fn a_stop_waits_for_a_synchronous_sound() {
    // D520: r5 `ps-sync-stopped stopped 1 2063.3`: a 2 s synchronous sound
    // on another thread played to its end after PlaySound(NULL); D523: r6's
    // m9_playsound `stop-other-thread returned at once got 0`: the stop
    // waited for it.
    let mut s = Slot::new();
    let Admit::Claimed(a) = s.admit(false, true, false) else { panic!() };
    assert!(s.synchronous_playing());
    let before = s.stops();
    assert!(s.stop(), "wait for the synchronous sound");
    assert_ne!(s.stops(), before, "a stop is counted");
    assert!(!s.stop_asked(a) && !s.asked(), "it is not asked to stop");
    assert!(s.playing());
    // A new sound does not ask it either and waits (D523: r6
    // `ps-sync-then-async-thread 1 2059.6`).
    assert_eq!(s.admit(false, false, false), Admit::Wait);
    assert_eq!(s.admit(false, true, false), Admit::Wait);
    assert!(!s.stop_asked(a));
    // SND_NOSTOP still yields.
    assert_eq!(s.admit(true, false, false), Admit::Busy);
    s.finish(a);
    assert!(!s.synchronous_playing());
    let Admit::Claimed(b) = s.admit(false, false, false) else { panic!() };
    assert!(!s.synchronous_playing());
    assert!(s.stop(), "an asynchronous one is asked");
    assert!(s.stop_asked(b) && s.asked());
}

#[test]
fn the_not_found_code_follows_the_last_sound() {
    // D520, D523 (r6's `ps-r6-*` lines): for a synchronous call 3 after a
    // sound from memory until a stop, else 2; for an asynchronous call 2.
    let mut s = Slot::new();
    assert_eq!(s.not_found(false), ERROR_FILE_NOT_FOUND, "no sound yet");
    let Admit::Claimed(a) = s.admit(false, true, true) else { panic!() };
    assert_eq!(s.not_found(false), ERROR_PATH_NOT_FOUND, "while it plays");
    assert_eq!(s.not_found(true), ERROR_FILE_NOT_FOUND, "asynchronously");
    // D525: an asynchronous name not found leaves the memory sound (r7
    // `ps-r7-missing-async 1 2`, then `ps-r7-missing-after-async-missing 0
    // 3`).
    assert_eq!(s.not_found(false), ERROR_PATH_NOT_FOUND, "after an asynchronous name not found");
    s.finish(a);
    assert_eq!(s.not_found(false), ERROR_PATH_NOT_FOUND, "after it ended");
    assert_eq!(s.admit(true, false, false), Admit::Claimed(a.wrapping_add(1)));
    assert_eq!(s.not_found(false), ERROR_FILE_NOT_FOUND, "a file or alias sound");
    s.finish(a.wrapping_add(1));
    let Admit::Claimed(c) = s.admit(false, false, true) else { panic!() };
    assert_eq!(s.admit(true, false, false), Admit::Busy);
    assert_eq!(s.not_found(false), ERROR_PATH_NOT_FOUND, "a refused call changes nothing");
    s.stop();
    assert_eq!(s.not_found(false), ERROR_FILE_NOT_FOUND, "a stop (NULL, a refused image) forgets it");
    s.finish(c);
}

#[test]
fn alias_with_filename_is_a_search() {
    // D520: r5 `ps-alias-and-file-existing 1 0`.
    assert_eq!(source(false, SND_ALIAS | SND_FILENAME), Source::Search);
    assert_eq!(source(false, SND_ALIAS), Source::Alias);
    assert_eq!(source(false, SND_FILENAME), Source::File);
    assert_eq!(source(false, SND_ALIAS | SND_FILENAME | SND_MEMORY), Source::Memory);
}

/// An image that records the byte ranges the parser reads.
struct Watched<'a> {
    bytes: &'a [u8],
    reads: core::cell::RefCell<Vec<(u64, usize)>>,
}

impl Image for Watched<'_> {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read(&self, at: u64, out: &mut [u8]) {
        self.reads.borrow_mut().push((at, out.len()));
        self.bytes.read(at, out);
    }
}

#[test]
fn an_image_in_place_is_read_only_at_its_headers_and_fmt_body() {
    // A SND_MEMORY or resource image is walked in place (no copy of
    // megabytes): the RIFF header, each chunk header up to the data's, then
    // the fmt body's 16 bytes; the 4,000 data bytes and the skipped LIST's
    // body never.
    let fmt = chunk(b"fmt ", &fmt_body(WAVE_FORMAT_PCM, 2, 44100, 16));
    let list = chunk(b"LIST", &[7u8; 30]);
    let b = riff(&[list, fmt, chunk(b"data", &[0u8; 4000])]);
    let img = Watched { bytes: &b, reads: core::cell::RefCell::new(Vec::new()) };
    assert_eq!(parse_memory_in(&img), parse_memory(&b));
    assert_eq!(img.reads.into_inner(), vec![(0, 12), (12, 8), (50, 8), (74, 8), (58, 16)]);
}
