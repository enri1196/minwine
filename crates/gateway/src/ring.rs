//! The split gateway (plan §5 M5, D63 to D67).
//!
//! The guest child and the broker share a ring (`sys::ring`): one slot per
//! guest thread, each with a request and a response counter. The child's
//! side is [`RingGateway`], an [`NtGateway`] like the in-process one, so
//! the runtime does not change. The broker's side is [`RingServer`]: one
//! worker per slot, and a supervisor on the child's pidfd.
//!
//! **The protocol (D64).** For call `n + 1` on a slot, the calling thread
//! writes the `RawCall`, sets `req_seq = n + 1` and waits for `resp_seq`
//! to reach it. The slot's worker waits until `req_seq` moves; any value
//! but `n + 1` means the guest corrupted the ring, and the child is
//! killed. Otherwise the worker copies the record once, handles it (the
//! same decode, policy and copy-out as [`InProcessGateway`]) and writes
//! the reply. The identity of the caller comes from the slot, never from
//! the record (D65).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nt_types::{NtStatus, RawCall};
use sys::ring::process::{Child, ChildStatus};
use sys::ring::{ExitRecord, REPLY_EXIT, REPLY_RETURN, Ring};

use crate::{CallCtx, Completion, InProcessGateway, NtGateway};

/// The slot of the main thread (D65).
pub const MAIN_SLOT: u32 = 0;

/// The counters of a fresh slot (D64, D65). Both sides start from it
/// rather than from what the slot holds, which the other side may already
/// have moved.
pub const FRESH_SEQ: u32 = 0;

/// How long the child may run on after the broker recorded its exit
/// before it is killed (D67).
pub const EXIT_GRACE: Duration = Duration::from_secs(1);

/// How long the supervisor waits for the workers once the child is gone;
/// after that it leaves the child unreaped (D67).
pub const WORKER_GRACE: Duration = Duration::from_secs(2);

/// What the broker gives the child before it starts (D65): no host paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bootstrap {
    pub process_id: u32,
    pub main_thread_id: u32,
    pub number_of_processors: u32,
    /// The exe is `C:\app\<file_name>`.
    pub file_name: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl Bootstrap {
    /// Little-endian, length-prefixed: three `u32`s, the file name, the
    /// argument count and arguments, the variable count and name/value
    /// pairs. Strings are a `u32` byte length and UTF-8.
    pub fn encode(&self) -> Vec<u8> {
        fn put_str(out: &mut Vec<u8>, s: &str) {
            out.extend((s.len() as u32).to_le_bytes());
            out.extend(s.as_bytes());
        }
        let mut out = Vec::new();
        for v in [self.process_id, self.main_thread_id, self.number_of_processors] {
            out.extend(v.to_le_bytes());
        }
        put_str(&mut out, &self.file_name);
        out.extend((self.args.len() as u32).to_le_bytes());
        for a in &self.args {
            put_str(&mut out, a);
        }
        out.extend((self.env.len() as u32).to_le_bytes());
        for (k, v) in &self.env {
            put_str(&mut out, k);
            put_str(&mut out, v);
        }
        out
    }

    /// The inverse of [`Bootstrap::encode`]. Every length is checked
    /// against what is left, and trailing bytes are refused.
    pub fn decode(bytes: &[u8]) -> Result<Bootstrap, String> {
        struct R<'a>(&'a [u8]);
        impl R<'_> {
            fn u32(&mut self) -> Result<u32, String> {
                let (h, t) = self.0.split_first_chunk::<4>().ok_or("truncated bootstrap")?;
                self.0 = t;
                Ok(u32::from_le_bytes(*h))
            }
            fn str(&mut self) -> Result<String, String> {
                let n = self.u32()? as usize;
                if n > self.0.len() {
                    return Err("bootstrap string past the end".into());
                }
                let (h, t) = self.0.split_at(n);
                self.0 = t;
                String::from_utf8(h.to_vec()).map_err(|_| "bootstrap string is not UTF-8".into())
            }
            fn count(&mut self) -> Result<usize, String> {
                // Each item takes at least 4 bytes.
                let n = self.u32()? as usize;
                if n > self.0.len() / 4 { Err("bootstrap count past the end".into()) } else { Ok(n) }
            }
        }
        let mut r = R(bytes);
        let (process_id, main_thread_id, number_of_processors) = (r.u32()?, r.u32()?, r.u32()?);
        let file_name = r.str()?;
        let args = (0..r.count()?).map(|_| r.str()).collect::<Result<_, _>>()?;
        let env = (0..r.count()?).map(|_| Ok((r.str()?, r.str()?))).collect::<Result<_, String>>()?;
        if !r.0.is_empty() {
            return Err("trailing bytes after the bootstrap".into());
        }
        Ok(Bootstrap { process_id, main_thread_id, number_of_processors, file_name, args, env })
    }
}

