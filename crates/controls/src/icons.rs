//! comctl32's LoadIconWithScaleDown choice of an icon image (D434).
//!
//! Windows' documentation: the function loads an image larger than the
//! size asked and scales it down, rather than a smaller one scaled up; with
//! no larger image it takes the closest smaller one. Among images of one
//! size the deepest colour wins. PNG images take part like DIBs (D441).

/// One image of an icon directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Width and height in pixels (a directory's 0 is 256).
    pub w: u32,
    pub h: u32,
    /// Bits per pixel.
    pub bits: u16,
    /// The image's data is missing (no RT_ICON of its id, or outside its
    /// file): never chosen.
    pub missing: bool,
}

/// A directory entry's size byte: 0 is 256.
pub fn dir_size(b: u8) -> u32 {
    if b == 0 { 256 } else { u32::from(b) }
}

/// The index of the image LoadIconWithScaleDown takes for `cx` by `cy`
/// among `n` images: the smallest that covers both (by area), else the
/// largest; the deepest colour among equal sizes, then the first. Missing
/// images are left out. `None` when no image is left.
pub fn scale_down_choice(n: usize, image: impl Fn(usize) -> Image, cx: u32, cy: u32) -> Option<usize> {
    let mut best: Option<(usize, Image)> = None;
    for i in 0..n {
        let im = image(i);
        if im.missing {
            continue;
        }
        let better = match best {
            None => true,
            Some((_, b)) => {
                let covers = |x: &Image| x.w >= cx && x.h >= cy;
                let area = |x: &Image| u64::from(x.w) * u64::from(x.h);
                match (covers(&im), covers(&b)) {
                    (true, false) => true,
                    (false, true) => false,
                    // Both cover: the smaller; neither: the larger.
                    (c, _) => {
                        let (a, ab) = (area(&im), area(&b));
                        if a == ab { im.bits > b.bits } else { (a < ab) == c }
                    }
                }
            }
        };
        if better {
            best = Some((i, im));
        }
    }
    best.map(|(i, _)| i)
}
