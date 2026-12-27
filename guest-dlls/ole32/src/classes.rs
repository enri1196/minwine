//! What the registry says of an OLE class (D1319, D1483): its user type,
//! status, verbs and formats, and the classes that stand in for it.

use com::hr;
use guest_common::com::{Guid, IEnumFORMATETC, IEnumOLEVERB};
use guest_common::object::{self, Answer, OK, code};
use nt_types::abi::FormatEtc;

use crate::base::{self, HEAP, Vector, Wide, cleared, give, handed, push, task_text};
use crate::enums::{Format, Verb};
use crate::imports as k;
use crate::parse::{NULL_CLASS, class_of_text};
use crate::ptr::GuestPtr;
use crate::reg::{self, Key, class_path};

/// The class's key; `REGDB_E_CLASSNOTREG` without one.
fn key_of(clsid: &Guid) -> Result<Key, u32> {
    Key::classes(&class_path(clsid, "")?).ok_or(hr::REGDB_E_CLASSNOTREG)
}

/// Whether the class has a server or a handler of any kind: with a key alone
/// it is as one that is not registered (D1403).
pub fn has_server(clsid: &Guid) -> Result<bool, u32> {
    for sub in ["InprocHandler32", "LocalServer32", "InprocServer32", "LocalServer"] {
        if subkey(clsid, sub)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The class's subkey `sub`. It is looked up from `HKEY_CLASSES_ROOT`: the
/// class may be the user's while the subkey is the machine's.
fn subkey(clsid: &Guid, sub: &str) -> Result<Option<Key>, u32> {
    Ok(Key::classes(&class_path(clsid, sub)?))
}

/// The text of the class's subkey `sub`.
fn text_of(clsid: &Guid, sub: &str) -> Result<Option<Vector<u16>>, u32> {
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

// ------------------------------------------------------------ what OleReg* read

/// `USERCLASSTYPE_*`: the full name, a short one, and the application's.
const FULL: u32 = 1;
const SHORT: u32 = 2;
const APP_NAME: u32 = 3;

/// The class at `clsid`, NULL is `E_INVALIDARG`.
fn class_at(clsid: GuestPtr<Guid>) -> Result<Guid, u32> {
    if clsid.is_null() { Err(hr::E_INVALIDARG) } else { Ok(clsid.read()) }
}

/// The user type `form` of a class. A class without a short or an
/// application's name gives the full one (inferred).
pub fn user_type(clsid: &Guid, form: u32) -> Result<Vector<u16>, u32> {
    let key = key_of(clsid)?;
    let aux = match form {
        FULL => None,
        SHORT => text_of(clsid, "AuxUserType\\2")?,
        APP_NAME => text_of(clsid, "AuxUserType\\3")?,
        _ => return Err(hr::E_INVALIDARG),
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
pub extern "system" fn OleRegGetUserType(clsid: GuestPtr<Guid>, form: u32, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    let run = || {
        cleared(out)?;
        let clsid = class_at(clsid)?;
        out.write(handed(task_text(&user_type(&clsid, form)?)?));
        OK
    };
    code(run())
}

/// The `OLEMISC` bits of a class for an aspect, or those for all aspects.
pub fn misc_status(clsid: &Guid, aspect: u32) -> Result<u32, u32> {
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

/// `HRESULT OleRegGetMiscStatus(REFCLSID clsid, DWORD dwAspect, DWORD
/// *pdwStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegGetMiscStatus(clsid: GuestPtr<Guid>, aspect: u32, out: GuestPtr<u32>) -> u32 {
    if clsid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(0);
    match misc_status(&clsid.read(), aspect) {
        Ok(n) => {
            out.write(n);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// The class's verbs: `Verb\<number>` is `name, menu flags, attributes`.
pub fn verbs(clsid: &Guid) -> Result<Vector<Verb>, u32> {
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
        base::make_room(&mut v)?;
        v.insert(at, Verb { verb, name: label, menu_flags, attribs });
    }
    if v.is_empty() { Err(hr::OLEOBJ_E_NOVERBS) } else { Ok(v) }
}

/// `HRESULT OleRegEnumVerbs(REFCLSID clsid, LPENUMOLEVERB *ppenum)`
#[unsafe(no_mangle)]
pub extern "system" fn OleRegEnumVerbs(clsid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IEnumOLEVERB>>) -> u32 {
    let run = || {
        cleared(out)?;
        give(base::enumerate(verbs(&class_at(clsid)?)?), out)
    };
    code(run())
}

/// `DATADIR_*`.
const GET: u32 = 1;
const SET: u32 = 2;

/// The class's formats for a direction: `DataFormats\GetSet\<n>` is
/// `format, aspect, medium, directions`.
pub fn formats(clsid: &Guid, direction: u32) -> Result<Vector<Format>, u32> {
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
        if flags.flatten().unwrap_or((GET | SET).into()) as u32 & direction == 0 {
            continue;
        }
        let cf = match number(name) {
            Some(n) => n as u32,
            None => k::RegisterClipboardFormatW(Wide::of(name)?.ptr()),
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
pub extern "system" fn OleRegEnumFormatEtc(
    clsid: GuestPtr<Guid>,
    direction: u32,
    out: GuestPtr<GuestPtr<IEnumFORMATETC>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        let clsid = class_at(clsid)?;
        if !matches!(direction, GET | SET) {
            return Err(hr::E_INVALIDARG);
        }
        give(base::enumerate(formats(&clsid, direction)?), out)
    };
    code(run())
}

// ------------------------------------------------------------ classes that stand in for others

/// `HRESULT CoGetTreatAsClass(REFCLSID clsidOld, LPCLSID pClsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetTreatAsClass(old: GuestPtr<Guid>, new: GuestPtr<Guid>) -> u32 {
    if old.is_null() || new.is_null() {
        return hr::E_INVALIDARG;
    }
    let old = old.read();
    new.write(old);
    let find = || -> Answer {
        let Some(key) = Key::classes(&class_path(&old, "TreatAs")?) else { return object::FALSE };
        let text = key.text(&[]).ok_or(hr::REGDB_E_READREGDB)?;
        new.write(class_of_text(&text).ok_or(hr::CO_E_CLASSSTRING)?);
        OK
    };
    code(find())
}

/// Set the subkey `sub` of `old` to `new`.
fn set_class(old: &Guid, sub: &str, new: &Guid) -> Answer {
    let g = com::guid::format(new);
    Key::create(&class_path(old, sub)?)?.set_text(&[], &g[..g.len() - 1])?;
    OK
}

/// `HRESULT CoTreatAsClass(REFCLSID clsidOld, REFCLSID clsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTreatAsClass(old: GuestPtr<Guid>, new: GuestPtr<Guid>) -> u32 {
    if old.is_null() || new.is_null() {
        return hr::E_INVALIDARG;
    }
    let (old, mut new) = (old.read(), new.read());
    let mut set = || {
        key_of(&old)?;
        if new == old {
            new = text_of(&old, "AutoTreatAs")?.and_then(|t| class_of_text(&t)).unwrap_or(NULL_CLASS);
        }
        if new == NULL_CLASS {
            reg::remove(&class_path(&old, "TreatAs")?)?;
            return OK;
        }
        set_class(&old, "TreatAs", &new)
    };
    code(set())
}

/// The class objects of class `old` are to be converted to.
pub fn converts_to(old: &Guid) -> Result<Guid, u32> {
    key_of(old)?;
    let text = text_of(old, "AutoConvertTo")?.ok_or(hr::REGDB_E_KEYMISSING)?;
    class_of_text(&text).ok_or(hr::REGDB_E_INVALIDVALUE)
}

/// `HRESULT OleGetAutoConvert(REFCLSID clsidOld, LPCLSID pClsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn OleGetAutoConvert(old: GuestPtr<Guid>, new: GuestPtr<Guid>) -> u32 {
    if old.is_null() || new.is_null() {
        return hr::E_INVALIDARG;
    }
    let old = old.read();
    new.write(old);
    match converts_to(&old) {
        Ok(c) => {
            new.write(c);
            hr::S_OK
        }
        // Learn has the old class for one that is not converted. One that
        // nobody registered does not get it (native run r2); that it is none
        // is inferred.
        Err(e) => {
            if e == hr::REGDB_E_CLASSNOTREG {
                new.write(NULL_CLASS);
            }
            e
        }
    }
}

/// `HRESULT OleSetAutoConvert(REFCLSID clsidOld, REFCLSID clsidNew)`
#[unsafe(no_mangle)]
pub extern "system" fn OleSetAutoConvert(old: GuestPtr<Guid>, new: GuestPtr<Guid>) -> u32 {
    if old.is_null() || new.is_null() {
        return hr::E_INVALIDARG;
    }
    let (old, new) = (old.read(), new.read());
    let set = || {
        key_of(&old)?;
        if new == NULL_CLASS {
            reg::remove(&class_path(&old, "AutoConvertTo")?)?;
            return OK;
        }
        set_class(&old, "AutoConvertTo", &new)
    };
    code(set())
}
