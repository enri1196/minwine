//! Our ntdsapi.dll (M11, D956, D1420): the service principal name functions
//! a target program imports, `DsMakeSpnA`, `DsGetSpnA` and
//! `DsFreeSpnArrayA`. They compose strings only: no directory is asked.
//! The composition is the `spn` crate's (Learn, and the Windows answers
//! Wine's ntdsapi tests record); the computer's names come from
//! `GetComputerNameA` (NetBIOS) and `GetComputerNameExA` (DNS, fully
//! qualified).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr};
use imports::{self as im, HeapBlock, ProcessHeap};
use spn::{ServiceType, Spn};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// `ComputerNameDnsFullyQualified`.
const DNS_FULLY_QUALIFIED: u32 = 3;
/// Room for a computer name and its NUL: a DNS name is at most 255
/// characters.
const NAME_ROOM: usize = 256;

/// A function's answer: a system error code (`winerror.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Win32(u32);

impl Win32 {
    const SUCCESS: Win32 = Win32(spn::ERROR_SUCCESS);
    const NOT_ENOUGH_MEMORY: Win32 = Win32(8);
    const INVALID_PARAMETER: Win32 = Win32(spn::ERROR_INVALID_PARAMETER);
}

/// What an export returns, however it got there.
fn answer(r: Result<Win32, Win32>) -> Win32 {
    r.unwrap_or_else(|e| e)
}

/// Characters in this DLL's own memory, without a NUL.
struct Text(Vec<u8, ProcessHeap>);

impl Text {
    fn new() -> Text {
        Text(Vec::new_in(ProcessHeap::new()))
    }

    fn reserve(&mut self, n: usize) -> Result<(), Win32> {
        self.0.try_reserve(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
    }

    /// The program's NUL-terminated string at `p`, each character read once:
    /// it stays what it was read as, whatever the program writes there next.
    fn read(mut p: GuestPtr<u8>) -> Result<Text, Win32> {
        let mut text = Text::new();
        loop {
            match p.read() {
                0 => return Ok(text),
                c => {
                    text.reserve(1)?;
                    text.0.push(c);
                }
            }
            p = p.add(1);
        }
    }

    /// As [`read`](Self::read), `None` for NULL.
    fn read_optional(p: GuestPtr<u8>) -> Result<Option<Text>, Win32> {
        if p.is_null() { Ok(None) } else { Text::read(p).map(Some) }
    }

    /// The computer's name for `t`'s default instance.
    fn computer_name(t: ServiceType) -> Result<Text, Win32> {
        let mut name = [0u8; NAME_ROOM];
        let mut size = NAME_ROOM as u32;
        let ok = if t.wants_netbios() {
            im::GetComputerNameA(ptr::start_of_mut(&mut name), GuestPtr::of(&mut size))
        } else {
            im::GetComputerNameExA(DNS_FULLY_QUALIFIED, ptr::start_of_mut(&mut name), GuestPtr::of(&mut size))
        };
        let name = name.get(..size as usize).filter(|n| ok != 0 && n.len() < NAME_ROOM);
        let name = name.ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let mut text = Text::new();
        text.reserve(name.len())?;
        text.0.extend_from_slice(name);
        Ok(text)
    }

    /// Add `spn` and its NUL.
    fn push(&mut self, spn: &Spn<'_>) -> Result<(), Win32> {
        self.reserve(spn.len() + 1)?;
        spn.parts(|part| self.0.extend_from_slice(part));
        Ok(())
    }
}

/// `DWORD DsMakeSpnA(LPCSTR ServiceClass, LPCSTR ServiceName, LPCSTR
/// InstanceName, USHORT InstancePort, LPCSTR Referrer, DWORD *pcSpnLength,
/// LPSTR pszSpn)`: the SPN, or its length with the NUL in `*pcSpnLength`
/// and `ERROR_BUFFER_OVERFLOW` for a NULL or short buffer (Learn). The
/// buffer may be one of the strings (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn DsMakeSpnA(
    class: GuestPtr<u8>,
    service_name: GuestPtr<u8>,
    instance: GuestPtr<u8>,
    port: u16,
    referrer: GuestPtr<u8>,
    length: GuestPtr<u32>,
    out: GuestPtr<u8>,
) -> Win32 {
    if class.is_null() || service_name.is_null() || length.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    let make = || {
        let (class, service_name) = (Text::read(class)?, Text::read(service_name)?);
        let (instance, referrer) = (Text::read_optional(instance)?, Text::read_optional(referrer)?);
        let spn = spn::make(
            &class.0,
            &service_name.0,
            instance.as_ref().map(|t| &t.0[..]),
            port,
            referrer.as_ref().map(|t| &t.0[..]),
        );
        let (code, need) = spn::make_answer(&spn, !out.is_null(), length.read());
        if Win32(code) == Win32::SUCCESS {
            let mut text = Text::new();
            text.push(&spn)?;
            ptr::write_bytes(out, &text.0);
        }
        length.write(need);
        Ok(Win32(code))
    };
    answer(make())
}