/// The child's side: calls go to the broker through the thread's slot.
#[derive(Debug)]
pub struct RingGateway {
    ring: Arc<Ring>,
    slot: u32,
    /// The last request number posted.
    seq: AtomicU32,
    /// A request is outstanding. The runtime never runs guest code while
    /// one is (D65), so a second call meanwhile is an internal error, not
    /// a request that would overwrite the first.
    busy: AtomicBool,
}

impl RingGateway {
    /// The gateway for a fresh `slot` of `ring` (M5: the main thread's
    /// slot).
    pub fn new(ring: Arc<Ring>, slot: u32) -> Self {
        RingGateway { ring, slot, seq: AtomicU32::new(FRESH_SEQ), busy: AtomicBool::new(false) }
    }
}

impl NtGateway for RingGateway {
    /// `ctx` is ignored: the broker takes the caller's identity from the
    /// slot (D65).
    fn call(&self, _ctx: CallCtx, call: &RawCall) -> Completion {
        let Some(slot) = self.ring.slot(self.slot) else { return Completion::Return(NtStatus::INTERNAL_ERROR) };
        if self.busy.swap(true, Ordering::Acquire) {
            return Completion::Return(NtStatus::INTERNAL_ERROR);
        }
        let seq = self.seq.load(Ordering::Relaxed).wrapping_add(1);
        self.seq.store(seq, Ordering::Relaxed);
        slot.post_request(&call.to_bytes(), seq);
        loop {
            let seen = slot.resp_seq();
            if seen == seq {
                break;
            }
            slot.wait_reply(seen, None);
        }
        let (kind, status) = slot.reply();
        self.busy.store(false, Ordering::Release);
        if kind == REPLY_EXIT { Completion::ExitProcess(status) } else { Completion::Return(NtStatus(status)) }
    }
}

/// Why the broker ended the child itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The guest corrupted a slot's counters (D64): `STATUS_FAIL_FAST_EXCEPTION`.
    ProtocolViolation { slot: u32 },
    /// A broker handler panicked (plan §8, invariant 10): `STATUS_INTERNAL_ERROR`.
    BrokerPanic(String),
}

/// How the child ended, for the exit code (D66).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The broker's own reason, if it killed the child.
    pub verdict: Option<Verdict>,
    /// The status `NtTerminateProcess` recorded.
    pub exit_status: Option<u32>,
    /// The ring's exit record (guest-written).
    pub record: Option<ExitRecord>,
    /// The child's own status.
    pub child: ChildStatus,
    /// Whether the child was reaped (every worker stopped in time).
    pub reaped: bool,
}

/// State shared by the workers and the supervisor.
#[derive(Debug)]
struct Shared {
    ring: Arc<Ring>,
    core: Arc<InProcessGateway>,
    child: Child,
    /// The child is gone: workers stop.
    cancel: AtomicBool,
    verdict: Mutex<Option<Verdict>>,
    /// When the broker recorded the exit; from then on no slot is served.
    exited: Mutex<Option<Instant>>,
}

impl Shared {
    fn give_verdict(&self, v: Verdict) {
        let mut g = self.verdict.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert(v);
        drop(g);
        let _ = self.child.kill();
    }

    fn has_exited(&self) -> bool {
        self.exited.lock().unwrap_or_else(|p| p.into_inner()).is_some()
    }
}

/// The broker's side: serves the child's slots until it is gone.
#[derive(Debug)]
pub struct RingServer {
    ring: Arc<Ring>,
    core: Arc<InProcessGateway>,
    /// The guest-visible process id, and each served slot's thread id.
    process_id: u32,
    threads: Vec<(u32, u32)>,
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default()
}

impl RingServer {
    /// `core` is the broker with guest memory over the child (D65);
    /// the main thread's slot has `main_thread_id`.
    pub fn new(ring: Arc<Ring>, core: Arc<InProcessGateway>, process_id: u32, main_thread_id: u32) -> Self {
        RingServer { ring, core, process_id, threads: vec![(MAIN_SLOT, main_thread_id)] }
    }

