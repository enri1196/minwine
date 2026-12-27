//! Debug events (D1326): the forms `DBGUI_WAIT_STATE_CHANGE` has, and the
//! `DEBUG_EVENT` made of it. The layouts are phnt's and winbase.h's.

use nt_types::debug::{
    DebugEvent, PRINT_EXCEPTION, PRINT_EXCEPTION_WIDE, RIP_EXCEPTION, WaitStateChange, event, info, state,
};
use nt_types::{Ptr, narrow, pick};

/// The x86 structure's `ULONG`s.
pub const WORDS32: usize = 24;
/// Its union's first.
const U: usize = 3;

/// The words an exception's `u64`s become in the x86 union: code, flags, the
/// next record, the address, the count and 15 parameters.
const EXCEPTION_WORDS: usize = 20;

/// Where the words of the x86 union go in [`WaitStateChange::info`], in half
/// `u64`s, for the events without an exception: phnt's structures, whose
/// handles and addresses are 4 bytes there.
fn places(new_state: u32) -> &'static [usize] {
    match new_state {
        // HandleToThread, SubSystemKey, StartAddress.
        state::CREATE_THREAD => &[0, 2, 4],
        // HandleToProcess, HandleToThread, SubSystemKey, FileHandle,
        // BaseOfImage, DebugInfoFileOffset, DebugInfoSize, SubSystemKey,
        // StartAddress.
        state::CREATE_PROCESS => &[0, 2, 4, 6, 8, 10, 11, 12, 14],
        // FileHandle, BaseOfDll, DebugInfoFileOffset, DebugInfoSize,
        // NamePointer.
        state::LOAD_DLL => &[0, 2, 4, 5, 6],
        state::EXIT_THREAD | state::EXIT_PROCESS | state::UNLOAD_DLL => &[0],
        _ => &[],
    }
}

fn is_exception(new_state: u32) -> bool {
    matches!(new_state, state::EXCEPTION | state::BREAKPOINT | state::SINGLE_STEP)
}

/// The x86 `DBGUI_WAIT_STATE_CHANGE` of `w`.
pub fn narrow32(w: &WaitStateChange) -> [u32; WORDS32] {
    let mut out = [0; WORDS32];
    (out[0], out[1], out[2]) = (w.new_state, w.process_id as u32, w.thread_id as u32);
    let half = |i: usize| (w.info[i / 2] >> (32 * (i % 2))) as u32;
    if is_exception(w.new_state) {
        (out[U], out[U + 1]) = (half(0), half(1));
        for i in 2..EXCEPTION_WORDS {
            out[U + i] = w.info[i - 1] as u32;
        }
        out[U + EXCEPTION_WORDS] = w.info[info::FIRST_CHANCE] as u32;
    }
    for (i, &p) in places(w.new_state).iter().enumerate() {
        out[U + i] = half(p);
    }
    out
}

/// The x64 form of the x86 structure `w`.
pub fn widen32(w: &[u32; WORDS32]) -> WaitStateChange {
    let mut out = WaitStateChange {
        new_state: w[0],
        process_id: w[1].into(),
        thread_id: w[2].into(),
        ..WaitStateChange::default()
    };
    if is_exception(w[0]) {
        out.info[0] = u64::from(w[U]) | u64::from(w[U + 1]) << 32;
        for i in 2..EXCEPTION_WORDS {
            out.info[i - 1] = w[U + i].into();
        }
        out.info[info::FIRST_CHANCE] = w[U + EXCEPTION_WORDS].into();
    }
    for (i, &p) in places(w[0]).iter().enumerate() {
        out.info[p / 2] |= u64::from(w[U + i]) << (32 * (p % 2));
    }
    out
}

