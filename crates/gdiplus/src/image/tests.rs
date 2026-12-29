use super::*;

const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = 0xFFFF_FFFF;

fn over(back: Matrix, mode: Mode) -> Sampler {
    Sampler { width: 2, height: 1, pixels: vec![BLACK, WHITE], back, mode, outside: Outside::Edge }
}

fn scaled(by: f64) -> Matrix {
    Matrix { m11: by, ..Matrix::IDENTITY }
}

#[test]
fn a_bitmap_at_its_own_size_is_itself() {
    for mode in [Mode::Nearest, Mode::Bilinear, Mode::Prefiltered] {
        let s = over(Matrix { dx: -5.0, dy: -3.0, ..Matrix::IDENTITY }, mode);
        assert_eq!((s.colour(5, 3), s.colour(6, 3)), (BLACK, WHITE), "{mode:?}");
    }
}

#[test]
fn between_two_pixels_is_a_mix_or_the_nearest() {
    assert_eq!(over(scaled(0.5), Mode::Bilinear).colour(1, 0), 0xFF80_8080);
    assert_eq!(over(scaled(0.25), Mode::Nearest).colour(1, 0), BLACK);
    assert_eq!(over(scaled(0.25), Mode::Nearest).colour(3, 0), WHITE);
}

#[test]
fn a_smaller_bitmap_is_the_mean_of_what_it_covers() {
    let s = over(Matrix { m11: 2.0, dx: 0.5, ..Matrix::IDENTITY }, Mode::Prefiltered);
    assert_eq!(s.colour(0, 0), 0xFF80_8080);
}

/// The colours from pixel -3 to 4 of two pixels, black and white.
fn beside(wrap: u32) -> Vec<u32> {
    let mut s = over(Matrix::IDENTITY, Mode::Nearest);
    s.outside = Outside::from_raw(wrap).unwrap();
    (-3..5).map(|x| s.colour(x, 0)).collect()
}

#[test]
fn a_texture_is_tiled_mirrored_or_clear_outside() {
    let (b, w) = (BLACK, WHITE);
    assert_eq!(beside(0), [w, b, w, b, w, b, w, b]);
    assert_eq!(beside(1), [w, w, b, b, w, w, b, b]);
    assert_eq!(beside(2), beside(0));
    assert_eq!(beside(3), beside(1));
    assert_eq!(beside(4), [0, 0, 0, b, w, 0, 0, 0]);
    assert_eq!(Outside::from_raw(5), None);
}

#[test]
fn a_clear_pixel_does_not_darken_its_neighbour() {
    let mut s = over(scaled(0.5), Mode::Bilinear);
    s.pixels[0] = 0;
    assert_eq!(s.colour(1, 0), 0x80FF_FFFF);
}
