//! A command's argument block split for the host's System V call (D754
//! "The host call").
//!
//! The guest's thunk stores every parameter in order, one slot each:
//! integers and pointers zero-extended, a `float`'s bits in the low 32
//! bits. On x86-64 System V, integers and floats are assigned registers
//! separately, and no Vulkan command has more than three floats or puts a
//! float on the stack, so the call takes the integers in order, then the
//! floats in order, whatever their interleaving.

use nt_types::vulkan::{BLOCK_SLOTS, Command};

/// The most integer arguments a command has.
pub const MAX_INTS: usize = BLOCK_SLOTS - 1;
/// The most `float` arguments a command has.
pub const MAX_FLOATS: usize = 3;

/// A command's arguments as the System V caller takes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    ints: [u64; MAX_INTS],
    floats: [f32; MAX_FLOATS],
    n_ints: u8,
    n_floats: u8,
}

/// Why a block does not fit a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeError {
    /// More parameters or floats than the generic caller has shapes for;
    /// the generator refuses such a registry, so only a corrupt table gets
    /// here.
    TooMany,
}

impl Split {
    /// Splits `block` by `command`'s shape.
    pub fn new(command: &Command, block: &[u64; BLOCK_SLOTS]) -> Result<Split, ShapeError> {
        let params = usize::from(command.params);
        if params > MAX_INTS || command.float_count() as usize > MAX_FLOATS {
            return Err(ShapeError::TooMany);
        }
        let mut s = Split { ints: [0; MAX_INTS], floats: [0.0; MAX_FLOATS], n_ints: 0, n_floats: 0 };
        for (i, &slot) in block.iter().enumerate().take(params) {
            if command.floats & (1 << i) != 0 {
                s.floats[usize::from(s.n_floats)] = f32::from_bits(slot as u32);
                s.n_floats += 1;
            } else {
                s.ints[usize::from(s.n_ints)] = slot;
                s.n_ints += 1;
            }
        }
        Ok(s)
    }

    /// The integer arguments, in order.
    pub fn ints(&self) -> &[u64] {
        &self.ints[..usize::from(self.n_ints)]
    }

    /// The `float` arguments, in order.
    pub fn floats(&self) -> &[f32] {
        &self.floats[..usize::from(self.n_floats)]
    }
}

/// The 64-bit `rax` a host call left, cut to what the command returns, as
/// the guest's result slot holds it.
pub fn result_slot(command: &Command, rax: u64) -> u64 {
    use nt_types::vulkan::Ret;
    match command.ret {
        Ret::Void => 0,
        // VkResult: sign-extended, so the thunk's `as i32` is exact.
        Ret::I32 => rax as u32 as i32 as i64 as u64,
        Ret::U32 => u64::from(rax as u32),
        Ret::U64 | Ret::Ptr => rax,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::vulkan::{command, command_index};

    fn cmd(name: &str) -> &'static Command {
        command(command_index(name).unwrap()).unwrap()
    }

    #[test]
    fn floats_are_taken_out_in_order() {
        let mut block = [0u64; BLOCK_SLOTS];
        block[0] = 0xC0FFEE;
        block[1] = u64::from(1.5f32.to_bits());
        block[2] = u64::from((-2.0f32).to_bits());
        block[3] = u64::from(0.25f32.to_bits()) | 0xDEAD_0000_0000_0000;
        let s = Split::new(cmd("vkCmdSetDepthBias"), &block).unwrap();
        assert_eq!(s.ints(), [0xC0FFEE]);
        assert_eq!(s.floats(), [1.5, -2.0, 0.25]);

        let mut block = [0u64; BLOCK_SLOTS];
        block[0] = 7;
        block[1] = 8;
        block[2] = u64::from(0.5f32.to_bits());
        let s = Split::new(cmd("vkSetDeviceMemoryPriorityEXT"), &block).unwrap();
        assert_eq!((s.ints(), s.floats()), (&[7u64, 8][..], &[0.5f32][..]));
    }

    #[test]
    fn integers_only() {
        let block: [u64; BLOCK_SLOTS] = core::array::from_fn(|i| i as u64 + 1);
        let s = Split::new(cmd("vkCmdTraceRaysNV"), &block).unwrap();
        assert_eq!(s.ints(), &block[..15]);
        assert!(s.floats().is_empty());
        let s = Split::new(cmd("vkCreateInstance"), &block).unwrap();
        assert_eq!(s.ints(), [1, 2, 3]);
    }

    #[test]
    fn results() {
        assert_eq!(result_slot(cmd("vkCreateInstance"), 0xFFFF_FFFF_FFFF_FFF7), (-9i64) as u64);
        assert_eq!(result_slot(cmd("vkCreateInstance"), 0x1234_0000_0000_0000), 0);
        assert_eq!(result_slot(cmd("vkCmdDraw"), 0x55), 0);
        assert_eq!(result_slot(cmd("vkGetPhysicalDeviceWin32PresentationSupportKHR"), 0xAAAA_0000_0000_0001), 1);
        assert_eq!(result_slot(cmd("vkGetBufferDeviceAddress"), u64::MAX), u64::MAX);
    }
}
