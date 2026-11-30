//! `RtlVerifyVersionInfo` and `VerSetConditionMask`.

use nt_types::NtStatus;

pub const VER_MINORVERSION: u32 = 0x01;
pub const VER_MAJORVERSION: u32 = 0x02;
pub const VER_BUILDNUMBER: u32 = 0x04;
pub const VER_PLATFORMID: u32 = 0x08;
pub const VER_SERVICEPACKMINOR: u32 = 0x10;
pub const VER_SERVICEPACKMAJOR: u32 = 0x20;
pub const VER_SUITENAME: u32 = 0x40;
pub const VER_PRODUCT_TYPE: u32 = 0x80;

pub const VER_EQUAL: u8 = 1;
pub const VER_GREATER: u8 = 2;
pub const VER_GREATER_EQUAL: u8 = 3;
pub const VER_LESS: u8 = 4;
pub const VER_LESS_EQUAL: u8 = 5;
pub const VER_AND: u8 = 6;
pub const VER_OR: u8 = 7;

/// The fields `RtlVerifyVersionInfo` compares (`OSVERSIONINFOEXW`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    pub platform: u32,
    pub sp_major: u16,
    pub sp_minor: u16,
    pub suite: u16,
    pub product_type: u8,
}

/// `VerSetConditionMask`: three bits per type, by the type's bit index.
pub fn set_condition(mask: u64, type_mask: u32, condition: u8) -> u64 {
    if type_mask == 0 || condition == 0 {
        return mask;
    }
    let mut m = mask;
    for i in 0..8 {
        if type_mask & (1 << i) != 0 {
            m |= ((condition & 7) as u64) << (3 * i);
        }
    }
    m
}

fn condition(mask: u64, type_bit: u32) -> u8 {
    ((mask >> (3 * type_bit.trailing_zeros())) & 7) as u8
}

fn compare(cond: u8, actual: u64, wanted: u64) -> bool {
    match cond {
        VER_EQUAL => actual == wanted,
        VER_GREATER => actual > wanted,
        VER_GREATER_EQUAL => actual >= wanted,
        VER_LESS => actual < wanted,
        VER_LESS_EQUAL => actual <= wanted,
        _ => false,
    }
}

/// `RtlVerifyVersionInfo`: does `actual` satisfy `wanted` for the types
/// in `type_mask` under `conditions`? The major version, minor version and
/// service pack are compared as one number, under the condition of the
/// most significant of them that is asked for, as Windows documents.
pub fn verify(actual: &Version, wanted: &Version, type_mask: u32, conditions: u64) -> Result<(), NtStatus> {
    if type_mask == 0 || conditions == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let fail = Err(NtStatus::REVISION_MISMATCH);
    let ordered = [VER_MAJORVERSION, VER_MINORVERSION, VER_SERVICEPACKMAJOR, VER_SERVICEPACKMINOR];
    if let Some(&top) = ordered.iter().find(|&&t| type_mask & t != 0) {
        let key = |v: &Version, t: u32| -> u64 {
            // Only the fields asked for take part.
            let pick = |bit: u32, x: u64| if type_mask & bit != 0 { x } else { 0 };
            let _ = t;
            pick(VER_MAJORVERSION, v.major as u64) << 48
                | pick(VER_MINORVERSION, v.minor as u64 & 0xFFFF) << 32
                | pick(VER_SERVICEPACKMAJOR, v.sp_major as u64) << 16
                | pick(VER_SERVICEPACKMINOR, v.sp_minor as u64)
        };
        if !compare(condition(conditions, top), key(actual, top), key(wanted, top)) {
            return fail;
        }
    }
    if type_mask & VER_BUILDNUMBER != 0
        && !compare(condition(conditions, VER_BUILDNUMBER), actual.build as u64, wanted.build as u64)
    {
        return fail;
    }
    if type_mask & VER_PLATFORMID != 0
        && !compare(condition(conditions, VER_PLATFORMID), actual.platform as u64, wanted.platform as u64)
    {
        return fail;
    }
    if type_mask & VER_PRODUCT_TYPE != 0
        && !compare(condition(conditions, VER_PRODUCT_TYPE), actual.product_type as u64, wanted.product_type as u64)
    {
        return fail;
    }
    if type_mask & VER_SUITENAME != 0 {
        let ok = match condition(conditions, VER_SUITENAME) {
            VER_AND => actual.suite & wanted.suite == wanted.suite,
            VER_OR => actual.suite & wanted.suite != 0,
            _ => false,
        };
        if !ok {
            return fail;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN11: Version = Version {
        major: 10,
        minor: 0,
        build: 26100,
        platform: 2,
        sp_major: 0,
        sp_minor: 0,
        suite: 0x100,
        product_type: 1,
    };

    fn v(major: u32, minor: u32) -> Version {
        Version { major, minor, ..Version::default() }
    }

    #[test]
    fn condition_masks() {
        assert_eq!(set_condition(0, VER_MAJORVERSION, VER_GREATER_EQUAL), 3 << 3);
        assert_eq!(set_condition(0, VER_MINORVERSION, VER_EQUAL), 1);
        assert_eq!(set_condition(0, VER_PRODUCT_TYPE, VER_EQUAL), 1 << 21);
        assert_eq!(set_condition(5, 0, VER_EQUAL), 5);
    }

    #[test]
    fn verification() {
        let mm = VER_MAJORVERSION | VER_MINORVERSION;
        let ge =
            set_condition(set_condition(0, VER_MAJORVERSION, VER_GREATER_EQUAL), VER_MINORVERSION, VER_GREATER_EQUAL);
        assert_eq!(verify(&WIN11, &v(6, 1), mm, ge), Ok(()), "IsWindows7OrGreater");
        assert_eq!(verify(&WIN11, &v(10, 0), mm, ge), Ok(()));
        assert_eq!(verify(&WIN11, &v(10, 1), mm, ge), Err(NtStatus::REVISION_MISMATCH));
        // 6.3 >= 6.2 even though the minor condition alone would say so
        // anyway; 10.0 >= 6.3 although 0 < 3.
        let lie = Version { major: 6, minor: 2, build: 9200, ..WIN11 };
        assert_eq!(verify(&lie, &v(6, 3), mm, ge), Err(NtStatus::REVISION_MISMATCH), "no manifest: not 8.1");
        assert_eq!(verify(&WIN11, &v(6, 3), mm, ge), Ok(()), "as one number");
        let eq = set_condition(0, VER_BUILDNUMBER, VER_EQUAL);
        assert_eq!(verify(&WIN11, &Version { build: 26100, ..Version::default() }, VER_BUILDNUMBER, eq), Ok(()));
        let suite = set_condition(0, VER_SUITENAME, VER_AND);
        assert_eq!(verify(&WIN11, &Version { suite: 0x100, ..Version::default() }, VER_SUITENAME, suite), Ok(()));
        assert_eq!(
            verify(&WIN11, &Version { suite: 0x101, ..Version::default() }, VER_SUITENAME, suite),
            Err(NtStatus::REVISION_MISMATCH)
        );
        assert_eq!(verify(&WIN11, &v(1, 0), 0, ge), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(verify(&WIN11, &v(1, 0), mm, 0), Err(NtStatus::INVALID_PARAMETER));
    }
}
