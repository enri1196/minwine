//! The bootstrap codec and transport (D271): round trips, truncated and
//! malformed metadata, descriptor batches and rollback. The cross-process
//! tests are `tests/bootstrap.rs`.

use std::os::fd::{AsFd, AsRawFd};

use super::*;

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn path(c: &[&str]) -> NtPath {
    NtPath::File { root: Root::C, components: c.iter().map(|s| s.to_string()).collect(), trailing_separator: false }
}

/// A bootstrap with every section and every record kind, and strings that
/// are not valid UTF-16 or UTF-8.
fn sample(fd_count: u32) -> Bootstrap {
    assert!(fd_count >= 6);
    let mut env = units("A=1");
    env.push(0);
    env.extend([0xD800, b'=' as u16, 0xDFFF]); // unpaired surrogates survive
    env.extend([0, 0]);
    Bootstrap {
        process_id: 40,
        thread_id: 44,
        parent_process_id: 8,
        member: 1,
        creation_flags: 0x0000_0010,
        thread_flags: 1,
        console_flags: 1,
        show_window: Some(7),
        image: units(r"C:\app\child.exe"),
        command_line: [units("child.exe \"a b\" "), vec![0xD83D], units("x\0y")].concat(),
        environment: env,
        current_directory: units(r"C:\app\"),
        prefix: Prefix { drive_c: Some(b"/tmp/p\xff/drive_c".to_vec()), system32: None, work: Some(b"/w".to_vec()) },
        std_handles: [StdSource::Null, StdSource::Value(24), StdSource::Host],
        family_fd: 1,
        family_version: nt_layer::family::VERSION,
        handles: vec![
            HandleRecord {
                value: 16,
                access: 0x0012_019F,
                inherit: true,
                protect: false,
                object: Inherited::File {
                    fd: 2,
                    opened_access: 0x0012_019F,
                    share_access: 7,
                    mode: 0x20,
                    directory: false,
                    asynchronous: false,
                    path: path(&["app", "f.txt"]),
                    host: Some((3, b"f.txt".to_vec())),
                    event: None,
                },
            },
            HandleRecord {
                value: 20,
                access: 0x0012_019F,
                inherit: true,
                protect: true,
                object: Inherited::File {
                    fd: 2,
                    opened_access: 0x0012_019F,
                    share_access: 7,
                    mode: 0x20,
                    directory: false,
                    asynchronous: false,
                    path: path(&["app", "f.txt"]),
                    host: Some((3, b"f.txt".to_vec())),
                    event: None,
                },
            },
            HandleRecord {
                value: 24,
                access: 0x0012_019F,
                inherit: true,
                protect: false,
                object: Inherited::File {
                    fd: 4,
                    opened_access: 0x0012_019F,
                    share_access: 3,
                    mode: 0,
                    directory: false,
                    asynchronous: true,
                    path: NtPath::File { root: Root::Z, components: vec!["tmp".into()], trailing_separator: true },
                    host: None,
                    event: Some(ObjId { slot: 3, generation: 9 }),
                },
            },
            HandleRecord {
                value: 28,
                access: 0x0012_0089,
                inherit: true,
                protect: false,
                object: Inherited::NullDevice { file: 7 },
            },
            HandleRecord {
                value: 32,
                access: 0x0012_0116,
                inherit: true,
                protect: false,
                object: Inherited::StdStream(StdStream::Stderr),
            },
            HandleRecord {
                value: 36,
                access: 0x001F_0003,
                inherit: true,
                protect: false,
                object: Inherited::Sync {
                    kind: SyncKind::Event,
                    id: ObjId { slot: 1, generation: 2 },
                    name: Some(units(r"\BaseNamedObjects\e")),
                },
            },
            HandleRecord {
                value: 40,
                access: 0x001F_0001,
                inherit: true,
                protect: false,
                object: Inherited::Sync { kind: SyncKind::Mutant, id: ObjId { slot: 2, generation: 0 }, name: None },
            },
            HandleRecord {
                value: 44,
                access: 0x001F_0003,
                inherit: true,
                protect: false,
                object: Inherited::Sync { kind: SyncKind::Semaphore, id: ObjId { slot: 4, generation: 1 }, name: None },
            },
            HandleRecord {
                value: 48,
                access: 0x000F_001F,
                inherit: true,
                protect: false,
                object: Inherited::Section {
                    fd: 5,
                    size: 0x1_0000_0000,
                    protection: 4,
                    file: false,
                    name: Some(units(r"\BaseNamedObjects\s")),
                },
            },
            HandleRecord {
                value: 52,
                access: 0x001F_0003,
                inherit: true,
                protect: false,
                object: Inherited::Sync {
                    kind: SyncKind::Timer,
                    id: ObjId { slot: 7, generation: 3 },
                    name: Some(units(r"\BaseNamedObjects\t")),
                },
            },
            HandleRecord {
                value: 56,
                access: 0x001F_0003,
                inherit: true,
                protect: true,
                object: Inherited::Port { id: ObjId { slot: 8, generation: 1 }, name: None },
            },
            // `\Device\CNG` (D575): its synchronous options cross.
            HandleRecord {
                value: 0x400,
                access: 0x0010_0001,
                inherit: true,
                protect: false,
                object: Inherited::CngDevice { file: 9, mode: 0x20 },
            },
            // A token and an object directory (D1301), as nt-layer's bytes.
            HandleRecord {
                value: 0x3F8,
                access: 8,
                inherit: true,
                protect: false,
                object: Inherited::Packed {
                    object: 1,
                    kind: nt_layer::inherit::kind::TOKEN,
                    id: None,
                    fds: vec![],
                    data: vec![1, 2, 3],
                },
            },
            HandleRecord {
                value: 0x3FC,
                access: 0xF_000F,
                inherit: true,
                protect: false,
                object: Inherited::Packed {
                    object: 2,
                    kind: nt_layer::inherit::kind::DIRECTORY,
                    id: Some(ObjId { slot: 5, generation: 6 }),
                    fds: vec![],
                    data: vec![],
                },
            },
        ],
        console: None,
        runtime_data: None,
        host: Default::default(),
        debugger: None,
    }
}

/// The runtime data a UCRT parent passes (D675 item 8): a count of 64, 64
/// flag bytes, 64 unaligned handles.
fn ucrt_table() -> Vec<u8> {
    let mut d = 64u32.to_le_bytes().to_vec();
    d.extend((0..64).map(|i: u8| if i < 3 { 0x81 } else { 0 }));
    for i in 0..64u64 {
        d.extend((if i < 3 { 0x40 + 4 * i } else { u64::MAX }).to_le_bytes());
    }
    assert_eq!(d.len(), 580);
    d
}

#[test]
fn a_runtime_data_section_round_trips_and_is_checked() {
    // D674 item 7: the optional section 11 with lpReserved2's bytes, of any
    // length from 1 to 65,535, after the console's.
    for data in [ucrt_table(), vec![0xA5], vec![0xFF; MAX_RUNTIME_DATA], (0..37).collect()] {
        let mut b = sample(6);
        b.runtime_data = Some(data);
        let bytes = encode(&b);
        assert!(bytes.len().is_multiple_of(8));
        assert_eq!(decode(&bytes, 6).unwrap(), b);
        let secs = sections(&bytes);
        assert_eq!(secs.len(), 10);
        assert_eq!(secs.last().unwrap().1, tag::RUNTIME_DATA);
    }
    let mut b = sample(8);
    b.console = Some(ConsoleSource { record_fd: 6, tty_fd: Some(7), group: 0, fresh: false });
    b.runtime_data = Some(ucrt_table());
    for value in [0x404u64, 0x408] {
        b.handles.push(HandleRecord {
            value,
            access: 0x0012_019F,
            inherit: true,
            protect: false,
            object: Inherited::Console { output: value == 0x408, screen: 0 },
        });
    }
    let bytes = encode(&b);
    assert_eq!(decode(&bytes, 8).unwrap(), b);
    let t: Vec<u16> = sections(&bytes).iter().map(|s| s.1).collect();
    assert_eq!(t[9..], [tag::CONSOLE, tag::RUNTIME_DATA]);

    let mut b = sample(6);
    b.runtime_data = Some(ucrt_table());
    let good = encode(&b);
    let (sec, _) = *sections(&good).last().unwrap();
    let patch = |at: usize, v: &[u8]| {
        let mut m = good.clone();
        m[at..at + v.len()].copy_from_slice(v);
        decode(&m, 6)
    };
    // The count must be the payload's: 0, one short, one over, too long.
    assert_eq!(malformed(patch(sec + 8, &0u32.to_le_bytes())), "bad runtime data length");
    assert_eq!(malformed(patch(sec + 8, &579u32.to_le_bytes())), "trailing bytes in a section");
    assert_eq!(malformed(patch(sec + 8, &581u32.to_le_bytes())), "truncated field");
    assert_eq!(malformed(patch(sec + 8, &65_536u32.to_le_bytes())), "bad runtime data length");
    // Its tag stays its own: the family's tag on it is a repeated section.
    assert_eq!(malformed(patch(sec, &tag::FAMILY.to_le_bytes())), "repeated section");
    // A second runtime data section.
    let mut twice = good.clone();
    twice.extend_from_slice(&good[sec..]);
    let len = twice.len() as u64;
    twice[16..24].copy_from_slice(&len.to_le_bytes());
    twice[24..28].copy_from_slice(&11u32.to_le_bytes());
    assert_eq!(malformed(decode(&twice, 6)), "repeated section");
    // Without its critical flag.
    assert_eq!(malformed(patch(sec + 2, &0u16.to_le_bytes())), "a known section without its critical flag");
    // Every truncation, and no single-byte corruption panics.
    for n in 0..good.len() {
        assert!(decode(&good[..n], 6).is_err(), "a prefix of {n} bytes");
    }
    for i in 0..good.len() {
        for x in [0x01u8, 0x80, 0xFF] {
            let mut m = good.clone();
            m[i] ^= x;
            if let Ok(d) = decode(&m, 6) {
                assert_ne!(d, b, "byte {i} ^ {x:#x} decoded to the original");
            }
        }
    }
}

#[test]
fn a_debug_section_round_trips_and_is_checked() {
    // D1326: the optional section 13, after every other one.
    let mut b = sample(6);
    b.runtime_data = Some(vec![1]);
    b.debugger = Some(DebuggerPlace { pid: 8, host_pid: 0x1234, nonce: 0xFEDC_BA98_7654_3210 });
    let good = encode(&b);
    assert_eq!(decode(&good, 6).unwrap(), b);
    let (sec, t) = {
        let s = sections(&good);
        (s.last().unwrap().0, s.last().unwrap().1)
    };
    assert_eq!(t, tag::DEBUG);
    let patch = |at: usize, v: &[u8]| {
        let mut m = good.clone();
        m[at..at + v.len()].copy_from_slice(v);
        decode(&m, 6)
    };
    // No debugger has the process id 0, here or on the host.
    assert_eq!(malformed(patch(sec + 8, &[0; 4])), "bad debugger");
    assert_eq!(malformed(patch(sec + 12, &[0; 4])), "bad debugger");
    assert_eq!(malformed(patch(sec + 2, &[0; 2])), "a known section without its critical flag");
    for n in 0..good.len() {
        assert!(decode(&good[..n], 6).is_err(), "a prefix of {n} bytes");
    }
}

#[test]
fn a_console_section_and_console_records_round_trip_and_are_checked() {
    // D651: the console's record and terminal at their own indices, and a
    // console handle record of each buffer.
    let with_console = |f: fn(&mut Bootstrap)| {
        let mut b = sample(8);
        b.console = Some(ConsoleSource { record_fd: 6, tty_fd: Some(7), group: 0x2C, fresh: false });
        for (value, output, screen) in [(0x404u64, false, 0), (0x408, true, 0), (0x40C, true, 3)] {
            b.handles.push(HandleRecord {
                value,
                access: 0x0012_019F,
                inherit: true,
                protect: false,
                object: Inherited::Console { output, screen },
            });
        }
        f(&mut b);
        (decode(&encode(&b), 8), b)
    };
    let (r, b) = with_console(|_| {});
    assert_eq!(r.unwrap(), b);
    assert_eq!(sections(&encode(&b)).len(), 10);
    assert!(encode(&b).len().is_multiple_of(8));
    let e = |f: fn(&mut Bootstrap)| malformed(with_console(f).0);
    assert_eq!(
        e(|b| b.console = Some(ConsoleSource { record_fd: 6, tty_fd: Some(6), group: 0, fresh: false })),
        "bad console descriptor"
    );
    assert_eq!(
        e(|b| b.console = Some(ConsoleSource { record_fd: 1, tty_fd: Some(7), group: 0, fresh: false })),
        "bad console descriptor"
    );
    assert_eq!(
        e(|b| b.console = Some(ConsoleSource { record_fd: 6, tty_fd: Some(8), group: 0, fresh: false })),
        "bad console descriptor"
    );
    assert_eq!(e(|b| b.console = None), "a descriptor no record names");
    assert_eq!(
        e(|b| if let Inherited::Section { fd, .. } = &mut b.handles[8].object {
            *fd = 6;
        }),
        "a record names a console descriptor"
    );
    // A bad buffer byte, and a record version the child does not know.
    let good = encode(&with_console(|_| {}).1);
    let mut needle = 0x408u64.to_le_bytes().to_vec();
    needle.extend(0x0012_019Fu32.to_le_bytes());
    let at = good.windows(needle.len()).position(|w| w == needle.as_slice()).unwrap() + 24;
    let mut bad = good.clone();
    // 1 + a slot past the console's screen buffers (D653 item 4).
    bad[at] = 1 + nt_layer::console::MAX_SCREENS as u8;
    assert_eq!(malformed(decode(&bad, 8)), "unknown console buffer");
    let (sec, t) = *sections(&good).last().unwrap();
    assert_eq!(t, tag::CONSOLE);
    let mut bad = good.clone();
    bad[sec + 16..sec + 20].copy_from_slice(&7u32.to_le_bytes());
    assert_eq!(malformed(decode(&bad, 8)), "unsupported console record version");
    // The fourth word is the child's console process group (D654 item 3).
    assert_eq!(&good[sec + 20..sec + 24], &0x2Cu32.to_le_bytes());
    // The fifth its flags: bit 0 a new console of the child's (D655).
    let mut bad = good.clone();
    bad[sec + 24..sec + 28].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(malformed(decode(&bad, 8)), "unknown console flags");
}

#[test]
fn a_headless_or_new_console_round_trips() {
    // D655: a headless console has no terminal descriptor; a
    // pseudoconsole's child is told the console is its own.
    let mut b = sample(8);
    b.console = Some(ConsoleSource { record_fd: 6, tty_fd: None, group: 0, fresh: true });
    // Index 7 is then named by nothing.
    assert_eq!(malformed(decode(&encode(&b), 8)), "a descriptor no record names");
    b.console = Some(ConsoleSource { record_fd: 6, tty_fd: Some(7), group: 0x30, fresh: true });
    assert_eq!(decode(&encode(&b), 8).unwrap(), b);
    let mut b = sample(7);
    b.console = Some(ConsoleSource { record_fd: 6, tty_fd: None, group: 0, fresh: false });
    assert_eq!(decode(&encode(&b), 7).unwrap(), b);
}

#[test]
fn every_field_survives_a_round_trip() {
    let b = sample(6);
    let bytes = encode(&b);
    assert_eq!(bytes.len() % 8, 0);
    assert_eq!(decode(&bytes, 6).unwrap(), b);
}

#[test]
fn every_truncation_is_refused() {
    let bytes = encode(&sample(6));
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n], 6).is_err(), "a prefix of {n} bytes");
    }
}

