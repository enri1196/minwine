//! The amdgpu kernel driver's description of an AMD card (M11, D1021):
//! `DRM_IOCTL_AMDGPU_INFO` with `AMDGPU_INFO_DEV_INFO` on the card's render
//! node (`linux/amdgpu_drm.h`). Read only: the query changes nothing.

use std::io;
use std::os::fd::AsFd;
use std::path::Path;

use rustix::fs::{Mode, OFlags};
use rustix::ioctl::{Direction, Ioctl, IoctlOutput, Opcode, opcode};

/// `struct drm_amdgpu_info`: `return_pointer`, `return_size`, `query`, and
/// a 16-byte union the device query leaves zero.
#[repr(C)]
#[derive(Default)]
struct Info {
    return_pointer: u64,
    return_size: u32,
    query: u32,
    union: [u32; 4],
}

/// `AMDGPU_INFO_DEV_INFO`.
const DEV_INFO: u32 = 0x16;
/// `DRM_COMMAND_BASE + DRM_AMDGPU_INFO`, in DRM's ioctl group `'d'`.
const INFO_NR: u8 = 0x40 + 0x05;
/// The head of `struct drm_amdgpu_info_device` the answer needs:
/// `device_id`, `chip_rev`, `external_rev`, `pci_rev`, `family`.
const DEVICE_WORDS: usize = 8;

/// `DRM_IOCTL_AMDGPU_INFO` over an [`Info`] whose `return_pointer` names a
/// buffer of `return_size` bytes.
struct Query<'a> {
    info: &'a mut Info,
}

// SAFETY: `as_ptr` points at the exclusively borrowed `Info`, the size the
// opcode encodes; the kernel reads it and writes at most `return_size`
// bytes at `return_pointer`, which the caller keeps borrowed for the call.
unsafe impl Ioctl for Query<'_> {
    type Output = IoctlOutput;
    const IS_MUTATING: bool = false;

    fn opcode(&self) -> Opcode {
        opcode::from_components(Direction::Write, b'd', INFO_NR, size_of::<Info>())
    }

    fn as_ptr(&mut self) -> *mut core::ffi::c_void {
        (self.info as *mut Info).cast()
    }

    unsafe fn output_from_ptr(out: IoctlOutput, _: *mut core::ffi::c_void) -> rustix::io::Result<IoctlOutput> {
        Ok(out)
    }
}

/// What amdgpu says of a card: its GPU family (`AMDGPU_FAMILY_*`) and its
/// external revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevInfo {
    pub family: u32,
    pub external_rev: u32,
}

/// The device information of the card whose render node is `node`
/// (`/dev/dri/renderD128`).
pub fn dev_info(node: &Path) -> io::Result<DevInfo> {
    let fd = rustix::fs::open(node, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY, Mode::empty())?;
    let mut device = [0u32; DEVICE_WORDS];
    let mut info = Info {
        return_pointer: device.as_mut_ptr() as u64,
        return_size: size_of_val(&device) as u32,
        query: DEV_INFO,
        ..Info::default()
    };
    // SAFETY: `Query` passes the `Info` the opcode's size describes; its
    // return pointer names `device`, live and exclusively borrowed here,
    // of the size it gives.
    unsafe { rustix::ioctl::ioctl(fd.as_fd(), Query { info: &mut info }) }?;
    Ok(DevInfo { family: device[4], external_rev: device[2] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_amdgpu_drm_h_s() {
        // DRM_IOCTL_AMDGPU_INFO: _IOW('d', 0x45, struct drm_amdgpu_info).
        assert_eq!(size_of::<Info>(), 32);
        let op = opcode::from_components(Direction::Write, b'd', INFO_NR, size_of::<Info>());
        assert_eq!(op as u64, 0x4020_6445);
    }

    #[test]
    fn a_node_that_is_not_amdgpu_s_fails() {
        assert!(dev_info(Path::new("/nonexistent/renderD128")).is_err());
        assert!(dev_info(Path::new("/dev/null")).is_err());
    }

    /// The host's AMD render nodes, printed (`--ignored --nocapture`): the
    /// observed family and revision of each.
    #[test]
    #[ignore = "reads the host's GPUs"]
    fn the_host_s_amd_cards() {
        for n in 128..136 {
            let node = format!("/dev/dri/renderD{n}");
            if let Ok(i) = dev_info(Path::new(&node)) {
                println!("{node}: family {:#x} external_rev {:#x}", i.family, i.external_rev);
            }
        }
    }
}
