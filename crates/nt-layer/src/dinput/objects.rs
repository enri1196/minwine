//! The system keyboard's and mouse's identity and objects (D461; digest
//! sections 4, 5 and 13.2 of `docs/m9-evidence/task30-dinput-probe-digest.md`):
//! GUIDs, device types, the object lists with their names, and the
//! structures that describe them (DIDEVICEINSTANCE, DIDEVICEOBJECTINSTANCE).
//! Game controllers' identity and objects are D462's (`controllers.rs`).

use std::borrow::Cow;

use guest_mem::to_bytes;
pub use nt_types::abi::Guid;
use nt_types::abi::{DiDeviceInstanceA, DiDeviceInstanceW, DiDeviceObjectInstanceA, DiDeviceObjectInstanceW};

/// A GUID from its parts.
pub const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    Guid { data1: d1, data2: d2, data3: d3, data4: d4 }
}

/// DirectInput's own Data4 (`BF C7 44 45 53 54 00 00`).
const DI: [u8; 8] = [0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00];

pub const GUID_NULL: Guid = guid(0, 0, 0, [0; 8]);
pub const GUID_SYS_MOUSE: Guid = guid(0x6F1D_2B60, 0xD5A0, 0x11CF, DI);
pub const GUID_SYS_KEYBOARD: Guid = guid(0x6F1D_2B61, 0xD5A0, 0x11CF, DI);
pub const GUID_JOYSTICK: Guid = guid(0x6F1D_2B70, 0xD5A0, 0x11CF, DI);
pub const GUID_SYS_MOUSE_EM: Guid = guid(0x6F1D_2B80, 0xD5A0, 0x11CF, DI);
pub const GUID_SYS_MOUSE_EM2: Guid = guid(0x6F1D_2B81, 0xD5A0, 0x11CF, DI);
pub const GUID_SYS_KEYBOARD_EM: Guid = guid(0x6F1D_2B82, 0xD5A0, 0x11CF, DI);
pub const GUID_SYS_KEYBOARD_EM2: Guid = guid(0x6F1D_2B83, 0xD5A0, 0x11CF, DI);
pub const GUID_X_AXIS: Guid = guid(0xA36D_02E0, 0xC9F3, 0x11CF, DI);
pub const GUID_Y_AXIS: Guid = guid(0xA36D_02E1, 0xC9F3, 0x11CF, DI);
pub const GUID_Z_AXIS: Guid = guid(0xA36D_02E2, 0xC9F3, 0x11CF, DI);
pub const GUID_RX_AXIS: Guid = guid(0xA36D_02F4, 0xC9F3, 0x11CF, DI);
pub const GUID_RY_AXIS: Guid = guid(0xA36D_02F5, 0xC9F3, 0x11CF, DI);
pub const GUID_RZ_AXIS: Guid = guid(0xA36D_02E3, 0xC9F3, 0x11CF, DI);
pub const GUID_SLIDER: Guid = guid(0xA36D_02E4, 0xC9F3, 0x11CF, DI);
pub const GUID_BUTTON: Guid = guid(0xA36D_02F0, 0xC9F3, 0x11CF, DI);
pub const GUID_KEY: Guid = guid(0x5572_8220, 0xD33C, 0x11CF, DI);
pub const GUID_POV: Guid = guid(0xA36D_02F2, 0xC9F3, 0x11CF, DI);

// DIDEVICEOBJECTINSTANCE.dwType (DIDFT_*).
pub const DIDFT_RELAXIS: u32 = 0x01;
pub const DIDFT_ABSAXIS: u32 = 0x02;
pub const DIDFT_AXIS: u32 = 0x03;
pub const DIDFT_PSHBUTTON: u32 = 0x04;
pub const DIDFT_TGLBUTTON: u32 = 0x08;
pub const DIDFT_BUTTON: u32 = 0x0C;
pub const DIDFT_POV: u32 = 0x10;
pub const DIDFT_COLLECTION: u32 = 0x40;
pub const DIDFT_NODATA: u32 = 0x80;
/// The kinds above, as a mask.
pub const DIDFT_KINDS: u32 = 0xDF;
pub const DIDFT_ANYINSTANCE: u32 = 0x00FF_FF00;
pub const DIDFT_FFACTUATOR: u32 = 0x0100_0000;
pub const DIDFT_FFEFFECTTRIGGER: u32 = 0x0200_0000;
pub const DIDFT_VENDORDEFINED: u32 = 0x0400_0000;
pub const DIDFT_ALIAS: u32 = 0x0800_0000;
pub const DIDFT_OUTPUT: u32 = 0x1000_0000;
pub const DIDFT_OPTIONAL: u32 = 0x8000_0000;
/// DIDOI_ASPECTPOSITION, and the aspect bits a format object may ask for.
pub const DIDOI_ASPECTPOSITION: u32 = 0x100;
pub const DIDOI_ASPECTMASK: u32 = 0xF00;