#[test]
fn single_byte_corruption_never_panics() {
    let b = sample(6);
    let bytes = encode(&b);
    let mut accepted = 0;
    for i in 0..bytes.len() {
        for x in [0x01u8, 0x80, 0xFF] {
            let mut m = bytes.clone();
            m[i] ^= x;
            if let Ok(d) = decode(&m, 6) {
                // Only payload values may change without a structural error.
                assert_ne!(d, b, "byte {i} ^ {x:#x} decoded to the original");
                accepted += 1;
            }
        }
    }
    assert!(accepted > 0, "data bytes (names, ids) decode to other values");
}

/// Rewrite the sample, encode and decode it.
fn with(f: impl FnOnce(&mut Bootstrap)) -> R<Bootstrap> {
    let mut b = sample(6);
    f(&mut b);
    decode(&encode(&b), 6)
}

fn malformed(r: R<Bootstrap>) -> &'static str {
    match r {
        Err(BootError::Malformed(w)) => w,
        other => panic!("expected a malformed bootstrap, got {other:?}"),
    }
}

#[test]
fn inconsistent_bootstraps_are_refused() {
    let e = |f: fn(&mut Bootstrap)| malformed(with(f));
    assert_eq!(e(|b| b.handles[1].value = 16), "bad or repeated handle value");
    assert_eq!(e(|b| b.handles[0].value = 18), "bad or repeated handle value");
    assert_eq!(e(|b| b.handles[0].value = 0), "bad or repeated handle value");
    assert_eq!(e(|b| b.handles[0].value = 1 << 32), "bad or repeated handle value");
    assert_eq!(
        e(|b| if let Inherited::Section { fd, .. } = &mut b.handles[8].object {
            *fd = 6;
        }),
        "descriptor index out of range"
    );
    assert_eq!(
        e(|b| if let Inherited::Section { fd, .. } = &mut b.handles[8].object {
            *fd = 1;
        }),
        "descriptor index out of range"
    );
    assert_eq!(
        e(|b| if let Inherited::File { mode, .. } = &mut b.handles[1].object {
            *mode = 0;
        }),
        "one descriptor names two objects"
    );
    assert_eq!(e(|b| b.handles.truncate(8)), "a descriptor no record names");
    // D328: a value may name nothing in the child; 0 is NULL, never a value.
    assert_eq!(with(|b| b.std_handles[0] = StdSource::Value(1000)).unwrap().std_handles[0], StdSource::Value(1000));
    assert_eq!(e(|b| b.std_handles[0] = StdSource::Value(0)), "bad standard handle");
    assert_eq!(e(|b| b.environment = units("A=1")), "the environment block is not double-NUL terminated");
    assert_eq!(e(|b| b.process_id = 6), "invalid process or thread id");
    assert_eq!(e(|b| b.thread_id = b.process_id), "invalid process or thread id");
    // Bit 1 is a DLL as the main image (D991), bit 2 an elevated process
    // (D1138); bit 3 is unknown.
    assert_eq!(with(|b| b.thread_flags = 7).unwrap().thread_flags, 7);
    assert_eq!(with(|b| b.show_window = None).unwrap().show_window, None);
    assert_eq!(e(|b| b.thread_flags = 8), "unknown thread flags");
    assert_eq!(e(|b| b.console_flags = 2), "unknown console flags");
    assert_eq!(e(|b| b.family_fd = 2), "bad descriptor table");
    assert_eq!(e(|b| b.family_version = 1), "unsupported arena version");
    assert_eq!(e(|b| b.prefix.drive_c = None), "no drive_c");
    assert_eq!(e(|b| b.command_line = vec![b'x' as u16; MAX_COMMAND_LINE + 1]), "string too long");
    assert_eq!(e(|b| b.handles[0].access = 0x1000_0000), "unmapped access rights");
    assert_eq!(e(|b| b.handles[0].access = 0x0200_0000), "unmapped access rights");
    assert_eq!(
        e(|b| if let Inherited::File { path, .. } = &mut b.handles[0].object {
            *path = path_with("..");
        }),
        "invalid path component"
    );
    assert_eq!(
        e(|b| b.handles[0].object = Inherited::File {
            fd: 2,
            opened_access: 1,
            share_access: 1,
            mode: 0,
            directory: false,
            asynchronous: true,
            path: path(&["x"]),
            host: Some((3, b"x".to_vec())),
            event: None,
        }),
        "an asynchronous file carries exactly one event"
    );
    // The importer is the one that checks ObjIds against the arena.
    assert!(with(|b| b.handles[5].object = Inherited::NullDevice { file: 7 }).is_ok());
    assert_eq!(e(|b| b.handles[5].object = Inherited::CngDevice { file: 9, mode: 0x40 }), "unknown CNG device options");
    let many = |b: &mut Bootstrap| {
        let Inherited::Packed { fds, .. } = &mut b.handles.last_mut().unwrap().object else { panic!() };
        *fds = vec![2, 3, 4];
    };
    assert_eq!(e(many), "too many descriptors of one object");
}

