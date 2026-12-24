extern crate std;

use std::vec::Vec;

use nt_types::abi::{MmCkInfo, MmioInfo};

use super::mmio::*;

/// Guest memory at [`BASE`] and a disk file behind an I/O procedure.
struct Guest {
    memory: Vec<u8>,
    disk: Vec<u8>,
    at: usize,
    /// The procedure's messages, by number.
    calls: [u32; 7],
    /// Fail every write.
    full: bool,
}

const BASE: u64 = 0x1000;
/// The program's own memory begins after the scratch bytes.
const DATA: u64 = BASE + 0x100;
const BUFFER: u64 = BASE + 0x1000;

impl Guest {
    fn new(disk: &[u8]) -> Guest {
        Guest { memory: std::vec![0xEE; 0x8000], disk: disk.to_vec(), at: 0, calls: [0; 7], full: false }
    }
    fn bytes(&self, at: u64, n: usize) -> &[u8] {
        &self.memory[(at - BASE) as usize..][..n]
    }
    fn set(&mut self, at: u64, b: &[u8]) {
        self.memory[(at - BASE) as usize..][..b.len()].copy_from_slice(b);
    }
}

impl Io for Guest {
    fn send(&mut self, f: &mut File, msg: u32, a: u64, b: u64) -> i32 {
        self.calls[msg as usize] += 1;
        let r = match msg {
            MMIOM_READ => {
                let n = (b as usize).min(self.disk.len().saturating_sub(self.at));
                let part = self.disk[self.at.min(self.disk.len())..][..n].to_vec();
                self.set(a, &part);
                self.at += n;
                n as i32
            }
            MMIOM_WRITE if self.full => return -1,
            MMIOM_WRITE => {
                let part = self.bytes(a, b as usize).to_vec();
                let end = self.at + part.len();
                if self.disk.len() < end {
                    self.disk.resize(end, 0);
                }
                self.disk[self.at..end].copy_from_slice(&part);
                self.at = end;
                b as i32
            }
            MMIOM_SEEK => {
                let from = [0, self.at, self.disk.len()][b as usize] as i64;
                let to = from + a as i64;
                if to < 0 {
                    return -1;
                }
                self.at = to as usize;
                to as i32
            }
            _ => panic!("message {msg}"),
        };
        f.disk_offset = self.at as i32;
        r
    }
    fn copy(&mut self, dst: u64, src: u64, len: u64) {
        let part = self.bytes(src, len as usize).to_vec();
        self.set(dst, &part);
    }
    fn grow(&mut self, buffer: u64, len: u32) -> Option<u64> {
        // Elsewhere, so that a stale pointer shows.
        let new = buffer + 0x1000;
        let old = self.bytes(buffer, 0x800).to_vec();
        self.set(new, &old);
        (len < 0x1000).then_some(new)
    }
    fn scratch(&self) -> u64 {
        BASE
    }
    fn load(&mut self, src: u64, out: &mut [u8]) {
        out.copy_from_slice(self.bytes(src, out.len()));
    }
    fn store(&mut self, dst: u64, bytes: &[u8]) {
        self.set(dst, bytes);
    }
}

fn buffered(len: u32) -> File {
    let mut f = File::default();
    f.attach(BUFFER, len);
    f
}

fn memory(data: &[u8], len: u32, expand: u32) -> (Guest, File) {
    let mut g = Guest::new(&[]);
    g.set(BUFFER, data);
    let mut f = File { memory: true, expand, ..buffered(len) };
    f.end_read += data.len() as u64;
    (g, f)
}

/// Bytes that name their position.
fn ramp(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 256) as u8).collect()
}