    /// Serve until the child exits; then stop the workers and reap it if
    /// they all stopped (D65, D66).
    pub fn serve(self, child: Child) -> Outcome {
        let shared = Arc::new(Shared {
            ring: self.ring,
            core: self.core,
            child,
            cancel: AtomicBool::new(false),
            verdict: Mutex::new(None),
            exited: Mutex::new(None),
        });
        let mut workers = Vec::new();
        for &(slot, tid) in &self.threads {
            let ctx = CallCtx { pid: self.process_id, tid };
            let s = shared.clone();
            let spawned =
                std::thread::Builder::new().name(format!("minwine-slot-{slot}")).spawn(move || worker(&s, slot, ctx));
            match spawned {
                Ok(h) => workers.push((slot, h)),
                Err(e) => shared.give_verdict(Verdict::BrokerPanic(format!("starting a worker: {e}"))),
            }
        }
        let status = supervise(&shared);
        // The child is gone: nothing else writes the ring now. Wake every
        // worker with a counter value it cannot mistake for a request.
        shared.cancel.store(true, Ordering::Release);
        for (slot, _) in &workers {
            if let Some(s) = shared.ring.slot(*slot) {
                s.store_req_seq(s.req_seq() ^ 0x8000_0000);
            }
        }
        let deadline = Instant::now() + WORKER_GRACE;
        while workers.iter().any(|(_, h)| !h.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let all_stopped = workers.iter().all(|(_, h)| h.is_finished());
        if all_stopped {
            for (_, h) in workers {
                let _ = h.join();
            }
        }
        // A worker still inside a host call (a blocking read) may yet
        // write to the child's pid: leave it unreaped, so the pid cannot
        // be reused, and let the caller exit (D67).
        let reaped = all_stopped && shared.child.reap().is_ok();
        let verdict = shared.verdict.lock().unwrap_or_else(|p| p.into_inner()).clone();
        Outcome {
            verdict,
            exit_status: shared.core.with_broker(|b| b.exit_status()),
            record: shared.ring.exit_record(),
            child: status,
            reaped,
        }
    }
}

/// Wait for the child to exit; kill it if it outlives its recorded exit
/// by [`EXIT_GRACE`].
fn supervise(shared: &Shared) -> ChildStatus {
    loop {
        match shared.child.wait_exit(Some(Duration::from_millis(100))) {
            Ok(Some(status)) => return status,
            Ok(None) => {}
            // Cannot watch it any more: end it, then wait for that.
            Err(_) => {
                let _ = shared.child.kill();
            }
        }
        let exited = *shared.exited.lock().unwrap_or_else(|p| p.into_inner());
        if exited.is_some_and(|t| t.elapsed() >= EXIT_GRACE) {
            let _ = shared.child.kill();
        }
    }
}

/// Serve one slot.
fn worker(shared: &Shared, slot_nr: u32, ctx: CallCtx) {
    let Some(slot) = shared.ring.slot(slot_nr) else { return };
    let mut last = FRESH_SEQ;
    loop {
        if shared.cancel.load(Ordering::Acquire) || shared.has_exited() {
            return;
        }
        let seq = slot.req_seq();
        if seq == last {
            // The timeout is only a backstop: the supervisor wakes us.
            slot.wait_request(last, Some(Duration::from_secs(1)));
            continue;
        }
        if seq != last.wrapping_add(1) {
            shared.give_verdict(Verdict::ProtocolViolation { slot: slot_nr });
            return;
        }
        // Copied once; the slot is not read again for this call.
        let call = RawCall::from_bytes(&slot.read_call());
        match catch_unwind(AssertUnwindSafe(|| shared.core.call(ctx, &call))) {
            Err(p) => {
                shared.give_verdict(Verdict::BrokerPanic(panic_text(&*p)));
                return;
            }
            Ok(Completion::Return(s)) => slot.post_reply(REPLY_RETURN, s.to_raw(), seq),
            Ok(Completion::ExitProcess(code)) => {
                // Recorded by the broker; from now on no slot is served.
                *shared.exited.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
                slot.post_reply(REPLY_EXIT, code, seq);
                return;
            }
        }
        last = seq;
    }
}

#[cfg(test)]
mod tests;