fn path_with(c: &str) -> NtPath {
    NtPath::File { root: Root::C, components: vec![c.to_string()], trailing_separator: false }
}

/// Patch `bytes` in place: the section with `tag` gets `f` applied to its
/// header (tag, flags) words.
fn sections(bytes: &[u8]) -> Vec<(usize, u16)> {
    let mut at = HEADER_SIZE;
    let mut out = Vec::new();
    while at < bytes.len() {
        let t = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        out.push((at, t));
        at = (at + 8 + len).next_multiple_of(8);
    }
    out
}

#[test]
fn header_versions_and_sections_are_checked() {
    let good = encode(&sample(6));
    let patch = |at: usize, v: &[u8]| {
        let mut b = good.clone();
        b[at..at + v.len()].copy_from_slice(v);
        decode(&b, 6)
    };
    assert_eq!(malformed(patch(0, b"MWBOOTXX")), "not bootstrap metadata");
    assert_eq!(malformed(patch(8, &1u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &2u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &3u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &4u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &5u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &6u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &7u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &8u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &9u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &10u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(8, &12u16.to_le_bytes())), "unsupported metadata version");
    assert_eq!(malformed(patch(16, &1u64.to_le_bytes())), "length does not match");
    let secs = sections(&good);
    assert_eq!(secs.len(), 9);
    // A repeated section: the image's tag on the command line's section.
    assert_eq!(malformed(patch(secs[2].0, &tag::IMAGE.to_le_bytes())), "repeated section");
    // An unknown critical section is refused; an unknown optional one is
    // skipped, and then the section it replaced is missing.
    assert_eq!(malformed(patch(secs[2].0, &99u16.to_le_bytes())), "unknown critical section");
    let mut b = good.clone();
    b[secs[2].0..secs[2].0 + 4].copy_from_slice(&[99, 0, 0, 0]);
    assert_eq!(malformed(decode(&b, 6)), "a required section is missing");
    assert_eq!(malformed(patch(secs[2].0 + 2, &[4, 0])), "unknown section flags");
    // Process and thread records do not transfer before Task 14: patch the
    // null device record's kind (value 28) to 9, then to 10.
    let mut needle = 28u64.to_le_bytes().to_vec();
    needle.extend(0x0012_0089u32.to_le_bytes());
    let at = good.windows(needle.len()).position(|w| w == needle.as_slice()).unwrap() + 16;
    for k in [9u16, 10] {
        assert_eq!(malformed(patch(at, &k.to_le_bytes())), "a record kind version 1 does not transfer");
    }
    // Nonzero padding.
    let mut b = good.clone();
    let end = |at: usize| at + 8 + u32::from_le_bytes(good[at + 4..at + 8].try_into().unwrap()) as usize;
    let at = secs.iter().map(|s| end(s.0)).find(|end| !end.is_multiple_of(8)).expect("a padded section");
    b[at] = 1;
    assert_eq!(malformed(decode(&b, 6)), "nonzero padding");
}

/// Open descriptors of this process that name a memfd called `leak`
/// (other tests open descriptors in parallel; these names are this test's).
fn open_fds() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| std::fs::read_link(e.path()).is_ok_and(|l| l.to_string_lossy().contains("memfd:leak")))
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn descriptors_cross_in_batches_and_keep_their_identity() {
    let (a, b) = sys::fd::socketpair().unwrap();
    // 400 descriptors: two batches after the hello.
    let n = 400u32;
    let files: Vec<OwnedFd> = (0..n).map(|_| sys::fd::sealed_memfd("t", b"x").unwrap()).collect();
    let mut boot = sample(6);
    boot.handles.truncate(5);
    boot.handles.retain(|r| r.object.fds().is_empty());
    for (fd, i) in (2..).zip(1..files.len()) {
        boot.handles.push(HandleRecord {
            value: 100 + 4 * i as u64,
            access: 0x000F_001F,
            inherit: true,
            protect: false,
            object: Inherited::Section { fd, size: 1, protection: 2, file: false, name: None },
        });
    }
    boot.std_handles = [StdSource::Host; 3];
    let borrowed: Vec<BorrowedFd<'_>> = files.iter().map(|f| f.as_fd()).collect();
    send(a.as_fd(), &boot, &borrowed).unwrap();
    let (got, fds) = receive(b.as_fd()).unwrap();
    assert_eq!(got, boot);
    assert_eq!(fds.len(), n as usize + 1);
    assert!(fds[0].is_none(), "the metadata memfd is consumed");
    for (i, f) in files.iter().enumerate() {
        let (x, y) = (rustix_stat(f.as_fd()), rustix_stat(fds[i + 1].as_ref().unwrap().as_fd()));
        assert_eq!(x, y, "descriptor {i} names the same file");
    }
}

