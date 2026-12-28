//! Geographical locations (D838), and the one the user has set (D1279).

use super::user;
use super::{Form, INVALID_FLAGS, Name, room, with_nul};
use crate::ansi::Page;
use crate::answer::*;
use crate::ptr::{GuestPtr, GuestSlice};

/// A `GEOID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct GeoId(pub i32);

impl GeoId {
    /// `GEOID_NOT_AVAILABLE`.
    const NOT_AVAILABLE: GeoId = GeoId(-1);
    /// The user's nation and region, as run 48995863837's machine has them.
    const UNITED_STATES: GeoId = GeoId(244);
    const WORLD: GeoId = GeoId(39070);
}

/// A `GEOTYPE`: which text of a location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct GeoType(pub u32);

impl GeoType {
    const NATION: GeoType = GeoType(1);
    const LCID: GeoType = GeoType(7);
    const PARENT: GeoType = GeoType(13);

    /// Which of a location's texts it is.
    fn index(self) -> R<usize> {
        if (1..=18).contains(&self.0) { Ok(self.0 as usize - 1) } else { Err(INVALID_FLAGS) }
    }
}

/// `GEOCLASS_NATION`, `GEOCLASS_REGION`.
const NATION: u32 = 16;
const REGION: u32 = 14;

/// A location: its GeoID, its GetGeoInfoEx names, and the text of
/// GEO_NATION (1) to GEO_ID (18) for GetGeoInfoW (`None`: not answered,
/// 0 with the last error untouched, as GEO_TIMEZONES and
/// GEO_OFFICIALLANGUAGES in run 48995863837). GEO_PARENT (13) is a GeoID
/// for GetGeoInfoW and the UN M.49 code for GetGeoInfoEx.
struct Geo {
    id: GeoId,
    names: [&'static str; 2],
    text: [Option<&'static str>; 18],
    m49_parent: &'static str,
}

/// Run 48995863837's rows for the United States, Germany and Japan, and
/// GetGeoInfoEx's "World" rows (its GetGeoInfoW rows were not captured:
/// `ERROR_CALL_NOT_IMPLEMENTED`).
const GEOS: [Geo; 4] = [
    Geo {
        id: GeoId::UNITED_STATES,
        names: ["US", "US"],
        text: [
            Some("244"),
            Some("39.450"),
            Some("-98.908"),
            Some("US"),
            Some("USA"),
            Some("en-us"),
            Some("00000409"),
            Some("United States"),
            Some("United States of America"),
            None,
            None,
            Some("840"),
            Some("23581"),
            Some("1"),
            Some("USD"),
            Some("$"),
            Some("US"),
            Some("244"),
        ],
        m49_parent: "021",
    },
    Geo {
        id: GeoId(94),
        names: ["DE", "DE"],
        text: [
            Some("94"),
            Some("51.202"),
            Some("10.382"),
            Some("DE"),
            Some("DEU"),
            Some("en-de"),
            Some("00000409"),
            Some("Germany"),
            Some("Federal Republic of Germany"),
            None,
            None,
            Some("276"),
            Some("10210824"),
            Some("49"),
            Some("EUR"),
            Some("\u{20ac}"),
            Some("DE"),
            Some("94"),
        ],
        m49_parent: "155",
    },
    Geo {
        id: GeoId(122),
        names: ["JP", "JP"],
        text: [
            Some("122"),
            Some("35.156"),
            Some("136.060"),
            Some("JP"),
            Some("JPN"),
            Some("en-jp"),
            Some("00000409"),
            Some("Japan"),
            Some("Japan"),
            None,
            None,
            Some("392"),
            Some("47600"),
            Some("81"),
            Some("JPY"),
            Some("\u{a5}"),
            Some("JP"),
            Some("122"),
        ],
        m49_parent: "030",
    },
    Geo {
        id: GeoId::WORLD,
        names: ["001", "XX"],
        text: [
            None,
            None,
            None,
            Some("XX"),
            Some("XX"),
            None,
            None,
            Some("World"),
            None,
            None,
            None,
            None,
            None,
            None,
            Some("XDR"),
            None,
            Some("001"),
            Some("39070"),
        ],
        m49_parent: "001",
    },
];

/// Which texts were captured for the World (the others are
/// `ERROR_CALL_NOT_IMPLEMENTED` rather than a guess).
fn world_captured(kind: GeoType) -> bool {
    matches!(kind.0, 4 | 5 | 8 | 13 | 15 | 17 | 18)
}

impl Geo {
    /// The nation of the number `id`.
    fn nation(id: GeoId) -> Option<&'static Geo> {
        GEOS.iter().find(|geo| geo.id == id && id != GeoId::WORLD)
    }

    /// The one the program names, by its ISO 3166 code, whatever case, or its UN M.49 one.
    fn named(name: GuestPtr<u16>) -> Option<&'static Geo> {
        let name = Name::read(given(name).ok()?)?;
        GEOS.iter().find(|geo| geo.names.iter().any(|n| name.is(n)))
    }

