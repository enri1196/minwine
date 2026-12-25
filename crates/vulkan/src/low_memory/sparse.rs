//! Imported memory has no sparse resources (D1179).
//!
//! Mesa's llvmpipe binds sparse memory by mapping the memory's file
//! descriptor again, and has none for memory imported from the program's
//! pages: it maps descriptor 0 instead. What the program writes is lost, or
//! goes to the file that is standard input. So where memory would be imported
//! the program finds no sparse feature, queue or format, and a device with
//! such a feature is refused.

use super::*;
use crate::external::ERROR_FORMAT_NOT_SUPPORTED;
use crate::layout::{PhysicalDeviceFeatures, PhysicalDeviceFeatures2, PhysicalDeviceImageFormatInfo2};

const ERROR_FEATURE_NOT_PRESENT: i32 = -8;
/// `VK_QUEUE_SPARSE_BINDING_BIT`.
const QUEUE_SPARSE_BINDING_BIT: u32 = 8;
/// The sparse binding, residency and aliased bits: the same three of
/// `VkBufferCreateFlagBits` and `VkImageCreateFlagBits`.
const CREATE_SPARSE_BITS: u32 = 7;

/// `VkQueueFamilyProperties`: its size, and where its `queueFlags` is.
const QUEUE_FAMILY: (usize, usize) = (24, 0);
/// The same of `VkQueueFamilyProperties2`.
const QUEUE_FAMILY_2: (usize, usize) = (40, 16);

/// The sparse features of a structure, each a `VkBool32` at one of `fields`.
struct Features {
    s_type: u32,
    size: usize,
    fields: &'static [usize],
}

/// `sparseBinding` to `sparseResidencyAliased` of a
/// `VkPhysicalDeviceFeatures` at `base`.
const fn core_fields(base: usize) -> [usize; 9] {
    let mut at = [0; 9];
    let mut i = 0;
    while i < at.len() {
        at[i] = base + offset_of!(PhysicalDeviceFeatures, sparse) + 4 * i;
        i += 1;
    }
    at
}

const CORE: Features = Features { s_type: 0, size: size_of::<PhysicalDeviceFeatures>(), fields: &core_fields(0) };

/// The structures of a chain that have some, as the registry's headers lay
/// them out on x64.
const CHAINED: [Features; 5] = [
    Features {
        s_type: stype::FEATURES_2,
        size: FEATURES_2_SIZE,
        fields: &core_fields(offset_of!(PhysicalDeviceFeatures2, features)),
    },
    // VkPhysicalDeviceShaderImageAtomicInt64FeaturesEXT
    Features { s_type: 1_000_234_000, size: 24, fields: &[20] },
    // VkPhysicalDeviceShaderAtomicFloatFeaturesEXT
    Features { s_type: 1_000_260_000, size: 64, fields: &[56, 60] },
    // VkPhysicalDeviceShaderAtomicFloat2FeaturesEXT
    Features { s_type: 1_000_273_000, size: 64, fields: &[60] },
    // VkPhysicalDeviceExtendedSparseAddressSpaceFeaturesNV
    Features { s_type: 1_000_492_000, size: 24, fields: &[16] },
];

impl Features {
    /// Whether the structure at `at` has one of them on; with `clear`, none
    /// is afterwards.
    fn on(&self, mem: &dyn Memory, at: u64, clear: bool) -> Result<bool, Fault> {
        let mut b = vec![0; self.size];
        mem.read(at, &mut b)?;
        let on = self.fields.iter().any(|&f| field_u32(&b, f) != 0);
        if on && clear {
            self.fields.iter().for_each(|&f| set_field_u32(&mut b, f, 0));
            mem.write(at, &b)?;
        }
        Ok(on)
    }

    /// [`Self::on`] for the structures of the chain at `head`.
    fn in_chain(c: &Call, head: u64, clear: bool) -> Result<bool, Fault> {
        let mut on = false;
        for (at, s_type) in c.chain(head)? {
            if let Some(f) = CHAINED.iter().find(|f| f.s_type == s_type) {
                on |= f.on(&c.both, at, clear)?;
            }
        }
        Ok(on)
    }
}