fn rustix_stat(fd: BorrowedFd<'_>) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    let f = std::fs::File::from(fd.try_clone_to_owned().unwrap());
    let m = f.metadata().unwrap();
    (m.dev(), m.ino())
}

#[test]
fn a_bootstrap_cut_short_drops_what_arrived() {
    let before = open_fds();
    {
        // The hello announces six descriptors; the sender dies after it.
        let (a, b) = sys::fd::socketpair().unwrap();
        let meta = encode(&sample(6));
        let memfd = sys::fd::sealed_memfd("leak", &meta).unwrap();
        let mut hello = HELLO_MAGIC.to_vec();
        hello.extend(VERSION.to_le_bytes());
        hello.extend(300u32.to_le_bytes());
        hello.extend((meta.len() as u64).to_le_bytes());
        hello.extend(0u64.to_le_bytes());
        let extra: Vec<OwnedFd> = (0..10).map(|_| sys::fd::sealed_memfd("leak", b"x").unwrap()).collect();
        let mut first = vec![memfd.as_fd()];
        first.extend(extra.iter().map(|f| f.as_fd()));
        sys::fd::send_with_fds(a.as_fd(), &hello, &first).unwrap();
        drop((a, memfd, extra));
        assert!(matches!(receive(b.as_fd()), Err(BootError::Closed)));
    }
    assert_eq!(open_fds(), before, "nothing leaked");
    // An unsealed metadata memfd, a length that does not match, a wrong
    // count, a version from the future.
    for case in 0..4 {
        let (a, b) = sys::fd::socketpair().unwrap();
        let meta = encode(&sample(6));
        let memfd =
            if case == 0 { sys::fd::memfd_sealable().unwrap() } else { sys::fd::sealed_memfd("leak", &meta).unwrap() };
        let mut hello = HELLO_MAGIC.to_vec();
        hello.extend((if case == 3 { 2u32 } else { VERSION }).to_le_bytes());
        hello.extend(2u32.to_le_bytes());
        hello.extend((meta.len() as u64 + (case == 1) as u64).to_le_bytes());
        hello.extend(0u64.to_le_bytes());
        let arena = sys::fd::sealed_memfd("leak", b"x").unwrap();
        let fds = if case == 2 { vec![memfd.as_fd()] } else { vec![memfd.as_fd(), arena.as_fd()] };
        sys::fd::send_with_fds(a.as_fd(), &hello, &fds).unwrap();
        drop(a);
        let r = receive(b.as_fd());
        assert!(r.is_err(), "case {case}: {r:?}");
    }
    assert_eq!(open_fds(), before, "nothing leaked");
}