/// `DbgUiConvertStateChangeStructure`, and with `wide` the `Ex` one, which
/// leaves an `OutputDebugStringW` string in Unicode, with its length in bytes
/// (native run 52106714478, D1417). `local_base` is the
/// thread's `lpThreadLocalBase`, asked for the events that have one. `None`:
/// `NewState` is none of an event's.
pub fn event_of(w: &WaitStateChange, wide: bool, local_base: impl FnOnce() -> u64) -> Option<DebugEvent> {
    let mut e = DebugEvent { process_id: w.process_id as u32, thread_id: w.thread_id as u32, ..DebugEvent::default() };
    let i = &w.info;
    // Two ULONGs, side by side in a pointer's place or one after the other.
    let pair = |u: &mut [Ptr], at: usize, v: u64| {
        u[at] = narrow(v);
        if pick(8, 4) == 4 {
            u[at + 1] = narrow(v >> 32);
        }
    };
    // The place of a member behind one such pair.
    let after = |n: usize| n + pick(0, 1);
    match w.new_state {
        s if is_exception(s) => {
            let code = i[info::EXCEPTION_CODE] as u32;
            let p = &i[info::EXCEPTION_PARAMETERS..];
            let string = |e: &mut DebugEvent, address: u64, length: u64, unicode: bool| {
                e.code = event::OUTPUT_DEBUG_STRING;
                e.u[0] = narrow(address);
                // Two WORDs: fUnicode, nDebugStringLength.
                e.u[1] = narrow(u64::from(unicode) | (length & 0xFFFF) << 16);
            };
            match code {
                PRINT_EXCEPTION => string(&mut e, p[1], p[0], false),
                PRINT_EXCEPTION_WIDE if wide => string(&mut e, p[1], 2 * p[0], true),
                PRINT_EXCEPTION_WIDE => string(&mut e, p[3], p[2], false),
                RIP_EXCEPTION => {
                    e.code = event::RIP;
                    // dwError, dwType.
                    pair(&mut e.u, 0, p[0] & 0xFFFF_FFFF | p[1] << 32);
                }
                _ => {
                    e.code = event::EXCEPTION;
                    pair(&mut e.u, 0, i[info::EXCEPTION_CODE]);
                    for n in 1..info::FIRST_CHANCE {
                        e.u[after(n)] = narrow(i[n]);
                    }
                    e.u[after(info::FIRST_CHANCE)] = i[info::FIRST_CHANCE] as Ptr;
                }
            }
        }
        state::CREATE_THREAD => {
            e.code = event::CREATE_THREAD;
            e.u[0] = narrow(i[info::THREAD_HANDLE]);
            e.u[1] = narrow(local_base());
            e.u[2] = narrow(i[info::THREAD_START]);
        }
        state::CREATE_PROCESS => {
            e.code = event::CREATE_PROCESS;
            e.u[0] = narrow(i[info::PROCESS_FILE]);
            e.u[1] = narrow(i[info::PROCESS_HANDLE]);
            e.u[2] = narrow(i[info::PROCESS_THREAD]);
            e.u[3] = narrow(i[info::PROCESS_BASE]);
            pair(&mut e.u, 4, i[info::PROCESS_DEBUG_INFO]);
            e.u[after(5)] = narrow(local_base());
            e.u[after(6)] = narrow(i[info::PROCESS_START]);
            // lpImageName stays NULL, which Learn allows, and fUnicode is set
            // all the same (inferred from published descriptions).
            e.u[after(8)] = 1;
        }
        state::EXIT_THREAD | state::EXIT_PROCESS => {
            e.code = if w.new_state == state::EXIT_THREAD { event::EXIT_THREAD } else { event::EXIT_PROCESS };
            e.u[0] = narrow(i[0] & 0xFFFF_FFFF);
        }
        state::LOAD_DLL => {
            e.code = event::LOAD_DLL;
            e.u[0] = narrow(i[info::DLL_FILE]);
            e.u[1] = narrow(i[info::DLL_BASE]);
            pair(&mut e.u, 2, i[info::DLL_DEBUG_INFO]);
            e.u[after(3)] = narrow(i[info::DLL_NAME]);
            e.u[after(4)] = 1;
        }
        state::UNLOAD_DLL => {
            e.code = event::UNLOAD_DLL;
            e.u[0] = narrow(i[0]);
        }
        _ => return None,
    }
    Some(e)
}

/// The components `DbgPrintEx` knows, and the one among them whose texts are
/// all shown (native run 52106714478, D1417).
const COMPONENTS: u32 = 156;
const ALL_SHOWN: u32 = 120;
/// `Kd_WIN2000_Mask`, which every component's mask is combined with: errors
/// alone (Learn's default).
const WIN2000_MASK: u32 = 1;