/// Whether `flags` of a buffer or an image make it sparse.
pub(super) fn is_sparse(flags: u32) -> bool {
    flags & CREATE_SPARSE_BITS != 0
}

impl LowMemory {
    /// Whether a device of `physical` would have imported memory.
    fn imports(&self, c: &mut Call, physical: u64) -> bool {
        matches!(self.pick(c, physical), Ok(Some(Pick { way: Way::Imported { .. }, .. })))
    }

    /// `vkCreateDevice`'s answer when the program enables a sparse feature,
    /// which it was not offered.
    pub(super) fn refuse_sparse(&self, c: &Call, info: &[u8]) -> Result<Option<u64>, Fault> {
        let core = field_u64(info, offset_of!(DeviceCreateInfo, p_enabled_features));
        let on = (core != 0 && CORE.on(&c.both, core, false)?)
            || Features::in_chain(c, field_u64(info, offset_of!(DeviceCreateInfo, p_next)), false)?;
        if !on {
            return Ok(None);
        }
        self.report(
            c.log,
            "vulkan: vkCreateDevice fails: a 32-bit program enables a sparse feature, and the memory of this driver, \
             imported from the program's pages, has none (D1179)",
        );
        Ok(Some(vk_result(ERROR_FEATURE_NOT_PRESENT)))
    }

    /// `vkGetPhysicalDeviceFeatures(physicalDevice, pFeatures)`, and with
    /// `chained` `vkGetPhysicalDeviceFeatures2`.
    pub(super) fn features(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        chained: bool,
    ) -> Result<u64, CallError> {
        let r = c.next(index, a)?;
        if self.imports(c, a[0]) {
            match chained {
                true => Features::in_chain(c, a[1], true)?,
                false => CORE.on(&c.both, a[1], true)?,
            };
        }
        Ok(r)
    }

    /// `vkGetPhysicalDeviceQueueFamilyProperties(physicalDevice, pCount,
    /// pProperties)`, and `vkGetPhysicalDeviceQueueFamilyProperties2` with
    /// `chained`.
    pub(super) fn queue_families(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        chained: bool,
    ) -> Result<u64, CallError> {
        let r = c.next(index, a)?;
        if a[2] != 0 && self.imports(c, a[0]) {
            let (size, flags) = if chained { QUEUE_FAMILY_2 } else { QUEUE_FAMILY };
            let mut all = vec![0; c.both.read_u32(a[1])? as usize * size];
            c.both.read(a[2], &mut all)?;
            for family in all.chunks_exact_mut(size) {
                let without = field_u32(family, flags) & !QUEUE_SPARSE_BINDING_BIT;
                set_field_u32(family, flags, without);
            }
            c.both.write(a[2], &all)?;
        }
        Ok(r)
    }

    /// A query of the sparse formats, whose count is at `count`: none.
    pub(super) fn sparse_formats(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        count: u64,
    ) -> Result<u64, CallError> {
        if !self.imports(c, a[0]) {
            return c.next(index, a);
        }
        c.both.write_u32(count, 0)?;
        Ok(0)
    }

    /// `vkGetPhysicalDeviceImageFormatProperties` or its second form, for an
    /// image with `flags`: a sparse one has no format.
    pub(super) fn image_format(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        flags: u32,
    ) -> Result<u64, CallError> {
        if is_sparse(flags) && self.imports(c, a[0]) {
            return Ok(vk_result(ERROR_FORMAT_NOT_SUPPORTED));
        }
        c.next(index, a)
    }

    /// The `flags` of `vkGetPhysicalDeviceImageFormatProperties2`'s
    /// structure at `at`.
    pub(super) fn image_flags(c: &Call, at: u64) -> Result<u32, Fault> {
        let info: [u8; size_of::<PhysicalDeviceImageFormatInfo2>()] = c.read(at)?;
        Ok(field_u32(&info, offset_of!(PhysicalDeviceImageFormatInfo2, flags)))
    }
}