#[test]
fn the_ack_carries_the_childs_status() {
    let (a, b) = sys::fd::socketpair().unwrap();
    ack(b.as_fd(), 0).unwrap();
    assert!(wait_ack(a.as_fd()).is_ok());
    ack(b.as_fd(), nt_types::NtStatus::INVALID_HANDLE.0).unwrap();
    assert!(matches!(wait_ack(a.as_fd()), Err(BootError::Refused(s)) if s == nt_types::NtStatus::INVALID_HANDLE.0));
    sys::fd::send_with_fds(b.as_fd(), b"MWBOOTNO\0\0\0\0\0\0\0\0", &[]).unwrap();
    assert!(matches!(wait_ack(a.as_fd()), Err(BootError::Malformed(_))));
    drop(b);
    assert!(matches!(wait_ack(a.as_fd()), Err(BootError::Closed)));
    let _ = a.as_raw_fd();
}

/// The sample with an anonymous pipe end at descriptor 6 (D282).
fn with_pipe(f: impl FnOnce(&mut Inherited)) -> R<Bootstrap> {
    let mut b = sample(7);
    let mut object = Inherited::Pipe {
        fd: 6,
        opened_access: 0x0012_0196,
        share_access: 3,
        mode: 0x20,
        asynchronous: false,
        server: false,
        server_reads: true,
        inbound_quota: 4096,
        outbound_quota: 10_000,
        max_instances: 1,
        event: None,
        named: None,
        flow: None,
    };
    f(&mut object);
    b.handles.push(HandleRecord { value: 60, access: 0x0012_0196, inherit: true, protect: false, object });
    decode(&encode(&b), 7)
}

