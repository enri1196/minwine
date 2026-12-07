//! Coverage against hand-computed areas (rectangles, exact) and against a
//! reference rasterization by 16 x 16 point sampling (lines and polygons:
//! zeno's area coverage within 8 of 255 of the samples' fraction).

use super::*;

const BIG: Rect = Rect { left: -1000, top: -1000, right: 1000, bottom: 1000 };

fn row(c: &Cov, y: i32) -> Vec<u8> {
    (c.area.left..c.area.right).map(|x| c.get(x, y)).collect()
}

#[test]
fn an_integer_rectangle_covers_half_pixels_at_its_edges() {
    // Pixel centres at integers: the edges of 0..4 x 0..2 cut pixels 0 and
    // 4 (columns) and 0 and 2 (rows) in half.
    let c = rect(0.0, 0.0, 4.0, 2.0, true, BIG);
    assert_eq!(c.area, Rect::new(0, 0, 5, 3));
    assert_eq!(row(&c, 0), [64, 128, 128, 128, 64]);
    assert_eq!(row(&c, 1), [128, 255, 255, 255, 128]);
    assert_eq!(row(&c, 2), [64, 128, 128, 128, 64]);
}

#[test]
fn a_half_offset_rectangle_is_crisp() {
    let c = rect(-0.5, -0.5, 3.5, 1.5, true, BIG);
    assert_eq!(c.area, Rect::new(0, 0, 4, 2));
    assert!(c.alpha.iter().all(|&a| a == 255));
}

#[test]
fn a_fractional_rectangle_covers_by_area() {
    // 0.25 of pixel 0's width from x = 0.25 to 0.5, all of its height.
    let c = rect(0.25, -0.5, 1.0, 0.5, true, BIG);
    assert_eq!(c.get(0, 0), 64);
    assert_eq!(c.get(1, 0), 128);
}

#[test]
fn aliased_rectangles_take_the_pixels_whose_centres_they_hold() {
    let c = rect(0.0, 0.0, 4.0, 2.0, false, BIG);
    assert_eq!(c.area, Rect::new(0, 0, 4, 2));
    assert!(c.alpha.iter().all(|&a| a == 255));
    // Reversed corners are the same rectangle.
    assert_eq!(rect(4.0, 2.0, 0.0, 0.0, false, BIG), c);
    // Centres 1 and 2 lie in [0.6, 2.4).
    assert_eq!(rect(0.6, 0.0, 2.4, 1.0, false, BIG).area, Rect::new(1, 0, 3, 1));
}

#[test]
fn empty_and_huge_rectangles() {
    assert!(rect(1.0, 1.0, 1.0, 5.0, true, BIG).is_empty());
    assert!(rect(f64::NAN, 0.0, 1.0, 1.0, true, BIG).is_empty());
    let limit = Rect::new(0, 0, 8, 8);
    let c = rect(-1e9, -1e9, 1e9, 1e9, true, limit);
    assert_eq!(c.area, limit);
    assert!(c.alpha.iter().all(|&a| a == 255));
}

/// The fraction of pixel (x, y)'s square inside the convex polygon `pts`,
/// by 16 x 16 samples, as 0 to 255.
fn sampled(pts: &[Pt], x: i32, y: i32) -> i32 {
    let inside = |px: f64, py: f64| {
        let mut sign = 0.0f64;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let cross = (b.0 - a.0) * (py - a.1) - (b.1 - a.1) * (px - a.0);
            if cross != 0.0 {
                if sign == 0.0 {
                    sign = cross.signum();
                } else if cross.signum() != sign {
                    return false;
                }
            }
        }
        true
    };
    let mut n = 0;
    for j in 0..16 {
        for i in 0..16 {
            let px = f64::from(x) - 0.5 + (f64::from(i) + 0.5) / 16.0;
            let py = f64::from(y) - 0.5 + (f64::from(j) + 0.5) / 16.0;
            if inside(px, py) {
                n += 1;
            }
        }
    }
    (n * 255 + 128) / 256
}

#[test]
fn a_horizontal_line_fills_its_row() {
    // y = 5, one pixel wide: the row from 4.5 to 5.5; flat caps at x = 0
    // and 10 cut pixels 0 and 10 in half.
    let c = line((0.0, 5.0), (10.0, 5.0), 1.0, true, BIG);
    let r = row(&c, 5);
    let at = |x: i32| r[(x - c.area.left) as usize];
    for x in 1..10 {
        assert_eq!(at(x), 255, "x {x}");
    }
    assert!((i32::from(at(0)) - 128).abs() <= 2 && (i32::from(at(10)) - 128).abs() <= 2);
    assert_eq!(c.get(5, 4), 0);
    assert_eq!(c.get(5, 6), 0);
}

#[test]
fn diagonal_lines_match_the_sampled_reference() {
    for &(p1, p2, w) in
        &[((2.0, 3.0), (17.0, 11.0), 1.0), ((10.0, 0.0), (0.0, 10.0), 2.5), ((1.5, 1.5), (9.0, 2.0), 1.0)]
    {
        let c = line(p1, p2, w, true, BIG);
        let (dx, dy): (f64, f64) = (p2.0 - p1.0, p2.1 - p1.1);
        let len = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / len * w / 2.0, dx / len * w / 2.0);
        let quad = [(p1.0 + nx, p1.1 + ny), (p2.0 + nx, p2.1 + ny), (p2.0 - nx, p2.1 - ny), (p1.0 - nx, p1.1 - ny)];
        for y in -2..22 {
            for x in -2..22 {
                let want = sampled(&quad, x, y);
                let got = i32::from(c.get(x, y));
                assert!((got - want).abs() <= 8, "{p1:?}-{p2:?} pixel {x},{y}: {got} vs {want}");
            }
        }
    }
}

#[test]
fn thin_pens_draw_one_pixel_and_points_draw_nothing() {
    let c = line((0.0, 2.0), (6.0, 2.0), 0.1, true, BIG);
    assert_eq!(c.get(3, 2), 255);
    assert!(line((3.0, 3.0), (3.0, 3.0), 4.0, true, BIG).is_empty());
}

#[test]
fn aliased_lines_are_whole_pixels() {
    let c = line((0.0, 2.0), (6.0, 2.0), 1.0, false, BIG);
    assert!(c.alpha.iter().all(|&a| a == 0 || a == 255));
    assert_eq!(c.get(3, 2), 255);
    assert_eq!(c.get(3, 1), 0);
}

#[test]
fn a_polygon_stays_in_its_limit() {
    let limit = Rect::new(0, 0, 4, 4);
    let c = polygon(&[(-50.0, -50.0), (50.0, -50.0), (50.0, 50.0), (-50.0, 50.0)], true, limit);
    assert_eq!(c.area, limit);
    assert!(c.alpha.iter().all(|&a| a == 255));
}

#[test]
fn clip_to_keeps_only_the_rectangle() {
    let mut c = rect(-0.5, -0.5, 3.5, 3.5, true, BIG);
    c.clip_to(Rect::new(1, 1, 3, 2));
    assert_eq!(c.get(1, 1), 255);
    assert_eq!(c.get(2, 1), 255);
    assert_eq!(c.get(0, 0), 0);
    assert_eq!(c.get(1, 2), 0);
}