/// The instance a dwType names (DIDFT_GETINSTANCE).
pub const fn instance(ty: u32) -> u32 {
    (ty >> 8) & 0xFFFF
}

/// A device kind. The keyboard and the mouse are D461's; the game
/// controllers are D462's: an SDL-mapped pad, shown as Windows shows an
/// XInput pad, and an SDL joystick without a gamepad mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Pad,
    Joystick,
}

/// One device object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub guid: Guid,
    /// Its native offset: EnumObjects' and GetObjectInfo's dwOfs, whatever
    /// the data format (D461).
    pub ofs: u32,
    pub ty: u32,
    pub flags: u32,
    pub name: String,
    pub usage_page: u16,
    pub usage: u16,
}

impl Object {
    pub fn is_axis(&self) -> bool {
        self.ty & DIDFT_AXIS != 0
    }
    pub fn is_pov(&self) -> bool {
        self.ty & DIDFT_POV != 0
    }
    /// The bytes it takes in a data format: a button one, an axis or POV four.
    pub fn width(&self) -> u32 {
        if self.is_axis() || self.is_pov() { 4 } else { 1 }
    }
}

/// The DIK codes DirectInput 8's keyboard lists, ascending (digest 5).
pub const KEYBOARD_DIKS: [u8; 127] = {
    let mut k = [0u8; 127];
    let mut i = 0;
    while i < 0x53 {
        k[i] = i as u8 + 1;
        i += 1;
    }
    let rest: [u8; 44] = [
        0x56, 0x57, 0x58, 0x7E, 0x90, 0x99, 0x9C, 0x9D, 0xA0, 0xA1, 0xA2, 0xA4, 0xAE, 0xB0, 0xB2, 0xB5, 0xB7, 0xB8,
        0xC5, 0xC7, 0xC8, 0xC9, 0xCB, 0xCD, 0xCF, 0xD0, 0xD1, 0xD2, 0xD3, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE3, 0xE5,
        0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xEB, 0xEC, 0xED,
    ];
    let mut j = 0;
    while j < rest.len() {
        k[0x53 + j] = rest[j];
        j += 1;
    }
    k
};

/// The key DirectX 3 and 7 keyboards list besides those (digest 13.2):
/// DIK_ABNT_C1, between 0x58 and 0x7E.
pub const LEGACY_EXTRA_DIK: u8 = 0x73;

/// Names the US layout's GetKeyNameText table (D407) does not give as
/// DirectInput does (digest 5's en-US names).
const OWN_NAMES: [(u8, &str); 27] = [
    (0x37, "*"),
    (0x45, "Num Lock"),
    (0x4A, "-"),
    (0x4E, "+"),
    (0x73, "Non-US / ?"),
    (0x90, "Prev Track"),
    (0x99, "Next Track"),
    (0xA0, "Mute"),
    (0xA1, "Calculator"),
    (0xA2, "Play/Pause"),
    (0xA4, "Media Stop"),
    (0xAE, "Volume -"),
    (0xB0, "Volume +"),
    (0xB2, "Web/Home"),
    (0xC5, "Pause"),
    (0xDE, "Power"),
    (0xDF, "Sleep"),
    (0xE3, "Wake"),
    (0xE5, "Search"),
    (0xE6, "Favorites"),
    (0xE7, "Refresh"),
    (0xE8, "Web Stop"),
    (0xE9, "Forward"),
    (0xEA, "Back"),
    (0xEB, "My Computer"),
    (0xEC, "Mail"),
    (0xED, "Media"),
];

/// The en-US name of key `dik` (D461): DirectInput's own where the US
/// layout's key names differ, else the layout's (an `E0` key's extended
/// name).
pub fn key_name(dik: u8) -> &'static str {
    if let Some((_, n)) = OWN_NAMES.iter().find(|(d, _)| *d == dik) {
        return n;
    }
    let Some(us) = keyboard::layout::by_klid("00000409") else { return "" };
    let lparam = (u32::from(dik & 0x7F) << 16) | (u32::from(dik >> 7) << 24);
    us.key_name(lparam)
}