#[test]
fn a_named_client_end_record_carries_its_type_mode_and_configuration() {
    // D284: flags bit 2 a named client end, bit 3 message type, bit 4
    // message read mode; the direction field is the configuration.
    for named in [(true, true, 2), (true, false, 0), (false, false, 1)] {
        let b = with_pipe(|o| {
            if let Inherited::Pipe { named: n, .. } = o {
                *n = Some(named);
            }
        })
        .unwrap();
        let Inherited::Pipe { named: got, server, .. } = &b.handles.last().unwrap().object else { panic!() };
        assert_eq!((*got, *server), (Some(named), false));
    }
    let bad = |f: fn(&mut Inherited)| malformed(with_pipe(f));
    assert_eq!(
        bad(|o| if let Inherited::Pipe { named, server, .. } = o {
            *named = Some((true, true, 2));
            *server = true;
        }),
        "bad named pipe end",
        "a named server end does not transfer"
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { named, .. } = o {
            *named = Some((false, true, 2));
        }),
        "bad named pipe end",
        "message read mode needs a message pipe"
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { named, .. } = o {
            *named = Some((false, false, 3));
        }),
        "bad named pipe end"
    );
}

#[test]
fn a_named_client_end_record_carries_its_flow_block() {
    // D285: flags bit 5, then the directory key, the slot and the
    // connection's generation.
    let key = "0123456789abcdef0123456789ABCDEF".to_string();
    let b = with_pipe(|o| {
        if let Inherited::Pipe { named, flow, .. } = o {
            *named = Some((true, true, 2));
            *flow = Some(("0123456789abcdef0123456789ABCDEF".into(), 7, 3));
        }
    })
    .unwrap();
    let Inherited::Pipe { flow, .. } = &b.handles.last().unwrap().object else { panic!() };
    assert_eq!(flow, &Some((key, 7, 3)));
    let bad = |f: fn(&mut Inherited)| malformed(with_pipe(f));
    assert_eq!(
        bad(|o| if let Inherited::Pipe { flow, .. } = o {
            *flow = Some(("0123456789abcdef0123456789abcdef".into(), 7, 3));
        }),
        "unknown pipe flags",
        "a flow block needs a named end"
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { named, flow, .. } = o {
            *named = Some((false, false, 2));
            *flow = Some(("../escape".into(), 7, 3));
        }),
        "a bad flow key"
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { named, flow, .. } = o {
            *named = Some((false, false, 2));
            *flow = Some(("0123456789abcdef0123456789abcdef".into(), 7, 0));
        }),
        "a bad flow generation"
    );
}