    /// The nation the user set (D1279), else the United States (D838).
    fn of_user() -> &'static Geo {
        user::nation().and_then(Geo::nation).unwrap_or(&GEOS[0])
    }

    /// The text `kind` to the program: 0 with the last error untouched for one that Windows
    /// does not answer either. `parent` is the text of `GEO_PARENT`.
    fn tell(&self, kind: GeoType, parent: Option<&'static str>, room: GuestSlice<u16>) -> R<i32> {
        let index = kind.index()?;
        if self.id == GeoId::WORLD && !world_captured(kind) {
            return Err(Win32::CALL_NOT_IMPLEMENTED);
        }
        let text = if kind == GeoType::PARENT { parent } else { self.text[index] };
        text.map_or(Ok(0), |text| tell(text, room))
    }
}

/// `text` and a NUL to the program.
fn tell(text: &str, room: GuestSlice<u16>) -> R<i32> {
    u16::answer(with_nul(&user::Value::of(text.encode_utf16()))?, Page::Latin1, room)
}

/// Make `geo` the user's nation. The World is a region, which minwine does not take.
fn set(geo: Option<&Geo>) -> R<()> {
    let geo = geo.filter(|geo| geo.id != GeoId::WORLD).ok_or_else(user::no_geo)?;
    user::set_geo(geo.id, geo.names[0])
}

/// `BOOL SetUserGeoID(GEOID GeoId)` (Learn; D1279): a nation minwine knows,
/// for the user; another is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn SetUserGeoID(id: GeoId) -> u32 {
    boolean(set(Geo::nation(id)))
}

/// `BOOL SetUserGeoName(PWSTR geoName)` (Learn; D1279): the same by the ISO
/// 3166 or UN M.49 code. The World (001) is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn SetUserGeoName(name: GuestPtr<u16>) -> u32 {
    boolean(set(Geo::named(name)))
}

/// `GEOID GetUserGeoID(GEOCLASS GeoClass)` (D838): the nation, 244 unless
/// the user set one (D1279), and the region 39070; any other class
/// `GEOID_NOT_AVAILABLE`, the last error untouched (run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserGeoID(class: u32) -> GeoId {
    match class {
        NATION => Geo::of_user().id,
        REGION => GeoId::WORLD,
        _ => GeoId::NOT_AVAILABLE,
    }
}

/// `int GetUserDefaultGeoName(LPWSTR geoName, int geoNameCount)` (D838):
/// the user nation's ISO 3166 code, "US" unless set (D1279); a buffer too small
/// stays untouched (run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultGeoName(to: GuestPtr<u16>, count: i32) -> i32 {
    or(room(to, count).and_then(|room| tell(Geo::of_user().names[0], room)), 0)
}

/// `int GetGeoInfoW(GEOID Location, GEOTYPE GeoType, LPWSTR lpGeoData, int
/// cchData, LANGID LangId)` (D838): run 48995863837's answers for the
/// locations minwine knows (the United States, Germany, Japan); another
/// GeoID `ERROR_INVALID_PARAMETER`, as Windows answers for an unknown one
/// (Windows knows about 300). The names are English whatever LangId (run
/// 48995863837, 0x0407); a LangId whose primary language is not a defined
/// one (beyond 0x9f, an inferred bound) is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoW(id: GeoId, kind: GeoType, to: GuestPtr<u16>, count: i32, language: u16) -> i32 {
    let answer = || {
        let room = room(to, count)?;
        let geo = Geo::nation(id).ok_or(Win32::INVALID_PARAMETER)?;
        let index = kind.index()?;
        if language & 0x3FF > 0x9F {
            return Err(Win32::INVALID_PARAMETER);
        }
        geo.tell(kind, geo.text[index], room)
    };
    or(answer(), 0)
}

/// `int GetGeoInfoEx(PWSTR location, GEOTYPE geoType, PWSTR geoData, int
/// geoDataCount)` (D838): the location by its ISO 3166 code (any case) or
/// UN M.49 code; "XX" and "001" are the World (run 48995863837). GEO_NATION
/// and GEO_LCID are `ERROR_INVALID_FLAGS` here (observed); GEO_PARENT is the
/// M.49 code. An empty or unknown location is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoEx(name: GuestPtr<u16>, kind: GeoType, to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = || {
        let room = room(to, count)?;
        let geo = Geo::named(name).ok_or(Win32::INVALID_PARAMETER)?;
        if matches!(kind, GeoType::NATION | GeoType::LCID) {
            return Err(INVALID_FLAGS);
        }
        geo.tell(kind, Some(geo.m49_parent), room)
    };
    or(answer(), 0)
}
