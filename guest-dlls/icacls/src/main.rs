//! minwine's `icacls.exe` (M11, D951).
//!
//! It shows and edits files' and directories' ACLs as Windows' icacls
//! does: the display, `/grant[:r]`, `/deny`, `/remove[:g|:d]`,
//! `/inheritance`, `/setintegritylevel`, `/setowner`, `/findsid`,
//! `/verify`, `/reset`, `/save` and `/restore`, with `/t`, `/c`, `/l` and
//! `/q`. The command line, the notation, the edits and the texts are
//! `acl_text`'s, tested on the host against native run 50122810967; this
//! program carries them out through advapi32's security functions and
//! kernelbase's file functions. `/l` is taken and not acted on (`limit
//! icacls-links`: minwine's names resolve no links of their own).

#![no_std]
#![no_main]
#![allow(non_snake_case)]

// rtl links md-5 (D971), whose dependencies link `alloc` in the guest
// workspace's build: a global allocator that never allocates (D682 item 3).
guest_common::explicit_allocators_only!();

mod imports;

use acl_text::acl::Sid;
use acl_text::engine::{self, Entry, System};
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{Acl as AclHeader, Plain, SecurityDescriptorRelative, Sid as SidHeader};

/// The longest command line Windows passes, in UTF-16 units.
const MAX_COMMAND_LINE: usize = 32_768;

const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
const STD_ERROR_HANDLE: u32 = -12i32 as u32;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const SE_FILE_OBJECT: u32 = 1;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// The program's entry: never returns.
#[unsafe(no_mangle)]
pub extern "system" fn mainCRTStartup() -> u32 {
    let code = run();
    imports::ExitProcess(code);
    code
}

fn run() -> u32 {
    let mut line = [0u16; MAX_COMMAND_LINE];
    let p = imports::GetCommandLineW();
    let mut n = 0;
    if p != 0 {
        let s = ptr::wide_str(GuestPtr::new(p));
        n = s.len().min(MAX_COMMAND_LINE);
        for (i, slot) in line[..n].iter_mut().enumerate() {
            *slot = s.ptr().add(i).read();
        }
    }
    let mut buf = [0u16; MAX_COMMAND_LINE];
    let mut ranges = [(0usize, 0usize); acl_text::cmd::MAX_ARGS];
    let count = acl_text::cmd::split(&line[..n], &mut buf, &mut ranges);
    let mut args: [&[u16]; acl_text::cmd::MAX_ARGS] = [&[]; acl_text::cmd::MAX_ARGS];
    for (slot, &(s, e)) in args.iter_mut().zip(&ranges[..count]) {
        *slot = &buf[s..e];
    }
    let mut sys = Win32 { save: INVALID_HANDLE_VALUE };
    let code = engine::run(&mut sys, args.get(1..count).unwrap_or(&[]));
    if sys.save != INVALID_HANDLE_VALUE {
        imports::CloseHandle(sys.save);
    }
    code
}

/// `units` and a NUL in `out`; false when it does not fit.
fn z(units: &[u16], out: &mut [u16; engine::MAX_PATH + 1]) -> bool {
    if units.len() > engine::MAX_PATH {
        return false;
    }
    out[..units.len()].copy_from_slice(units);
    out[units.len()] = 0;
    true
}

/// A `LocalAlloc` block holding a file's bytes.
struct Block {
    block: imports::LocalBlock,
    len: usize,
}

impl core::ops::Deref for Block {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        ptr::bytes(self.block.addr(), self.len)
    }
}

/// The size of the self-relative descriptor at `sd`: the end of its last
/// part.
fn sd_size(sd: u64) -> usize {
    let head = GuestPtr::<SecurityDescriptorRelative>::new(sd).read();
    let mut end = SecurityDescriptorRelative::SIZE as u64;
    for (o, is_sid) in [(head.owner, true), (head.group, true), (head.sacl, false), (head.dacl, false)] {
        if o == 0 {
            continue;
        }
        let at = sd + u64::from(o);
        let size = if is_sid {
            sid_size(at)
        } else {
            AclHeader::read_from(ptr::bytes(at, AclHeader::SIZE)).map_or(0, |h| u64::from(h.acl_size))
        };
        end = end.max(u64::from(o) + size);
    }
    end as usize
}

/// The length of the SID at `p`: its header and sub-authorities.
fn sid_size(p: u64) -> u64 {
    let count = SidHeader::read_from(ptr::bytes(p, SidHeader::SIZE)).map_or(0, |h| h.sub_authority_count).min(15);
    rtl::sid::length(count) as u64
}