#[test]
fn a_pipe_end_record_survives_a_round_trip_and_is_checked() {
    let b = with_pipe(|_| {}).unwrap();
    let Inherited::Pipe { server, server_reads, outbound_quota, event, .. } = &b.handles.last().unwrap().object else {
        panic!("a pipe end")
    };
    assert_eq!((*server, *server_reads, *outbound_quota, *event), (false, true, 10_000, None));
    let asynchronous = with_pipe(|o| {
        if let Inherited::Pipe { asynchronous, event, server, server_reads, .. } = o {
            *asynchronous = true;
            *event = Some(ObjId { slot: 9, generation: 2 });
            *server = true;
            *server_reads = false;
        }
    })
    .unwrap();
    assert!(matches!(
        asynchronous.handles.last().unwrap().object,
        Inherited::Pipe { asynchronous: true, server: true, server_reads: false, event: Some(_), .. }
    ));
    let bad = |f: fn(&mut Inherited)| malformed(with_pipe(f));
    assert_eq!(
        bad(|o| if let Inherited::Pipe { asynchronous, .. } = o {
            *asynchronous = true;
        }),
        "an asynchronous pipe end carries exactly one event"
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { max_instances, .. } = o {
            *max_instances = 0;
        }),
        "bad pipe instances"
    );
    assert!(
        with_pipe(|o| if let Inherited::Pipe { inbound_quota, .. } = o {
            *inbound_quota = 0;
        })
        .is_ok()
    );
    assert_eq!(
        bad(|o| if let Inherited::Pipe { fd, .. } = o {
            *fd = 2;
        }),
        "one descriptor names two objects"
    );
    // A corrupted flag word or end is refused, never a panic.
    let mut bytes = encode(&{
        let mut b = sample(7);
        b.handles.push(with_pipe(|_| {}).unwrap().handles.pop().unwrap());
        b
    });
    let n = bytes.len();
    for i in 0..n {
        let mut m = bytes.clone();
        m[i] ^= 0xFF;
        let _ = decode(&m, 7);
    }
    bytes.truncate(n - 8);
    assert!(decode(&bytes, 7).is_err());
}

