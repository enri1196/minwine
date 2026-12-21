//! GDI frames on Wayland in minwine's own `wl_shm` buffers on SDL's
//! `wl_surface` (D1028), instead of SDL's window surface and its GLES
//! renderer (D237). This slice holds the pure parts: [`plan`] decides where
//! a frame goes and which buffer is written, [`copy`] writes it.

#[allow(dead_code)] // Called by the presenter from D1028's slice S3 on.
pub(crate) mod copy;
#[allow(dead_code)] // Called by the presenter from D1028's slice S3 on.
pub(crate) mod plan;
#[cfg(test)]
mod tests;
