// Task 44 item 4 host micro-benchmark: what registered files
// (IORING_REGISTER_FILES, IOSQE_FIXED_FILE) and registered buffers
// (IORING_REGISTER_BUFFERS, READ_FIXED/WRITE_FIXED) save per 4 KiB
// operation on one ring, against plain READ/WRITE with a descriptor and a
// buffer. Queue depth 1 (one submit_and_wait per operation, minwine's
// common case) and 32. Files on btrfs (the work tree) and tmpfs (/dev/shm),
// page cache warm. A second idle thread exists, as in minwine, so the
// process is multi-threaded. Each variant runs in its own pass, rotated
// over rounds; the median ns/op per variant is printed.
use io_uring::{IoUring, opcode, types};
use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::time::Instant;

const BLOCK: usize = 4096;
const BLOCKS: u64 = 16;

#[derive(Clone, Copy, Debug)]
enum V { Plain, FixedFile, FixedBuf, Both }

fn run(path: &str, write: bool, v: V, qd: usize, ops: usize) -> f64 {
    let f = OpenOptions::new().read(true).write(true).open(path).unwrap();
    let mut ring = IoUring::new(64).unwrap();
    let mut bufs: Vec<Vec<u8>> = (0..qd).map(|_| vec![7u8; BLOCK]).collect();
    let fixed_file = matches!(v, V::FixedFile | V::Both);
    let fixed_buf = matches!(v, V::FixedBuf | V::Both);
    if fixed_file {
        ring.submitter().register_files(&[f.as_raw_fd()]).unwrap();
    }
    if fixed_buf {
        let iov: Vec<libc::iovec> =
            bufs.iter_mut().map(|b| libc::iovec { iov_base: b.as_mut_ptr() as *mut _, iov_len: BLOCK }).collect();
        unsafe { ring.submitter().register_buffers(&iov).unwrap() };
    }
    let mut off = 0u64;
    let mut sqe = |i: usize, off: u64| {
        let p = bufs[i].as_mut_ptr();
        let e = match (write, fixed_buf, fixed_file) {
            (false, false, false) => opcode::Read::new(types::Fd(f.as_raw_fd()), p, BLOCK as u32).offset(off).build(),
            (false, false, true) => opcode::Read::new(types::Fixed(0), p, BLOCK as u32).offset(off).build(),
            (false, true, false) => opcode::ReadFixed::new(types::Fd(f.as_raw_fd()), p, BLOCK as u32, i as u16).offset(off).build(),
            (false, true, true) => opcode::ReadFixed::new(types::Fixed(0), p, BLOCK as u32, i as u16).offset(off).build(),
            (true, false, false) => opcode::Write::new(types::Fd(f.as_raw_fd()), p, BLOCK as u32).offset(off).build(),
            (true, false, true) => opcode::Write::new(types::Fixed(0), p, BLOCK as u32).offset(off).build(),
            (true, true, false) => opcode::WriteFixed::new(types::Fd(f.as_raw_fd()), p, BLOCK as u32, i as u16).offset(off).build(),
            (true, true, true) => opcode::WriteFixed::new(types::Fixed(0), p, BLOCK as u32, i as u16).offset(off).build(),
        };
        e.user_data(i as u64)
    };
    let t = Instant::now();
    let mut done = 0;
    let mut inflight = 0;
    let mut free: Vec<usize> = (0..qd).collect();
    while done < ops {
        while inflight < qd && done + inflight < ops {
            let i = free.pop().unwrap();
            let e = sqe(i, off);
            off = (off + BLOCK as u64) % (BLOCK as u64 * BLOCKS);
            unsafe { ring.submission().push(&e).unwrap() };
            inflight += 1;
        }
        ring.submit_and_wait(1).unwrap();
        for c in ring.completion() {
            assert_eq!(c.result(), BLOCK as i32, "{v:?}");
            free.push(c.user_data() as usize);
            inflight -= 1;
            done += 1;
        }
    }
    t.elapsed().as_nanos() as f64 / ops as f64
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rounds: usize = args[1].parse().unwrap();
    let paths = &args[2..];
    let _idle = std::thread::spawn(|| std::thread::park());
    for p in paths {
        std::fs::write(p, vec![1u8; BLOCK * BLOCKS as usize]).unwrap();
    }
    let vs = [V::Plain, V::FixedFile, V::FixedBuf, V::Both];
    let mut res: std::collections::BTreeMap<String, Vec<f64>> = Default::default();
    for r in 0..rounds {
        for p in paths {
            for write in [false, true] {
                for qd in [1usize, 32] {
                    for k in 0..4 {
                        let v = vs[(k + r) % 4];
                        let ops = if qd == 1 { 100_000 } else { 400_000 };
                        let ns = run(p, write, v, qd, ops);
                        let fs = if p.starts_with("/dev/shm") { "tmpfs" } else { "btrfs" };
                        let key = format!("{fs:5} {:5} qd{qd:<2} {v:?}", if write { "write" } else { "read" });
                        res.entry(key).or_default().push(ns);
                    }
                }
            }
        }
    }
    for (k, mut v) in res {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{k:32} median {:8.1} ns/op  min {:8.1}  max {:8.1}  n={}", v[v.len() / 2], v[0], v[v.len() - 1], v.len());
    }
}
