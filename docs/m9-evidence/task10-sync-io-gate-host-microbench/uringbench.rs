// Host micro-benchmark: a synchronous read/write done (a) directly with
// pread/pwrite on the caller, (b) through one reactor thread with an io_uring
// ring woken by an eventfd POLL_ADD (minwine's D257 shape), with the caller
// parking or spinning first, (c) on a per-thread ring the caller submits and
// reaps itself.
use io_uring::{IoUring, opcode, types::Fd};
use std::collections::VecDeque;
use std::fs::File;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Slot {
    done: AtomicBool,
    res: AtomicI32,
    thread: std::thread::Thread,
}

struct Job {
    fd: RawFd,
    write: bool,
    ptr: u64,
    len: u32,
    off: u64,
    slot: Arc<Slot>,
}
unsafe impl Send for Job {}

struct Reactor {
    q: Mutex<VecDeque<Job>>,
    efd: RawFd,
}

fn reactor_thread(r: Arc<Reactor>, entries: u32, flags: u32) {
    let mut b = IoUring::builder();
    if flags & 1 != 0 {
        b.setup_single_issuer();
    }
    if flags & 2 != 0 {
        b.setup_defer_taskrun();
    }
    let mut ring: IoUring = b.build(entries).unwrap();
    let poll = opcode::PollAdd::new(Fd(r.efd), libc::POLLIN as u32).build().user_data(0);
    unsafe { ring.submission().push(&poll).unwrap() };
    let mut slots: std::collections::HashMap<u64, Arc<Slot>> = Default::default();
    let mut next = 1u64;
    loop {
        ring.submit_and_wait(1).unwrap();
        let cqes: Vec<_> = ring.completion().map(|c: io_uring::cqueue::Entry| (c.user_data(), c.result())).collect();
        for (ud, res) in cqes {
            if ud == 0 {
                let mut v = 0u64;
                unsafe { libc::read(r.efd, &mut v as *mut u64 as *mut _, 8) };
                let jobs = std::mem::take(&mut *r.q.lock().unwrap());
                unsafe { ring.submission().push(&poll).unwrap() };
                for j in jobs {
                    let e = if j.write {
                        opcode::Write::new(Fd(j.fd), j.ptr as *const u8, j.len).offset(j.off).build()
                    } else {
                        opcode::Read::new(Fd(j.fd), j.ptr as *mut u8, j.len).offset(j.off).build()
                    };
                    let ud = next;
                    next += 1;
                    slots.insert(ud, j.slot);
                    unsafe { ring.submission().push(&e.user_data(ud)).unwrap() };
                }
            } else if let Some(s) = slots.remove(&ud) {
                s.res.store(res, Ordering::Relaxed);
                s.done.store(true, Ordering::Release);
                s.thread.unpark();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Direct,
    Reactor { spin: u32 },
    PerThread,
    NowaitFirst,
}
static FALLBACKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    static RING: std::cell::RefCell<Option<IoUring>> = const { std::cell::RefCell::new(None) };
}

fn op(mode: Mode, r: &Arc<Reactor>, f: &File, write: bool, buf: &mut [u8], off: u64) -> i32 {
    match mode {
        Mode::Direct => {
            if write {
                f.write_at(buf, off).unwrap() as i32
            } else {
                f.read_at(buf, off).unwrap() as i32
            }
        }
        Mode::Reactor { spin } => {
            let slot = Arc::new(Slot { done: AtomicBool::new(false), res: AtomicI32::new(0), thread: std::thread::current() });
            r.q.lock().unwrap().push_back(Job {
                fd: f.as_raw_fd(),
                write,
                ptr: buf.as_mut_ptr() as u64,
                len: buf.len() as u32,
                off,
                slot: slot.clone(),
            });
            let one = 1u64;
            unsafe { libc::write(r.efd, &one as *const u64 as *const _, 8) };
            let mut i = 0;
            while !slot.done.load(Ordering::Acquire) {
                if i < spin {
                    std::hint::spin_loop();
                    i += 1;
                } else {
                    std::thread::park();
                }
            }
            slot.res.load(Ordering::Relaxed)
        }
        Mode::NowaitFirst => {
            let iov = libc::iovec { iov_base: buf.as_mut_ptr() as *mut _, iov_len: buf.len() };
            let n = unsafe {
                if write { libc::pwritev2(f.as_raw_fd(), &iov, 1, off as i64, libc::RWF_NOWAIT) }
                else { libc::preadv2(f.as_raw_fd(), &iov, 1, off as i64, libc::RWF_NOWAIT) }
            };
            if n >= 0 && (n as usize == buf.len() || !write) { return n as i32; }
            FALLBACKS.fetch_add(1, Ordering::Relaxed);
            op(Mode::Reactor { spin: 0 }, r, f, write, buf, off)
        }
        Mode::PerThread => RING.with(|cell| {
            let mut g = cell.borrow_mut();
            let ring = g.get_or_insert_with(|| IoUring::builder().setup_single_issuer().build(8).unwrap());
            let e = if write {
                opcode::Write::new(Fd(f.as_raw_fd()), buf.as_ptr(), buf.len() as u32).offset(off).build()
            } else {
                opcode::Read::new(Fd(f.as_raw_fd()), buf.as_mut_ptr(), buf.len() as u32).offset(off).build()
            };
            unsafe { ring.submission().push(&e.user_data(7)).unwrap() };
            ring.submit_and_wait(1).unwrap();
            let c = ring.completion().next().unwrap();
            c.result()
        }),
    }
}

fn median(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p95 = v[((v.len() as f64) * 0.95).ceil() as usize - 1];
    (v[v.len() / 2], p95)
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "/tmp".into());
    let path = format!("{dir}/uringbench.dat");
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
    f.write_all_at(&vec![7u8; 1 << 20], 0).unwrap();
    let f = Arc::new(f);
    let efd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
    let r = Arc::new(Reactor { q: Mutex::new(VecDeque::new()), efd });
    let flags: u32 = std::env::var("RFLAGS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    {
        let r = r.clone();
        std::thread::spawn(move || reactor_thread(r, 256, flags));
    }
    let modes = [
        ("direct", Mode::Direct),
        ("reactor-park", Mode::Reactor { spin: 0 }),
        ("reactor-spin20us", Mode::Reactor { spin: 20_000 }),
        ("per-thread-ring", Mode::PerThread),
        ("nowait-first", Mode::NowaitFirst),
    ];
    let runs = 9;
    // 1/2: 1 MiB sequential in chunk calls; 3: random 4K; 6': 64B write+read.
    let workloads: [(&str, usize, u8); 4] =
        [("seq-4k (1MiB)", 4096, 0), ("seq-64k (1MiB)", 65536, 0), ("rand-4k x256", 4096, 1), ("rw-64B x256", 64, 2)];
    for (name, chunk, kind) in workloads {
        for (mname, mode) in modes {
            let mut samples = Vec::new();
            for _ in 0..runs {
                let mut buf = vec![0u8; chunk];
                let mut seed = 12345u64;
                let t = Instant::now();
                let reps = 20;
                let mut ops = 0;
                for _ in 0..reps {
                    match kind {
                        0 => {
                            let mut off = 0;
                            while off < (1 << 20) {
                                assert_eq!(op(mode, &r, &f, false, &mut buf, off), chunk as i32);
                                off += chunk as u64;
                                ops += 1;
                            }
                        }
                        1 => {
                            for _ in 0..256 {
                                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                                let off = ((seed >> 33) % 256) * 4096;
                                assert_eq!(op(mode, &r, &f, false, &mut buf, off), 4096);
                                ops += 1;
                            }
                        }
                        _ => {
                            for i in 0..256u64 {
                                assert_eq!(op(mode, &r, &f, true, &mut buf, i * 64), 64);
                                assert_eq!(op(mode, &r, &f, false, &mut buf, i * 64), 64);
                                ops += 1;
                            }
                        }
                    }
                }
                samples.push(t.elapsed().as_nanos() as f64 / ops as f64);
            }
            let (m, p) = median(samples);
            let fb = FALLBACKS.swap(0, Ordering::Relaxed);
            println!("{name:16} {mname:18} median {m:9.0} ns/op  p95 {p:9.0}  fallbacks {fb}");
        }
    }
    // 5: 8 threads doing seq-4k at once.
    for (mname, mode) in modes {
        let mut samples = Vec::new();
        for _ in 0..runs {
            let t = Instant::now();
            let hs: Vec<_> = (0..8)
                .map(|_| {
                    let (r, f) = (r.clone(), f.clone());
                    std::thread::spawn(move || {
                        let mut buf = vec![0u8; 4096];
                        for _ in 0..10 {
                            let mut off = 0;
                            while off < (1 << 20) {
                                op(mode, &r, &f, false, &mut buf, off);
                                off += 4096;
                            }
                        }
                    })
                })
                .collect();
            for h in hs {
                h.join().unwrap();
            }
            samples.push(t.elapsed().as_nanos() as f64 / (8.0 * 10.0 * 256.0));
        }
        let (m, p) = median(samples);
        println!("{:16} {mname:18} median {m:9.0} ns/op  p95 {p:9.0}", "8thr seq-4k");
    }
    std::fs::remove_file(&path).ok();
}