/// The instances that `DsGetSpnA` makes names for.
enum Instances {
    /// The computer itself.
    Local { name: Text, port: u16 },
    /// `count` strings of the program's, and their ports or NULL for none.
    Named { count: u16, names: GuestPtr<GuestPtr<u8>>, ports: GuestPtr<u16> },
}

/// What `DsGetSpnA` gives the program: an array of string pointers, and the
/// strings after it in the same block.
struct SpnArray {
    /// Where each string starts in `strings`.
    starts: Vec<usize, ProcessHeap>,
    strings: Text,
}

impl SpnArray {
    fn push(&mut self, spn: &Spn<'_>) -> Result<(), Win32> {
        self.starts.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        self.starts.push(self.strings.0.len());
        self.strings.push(spn)
    }

    /// One SPN for each of `instances`, whose names and ports are read here,
    /// once.
    fn new(t: ServiceType, class: &Text, service: Option<&Text>, instances: &Instances) -> Result<SpnArray, Win32> {
        let mut array = SpnArray { starts: Vec::new_in(ProcessHeap::new()), strings: Text::new() };
        let service = service.map(|t| &t.0[..]);
        match *instances {
            Instances::Local { ref name, port } => array.push(&spn::get_spn(t, &class.0, service, &name.0, port))?,
            Instances::Named { count, names, ports } => {
                for i in 0..usize::from(count) {
                    let name = Text::read(names.add(i).read())?;
                    let port = if ports.is_null() { 0 } else { ports.add(i).read() };
                    array.push(&spn::get_spn(t, &class.0, service, &name.0, port))?;
                }
            }
        }
        Ok(array)
    }

    /// The program's block, which `DsFreeSpnArrayA` frees.
    fn into_block(self) -> Result<HeapBlock, Win32> {
        let table = size_of::<GuestPtr<u8>>() * self.starts.len();
        let block = HeapBlock::new((table + self.strings.0.len()) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let pointers = GuestPtr::<GuestPtr<u8>>::new(block.addr());
        let strings = pointers.add(self.starts.len()).cast::<u8>();
        for (i, &start) in self.starts.iter().enumerate() {
            pointers.add(i).write(strings.add(start));
        }
        ptr::write_bytes(strings, &self.strings.0);
        Ok(block)
    }
}

/// `DWORD DsGetSpnA(DS_SPN_NAME_TYPE ServiceType, LPCSTR ServiceClass,
/// LPCSTR ServiceName, USHORT InstancePort, USHORT cInstanceNames, LPCSTR
/// *pInstanceNames, const USHORT *pInstancePorts, DWORD *pcSpn, LPSTR
/// **prpszSpn)`: one SPN per instance name, with its port (`pInstancePorts`,
/// none when NULL), or one on the computer's name with `InstancePort` when
/// there are none (Learn), in one block that `DsFreeSpnArrayA` frees.
#[unsafe(no_mangle)]
pub extern "system" fn DsGetSpnA(
    service_type: u32,
    class: GuestPtr<u8>,
    service_name: GuestPtr<u8>,
    instance_port: u16,
    count: u16,
    names: GuestPtr<GuestPtr<u8>>,
    ports: GuestPtr<u16>,
    out_count: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<GuestPtr<u8>>>,
) -> Win32 {
    let get = || {
        let t = spn::get_spn_check(
            service_type,
            !class.is_null(),
            !service_name.is_null(),
            count,
            !names.is_null(),
            !out_count.is_null() && !out.is_null(),
        );
        let t = t.map_err(Win32)?;
        let (class, service) = (Text::read(class)?, Text::read_optional(service_name)?);
        let instances = match count {
            0 => Instances::Local { name: Text::computer_name(t)?, port: instance_port },
            count => Instances::Named { count, names, ports },
        };
        let array = SpnArray::new(t, &class, service.as_ref(), &instances)?;
        let made = array.starts.len() as u32;
        let block = array.into_block()?;
        out_count.write(made);
        out.write(GuestPtr::new(block.into_raw()));
        Ok(Win32::SUCCESS)
    };
    answer(get())
}

/// `void DsFreeSpnArrayA(DWORD cSpn, LPSTR *rpszSpn)`: the block
/// `DsGetSpnA` returned; NULL is nothing.
#[unsafe(no_mangle)]
pub extern "system" fn DsFreeSpnArrayA(_count: u32, array: GuestPtr<GuestPtr<u8>>) {
    drop(HeapBlock::from_raw(array.addr()));
}
