//! Functions imported from our bcryptprimitives.dll.

guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: u64, len: u64) -> u32;
}
