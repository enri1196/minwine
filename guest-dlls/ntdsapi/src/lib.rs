//! Our ntdsapi.dll (M11, D956): the service principal name functions a
//! target program imports, `DsMakeSpnA`, `DsGetSpnA` and
//! `DsFreeSpnArrayA`. They compose strings only: no directory is asked.
//! The composition is the `spn` crate's (Learn, and the Windows answers
//! Wine's ntdsapi tests record); the computer's names come from
//! `GetComputerNameA` (NetBIOS) and `GetComputerNameExA` (DNS, fully
//! qualified).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::{self, GuestPtr};
use imports as im;
use nt_types::Ptr;
use spn::{ERROR_INVALID_PARAMETER, ERROR_SUCCESS, ServiceType, Spn};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `ComputerNameDnsFullyQualified`.
const DNS_FULLY_QUALIFIED: u32 = 3;
/// Room for a computer name and its NUL: a DNS name is at most 255
/// characters.
const NAME_ROOM: usize = 256;
/// `ERROR_NOT_ENOUGH_MEMORY`.
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;

/// The NUL-terminated string at `p` (not NULL).
fn cstr<'a>(p: u64) -> &'a [u8] {
    ptr::bytes(p, ptr::strlen(p))
}

fn opt_cstr<'a>(p: u64) -> Option<&'a [u8]> {
    (p != 0).then(|| cstr(p))
}

/// Write `s` and its NUL at `out`; the bytes written.
fn put(out: u64, s: &Spn<'_>) -> u64 {
    let mut n = 0u64;
    s.parts(|b| {
        ptr::write_bytes(ptr::GuestPtr::new(out + n), b);
        n += b.len() as u64;
    });
    n
}

/// `DWORD DsMakeSpnA(LPCSTR ServiceClass, LPCSTR ServiceName, LPCSTR
/// InstanceName, USHORT InstancePort, LPCSTR Referrer, DWORD *pcSpnLength,
/// LPSTR pszSpn)`: the SPN, or its length with the NUL in `*pcSpnLength`
/// and `ERROR_BUFFER_OVERFLOW` for a NULL or short buffer (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn DsMakeSpnA(
    class: Ptr,
    service_name: Ptr,
    instance: Ptr,
    port: Ptr,
    referrer: Ptr,
    len_ptr: Ptr,
    out: Ptr,
) -> u32 {
    let class = nt_types::wide(class);
    let service_name = nt_types::wide(service_name);
    let instance = nt_types::wide(instance);
    let port = nt_types::wide(port);
    let referrer = nt_types::wide(referrer);
    let len_ptr = nt_types::wide(len_ptr);
    let out = nt_types::wide(out);
    if class == 0 || service_name == 0 || len_ptr == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let s = spn::make(cstr(class), cstr(service_name), opt_cstr(instance), port as u16, opt_cstr(referrer));
    let (code, need) = spn::make_answer(&s, out != 0, ptr::read_u32(len_ptr));
    if code == ERROR_SUCCESS {
        put(out, &s);
    }
    ptr::write_u32(len_ptr, need);
    code
}

/// The computer's name for `t`'s default instance, in `buf`; its length.
fn computer_name(t: ServiceType, buf: &mut [u8; NAME_ROOM]) -> Option<usize> {
    let mut size = NAME_ROOM as u32;
    let ok = if t.wants_netbios() {
        im::GetComputerNameA(ptr::addr_of(buf) as u64, ptr::addr_of(&mut size) as u64)
    } else {
        im::GetComputerNameExA(DNS_FULLY_QUALIFIED, ptr::addr_of(buf) as u64, ptr::addr_of(&mut size) as u64)
    };
    (ok != 0 && (size as usize) < NAME_ROOM).then_some(size as usize)
}

/// `DWORD DsGetSpnA(DS_SPN_NAME_TYPE ServiceType, LPCSTR ServiceClass,
/// LPCSTR ServiceName, USHORT InstancePort, USHORT cInstanceNames, LPCSTR
/// *pInstanceNames, const USHORT *pInstancePorts, DWORD *pcSpn, LPSTR
/// **prpszSpn)`: one SPN per instance name, or one on the computer's name
/// when there are none (Learn), in one block that `DsFreeSpnArrayA` frees:
/// the pointer array, then the strings.
#[unsafe(no_mangle)]
pub extern "system" fn DsGetSpnA(
    service_type: u32,
    class: Ptr,
    service_name: Ptr,
    instance_port: Ptr,
    instances: Ptr,
    instance_names: Ptr,
    instance_ports: Ptr,
    count_ptr: Ptr,
    array_ptr: Ptr,
) -> u32 {
    let class = nt_types::wide(class);
    let service_name = nt_types::wide(service_name);
    let instance_port = nt_types::wide(instance_port);
    let instances = nt_types::wide(instances);
    let instance_names = nt_types::wide(instance_names);
    let instance_ports = nt_types::wide(instance_ports);
    let count_ptr = nt_types::wide(count_ptr);
    let array_ptr = nt_types::wide(array_ptr);
    let instances = instances as u16;
    let t = match spn::get_spn_check(
        service_type,
        class != 0,
        service_name != 0,
        instances,
        instance_names != 0,
        count_ptr != 0 && array_ptr != 0,
    ) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let (class, service) = (cstr(class), opt_cstr(service_name));
    let mut local = [0u8; NAME_ROOM];
    let local_len = if instances == 0 {
        match computer_name(t, &mut local) {
            Some(n) => n,
            None => return ERROR_NOT_ENOUGH_MEMORY,
        }
    } else {
        0
    };
    let count = usize::from(instances).max(1);
    // SPN `i`: an instance name and its port (`pInstancePorts`, none when
    // NULL), or the computer's name with `InstancePort` (Learn).
    let spn_at = |i: usize| -> Spn<'_> {
        if instances == 0 {
            spn::get_spn(t, class, service, &local[..local_len], instance_port as u16)
        } else {
            let host = cstr(nt_types::wide(GuestPtr::<Ptr>::new(instance_names).add(i).read()));
            let port = if instance_ports == 0 { 0 } else { GuestPtr::<u16>::new(instance_ports).add(i).read() };
            spn::get_spn(t, class, service, host, port)
        }
    };
    let table = (size_of::<Ptr>() * count) as u64;
    let total = (0..count).fold(table, |acc, i| acc + spn_at(i).len() as u64 + 1);
    let Some(block) = im::HeapBlock::new(total) else { return ERROR_NOT_ENOUGH_MEMORY };
    let base = block.addr();
    let mut at = base + table;
    for i in 0..count {
        GuestPtr::<Ptr>::new(base).add(i).write(nt_types::narrow(at));
        at += put(at, &spn_at(i));
    }
    ptr::write_u32(count_ptr, count as u32);
    ptr::write_ptr(array_ptr, block.into_raw());
    ERROR_SUCCESS
}

/// `void DsFreeSpnArrayA(DWORD cSpn, LPSTR *rpszSpn)`: the block
/// `DsGetSpnA` returned; NULL is nothing.
#[unsafe(no_mangle)]
pub extern "system" fn DsFreeSpnArrayA(_count: u32, array: Ptr) {
    let array = nt_types::wide(array);
    drop(im::HeapBlock::from_raw(array));
}