#[test]
fn a_buffered_read_is_the_files_bytes_for_every_size() {
    let disk = ramp(1000);
    for buffer in [1, 7, 64, 2000] {
        for step in [1usize, 5, 63, 64, 65, 400, 1500] {
            let mut g = Guest::new(&disk);
            let mut f = buffered(buffer);
            let mut out = Vec::new();
            loop {
                let n = read(&mut g, &mut f, DATA, step as i32);
                assert!(n >= 0);
                out.extend_from_slice(g.bytes(DATA, n as usize));
                assert_eq!(seek(&mut g, &mut f, 0, SEEK_CUR) as usize, out.len());
                if (n as usize) < step {
                    break;
                }
            }
            assert_eq!(out, disk, "buffer {buffer}, step {step}");
            assert_eq!(read(&mut g, &mut f, DATA, 1), 0, "the end");
        }
    }
    let mut g = Guest::new(&disk);
    let mut f = buffered(64);
    assert_eq!(read(&mut g, &mut f, DATA, 0), 0);
    assert_eq!(read(&mut g, &mut f, DATA, -1), -1);
}

/// Reads, writes and seeks in every order leave what the same calls on a
/// plain array leave.
#[test]
fn buffered_reads_writes_and_seeks_match_a_plain_file() {
    let mut seed = 0x1234_5678u32;
    let mut next = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    for buffer in [3, 16, 100] {
        let mut model = ramp(300);
        let mut pos = 0usize;
        let mut g = Guest::new(&model);
        let mut f = buffered(buffer);
        for round in 0..4000u32 {
            let n = next(150) as usize;
            match next(4) {
                0 => {
                    let want = &model[pos.min(model.len())..(pos + n).min(model.len()).max(pos.min(model.len()))];
                    assert_eq!(read(&mut g, &mut f, DATA, n as i32) as usize, want.len());
                    assert_eq!(g.bytes(DATA, want.len()), want, "round {round}");
                    pos += want.len();
                }
                1 => {
                    let new: Vec<u8> = (0..n).map(|i| (round as usize + i) as u8).collect();
                    g.set(DATA, &new);
                    assert_eq!(write(&mut g, &mut f, DATA, n as i32), n as i32);
                    if model.len() < pos + n {
                        model.resize(pos + n, 0);
                    }
                    model[pos..pos + n].copy_from_slice(&new);
                    pos += n;
                }
                2 => {
                    pos = next(model.len() as u32 + 1) as usize;
                    assert_eq!(seek(&mut g, &mut f, pos as i32, SEEK_SET), pos as i32);
                }
                _ => {
                    pos = model.len() - n.min(model.len());
                    let back = (model.len() - pos) as i32;
                    assert_eq!(seek(&mut g, &mut f, back, SEEK_END), pos as i32);
                }
            }
            if model.len() > 900 {
                model.truncate(300);
                flush(&mut g, &mut f, true).unwrap();
                g.disk.truncate(300);
                pos = 0;
                assert_eq!(seek(&mut g, &mut f, 0, SEEK_SET), 0);
            }
        }
        flush(&mut g, &mut f, false).unwrap();
        assert_eq!(g.disk, model);
    }
}

#[test]
fn small_reads_go_to_the_disk_once_per_buffer() {
    let mut g = Guest::new(&ramp(256));
    let mut f = buffered(128);
    for _ in 0..256 {
        assert_eq!(read(&mut g, &mut f, DATA, 1), 1);
    }
    assert_eq!(g.calls[MMIOM_READ as usize], 2);
    assert_eq!(g.calls[MMIOM_SEEK as usize], 0);
}

#[test]
fn a_file_without_a_buffer_asks_its_procedure_each_time() {
    let mut g = Guest::new(&ramp(10));
    let mut f = File::default();
    assert_eq!(read(&mut g, &mut f, DATA, 4), 4);
    assert_eq!(seek(&mut g, &mut f, -2, SEEK_CUR), 2);
    assert_eq!((f.disk_offset, f.buffer_offset), (2, 2));
    assert_eq!(seek(&mut g, &mut f, 3, SEEK_END), 7, "back from the end");
    assert_eq!(seek(&mut g, &mut f, 11, SEEK_END), -1);
    assert_eq!(seek(&mut g, &mut f, 2, SEEK_SET), 2);
    // A buffer of no size is kept, and is none.
    f.attach(BUFFER, 0);
    assert_eq!((f.next, f.end_read, f.end_write), (BUFFER, BUFFER, BUFFER));
    assert_eq!(read(&mut g, &mut f, DATA, 4), 4);
    assert_eq!(g.bytes(DATA, 4), &ramp(6)[2..]);
    assert_eq!((f.buffer, f.buffer_offset), (BUFFER, 6));
    assert_eq!(advance(&mut g, &mut f, false), Err(MMIOERR_UNBUFFERED));
    assert_eq!(flush(&mut g, &mut f, true), Ok(()));
}