/// D837, D1610: the host section carries the creator's extension ids, export
/// redirects and added exports; an empty setup writes no section; its counts are bounded.
#[test]
fn a_host_section_round_trips_and_is_checked() {
    let b = sample(6);
    assert_eq!(sections(&encode(&b)).len(), 9, "no host section for an empty setup");
    let mut b = sample(6);
    b.host = crate::extension::HostSetup {
        extensions: vec![1, 0x8000_0001],
        redirects: vec![crate::modules::ExportRedirect {
            module: r"C:\dir\a.dll".into(),
            target: "C:\\dir\\b\u{e9}.dll".into(),
        }],
        added_exports: vec![crate::modules::AddedExport {
            module: "kernel32.dll".into(),
            name: "extra".into(),
            target: "C:\\dir\\b\u{e9}.dll".into(),
            export: "it".into(),
        }],
        report_programs: true,
    };
    let bytes = encode(&b);
    assert_eq!(decode(&bytes, 6).unwrap(), b);
    let (sec, t) = *sections(&bytes).last().unwrap();
    assert_eq!(t, tag::HOST);
    let patch = |at: usize, v: &[u8]| {
        let mut m = bytes.clone();
        m[at..at + v.len()].copy_from_slice(v);
        decode(&m, 6)
    };
    let too_many = (crate::extension::MAX_EXTENSIONS as u32 + 1).to_le_bytes();
    assert_eq!(malformed(patch(sec + 8, &too_many)), "too many host extensions");
    // The redirect count follows the two ids.
    let too_many = (crate::extension::MAX_REDIRECTS as u32 + 1).to_le_bytes();
    assert_eq!(malformed(patch(sec + 8 + 12, &too_many)), "too many export redirects");
    // A lone surrogate in a path.
    let first_unit = sec + 8 + 16 + 4;
    assert_eq!(malformed(patch(first_unit, &0xD800u16.to_le_bytes())), "an export redirect is not UTF-16");
    // The added exports follow the redirect: their count, then four strings.
    let name = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let module = name("kernel32.dll");
    let at = bytes.windows(module.len()).position(|w| w == module).unwrap();
    let count = at - 8;
    assert_eq!(bytes[count..count + 4], 1u32.to_le_bytes());
    let too_many = (crate::extension::MAX_ADDED_EXPORTS as u32 + 1).to_le_bytes();
    assert_eq!(malformed(patch(count, &too_many)), "too many added exports");
    assert_eq!(malformed(patch(at, &0xD800u16.to_le_bytes())), "an added export is not UTF-16");
    assert!(patch(count, &2u32.to_le_bytes()).is_err(), "more than there are");
    assert!(patch(at - 4, &u32::MAX.to_le_bytes()).is_err(), "a string without an end");

    // The program report is the section's last word.
    let end = sec + 8 + u32::from_le_bytes(bytes[sec + 4..sec + 8].try_into().unwrap()) as usize;
    assert_eq!(malformed(patch(end - 4, &2u32.to_le_bytes())), "the program report is neither on nor off");

    // A setup of added exports alone has a section too, and one of the
    // report alone.
    b.host.extensions.clear();
    b.host.redirects.clear();
    b.host.report_programs = false;
    assert_eq!(decode(&encode(&b), 6).unwrap(), b);
    b.host = crate::extension::HostSetup { report_programs: true, ..Default::default() };
    assert_eq!(decode(&encode(&b), 6).unwrap(), b);
}
