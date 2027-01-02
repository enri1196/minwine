//! The class object, and the class factory that makes engines.

use guest_common::com::{
    Com, Guid, IClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineClassFactory2,
    IMFMediaEngineClassFactoryEx, IMFMediaEngineNotify, IMFMediaError, IMFMediaTimeRange, IUnknown,
};
use guest_common::object::{Answer, OK, check, create};
use guest_common::{class, implement};
use mfcore::{engine as rules, hr};

use crate::GuestPtr;
use crate::base::{Note, absent, no_interface, note, say};
use crate::imports::ProcessHeap;
use crate::{engine, values};

struct ClassObject;

class! { ClassObject in ProcessHeap { IClassFactory } }

implement! {
    IClassFactory for ClassObject {
        fn create_instance(_s, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) {
            if out.is_null() || iid.is_null() {
                return Err(hr::E_POINTER);
            }
            out.write(GuestPtr::null());
            if !outer.is_null() {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            check(create(Factory)?.as_ptr::<IMFMediaEngineClassFactoryEx>().query_interface(iid, out))
        }
        fn lock_server(_s: Uncounted, _lock: u32) {
            OK
        }
    }
}

/// The class object's interface `iid`.
pub fn class_object(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    check(create(ClassObject)?.as_ptr::<IClassFactory>().query_interface(iid, out))
}

struct Factory;

class! { Factory in ProcessHeap { IMFMediaEngineClassFactoryEx, IMFMediaEngineClassFactory2 }
    fn part(&self, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        Err(no_interface("the class factory", iid))
    }
}

/// The engine that `attributes` describe. That one without a callback answers
/// `MF_E_ATTRIBUTENOTFOUND` is inferred; the attribute is required (Learn).
fn make(flags: u32, attributes: GuestPtr<IMFAttributes>) -> Result<Com<IMFMediaEngine>, u32> {
    if flags & !rules::create::ALL != 0 {
        return Err(hr::E_INVALIDARG);
    }
    let callback = attributes.object::<IMFMediaEngineNotify>(&rules::key::CALLBACK)?;
    let window = attributes.uint64(&rules::key::PLAYBACK_HWND).is_some_and(|w| w != 0)
        || attributes.object::<IUnknown>(&rules::key::PLAYBACK_VISUAL).is_ok();
    if window {
        note(
            Note::WindowMode,
            &[b"mfmediaengine: limit playing into a window or a visual (MF_MEDIA_ENGINE_PLAYBACK_HWND, _VISUAL) is not built (D1660); E_NOTIMPL"],
        );
        return Err(hr::E_NOTIMPL);
    }
    let manager = attributes.object::<IUnknown>(&rules::key::DXGI_MANAGER).ok();
    if flags & rules::create::WAIT_FOR_STABLE_STATE != 0 {
        note(
            Note::StableState,
            &[b"mfmediaengine: MF_MEDIA_ENGINE_WAITFORSTABLE_STATE: the engine never waits, and sends no NOTIFYSTABLESTATE (D1660)"],
        );
    }
    let setting = |key| attributes.uint32(&key);
    engine::new(
        callback,
        manager,
        engine::Settings {
            flags,
            category: setting(rules::key::AUDIO_CATEGORY).unwrap_or(0),
            role: setting(rules::key::AUDIO_ENDPOINT_ROLE).unwrap_or(0),
        },
    )
}

/// Media keys: there is no content protection here, and no key system.
fn keys(bit: u32, method: &str, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    if out.is_null() {
        return Err(hr::E_POINTER);
    }
    out.write(GuestPtr::null());
    absent(bit, method)
}

implement! {
    IMFMediaEngineClassFactoryEx for Factory {
        IMFMediaEngineClassFactory {
            fn create_instance(_s, flags: u32, attributes: GuestPtr<IMFAttributes>, out: GuestPtr<GuestPtr<IMFMediaEngine>>) {
                if out.is_null() {
                    return Err(hr::E_POINTER);
                }
                out.write(GuestPtr::null());
                if attributes.is_null() {
                    return Err(hr::E_POINTER);
                }
                let engine = make(flags, attributes).inspect_err(|why| {
                    say(format_args!("CreateInstance with the flags {flags:#x}: {why:#010x}"));
                })?;
                engine.give(out);
                OK
            }
            fn create_time_range(_s: Uncounted, out: GuestPtr<GuestPtr<IMFMediaTimeRange>>) {
                if out.is_null() {
                    return Err(hr::E_POINTER);
                }
                values::ranges(None)?.give(out);
                OK
            }
            fn create_error(_s: Uncounted, out: GuestPtr<GuestPtr<IMFMediaError>>) {
                if out.is_null() {
                    return Err(hr::E_POINTER);
                }
                values::error(rules::error::NONE, 0)?.give(out);
                OK
            }
        }
        IMFMediaEngineClassFactoryEx {
            fn create_media_source_extension(
                _s: Uncounted,
                _flags: u32,
                _attributes: GuestPtr<IMFAttributes>,
                out: GuestPtr<GuestPtr<IUnknown>>,
            ) {
                if out.is_null() {
                    return Err(hr::E_POINTER);
                }
                out.write(GuestPtr::null());
                absent(18, "IMFMediaEngineClassFactoryEx::CreateMediaSourceExtension")
            }
            fn create_media_keys(
                _s: Uncounted,
                _system: GuestPtr<u16>,
                _store: GuestPtr<u16>,
                out: GuestPtr<GuestPtr<IUnknown>>,
            ) {
                keys(19, "IMFMediaEngineClassFactoryEx::CreateMediaKeys", out)
            }
            /// A type plays if `CanPlayType` says so, and none with a key system.
            fn is_type_supported(_s: Uncounted, kind: GuestPtr<u16>, system: GuestPtr<u16>, answer: GuestPtr<u32>) {
                if answer.is_null() {
                    return Err(hr::E_POINTER);
                }
                let free = engine::units(system)?.is_empty();
                answer.write(u32::from(free && rules::can_play(&engine::units(kind)?) != 0));
                OK
            }
        }
    }
}

implement! {
    IMFMediaEngineClassFactory2 for Factory {
        fn create_media_keys2(
            _s: Uncounted,
            _system: GuestPtr<u16>,
            _store: GuestPtr<u16>,
            _private_store: GuestPtr<u16>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            keys(20, "IMFMediaEngineClassFactory2::CreateMediaKeys2", out)
        }
    }
}