/// The keyboard's objects: 127 keys, or 128 for a legacy device.
pub fn keyboard_objects(legacy: bool) -> Vec<Object> {
    let mut diks: Vec<u8> = KEYBOARD_DIKS.to_vec();
    if legacy {
        diks.push(LEGACY_EXTRA_DIK);
        diks.sort_unstable();
    }
    diks.into_iter()
        .map(|dik| Object {
            guid: GUID_KEY,
            ofs: u32::from(dik),
            ty: (u32::from(dik) << 8) | DIDFT_PSHBUTTON,
            flags: 0,
            name: key_name(dik).to_string(),
            usage_page: 0,
            usage: 0,
        })
        .collect()
}

/// The mouse's eight objects (digest 5).
pub fn mouse_objects() -> Vec<Object> {
    let axis = |guid, n: u32, name: &str| Object {
        guid,
        ofs: 4 * n,
        ty: (n << 8) | DIDFT_RELAXIS,
        flags: DIDOI_ASPECTPOSITION,
        name: name.to_string(),
        usage_page: 0,
        usage: 0,
    };
    let mut v = vec![axis(GUID_X_AXIS, 0, "X-axis"), axis(GUID_Y_AXIS, 1, "Y-axis"), axis(GUID_Z_AXIS, 2, "Wheel")];
    for b in 0..5u32 {
        v.push(Object {
            guid: GUID_BUTTON,
            ofs: 12 + b,
            ty: ((3 + b) << 8) | DIDFT_PSHBUTTON,
            flags: 0,
            name: format!("Button {b}"),
            usage_page: 0,
            usage: 0,
        });
    }
    v
}

/// A game controller's objects (D462): how many axes, POVs and buttons it
/// presents, within DIJOYSTATE2's layout. The keyboard's and the mouse's
/// are fixed (0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub axes: u8,
    pub povs: u8,
    pub buttons: u8,
}

/// A device instance as EnumDevices and GetDeviceInfo describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub instance: Guid,
    pub product: Guid,
    pub kind: Kind,
    /// An Em or Em2 alias (DI_NOTATTACHED to GetDeviceStatus).
    pub alias: bool,
    /// tszInstanceName and tszProductName.
    pub name: Cow<'static, str>,
    pub shape: Shape,
}

const fn system(instance: Guid, product: Guid, kind: Kind, alias: bool, name: &'static str) -> Instance {
    Instance {
        instance,
        product,
        kind,
        alias,
        name: Cow::Borrowed(name),
        shape: Shape { axes: 0, povs: 0, buttons: 0 },
    }
}

/// The keyboard's and the mouse's instances with their aliases, in
/// EnumDevices' order (digest 4); the names are en-US (D461).
pub const SYSTEM: [Instance; 6] = [
    system(GUID_SYS_MOUSE, GUID_SYS_MOUSE, Kind::Mouse, false, "Mouse"),
    system(GUID_SYS_MOUSE_EM, GUID_SYS_MOUSE, Kind::Mouse, true, "Mouse"),
    system(GUID_SYS_MOUSE_EM2, GUID_SYS_MOUSE, Kind::Mouse, true, "Mouse"),
    system(GUID_SYS_KEYBOARD, GUID_SYS_KEYBOARD, Kind::Keyboard, false, "Keyboard"),
    system(GUID_SYS_KEYBOARD_EM, GUID_SYS_KEYBOARD, Kind::Keyboard, true, "Keyboard"),
    system(GUID_SYS_KEYBOARD_EM2, GUID_SYS_KEYBOARD, Kind::Keyboard, true, "Keyboard"),
];

/// The system instance with GUID `g`.
pub fn system_instance(g: &Guid) -> Option<Instance> {
    SYSTEM.iter().find(|i| &i.instance == g).cloned()
}

impl Kind {
    /// A game controller (D462)?
    pub fn is_controller(self) -> bool {
        matches!(self, Kind::Pad | Kind::Joystick)
    }

    /// dwDevType: DirectInput 8's, or DirectInput 7's and earlier. A pad
    /// is a standard HID gamepad (a joystick of the gamepad subtype for a
    /// legacy object), a joystick a standard HID joystick (D462).
    pub fn dev_type(self, legacy: bool) -> u32 {
        match (self, legacy) {
            (Kind::Mouse, false) => 0x112,
            (Kind::Keyboard, false) => 0x413,
            (Kind::Mouse, true) => 0x102,
            (Kind::Keyboard, true) => 0x403,
            (Kind::Pad, false) => 0x1_0215,
            (Kind::Pad, true) => 0x1_0804,
            (Kind::Joystick, false) => 0x1_0214,
            (Kind::Joystick, true) => 0x1_0204,
        }
    }

