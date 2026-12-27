//! What the registry says of an OLE class (D1319): its user type, status,
//! verbs and formats, and the classes that stand in for it.

use com::hr;
use guest_common::object::{self, Answer, OK, read_guid, write_guid};
use nt_types::Ptr;
use nt_types::abi::FormatEtc;

use crate::base::{self, HEAP, Vector, give, push, task_text, with_nul};
use crate::enums::{Format, Verb};
use crate::imports as k;
use crate::parse::class_of_text;
use crate::ptr;
use crate::reg::{self, Key, class_path};

const NULL_CLASS: [u8; 16] = [0; 16];

/// The class's key; `REGDB_E_CLASSNOTREG` without one.
pub fn key_of(clsid: &[u8; 16]) -> Result<Key, u32> {
    Key::classes(&class_path(clsid, "")?).ok_or(hr::REGDB_E_CLASSNOTREG)
}

/// Whether the class has a server or a handler of any kind: with a key alone
/// it is as one that is not registered (D1403).
pub fn has_server(clsid: &[u8; 16]) -> Result<bool, u32> {
    for sub in ["InprocHandler32", "LocalServer32", "InprocServer32", "LocalServer"] {
        if subkey(clsid, sub)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The class's subkey `sub`. It is looked up from `HKEY_CLASSES_ROOT`: the
/// class may be the user's while the subkey is the machine's.
fn subkey(clsid: &[u8; 16], sub: &str) -> Result<Option<Key>, u32> {
    Ok(Key::classes(&class_path(clsid, sub)?))
}

/// The text of the class's subkey `sub`.
pub fn text_of(clsid: &[u8; 16], sub: &str) -> Result<Option<Vector<u16>>, u32> {
    Ok(subkey(clsid, sub)?.and_then(|k| k.text(&[])))
}

fn trimmed(s: &[u16]) -> &[u16] {
    let space = |c: &u16| *c == 0x20 || *c == 9;
    let from = s.iter().position(|c| !space(c)).unwrap_or(s.len());
    let to = s.iter().rposition(|c| !space(c)).map_or(from, |i| i + 1);
    &s[from..to]
}

/// A decimal number, with a sign or without.
fn number(s: &[u16]) -> Option<i64> {
    let s = trimmed(s);
    let (neg, d) = if s.first() == Some(&0x2D) { (true, &s[1..]) } else { (false, s) };
    if d.is_empty() || d.len() > 10 {
        return None;
    }
    let v = d.iter().try_fold(0i64, |v, &c| Some(10 * v + i64::from(char::from_u32(c.into())?.to_digit(10)?)))?;
    Some(if neg { -v } else { v })
}

// ------------------------------------------------------------ what OleReg* read

/// `USERCLASSTYPE_*`.
const FULL: u32 = 1;
const APP_NAME: u32 = 3;

/// The user type `form` of a class. A class without a short or an
/// application's name gives the full one (inferred).
pub fn user_type(clsid: &[u8; 16], form: u32) -> Result<Vector<u16>, u32> {
    let key = key_of(clsid)?;
    if !(FULL..=APP_NAME).contains(&form) {
        return Err(hr::E_INVALIDARG);
    }
    let aux = match form {
        FULL => None,
        2 => text_of(clsid, "AuxUserType\\2")?,
        _ => text_of(clsid, "AuxUserType\\3")?,
    };
    let own = || key.text(&[]).filter(|t| !t.is_empty());
    if let Some(t) = aux.or_else(own) {
        return Ok(t);
    }
    let progid = text_of(clsid, "ProgID")?.and_then(|p| Key::classes(&p)).and_then(|k| k.text(&[]));
    progid.ok_or(hr::REGDB_E_KEYMISSING)
}

/// `HRESULT OleRegGetUserType(REFCLSID clsid, DWORD dwFormOfType, LPOLESTR
/// *pszUserType)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegGetUserType(clsid: Ptr, form: u32, out: Ptr) -> u32 {
    let run = || {
        let (clsid, out) = args(clsid, out)?;
        ptr::write_ptr(out, task_text(&user_type(&clsid, form)?)?);
        OK
    };
    object::code(run())
}

/// The class and the out-parameter, NULL in it so far.
fn args(clsid: Ptr, out: Ptr) -> Result<([u8; 16], u64), u32> {
    let out = nt_types::wide(out);
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    ptr::write_ptr(out, 0);
    if clsid == 0 {
        return Err(hr::E_INVALIDARG);
    }
    Ok((read_guid(nt_types::wide(clsid)), out))
}

/// The `OLEMISC` bits of a class for an aspect, or those for all aspects.
pub fn misc_status(clsid: &[u8; 16], aspect: u32) -> Result<u32, u32> {
    key_of(clsid)?;
    let key = subkey(clsid, "MiscStatus")?.ok_or(hr::REGDB_E_KEYMISSING)?;
    let name = decimal(aspect)?;
    let own = key.open(&name).and_then(|k| k.text(&[]));
    let text = own.or_else(|| key.text(&[])).ok_or(hr::REGDB_E_KEYMISSING)?;
    if text.is_empty() {
        return Ok(0);
    }
    Ok(number(&text).ok_or(hr::REGDB_E_INVALIDVALUE)? as u32)
}

fn decimal(mut n: u32) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    loop {
        push(&mut v, 0x30 + (n % 10) as u16)?;
        n /= 10;
        if n == 0 {
            v.reverse();
            return Ok(v);
        }
    }
}