struct Win32 {
    /// `/save`'s file.
    save: u64,
}

impl Win32 {
    fn write(h: u64, b: &[u8]) {
        let mut done = 0u32;
        imports::WriteFile(h, b.as_ptr() as u64, b.len() as u32, ptr::addr_of(&mut done), 0);
    }
}

impl System for Win32 {
    type Data = Block;

    fn out(&mut self, b: &[u8]) {
        Win32::write(imports::GetStdHandle(STD_OUTPUT_HANDLE), b);
    }

    fn err(&mut self, b: &[u8]) {
        Win32::write(imports::GetStdHandle(STD_ERROR_HANDLE), b);
    }

    fn sid_of_name(&mut self, name: &[u16]) -> Result<Sid, u32> {
        let mut path = [0u16; engine::MAX_PATH + 1];
        if !z(name, &mut path) {
            return Err(1332);
        }
        let mut sid: Sid = ([0; 68], 0);
        let mut cb = 68u32;
        let mut domain = [0u16; 256];
        let mut cch = 256u32;
        let mut use_ = 0u32;
        let ok = imports::LookupAccountNameW(
            0,
            path.as_ptr() as u64,
            sid.0.as_mut_ptr() as u64,
            ptr::addr_of(&mut cb),
            domain.as_mut_ptr() as u64,
            ptr::addr_of(&mut cch),
            ptr::addr_of(&mut use_),
        );
        if ok == 0 {
            return Err(imports::GetLastError());
        }
        sid.1 = 8 + 4 * usize::from(sid.0[1]);
        Ok(sid)
    }

    fn sid_of_string(&mut self, s: &[u16]) -> Result<Sid, u32> {
        let mut text = [0u16; engine::MAX_PATH + 1];
        if !z(s, &mut text) {
            return Err(1337);
        }
        let mut p = 0u64;
        if imports::ConvertStringSidToSidW(text.as_ptr() as u64, ptr::addr_of(&mut p)) == 0 {
            return Err(imports::GetLastError());
        }
        let Some(block) = imports::LocalBlock::from_raw(p) else { return Err(1337) };
        let mut sid: Sid = ([0; 68], 0);
        sid.1 = sid_size(block.addr()) as usize;
        sid.0[..sid.1].copy_from_slice(ptr::bytes(block.addr(), sid.1));
        Ok(sid)
    }

    fn name_of_sid(&mut self, sid: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        let mut name = [0u16; 512];
        let mut domain = [0u16; 512];
        let (mut nn, mut dn, mut use_) = (512u32, 512u32, 0u32);
        let ok = imports::LookupAccountSidW(
            0,
            sid.as_ptr() as u64,
            name.as_mut_ptr() as u64,
            ptr::addr_of(&mut nn),
            domain.as_mut_ptr() as u64,
            ptr::addr_of(&mut dn),
            ptr::addr_of(&mut use_),
        );
        if ok == 0 {
            return Err(imports::GetLastError());
        }
        let (nn, dn) = ((nn as usize).min(511), (dn as usize).min(511));
        if dn != 0 {
            domain[..dn].iter().for_each(|&u| out(u));
            out(u16::from(b'\\'));
        }
        name[..nn].iter().for_each(|&u| out(u));
        Ok(())
    }

    fn machine_domain(&mut self) -> Option<Sid> {
        let mut user = [0u16; 257];
        let mut size = 257u32;
        if imports::GetUserNameW(user.as_mut_ptr() as u64, ptr::addr_of(&mut size)) == 0 {
            return None;
        }
        let len = (size as usize).saturating_sub(1);
        let (b, n) = self.sid_of_name(&user[..len]).ok()?;
        let count = usize::from(b[1]);
        let (authority, subs, k) = rtl::sid::decode(&b[..n])?;
        (count >= 2 && subs[0] == 21).then(|| {
            let (d, dn) = rtl::sid::encode(authority, &subs[..k - 1]);
            let mut out: Sid = ([0; 68], dn);
            out.0[..dn].copy_from_slice(&d[..dn]);
            out
        })
    }

