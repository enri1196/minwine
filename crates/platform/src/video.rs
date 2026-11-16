//! Owned SDL commands and window frames. Windows policy and HWND validation
//! live in nt-layer.
use std::sync::{Arc, Mutex};
pub use sys::sdl::WindowEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Create {
        id: u64,
        title: String,
        width: i32,
        height: i32,
    },
    Show {
        id: u64,
        visible: bool,
    },
    Destroy {
        id: u64,
    },
    /// The primary display's desktop size and refresh rate, for
    /// GetDeviceCaps (Task 25 owns monitor topology).
    Display,
}
impl Command {
    pub(crate) fn run(self, owner: &mut sys::sdl::Owner) -> Result<Vec<u8>, String> {
        let create = matches!(self, Self::Create { .. });
        match self {
            Self::Create { id, title, width, height } => owner.create_window(id, &title, width, height)?,
            Self::Show { id, visible } => owner.show_window(id, visible)?,
            Self::Destroy { id } => owner.destroy_window(id),
            Self::Display => {
                let (w, h, hz) = owner.display()?;
                return Ok([w, h, hz].iter().flat_map(|v| v.to_le_bytes()).collect());
            }
        }
        Ok(if create { owner.initialize_video()?.into_bytes() } else { Vec::new() })
    }
}

/// A window's client pixels (M9 Task 24, D337): 32 bpp, 0x00RRGGBB little
/// endian, top-down rows of `width * 4` bytes. GDI writes it on the
/// drawing thread; the original-main owner reads it to present. Only GDI
/// writes a frame: a window has one render owner, and M10's swapchains
/// will take a window instead of sharing this frame.
#[derive(Debug, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// What changed since the last present: left, top, right, bottom.
    pub dirty: Option<[i32; 4]>,
}

pub type SharedFrame = Arc<Mutex<Frame>>;

impl Frame {
    pub fn new(width: u32, height: u32) -> Frame {
        Frame { width, height, pixels: vec![0; width as usize * height as usize * 4], dirty: None }
    }

    /// A new size: the old pixels stay at the top left, the rest is black.
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        let mut p = vec![0u8; width as usize * height as usize * 4];
        let (cw, ch) = (width.min(self.width) as usize * 4, height.min(self.height) as usize);
        for y in 0..ch {
            let src = y * self.width as usize * 4;
            let dst = y * width as usize * 4;
            p[dst..dst + cw].copy_from_slice(&self.pixels[src..src + cw]);
        }
        *self = Frame { width, height, pixels: p, dirty: None };
        self.mark_all();
    }

    pub fn mark(&mut self, r: [i32; 4]) {
        let r = [r[0].max(0), r[1].max(0), r[2].min(self.width as i32), r[3].min(self.height as i32)];
        if r[0] >= r[2] || r[1] >= r[3] {
            return;
        }
        self.dirty = Some(match self.dirty {
            None => r,
            Some(d) => [d[0].min(r[0]), d[1].min(r[1]), d[2].max(r[2]), d[3].max(r[3])],
        });
    }

    pub fn mark_all(&mut self) {
        self.mark([0, 0, self.width as i32, self.height as i32]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_the_top_left_and_marks_everything() {
        let mut f = Frame::new(2, 2);
        f.pixels.copy_from_slice(&[1; 16]);
        f.resize(3, 1);
        assert_eq!(f.pixels, [1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(f.dirty, Some([0, 0, 3, 1]));
        f.dirty = None;
        f.mark([-4, 0, 1, 9]);
        f.mark([2, 0, 3, 1]);
        assert_eq!(f.dirty, Some([0, 0, 3, 1]));
        f.dirty = None;
        f.mark([5, 5, 6, 6]);
        assert_eq!(f.dirty, None);
    }
}
