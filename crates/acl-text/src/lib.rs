//! The logic of minwine's icacls.exe (M11, D951), no_std and without
//! allocation so the guest program and the host tests share it: the
//! command line ([`cmd`]), the permission notation ([`perm`]), the ACL
//! edits ([`acl`]), the texts ([`msg`]) and the commands carried out over
//! a [`engine::System`] ([`engine`]). Every rule is native run
//! 50122810967's (`docs/m11-evidence/icacls/`); the ones it did not show
//! are marked inferred where they are written.

#![no_std]

pub mod acl;
pub mod cmd;
pub mod engine;
pub mod msg;
pub mod perm;

#[cfg(test)]
mod tests;
