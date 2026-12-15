//! The product queries over the registration (D891, D892):
//! `MsiQueryProductState`, `MsiGetProductInfo`, `MsiEnumProducts` and
//! `MsiEnumRelatedProducts`.

use alloc::vec::Vec;

use crate::register::{self, CLASSES, USER_DATA, key, pack, read_text, unpack};
use crate::{Alloc, Machine, Text, as_str, text};

/// `INSTALLSTATE_*`.
pub const INSTALLSTATE_INVALIDARG: i32 = -2;
pub const INSTALLSTATE_UNKNOWN: i32 = -1;
pub const INSTALLSTATE_DEFAULT: i32 = 5;

/// `ERROR_*`.
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_NO_MORE_ITEMS: u32 = 259;
pub const ERROR_UNKNOWN_PRODUCT: u32 = 1605;
pub const ERROR_UNKNOWN_PROPERTY: u32 = 1608;

/// `MsiQueryProductState`: 5 for a registered product, -1 for another
/// GUID, -2 for a string that is no GUID (run 49606840429).
pub fn product_state<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, product: &str) -> i32 {
    let mut packed = Vec::new_in(a.clone());
    if !pack(product, &mut packed) {
        return INSTALLSTATE_INVALIDARG;
    }
    if register::registered(a, machine, as_str(&packed)) { INSTALLSTATE_DEFAULT } else { INSTALLSTATE_UNKNOWN }
}

/// Where a `MsiGetProductInfo` property is read.
enum From {
    /// `UserData\...\Products\<P>\InstallProperties`.
    Install(&'static str),
    /// `Classes\Installer\Products\<P>`.
    Product(&'static str),
    /// Its `SourceList` key.
    Sources(&'static str),
    /// A packed GUID value of `Classes\Installer\Products\<P>`.
    PackedProduct(&'static str),
}

/// `MsiGetProductInfo`'s properties (`INSTALLPROPERTY_*`) and their
/// values, as run 49606840429 read them.
const PROPERTIES: &[(&str, From)] = &[
    ("VersionString", From::Install("DisplayVersion")),
    ("InstalledProductName", From::Install("DisplayName")),
    ("Publisher", From::Install("Publisher")),
    ("InstallDate", From::Install("InstallDate")),
    ("InstallLocation", From::Install("InstallLocation")),
    ("InstallSource", From::Install("InstallSource")),
    ("LocalPackage", From::Install("LocalPackage")),
    ("Language", From::Install("Language")),
    ("Version", From::Install("Version")),
    ("VersionMajor", From::Install("VersionMajor")),
    ("VersionMinor", From::Install("VersionMinor")),
    ("HelpLink", From::Install("HelpLink")),
    ("HelpTelephone", From::Install("HelpTelephone")),
    ("URLInfoAbout", From::Install("URLInfoAbout")),
    ("URLUpdateInfo", From::Install("URLUpdateInfo")),
    ("ProductID", From::Install("ProductID")),
    ("RegCompany", From::Install("RegCompany")),
    ("RegOwner", From::Install("RegOwner")),
    ("AssignmentType", From::Product("Assignment")),
    ("PackageCode", From::PackedProduct("PackageCode")),
    ("ProductName", From::Product("ProductName")),
    ("Transforms", From::Product("Transforms")),
    ("InstanceType", From::Product("InstanceType")),
    ("ProductIcon", From::Product("ProductIcon")),
    ("PackageName", From::Sources("PackageName")),
    ("LastUsedSource", From::Sources("LastUsedSource")),
    // The run read `LastUsedType` as the same text as `LastUsedSource`.
    ("LastUsedType", From::Sources("LastUsedSource")),
    ("MediaPackagePath", From::Sources("MediaPackagePath")),
    ("DiskPrompt", From::Sources("DiskPrompt")),
];

/// `MsiGetProductInfo`: property `property` of `product`. A value the
/// registration lacks reads as empty, as the run's `ProductID` did.
pub fn product_info<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    product: &str,
    property: &str,
) -> Result<Text<A>, u32> {
    let mut packed = Vec::new_in(a.clone());
    if !pack(product, &mut packed) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if !register::registered(a, machine, as_str(&packed)) {
        return Err(ERROR_UNKNOWN_PRODUCT);
    }
    let Some((_, from)) = PROPERTIES.iter().find(|(name, _)| *name == property) else {
        return Err(ERROR_UNKNOWN_PROPERTY);
    };
    let p = as_str(&packed);
    let (k, name, packed_value) = match from {
        From::Install(n) => (key(a, &[USER_DATA, "Products", p, "InstallProperties"]), *n, false),
        From::Product(n) => (key(a, &[CLASSES, "Products", p]), *n, false),
        From::PackedProduct(n) => (key(a, &[CLASSES, "Products", p]), *n, true),
        From::Sources(n) => (key(a, &[CLASSES, "Products", p, "SourceList"]), *n, false),
    };
    let value = read_text(a, machine, &k, name).unwrap_or_else(|| Vec::new_in(a.clone()));
    if packed_value {
        let mut out = Vec::new_in(a.clone());
        if unpack(as_str(&value), &mut out) {
            return Ok(out);
        }
    }
    Ok(value)
}

/// The braced GUID of the `index`th packed name of `k` (values or
/// subkeys): `ERROR_NO_MORE_ITEMS` past the end.
fn nth<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    k: &crate::script::RegKey<A>,
    subkeys: bool,
    index: u32,
) -> Result<Text<A>, u32> {
    let mut names = Vec::new_in(a.clone());
    machine.names(k.key(), subkeys, &mut names);
    let mut seen = 0;
    for n in &names {
        let mut out = Vec::new_in(a.clone());
        if !unpack(as_str(n), &mut out) {
            continue;
        }
        if subkeys && !register::registered(a, machine, as_str(n)) {
            continue;
        }
        if seen == index {
            return Ok(out);
        }
        seen += 1;
    }
    Err(ERROR_NO_MORE_ITEMS)
}

/// `MsiEnumProducts`: the `index`th registered product.
pub fn enum_products<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, index: u32) -> Result<Text<A>, u32> {
    nth(a, machine, &key(a, &[USER_DATA, "Products"]), true, index)
}

/// `MsiEnumRelatedProducts`: the `index`th product of `upgrade_code`.
pub fn enum_related<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    upgrade_code: &str,
    index: u32,
) -> Result<Text<A>, u32> {
    let mut packed = Vec::new_in(a.clone());
    if !pack(upgrade_code, &mut packed) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let k = key(a, &[CLASSES, "UpgradeCodes", as_str(&packed)]);
    nth(a, machine, &k, false, index)
}

/// The cached package of `product`, for an uninstall: its
/// `LocalPackage`.
pub fn local_package<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, product: &str) -> Result<Text<A>, u32> {
    product_info(a, machine, product, "LocalPackage")
        .and_then(|p| if p.is_empty() { Err(ERROR_UNKNOWN_PRODUCT) } else { Ok(text(a, as_str(&p))) })
}

#[cfg(test)]
mod tests;