/// `HRESULT OleRegGetMiscStatus(REFCLSID clsid, DWORD dwAspect, DWORD
/// *pdwStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegGetMiscStatus(clsid: Ptr, aspect: u32, out: Ptr) -> u32 {
    let (clsid, out) = (nt_types::wide(clsid), nt_types::wide(out));
    if clsid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_u32(out, 0);
    match misc_status(&read_guid(clsid), aspect) {
        Ok(n) => {
            ptr::write_u32(out, n);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// The class's verbs: `Verb\<number>` is `name, menu flags, attributes`.
pub fn verbs(clsid: &[u8; 16]) -> Result<Vector<Verb>, u32> {
    key_of(clsid)?;
    let key = subkey(clsid, "Verb")?.ok_or(hr::OLEOBJ_E_NOVERBS)?;
    let mut v: Vector<Verb> = Vector::new_in(HEAP);
    let mut i = 0;
    while let Some(name) = key.subkey(i) {
        i += 1;
        let (Some(verb), Some(text)) = (number(&name), key.open(&name).and_then(|k| k.text(&[]))) else { continue };
        let Ok(verb) = i32::try_from(verb) else { continue };
        let mut fields = text.split(|&c| c == u16::from(b','));
        let label = base::copied(trimmed(fields.next().unwrap_or(&[])))?;
        let mut flags = || fields.next().and_then(number).unwrap_or(0) as u32;
        let (menu_flags, attribs) = (flags(), flags());
        let at = v.iter().position(|o| o.verb > verb).unwrap_or(v.len());
        v.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.insert(at, Verb { verb, name: label, menu_flags, attribs });
    }
    if v.is_empty() { Err(hr::OLEOBJ_E_NOVERBS) } else { Ok(v) }
}

/// `HRESULT OleRegEnumVerbs(REFCLSID clsid, LPENUMOLEVERB *ppenum)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegEnumVerbs(clsid: Ptr, out: Ptr) -> u32 {
    let run = || {
        let (clsid, out) = args(clsid, out)?;
        give(base::enumerate(verbs(&clsid)?), out)
    };
    object::code(run())
}

/// The class's formats for a direction: `DataFormats\GetSet\<n>` is
/// `format, aspect, medium, directions`.
pub fn formats(clsid: &[u8; 16], direction: u32) -> Result<Vector<Format>, u32> {
    key_of(clsid)?;
    let key = subkey(clsid, "DataFormats\\GetSet")?.ok_or(hr::REGDB_E_KEYMISSING)?;
    let mut v = Vector::new_in(HEAP);
    // In the order of their numbers.
    for i in 0.. {
        let Some(text) = key.open(&decimal(i)?).and_then(|k| k.text(&[])) else { break };
        let mut fields = text.split(|&c| c == u16::from(b',')).map(trimmed);
        let name = fields.next().unwrap_or(&[]);
        let mut numbers = fields.map(number);
        let (Some(Some(aspect)), Some(Some(tymed)), flags) = (numbers.next(), numbers.next(), numbers.next()) else {
            return Err(hr::REGDB_E_INVALIDVALUE);
        };
        let both = 3;
        if flags.flatten().unwrap_or(both) as u32 & direction == 0 {
            continue;
        }
        let cf = match number(name) {
            Some(n) => n as u32,
            None => k::RegisterClipboardFormatW(with_nul(name)?.as_ptr() as u64),
        };
        let cf_format = u16::try_from(cf).ok().filter(|&c| c != 0).ok_or(hr::REGDB_E_INVALIDVALUE)?;
        let etc = FormatEtc { cf_format, aspect: aspect as u32, lindex: -1, tymed: tymed as u32, ..Default::default() };
        push(&mut v, Format::of(etc)?)?;
    }
    Ok(v)
}

/// `HRESULT OleRegEnumFormatEtc(REFCLSID clsid, DWORD dwDirection,
/// LPENUMFORMATETC *ppenum)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegEnumFormatEtc(clsid: Ptr, direction: u32, out: Ptr) -> u32 {
    let run = || {
        let (clsid, out) = args(clsid, out)?;
        if !matches!(direction, 1 | 2) {
            return Err(hr::E_INVALIDARG);
        }
        give(base::enumerate(formats(&clsid, direction)?), out)
    };
    object::code(run())
}