/// `NtQueryDebugFilterState`: is a text of `level` shown? None of a component
/// there is not. Learn: a level below 32 is the number of a bit, any other
/// the bits themselves, and a component shows nothing of its own unless the
/// registry or a kernel debugger says so.
pub fn shown(component: u32, level: u32) -> bool {
    let bits = if level < 32 { 1 << level } else { level };
    component < COMPONENTS && (component == ALL_SHOWN || bits & WIN2000_MASK != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(new_state: u32, info: &[u64]) -> WaitStateChange {
        let mut w = WaitStateChange { new_state, process_id: 0x30, thread_id: 0x34, ..WaitStateChange::default() };
        w.info[..info.len()].copy_from_slice(info);
        w
    }

    /// Every state there and back through the x86 form.
    #[test]
    fn the_x86_form_keeps_everything_32_bit() {
        let mut exception: [u64; 20] = core::array::from_fn(|i| (i as u64 + 1) * 0x11);
        exception[0] = 0xC000_0005 | 1 << 32;
        for s in [state::EXCEPTION, state::BREAKPOINT, state::SINGLE_STEP] {
            let w = change(s, &exception);
            let n = narrow32(&w);
            // The record's 80 bytes from 12, FirstChance behind them.
            assert_eq!((n[0], n[1], n[2], n[3], n[4]), (s, 0x30, 0x34, 0xC000_0005, 1));
            assert_eq!((n[5], n[6], n[7], n[8], n[22], n[23]), (0x22, 0x33, 0x44, 0x55, 0x11 * 19, 0x11 * 20));
            assert_eq!(widen32(&n), w);
        }
        let process = [0x40, 0x44, 7, 0x48, 0x40_0000, 0x100 | 0x20 << 32, 8, 0x40_1000];
        let n = narrow32(&change(state::CREATE_PROCESS, &process));
        assert_eq!(n[3..12], [0x40, 0x44, 7, 0x48, 0x40_0000, 0x100, 0x20, 8, 0x40_1000]);
        assert_eq!(widen32(&n), change(state::CREATE_PROCESS, &process));
        let dll = [0x4C, 0x7000_0000, 5 | 6 << 32, 0x1234];
        let n = narrow32(&change(state::LOAD_DLL, &dll));
        assert_eq!(n[3..8], [0x4C, 0x7000_0000, 5, 6, 0x1234]);
        assert_eq!(widen32(&n), change(state::LOAD_DLL, &dll));
        for (s, i) in [(state::CREATE_THREAD, &[1u64, 2, 3][..]), (state::EXIT_THREAD, &[9]), (state::UNLOAD_DLL, &[9])]
        {
            assert_eq!(widen32(&narrow32(&change(s, i))), change(s, i));
        }
        assert_eq!(narrow32(&change(state::IDLE, &[1, 2]))[3..], [0; 21]);
    }

    fn event(w: &WaitStateChange, wide: bool) -> DebugEvent {
        let e = event_of(w, wide, || 0x7777).unwrap();
        assert_eq!((e.process_id, e.thread_id), (0x30, 0x34));
        e
    }

    #[test]
    fn events_have_winbase_s_layout() {
        let mut exception = [0u64; 20];
        exception[..6].copy_from_slice(&[0xC000_0005, 0, 0x1000, 2, 1, 0x10]);
        exception[19] = 1;
        let e = event(&change(state::EXCEPTION, &exception), false);
        assert_eq!((e.code, e.u), (event::EXCEPTION, exception));
        // The exceptions of the strings, and RtlRip's.
        let print = |code: u32, p: [u64; 4]| change(state::EXCEPTION, &[code.into(), 0, 0, 4, p[0], p[1], p[2], p[3]]);
        let w = print(PRINT_EXCEPTION, [4, 0x5000, 0, 0]);
        for wide in [false, true] {
            let e = event(&w, wide);
            assert_eq!((e.code, e.u[0], e.u[1]), (event::OUTPUT_DEBUG_STRING, 0x5000, 4 << 16));
        }
        let w = print(PRINT_EXCEPTION_WIDE, [4, 0x5000, 5, 0x6000]);
        let e = event(&w, true);
        assert_eq!((e.code, e.u[0], e.u[1]), (event::OUTPUT_DEBUG_STRING, 0x5000, 8 << 16 | 1));
        let e = event(&w, false);
        assert_eq!((e.u[0], e.u[1]), (0x6000, 5 << 16));
        // nDebugStringLength is a WORD.
        assert_eq!(event(&print(PRINT_EXCEPTION, [0x1_0003, 1, 0, 0]), false).u[1], 3 << 16);
        let e = event(&print(RIP_EXCEPTION, [5, 1, 0, 0]), false);
        assert_eq!((e.code, e.u[0]), (event::RIP, 5 | 1 << 32));
        let e = event(&change(state::CREATE_THREAD, &[0x40, 0, 0x1234]), false);
        assert_eq!((e.code, &e.u[..3]), (event::CREATE_THREAD, &[0x40, 0x7777, 0x1234][..]));
        let e = event(&change(state::CREATE_PROCESS, &[1, 2, 0, 3, 4, 5, 0, 6]), false);
        assert_eq!((e.code, &e.u[..9]), (event::CREATE_PROCESS, &[3, 1, 2, 4, 5, 0x7777, 6, 0, 1][..]));
        let e = event(&change(state::LOAD_DLL, &[1, 2, 3, 4]), false);
        assert_eq!((e.code, &e.u[..5]), (event::LOAD_DLL, &[1, 2, 3, 4, 1][..]));
        let e = event(&change(state::UNLOAD_DLL, &[0x7000]), false);
        assert_eq!((e.code, e.u[0]), (event::UNLOAD_DLL, 0x7000));
        let e = event(&change(state::EXIT_THREAD, &[3]), false);
        assert_eq!((e.code, e.u[0]), (event::EXIT_THREAD, 3));
        assert_eq!(event(&change(state::EXIT_PROCESS, &[3]), false).code, event::EXIT_PROCESS);
        for s in [state::IDLE, state::REPLY_PENDING, 11, u32::MAX] {
            assert_eq!(event_of(&change(s, &[]), false, || 0), None);
        }
    }

    #[test]
    fn only_errors_are_shown() {
        assert_eq!([0, 1, 2, 3, 31].map(|l| shown(101, l)), [true, false, false, false, false]);
        assert_eq!([0x8000_0001, 0x8000_0000, 32, 33].map(|l| shown(0, l)), [true, false, false, true]);
        // Native run 52106714478, D1417.
        assert_eq!([119, 120, 121, 155].map(|c| shown(c, 3)), [false, true, false, false]);
        assert_eq!([155, 156, u32::MAX - 1, u32::MAX].map(|c| shown(c, 0)), [true, false, false, false]);
    }
}