    fn attributes(&mut self, path: &[u16]) -> Result<bool, u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(path, &mut p) {
            return Err(206);
        }
        let a = imports::GetFileAttributesW(p.as_ptr() as u64);
        if a == INVALID_FILE_ATTRIBUTES {
            return Err(imports::GetLastError());
        }
        Ok(a & FILE_ATTRIBUTE_DIRECTORY != 0)
    }

    fn security(&mut self, path: &[u16], info: u32, out: &mut [u8]) -> Result<usize, u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(path, &mut p) {
            return Err(206);
        }
        let mut sd = 0u64;
        let e =
            imports::GetNamedSecurityInfoW(p.as_ptr() as u64, SE_FILE_OBJECT, info, 0, 0, 0, 0, ptr::addr_of(&mut sd));
        if e != 0 {
            return Err(e);
        }
        let Some(block) = imports::LocalBlock::from_raw(sd) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
        let n = sd_size(block.addr());
        let dst = out.get_mut(..n).ok_or(ERROR_INSUFFICIENT_BUFFER)?;
        dst.copy_from_slice(ptr::bytes(block.addr(), n));
        Ok(n)
    }

    fn set_security(
        &mut self,
        path: &[u16],
        info: u32,
        owner: Option<&[u8]>,
        dacl: Option<&[u8]>,
        sacl: Option<&[u8]>,
    ) -> Result<(), u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(path, &mut p) {
            return Err(206);
        }
        let at = |b: Option<&[u8]>| b.map_or(0, |b| b.as_ptr() as u64);
        match imports::SetNamedSecurityInfoW(p.as_ptr() as u64, SE_FILE_OBJECT, info, at(owner), 0, at(dacl), at(sacl))
        {
            0 => Ok(()),
            e => Err(e),
        }
    }

    fn find_first(&mut self, pattern: &[u16], e: &mut Entry) -> Result<u64, u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(pattern, &mut p) {
            return Err(206);
        }
        let mut data = [0u32; 150];
        let h = imports::FindFirstFileW(p.as_ptr() as u64, data.as_mut_ptr() as u64);
        if h == INVALID_HANDLE_VALUE {
            return Err(imports::GetLastError());
        }
        entry(&data, e);
        Ok(h)
    }

    fn find_next(&mut self, h: u64, e: &mut Entry) -> bool {
        let mut data = [0u32; 150];
        if imports::FindNextFileW(h, data.as_mut_ptr() as u64) == 0 {
            return false;
        }
        entry(&data, e);
        true
    }

    fn find_close(&mut self, h: u64) {
        imports::FindClose(h);
    }

    fn create_file(&mut self, path: &[u16]) -> Result<(), u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(path, &mut p) {
            return Err(206);
        }
        let h = imports::CreateFileW(p.as_ptr() as u64, GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, 0, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(imports::GetLastError());
        }
        self.save = h;
        Ok(())
    }

    fn write_file(&mut self, units: &[u16]) {
        let mut bytes = [0u8; 1024];
        for chunk in units.chunks(512) {
            for (i, u) in chunk.iter().enumerate() {
                bytes[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
            }
            Win32::write(self.save, &bytes[..2 * chunk.len()]);
        }
    }

    fn read_file(&mut self, path: &[u16]) -> Result<Block, u32> {
        let mut p = [0u16; engine::MAX_PATH + 1];
        if !z(path, &mut p) {
            return Err(206);
        }
        let h = imports::CreateFileW(p.as_ptr() as u64, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(imports::GetLastError());
        }
        let mut size = 0u64;
        let r = if imports::GetFileSizeEx(h, ptr::addr_of(&mut size)) == 0 {
            Err(imports::GetLastError())
        } else {
            let len = size.min(u64::from(u32::MAX)) as usize;
            match imports::LocalBlock::new(len.max(1) as u64) {
                None => Err(ERROR_NOT_ENOUGH_MEMORY),
                Some(block) => {
                    let mut done = 0u32;
                    imports::ReadFile(h, block.addr(), len as u32, ptr::addr_of(&mut done), 0);
                    Ok(Block { block, len: (done as usize).min(len) })
                }
            }
        };
        imports::CloseHandle(h);
        r
    }
}

/// A `WIN32_FIND_DATAW`'s name and kind.
fn entry(data: &[u32; 150], e: &mut Entry) {
    e.dir = data[0] & FILE_ATTRIBUTE_DIRECTORY != 0;
    // `cFileName` at byte 44.
    let name = |i: usize| {
        let at = 44 + 2 * i;
        let w = data[at / 4];
        if at.is_multiple_of(4) { w as u16 } else { (w >> 16) as u16 }
    };
    e.len = (0..260).take_while(|&i| name(i) != 0).count();
    for i in 0..e.len {
        e.name[i] = name(i);
    }
}