/// The documented direct access: read through `pchNext` until it reaches
/// `pchEndRead`, then advance.
#[test]
fn a_program_reads_the_buffer_itself() {
    let disk = ramp(300);
    let mut g = Guest::new(&disk);
    let mut f = buffered(128);
    let mut out = Vec::new();
    loop {
        if f.next == f.end_read {
            advance(&mut g, &mut f, false).unwrap();
            if f.next == f.end_read {
                break;
            }
        }
        out.push(g.bytes(f.next, 1)[0]);
        f.next += 1;
    }
    assert_eq!(out, disk);
}

/// And write through it until `pchEndWrite`, with `MMIO_DIRTY`.
#[test]
fn a_program_writes_the_buffer_itself() {
    let mut g = Guest::new(&[]);
    let mut f = buffered(16);
    for i in 0..50u8 {
        if f.next == f.end_write {
            f.flags |= MMIO_DIRTY;
            advance(&mut g, &mut f, true).unwrap();
        }
        g.set(f.next, &[i]);
        f.next += 1;
    }
    f.flags |= MMIO_DIRTY;
    flush(&mut g, &mut f, false).unwrap();
    assert_eq!(g.disk, (0..50).collect::<Vec<u8>>());
    assert_eq!(f.flags & MMIO_DIRTY, 0);
}

#[test]
fn another_buffer_keeps_the_position_and_the_bytes() {
    let mut g = Guest::new(&ramp(100));
    let mut f = buffered(16);
    assert_eq!(read(&mut g, &mut f, DATA, 5), 5);
    g.set(DATA, b"ab");
    assert_eq!(write(&mut g, &mut f, DATA, 2), 2);
    rebuffer(&mut g, &mut f, 0, 0).unwrap();
    assert_eq!(&g.disk[5..7], b"ab");
    assert_eq!(read(&mut g, &mut f, DATA, 1), 1);
    assert_eq!(g.bytes(DATA, 1)[0], ramp(8)[7]);
    rebuffer(&mut g, &mut f, BUFFER, 32).unwrap();
    assert_eq!(seek(&mut g, &mut f, 0, SEEK_CUR), 8);
    assert_eq!(read(&mut g, &mut f, DATA, 1), 1);
    assert_eq!(g.bytes(DATA, 1)[0], ramp(9)[8]);
}

#[test]
fn a_failed_write_is_an_error() {
    let mut g = Guest::new(&[]);
    g.full = true;
    let mut f = buffered(16);
    assert_eq!(write(&mut g, &mut f, DATA, 4), 4, "in the buffer");
    assert_eq!(flush(&mut g, &mut f, false), Err(MMIOERR_CANNOTWRITE));
    assert_eq!(write(&mut g, &mut f, DATA, 40), -1);
}

#[test]
fn a_memory_file_is_its_buffer() {
    let (mut g, mut f) = memory(b"0123456789", 10, 0);
    assert_eq!(read(&mut g, &mut f, DATA, 4), 4);
    assert_eq!(g.bytes(DATA, 4), b"0123");
    assert_eq!(seek(&mut g, &mut f, 3, SEEK_END), 7);
    assert_eq!(read(&mut g, &mut f, DATA, 99), 3);
    assert_eq!(read(&mut g, &mut f, DATA, 1), 0);
    assert_eq!(seek(&mut g, &mut f, 11, SEEK_SET), -1);
    assert_eq!(seek(&mut g, &mut f, -1, SEEK_SET), -1);
    assert_eq!(seek(&mut g, &mut f, 0, 3), -1);
    assert_eq!(seek(&mut g, &mut f, 8, SEEK_SET), 8);
    g.set(DATA, b"abc");
    assert_eq!(write(&mut g, &mut f, DATA, 2), 2);
    assert_eq!(write(&mut g, &mut f, DATA, 1), -1, "full, and adwInfo[0] is 0");
    assert_eq!(advance(&mut g, &mut f, true), Err(MMIOERR_CANNOTEXPAND));
    assert_eq!(g.bytes(BUFFER, 10), b"01234567ab");
}