// ------------------------------------------------------------ classes that stand in for others

/// `HRESULT CoGetTreatAsClass(REFCLSID clsidOld, LPCLSID pClsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetTreatAsClass(old: Ptr, new: Ptr) -> u32 {
    let (old, new) = (nt_types::wide(old), nt_types::wide(new));
    if old == 0 || new == 0 {
        return hr::E_INVALIDARG;
    }
    let old = read_guid(old);
    write_guid(new, &old);
    let find = || -> Answer {
        let Some(key) = Key::classes(&class_path(&old, "TreatAs")?) else { return object::FALSE };
        let text = key.text(&[]).ok_or(hr::REGDB_E_READREGDB)?;
        write_guid(new, &class_of_text(&text).ok_or(hr::CO_E_CLASSSTRING)?);
        OK
    };
    object::code(find())
}

/// Set the subkey `sub` of `old` to `new`.
fn set_class(old: &[u8; 16], sub: &str, new: &[u8; 16]) -> Answer {
    let g = com::guid::format(new);
    Key::create(&class_path(old, sub)?)?.set_text(&[], &g[..g.len() - 1])?;
    OK
}

/// `HRESULT CoTreatAsClass(REFCLSID clsidOld, REFCLSID clsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTreatAsClass(old: Ptr, new: Ptr) -> u32 {
    if old == 0 || new == 0 {
        return hr::E_INVALIDARG;
    }
    let (old, new) = (read_guid(nt_types::wide(old)), read_guid(nt_types::wide(new)));
    let set = || {
        key_of(&old)?;
        let mut new = new;
        if new == old {
            new = text_of(&old, "AutoTreatAs")?.and_then(|t| class_of_text(&t)).unwrap_or(NULL_CLASS);
        }
        if new == NULL_CLASS {
            reg::remove(&class_path(&old, "TreatAs")?)?;
            return OK;
        }
        set_class(&old, "TreatAs", &new)
    };
    object::code(set())
}

/// The class objects of class `old` are to be converted to.
pub fn converts_to(old: &[u8; 16]) -> Result<[u8; 16], u32> {
    key_of(old)?;
    let text = text_of(old, "AutoConvertTo")?.ok_or(hr::REGDB_E_KEYMISSING)?;
    class_of_text(&text).ok_or(hr::REGDB_E_INVALIDVALUE)
}

/// `HRESULT OleGetAutoConvert(REFCLSID clsidOld, LPCLSID pClsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn OleGetAutoConvert(old: Ptr, new: Ptr) -> u32 {
    let (old, new) = (nt_types::wide(old), nt_types::wide(new));
    if old == 0 || new == 0 {
        return hr::E_INVALIDARG;
    }
    let old = read_guid(old);
    write_guid(new, &old);
    match converts_to(&old) {
        Ok(c) => {
            write_guid(new, &c);
            hr::S_OK
        }
        // Learn has the old class for one that is not converted. One that
        // nobody registered does not get it (native run r2); that it is none
        // is inferred.
        Err(e) => {
            if e == hr::REGDB_E_CLASSNOTREG {
                write_guid(new, &[0; 16]);
            }
            e
        }
    }
}

/// `HRESULT OleSetAutoConvert(REFCLSID clsidOld, REFCLSID clsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSetAutoConvert(old: Ptr, new: Ptr) -> u32 {
    if old == 0 || new == 0 {
        return hr::E_INVALIDARG;
    }
    let (old, new) = (read_guid(nt_types::wide(old)), read_guid(nt_types::wide(new)));
    let set = || {
        key_of(&old)?;
        if new == NULL_CLASS {
            reg::remove(&class_path(&old, "AutoConvertTo")?)?;
            return OK;
        }
        set_class(&old, "AutoConvertTo", &new)
    };
    object::code(set())
}