    /// The keyboard's and the mouse's name (en-US, D461).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Mouse => "Mouse",
            Kind::Keyboard => "Keyboard",
            Kind::Pad | Kind::Joystick => "",
        }
    }

    /// The HID usage page and usage: a gamepad 1/5, a joystick 1/4, the
    /// keyboard and the mouse none (digest 4, D462).
    pub fn usage(self) -> (u16, u16) {
        match self {
            Kind::Pad => (1, 5),
            Kind::Joystick => (1, 4),
            Kind::Keyboard | Kind::Mouse => (0, 0),
        }
    }
}

impl Instance {
    /// GetCapabilities' axes, buttons and POVs.
    pub fn counts(&self) -> (u32, u32, u32) {
        match self.kind {
            Kind::Mouse => (3, 5, 0),
            Kind::Keyboard => (0, 128, 0),
            Kind::Pad | Kind::Joystick => {
                (u32::from(self.shape.axes), u32::from(self.shape.buttons), u32::from(self.shape.povs))
            }
        }
    }

    pub fn objects(&self, legacy: bool) -> Vec<Object> {
        match self.kind {
            Kind::Keyboard => keyboard_objects(legacy),
            Kind::Mouse => mouse_objects(),
            Kind::Pad | Kind::Joystick => super::controller_objects(self.shape),
        }
    }
}

/// `s` as a WCHAR array of `N` units, zero-terminated and padded (UTF-16).
pub fn wide_chars<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (o, u) in out.iter_mut().zip(s.encode_utf16().take(N - 1)) {
        *o = u;
    }
    out
}

/// `s` as a CHAR array of `N` bytes, zero-terminated and padded: anything
/// beyond ASCII as `?`.
pub fn ansi_chars<const N: usize>(s: &str) -> [u8; N] {
    let mut out = [0u8; N];
    for (o, c) in out.iter_mut().zip(s.chars().take(N - 1)) {
        *o = if c.is_ascii() { c as u8 } else { b'?' };
    }
    out
}

/// The DIDEVICEINSTANCEW or ...A of `i` (`wide`), its dwSize `size`, cut
/// to `size` bytes: the full size, or the DirectX 3 form's without
/// guidFFDriver and the usages.
pub fn instance_bytes(i: &Instance, legacy: bool, wide: bool, size: u32) -> Vec<u8> {
    let dev_type = i.kind.dev_type(legacy);
    // guidFFDriver GUID_NULL (no force feedback, D459), the HID usages.
    let (usage_page, usage) = i.kind.usage();
    let mut b = if wide {
        let name = wide_chars(&i.name);
        to_bytes(&DiDeviceInstanceW {
            size,
            instance: i.instance,
            product: i.product,
            dev_type,
            instance_name: name,
            product_name: name,
            ff_driver: GUID_NULL,
            usage_page,
            usage,
        })
    } else {
        let name = ansi_chars(&i.name);
        to_bytes(&DiDeviceInstanceA {
            size,
            instance: i.instance,
            product: i.product,
            dev_type,
            instance_name: name,
            product_name: name,
            ff_driver: GUID_NULL,
            usage_page,
            usage,
        })
    };
    b.truncate(size as usize);
    b
}

/// The DIDEVICEOBJECTINSTANCEW or ...A of `o` (`wide`), its dwSize `size`,
/// cut to `size` bytes: the full size, or the DirectX 3 form's ending with
/// tszName. dwFFMaxForce, dwFFForceResolution, wCollectionNumber,
/// wDesignatorIndex, dwDimension, wExponent and wReportId are 0.
pub fn object_bytes(o: &Object, wide: bool, size: u32) -> Vec<u8> {
    let mut b = if wide {
        to_bytes(&DiDeviceObjectInstanceW {
            size,
            guid_type: o.guid,
            ofs: o.ofs,
            ty: o.ty,
            flags: o.flags,
            name: wide_chars(&o.name),
            ff_max_force: 0,
            ff_force_resolution: 0,
            collection_number: 0,
            designator_index: 0,
            usage_page: o.usage_page,
            usage: o.usage,
            dimension: 0,
            exponent: 0,
            report_id: 0,
        })
    } else {
        to_bytes(&DiDeviceObjectInstanceA {
            size,
            guid_type: o.guid,
            ofs: o.ofs,
            ty: o.ty,
            flags: o.flags,
            name: ansi_chars(&o.name),
            ff_max_force: 0,
            ff_force_resolution: 0,
            collection_number: 0,
            designator_index: 0,
            usage_page: o.usage_page,
            usage: o.usage,
            dimension: 0,
            exponent: 0,
            report_id: 0,
        })
    };
    b.truncate(size as usize);
    b
}