#[test]
fn a_memory_file_grows_by_adwinfo() {
    let (mut g, mut f) = memory(b"", 4, 8);
    g.set(DATA, b"abcdefgh");
    assert_eq!(write(&mut g, &mut f, DATA, 6), 6);
    assert_eq!((f.buffer, f.len), (BUFFER + 0x1000, 12), "4 + 8");
    assert_eq!(f.end_write - f.buffer, 12);
    assert_eq!(g.bytes(f.buffer, 6), b"abcdef");
    f.next = f.end_write;
    f.flags |= MMIO_DIRTY;
    assert_eq!(advance(&mut g, &mut f, true), Ok(()));
    assert_eq!((f.len, f.end_read - f.buffer), (20, 12));
    f.expand = 0x2000;
    f.next = f.end_write;
    assert_eq!(advance(&mut g, &mut f, true), Err(MMIOERR_OUTOFMEMORY));
}

fn code(s: &str) -> u32 {
    string_to_fourcc(s.encode_utf16(), false)
}

/// Write a RIFF file with an odd chunk and a list, then walk it, buffered,
/// unbuffered and in memory.
#[test]
fn chunks_are_written_and_found() {
    let files = [buffered(16), File::default(), File { memory: true, expand: 64, ..buffered(8) }];
    for mut f in files {
        let mut g = Guest::new(&[]);
        let mut riff = MmCkInfo { kind: code("WAVE"), ..Default::default() };
        create_chunk(&mut g, &mut f, &mut riff, MMIO_CREATERIFF).unwrap();
        assert_eq!((riff.data_offset, riff.flags, riff.id), (8, MMIO_DIRTY, FOURCC_RIFF));
        let mut odd = MmCkInfo { id: code("odd"), size: 99, ..Default::default() };
        create_chunk(&mut g, &mut f, &mut odd, 0).unwrap();
        g.set(DATA, b"xyz");
        assert_eq!(write(&mut g, &mut f, DATA, 3), 3);
        ascend(&mut g, &mut f, &mut odd).unwrap();
        assert_eq!({ odd.size }, 3);
        let mut list = MmCkInfo { kind: code("INFO"), ..Default::default() };
        create_chunk(&mut g, &mut f, &mut list, MMIO_CREATELIST).unwrap();
        ascend(&mut g, &mut f, &mut list).unwrap();
        ascend(&mut g, &mut f, &mut riff).unwrap();
        assert_eq!({ riff.size }, 28);
        flush(&mut g, &mut f, false).unwrap();
        let want = b"RIFF\x1c\0\0\0WAVEodd \x03\0\0\0xyz\0LIST\x04\0\0\0INFO";
        let bytes = if f.memory { g.bytes(f.buffer, 36) } else { &g.disk[..] };
        assert_eq!(bytes, want);

        assert_eq!(seek(&mut g, &mut f, 0, SEEK_SET), 0);
        let mut riff = MmCkInfo { kind: code("AVI "), ..Default::default() };
        assert_eq!(descend(&mut g, &mut f, &mut riff, None, MMIO_FINDRIFF), Err(MMIOERR_CHUNKNOTFOUND));
        assert_eq!(seek(&mut g, &mut f, 0, SEEK_SET), 0);
        assert_eq!((riff.id, riff.kind), (FOURCC_RIFF, code("WAVE")), "the chunk looked at");
        riff = MmCkInfo::default();
        descend(&mut g, &mut f, &mut riff, None, MMIO_FINDRIFF).unwrap();
        assert_eq!((riff.size, riff.data_offset, riff.flags), (28, 8, 0));
        assert_eq!(seek(&mut g, &mut f, 0, SEEK_CUR), 12, "after the form type");
        let mut ck = MmCkInfo { kind: code("INFO"), ..Default::default() };
        descend(&mut g, &mut f, &mut ck, Some(&riff), MMIO_FINDLIST).unwrap();
        assert_eq!((ck.id, ck.data_offset), (FOURCC_LIST, 32));
        ascend(&mut g, &mut f, &mut ck).unwrap();
        let mut none = MmCkInfo { id: code("data"), ..Default::default() };
        assert_eq!(descend(&mut g, &mut f, &mut none, Some(&riff), MMIO_FINDCHUNK), Err(MMIOERR_CHUNKNOTFOUND));
        assert_ne!({ none.id }, code("data"));
        // Without a flag: the chunk at the position.
        assert_eq!(seek(&mut g, &mut f, 12, SEEK_SET), 12);
        descend(&mut g, &mut f, &mut none, Some(&riff), 0).unwrap();
        assert_eq!((none.id, none.size, none.kind, none.data_offset), (code("odd"), 3, 0, 20));
        ascend(&mut g, &mut f, &mut none).unwrap();
        assert_eq!(seek(&mut g, &mut f, 0, SEEK_CUR), 24, "past the pad byte");
    }
}

