//! The RawCall decoders on arbitrary input (plan §6.3, M3): a call record
//! and mock guest memory built from the fuzzer's bytes must decode to a
//! request or an error status, never panic or overflow. Broker and local
//! decoders both run, so every call meets both, and copy-out runs on a
//! reply built from the decoded output pointers.
//!
//! Input: 2 bytes of shape, 16 argument selectors, then the bytes of two
//! mapped regions (up to 4 KiB each) and of raw argument values.

#![no_main]

use guest_mem::{GuestPtr, VecMemory};
use libfuzzer_sys::fuzz_target;
use nt_abi::{Limits, NtReply, NtRequest, Output};
use nt_types::{MAX_ARGS, NtStatus, RawCall, SYSCALLS};

/// Where the two regions are mapped: one low, one ending at the top of the
/// address space, so pointers near both ends are exercised.
const REGION_A: u64 = 0x1_0000;
const REGION_B: u64 = u64::MAX - 0xFFF;
const REGION_LEN: usize = 0x1000;

fn u64_from(bytes: &[u8]) -> u64 {
    let mut b = [0u8; 8];
    let n = bytes.len().min(8);
    b[..n].copy_from_slice(&bytes[..n]);
    u64::from_le_bytes(b)
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 2 + MAX_ARGS {
        return;
    }
    let (shape, rest) = data.split_at(2);
    let (selectors, rest) = rest.split_at(MAX_ARGS);
    let a_len = rest.len().min(REGION_LEN);
    let (region_a, rest) = rest.split_at(a_len);
    let b_len = rest.len().min(REGION_LEN);
    let (region_b, raw) = rest.split_at(b_len);

    let mem = VecMemory::new();
    if !region_a.is_empty() {
        mem.map_bytes(REGION_A, region_a);
    }
    if !region_b.is_empty() {
        mem.map_bytes(REGION_B, region_b);
    }

    // Mostly real calls with the right argument count; sometimes anything.
    let desc = &SYSCALLS[shape[0] as usize % SYSCALLS.len()];
    let nr = if shape[1] & 0x80 != 0 { u64_from(raw) as u32 } else { desc.nr as u32 };
    let argc = if shape[1] & 0x40 != 0 { shape[1] as u32 & 0x1F } else { desc.argc };
    let mut args = [0u64; MAX_ARGS];
    for (i, (a, &sel)) in args.iter_mut().zip(selectors).enumerate() {
        let off = (sel >> 2) as u64 * 8;
        *a = match sel & 3 {
            0 => 0,
            1 => REGION_A + off,
            2 => REGION_B.wrapping_add(off),
            _ => u64_from(raw.get(i * 8..).unwrap_or(&[])),
        };
    }
    let call = RawCall { nr, argc, args };
    assert_eq!(RawCall::from_bytes(&call.to_bytes()), call);

    let limits = Limits { max_io_len: 1 << 16, max_info_len: 1 << 12 };
    match nt_abi::decode(&call, &mem, &limits) {
        Ok(NtRequest::ReadFile { io_status, buffer, length, .. }) => {
            let data = vec![0x5A; length.min(64)];
            let _ = nt_abi::complete(&NtReply::io_data(NtStatus::SUCCESS, buffer, data, io_status), &mem);
        }
        Ok(NtRequest::CreateFile(cf)) => {
            let reply = NtReply::Created { handle: nt_types::Handle(16), handle_out: cf.handle_out, io_status: cf.io_status, information: 2 };
            let _ = nt_abi::complete(&reply, &mem);
        }
        Ok(NtRequest::QueryDirectoryFile { io_status, buffer, length, .. }) => {
            let data = vec![0xA5; (length as usize).min(96)];
            let _ = nt_abi::complete(&NtReply::io_data(NtStatus::SUCCESS, buffer, data, io_status), &mem);
        }
        Ok(NtRequest::DuplicateObject { target_out: Some(handle_out), .. }) => {
            let reply = NtReply::Handle { status: NtStatus::SUCCESS, handle: nt_types::Handle(20), handle_out, extra: Vec::new() };
            let _ = nt_abi::complete(&reply, &mem);
        }
        Ok(NtRequest::CreateSync { handle_out, .. } | NtRequest::OpenSync { handle_out, .. }) => {
            let reply = NtReply::Handle { status: NtStatus::OBJECT_NAME_EXISTS, handle: nt_types::Handle(24), handle_out, extra: Vec::new() };
            let _ = nt_abi::complete(&reply, &mem);
        }
        Ok(NtRequest::CreateThread { handle_out, info_out, .. }) => {
            // The thread info goes out first; the handle is orphaned if it
            // cannot be written.
            let extra = vec![Output::new(info_out.addr(), vec![0x11; 16])];
            let reply = NtReply::Handle { status: NtStatus::SUCCESS, handle: nt_types::Handle(28), handle_out, extra };
            let _ = nt_abi::complete(&reply, &mem);
        }
        Ok(NtRequest::QueryInformationThread { buffer, length, return_length, .. }) => {
            let mut outputs = vec![Output::new(buffer.addr(), vec![0x22; (length as usize).min(48)])];
            if let Some(rl) = return_length {
                outputs.push(Output::u32(rl, length));
            }
            let _ = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &mem);
        }
        Ok(_) | Err(_) => {}
    }
    match nt_abi::local::decode(&call, &mem) {
        Ok(nt_abi::local::LocalRequest::QueryVirtualMemory { buffer, return_length, .. }) => {
            let mut outputs = vec![Output::new(buffer.addr(), vec![0; 48])];
            if let Some(rl) = return_length {
                outputs.push(Output::u64(rl, 48));
            }
            let _ = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &mem);
        }
        Ok(nt_abi::local::LocalRequest::CreateThread(ct)) => {
            let mut outputs = vec![Output::u64(ct.handle_out, 32)];
            if let Some(p) = ct.client_id_out {
                outputs.push(Output::new(p.addr(), vec![0x33; 16]));
            }
            if let Some(p) = ct.teb_out {
                outputs.push(Output::u64(p, 0x7000));
            }
            let _ = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &mem);
        }
        Ok(nt_abi::local::LocalRequest::LockLoaderLock { disposition, cookie, .. }) => {
            let mut outputs = vec![Output::u64(cookie, 1)];
            if let Some(d) = disposition {
                outputs.push(Output::u32(d, 1));
            }
            let _ = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &mem);
        }
        _ => {}
    }
    let _ = GuestPtr::<u8>::null();
});
