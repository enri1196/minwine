//! Posted messages and generated quit state, one queue per Windows thread.
use crate::CallCtx;
use std::collections::{BTreeMap, VecDeque};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub hwnd: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    pub time: u32,
    pub x: i32,
    pub y: i32,
}
impl Message {
    pub fn bytes(&self) -> [u8; 48] {
        let mut b = [0; 48];
        b[..8].copy_from_slice(&self.hwnd.to_le_bytes());
        b[8..12].copy_from_slice(&self.message.to_le_bytes());
        b[16..24].copy_from_slice(&self.wparam.to_le_bytes());
        b[24..32].copy_from_slice(&self.lparam.to_le_bytes());
        b[32..36].copy_from_slice(&self.time.to_le_bytes());
        b[36..40].copy_from_slice(&self.x.to_le_bytes());
        b[40..44].copy_from_slice(&self.y.to_le_bytes());
        b
    }
    pub fn read(mem: &dyn guest_mem::GuestMemory, p: u64) -> super::windows::Result<Self> {
        use super::windows::{bytes, quad, word};
        let b = bytes(mem, p, 48)?;
        Ok(Self {
            hwnd: quad(&b, 0),
            message: word(&b, 8),
            wparam: quad(&b, 16),
            lparam: quad(&b, 24),
            time: word(&b, 32),
            x: word(&b, 36) as i32,
            y: word(&b, 40) as i32,
        })
    }
}
#[derive(Debug, Default)]
struct Queue {
    posted: VecDeque<Message>,
    quit: Option<u32>,
}
#[derive(Debug, Default)]
pub struct Queues {
    threads: BTreeMap<(u32, u32), Queue>,
}
impl Queues {
    pub fn ensure(&mut self, ctx: CallCtx) {
        self.threads.entry((ctx.pid, ctx.tid)).or_default();
    }
    pub fn post(&mut self, ctx: CallCtx, m: Message) -> super::windows::Result<()> {
        let q = self.threads.entry((ctx.pid, ctx.tid)).or_default();
        if q.posted.len() >= 10000 {
            return Err(1816);
        }
        q.posted.push_back(m);
        Ok(())
    }
    pub fn quit(&mut self, ctx: CallCtx, code: u32) {
        self.threads.entry((ctx.pid, ctx.tid)).or_default().quit = Some(code);
    }
    pub fn peek(&mut self, ctx: CallCtx, hwnd: u64, min: u32, max: u32, remove: bool) -> Option<Message> {
        let q = self.threads.entry((ctx.pid, ctx.tid)).or_default();
        let pos = q.posted.iter().position(|m| {
            let window = hwnd == 0 || (hwnd == u64::MAX && m.hwnd == 0) || hwnd == m.hwnd;
            m.message == 0x12 || (window && ((min == 0 && max == 0) || (m.message >= min && m.message <= max)))
        });
        if let Some(p) = pos {
            return if remove { q.posted.remove(p) } else { q.posted.get(p).cloned() };
        }
        // WM_QUIT waits behind every other pending message on the thread, then comes
        // out whatever the filter is. Observed on Windows (M9 Task 04 queue probes).
        if !q.posted.is_empty() {
            return None;
        }
        let code = q.quit?;
        if remove {
            q.quit = None;
        }
        Some(Message { message: 0x12, wparam: u64::from(code), ..Message::default() })
    }
    pub fn remove_window(&mut self, hwnd: u64) {
        for q in self.threads.values_mut() {
            q.posted.retain(|m| m.hwnd != hwnd);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_queues_thread_messages_filters_no_remove_and_quit() {
        let a = CallCtx { pid: 1, tid: 1 };
        let b = CallCtx { pid: 1, tid: 2 };
        let mut q = Queues::default();
        q.post(a, Message { hwnd: 42, message: 0x401, ..Message::default() }).unwrap();
        q.post(a, Message { message: 0x402, ..Message::default() }).unwrap();
        q.quit(b, 77);
        assert_eq!(q.peek(b, 99, 999, 1000, true).unwrap().wparam, 77);
        assert!(q.peek(b, 0, 0, 0, true).is_none());
        assert_eq!(q.peek(a, u64::MAX, 0, 0, false).unwrap().message, 0x402);
        assert_eq!(q.peek(a, u64::MAX, 0, 0, true).unwrap().message, 0x402);
        assert!(q.peek(a, 42, 0x402, 0x403, true).is_none());
        q.quit(a, 9);
        assert_eq!(q.peek(a, 0, 0, 0, true).unwrap().message, 0x401);
        assert_eq!(q.peek(a, 42, 100, 200, false).unwrap().message, 0x12);
        assert_eq!(q.peek(a, u64::MAX, 100, 200, true).unwrap().wparam, 9);
        assert!(q.peek(a, 0, 0, 0, true).is_none());
    }

    #[test]
    fn quit_waits_for_pending_messages() {
        let a = CallCtx { pid: 1, tid: 1 };
        let mut q = Queues::default();
        // A pending message that the filter does not match holds back the quit.
        q.post(a, Message { message: 0x60, wparam: 5, lparam: 4, ..Message::default() }).unwrap();
        q.quit(a, 37);
        assert!(q.peek(a, 0, 0x8063, 0x8063, true).is_none());
        assert!(q.peek(a, 0, 0x8063, 0x8063, false).is_none());
        assert_eq!(q.peek(a, 0, 0, 0, false).unwrap().message, 0x60);
        assert_eq!(q.peek(a, 0, 0, 0, true).unwrap().message, 0x60);
        // With nothing else pending the quit comes out, whatever the filter.
        assert_eq!(q.peek(a, 0, 0x8063, 0x8063, true).unwrap().wparam, 37);
        assert!(q.peek(a, 0, 0, 0, true).is_none());

        // A matching message is returned first, then the quit.
        let b = CallCtx { pid: 1, tid: 2 };
        q.post(b, Message { message: 0x8063, ..Message::default() }).unwrap();
        q.quit(b, 38);
        assert_eq!(q.peek(b, 0, 0x8063, 0x8063, true).unwrap().message, 0x8063);
        assert_eq!(q.peek(b, 0, 0x8063, 0x8063, true).unwrap().wparam, 38);
    }
}