/// A chunk past its parent's end is not the parent's.
#[test]
fn a_parent_bounds_the_search() {
    let (mut g, mut f) = memory(b"aaaa\x02\0\0\0..bbbb\0\0\0\0", 18, 0);
    let parent = MmCkInfo { data_offset: 0, size: 10, ..Default::default() };
    let mut ck = MmCkInfo { id: code("bbbb"), ..Default::default() };
    assert_eq!(descend(&mut g, &mut f, &mut ck, Some(&parent), MMIO_FINDCHUNK), Err(MMIOERR_CHUNKNOTFOUND));
    seek(&mut g, &mut f, 0, SEEK_SET);
    ck.id = code("bbbb");
    assert_eq!(descend(&mut g, &mut f, &mut ck, None, MMIO_FINDCHUNK), Ok(()));
    assert_eq!({ ck.id }, code("bbbb"));
    seek(&mut g, &mut f, 0, SEEK_SET);
    ck.id = 0;
    assert_eq!(descend(&mut g, &mut f, &mut ck, None, MMIO_FINDCHUNK), Ok(()), "any");
    assert_eq!({ ck.id }, code("aaaa"));
    // Sizes that lie past any file end the search.
    let (mut g, mut f) = memory(b"aaaa\xFF\xFF\xFF\xFF", 8, 0);
    ck.id = code("bbbb");
    assert_eq!(descend(&mut g, &mut f, &mut ck, None, MMIO_FINDCHUNK), Err(MMIOERR_CHUNKNOTFOUND));
}

#[test]
fn codes_names_and_modes() {
    assert_eq!(string_to_fourcc("wavefmt".encode_utf16(), true), fourcc(*b"WAVE"));
    assert_eq!(string_to_fourcc("ab".encode_utf16(), false), fourcc(*b"ab  "));
    let name = |s: &str| name_code(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(name(r"c:\x\bank.bnd+a.wav"), Some(fourcc(*b"BND ")));
    assert_eq!(name(r"c:\x\a.wav"), None);
    assert_eq!(name(r"c:\x.y\a+b.wav"), None, "a directory's dot");
    assert_eq!(open_mode(0), (0x8000_0000, 3, 3));
    assert_eq!(open_mode(MMIO_WRITE | MMIO_EXCLUSIVE), (0x4000_0000, 0, 3));
    assert_eq!(open_mode(MMIO_CREATE | MMIO_WRITE | MMIO_DENYWRITE), (0xC000_0000, 1, 2));
    assert_eq!(file_error(2, MMIOERR_CANNOTOPEN), MMIOERR_FILENOTFOUND);
    assert_eq!(file_error(87, MMIOERR_CANNOTOPEN), MMIOERR_CANNOTOPEN);
}

#[test]
fn a_file_is_its_mmioinfo() {
    let mut i = MmioInfo { proc_code: FOURCC_MEM, info: [5, 6, 7], ..Default::default() };
    let mut f = File::load(&i);
    assert!(f.memory);
    assert_eq!(f.expand, 5);
    f.attach(0x100, 0x20);
    f.save(&mut i);
    assert_eq!((nt_types::wide(i.end_write), i.buffer_len, i.info[0]), (0x120, 0x20, 5));
    assert_eq!(File::load(&i), f);
}
