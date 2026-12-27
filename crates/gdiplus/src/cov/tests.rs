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

// ------------------------------------------------------------ D746: shapes through a mapping

fn scale_translate(sx: f64, sy: f64, dx: f64, dy: f64) -> Matrix {
    Matrix { m11: sx, m12: 0.0, m21: 0.0, m22: sy, dx, dy }
}

fn total(c: &Cov) -> i64 {
    c.alpha.iter().map(|&a| i64::from(a)).sum()
}

#[test]
fn world_rectangles_go_through_the_mapping() {
    // ScaleTransform(-1, 1) then TranslateTransform(20, 0) appended: x maps
    // to 20 - x, so 2..6 lands on 14..18.
    let m = scale_translate(-1.0, 1.0, 20.0, 0.0);
    assert_eq!(fill_rect((2.0, 1.0, 4.0, 3.0), &m, true, BIG), rect(14.0, 1.0, 18.0, 4.0, true, BIG));
    // A scale doubles it.
    let m = scale_translate(2.0, 2.0, 0.0, 0.0);
    assert_eq!(fill_rect((1.0, 1.0, 2.0, 2.0), &m, false, BIG), rect(2.0, 2.0, 6.0, 6.0, false, BIG));
    assert!(fill_rect((0.0, 0.0, 0.0, 3.0), &Matrix::IDENTITY, true, BIG).is_empty());
    // A rotation is a polygon.
    let r = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 0.0, dy: 0.0 };
    let c = fill_rect((0.0, 0.0, 4.0, 2.0), &r, true, BIG);
    assert!((total(&c) - 8 * 255).abs() <= 8 * 255 / 100, "{}", total(&c));
}

/// Pixel (x, y)'s fraction inside the ellipse centred at (cx, cy) with
/// radii rx, ry, by 16 x 16 samples, as 0 to 255.
fn sampled_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, x: i32, y: i32) -> i32 {
    let mut n = 0;
    for j in 0..16 {
        for i in 0..16 {
            let px = f64::from(x) - 0.5 + (f64::from(i) + 0.5) / 16.0;
            let py = f64::from(y) - 0.5 + (f64::from(j) + 0.5) / 16.0;
            let (u, v) = ((px - cx) / rx, (py - cy) / ry);
            if u * u + v * v <= 1.0 {
                n += 1;
            }
        }
    }
    (n * 255 + 128) / 256
}

/// Tolerance: every pixel within 10 of 255 of the sampled reference, the
/// total area within 0.5% of pi rx ry.
#[test]
fn ellipses_match_the_sampled_reference() {
    for &(x, y, w, h) in &[(2.0, 3.0, 16.0, 16.0), (0.0, 0.0, 21.0, 9.0), (5.5, 1.0, 7.0, 12.0)] {
        let c = ellipse((x, y, w, h), &Matrix::IDENTITY, true, BIG);
        let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        for py in -2..30 {
            for px in -2..30 {
                let want = sampled_ellipse(cx, cy, rx, ry, px, py);
                let got = i32::from(c.get(px, py));
                assert!((got - want).abs() <= 10, "{x},{y} {w}x{h} pixel {px},{py}: {got} vs {want}");
            }
        }
        let area = std::f64::consts::PI * rx * ry * 255.0;
        assert!(((total(&c) as f64) - area).abs() <= area * 0.005, "{} vs {area}", total(&c));
    }
}

#[test]
fn a_mirrored_ellipse_is_the_mirror_image() {
    // DrawCloseButton's right-to-left case: Scale(-1, 1), Translate(32, 0)
    // appended, then Translate(4, 2) prepended: x maps to 32 - (x + 4).
    let m = scale_translate(-1.0, 1.0, 28.0, 2.0);
    let c = ellipse((0.0, 0.0, 14.0, 14.0), &m, true, BIG);
    for py in -1..20 {
        for px in -1..40 {
            let want = sampled_ellipse(21.0, 9.0, 7.0, 7.0, px, py);
            assert!((i32::from(c.get(px, py)) - want).abs() <= 10, "pixel {px},{py}");
        }
    }
    // Aliased: whole pixels; degenerate: nothing.
    let a = ellipse((0.0, 0.0, 14.0, 14.0), &m, false, BIG);
    assert!(a.alpha.iter().all(|&v| v == 0 || v == 255));
    assert!(ellipse((0.0, 0.0, 14.0, -1.0), &m, true, BIG).is_empty());
    assert!(ellipse((0.0, 0.0, 14.0, 14.0), &scale_translate(0.0, 1.0, 0.0, 0.0), true, BIG).is_empty());
}

#[test]
fn world_pens_scale_with_the_transform_and_device_pens_do_not() {
    let m = scale_translate(2.0, 2.0, 0.0, 0.0);
    // y = 5 world is y = 10 device; a World width of 1 is 2 device pixels:
    // rows 9 and 10 fully (9.0..11.0 covers half of 9 and 11, all of 10).
    let c = stroke((1.0, 5.0), (8.0, 5.0), Width::World(1.0), &m, true, BIG);
    assert_eq!((c.get(8, 9), c.get(8, 10), c.get(8, 11)), (128, 255, 128));
    // A device width of 1 stays one pixel.
    let d = stroke((1.0, 5.0), (8.0, 5.0), Width::Device(1.0), &m, true, BIG);
    assert_eq!((d.get(8, 9), d.get(8, 10), d.get(8, 11)), (0, 255, 0));
    // Width 0 is one device pixel (Learn), and so is a world width that
    // shrinks below it.
    let z = stroke((1.0, 5.0), (8.0, 5.0), Width::World(0.0), &m, true, BIG);
    assert_eq!(z, d);
    let thin = stroke((1.0, 5.0), (8.0, 5.0), Width::World(0.2), &m, true, BIG);
    assert_eq!(thin, d);
    // The line moves with the mapping.
    let t = stroke((0.0, 0.0), (4.0, 0.0), Width::Device(1.0), &scale_translate(1.0, 1.0, 3.0, 7.0), true, BIG);
    assert_eq!(t.get(5, 7), 255);
    assert!(stroke((2.0, 2.0), (2.0, 2.0), Width::World(3.0), &m, true, BIG).is_empty());
}

#[test]
fn a_pen_rectangle_is_its_outline() {
    // DrawRectangle(0, 0, 4, 2) with a 1-pixel pen: the stroke from -0.5 to
    // 0.5 either side of each edge, whole pixels: the ring of 0..=4 x
    // 0..=2 without its inside, pixels (1..=3, 1).
    let c = frame((0.0, 0.0, 4.0, 2.0), Width::Device(1.0), &Matrix::IDENTITY, true, BIG);
    assert_eq!(c.area, Rect::new(0, 0, 5, 3));
    for y in 0..3 {
        for x in 0..5 {
            let ring = x == 0 || x == 4 || y == 0 || y == 2;
            assert_eq!(c.get(x, y), if ring { 255 } else { 0 }, "pixel {x},{y}");
        }
    }
    // The same in world units through no scaling, aliased.
    assert_eq!(frame((0.0, 0.0, 4.0, 2.0), Width::World(1.0), &Matrix::IDENTITY, false, BIG), c);
    // A pen as wide as the rectangle fills it.
    let f = frame((0.0, 0.0, 4.0, 2.0), Width::Device(4.0), &Matrix::IDENTITY, true, BIG);
    assert_eq!(f, rect(-2.0, -2.0, 6.0, 4.0, true, BIG));
    // A World pen scales: 2 device pixels under Scale(2, 2).
    let s = frame((0.0, 0.0, 4.0, 4.0), Width::World(1.0), &scale_translate(2.0, 2.0, 0.0, 0.0), true, BIG);
    assert_eq!(s.get(0, 4), 255);
    assert!((i32::from(s.get(1, 4)) - 128).abs() <= 1);
    assert_eq!(s.get(2, 4), 0);
    // Negative sizes draw nothing; a zero width draws the collapsed outline.
    assert!(frame((0.0, 0.0, -1.0, 2.0), Width::Device(1.0), &Matrix::IDENTITY, true, BIG).is_empty());
    assert_eq!(
        frame((3.0, 0.0, 0.0, 2.0), Width::Device(1.0), &Matrix::IDENTITY, true, BIG),
        rect(2.5, -0.5, 3.5, 2.5, true, BIG)
    );
}

#[test]
fn a_rotated_pen_rectangle_covers_its_area() {
    // 45 degrees: the outline of a 10 x 6 rectangle, pen 2 wide: (12 x 8) -
    // (8 x 4) = 64 square units, mitred corners included.
    let (c, s) = (std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2);
    let m = Matrix { m11: c, m12: s, m21: -s, m22: c, dx: 20.0, dy: 2.0 };
    let f = frame((0.0, 0.0, 10.0, 6.0), Width::World(2.0), &m, true, BIG);
    assert!((total(&f) - 64 * 255).abs() <= 64 * 255 / 100, "{}", total(&f));
    let d = frame((0.0, 0.0, 10.0, 6.0), Width::Device(2.0), &m, true, BIG);
    assert!((total(&d) - 64 * 255).abs() <= 64 * 255 / 100, "{}", total(&d));
}

#[test]
fn offsets_move_edges_outward_and_inward() {
    let p = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)];
    assert_eq!(offset(&p, 1.0), Some([(-1.0, -1.0), (5.0, -1.0), (5.0, 3.0), (-1.0, 3.0)]));
    assert_eq!(offset(&p, -0.5), Some([(0.5, 0.5), (3.5, 0.5), (3.5, 1.5), (0.5, 1.5)]));
    // The other way round gives the same outline.
    let mut q = p;
    q.reverse();
    let mut o = offset(&q, 1.0).unwrap();
    o.reverse();
    assert_eq!(o.iter().map(|v| v.0 + v.1).sum::<f64>(), 12.0);
    // Too far inward turns it inside out.
    assert_eq!(offset(&p, -1.0), None);
    assert_eq!(offset(&p, -2.0), None);
}

#[test]
fn far_shapes_are_cut_off_outside_their_limit() {
    // zeno took more than a minute over some of these, and its arithmetic
    // overflowed (D1356).
    let limit = Rect::new(0, 0, 40, 30);
    let far = f64::from(i32::MIN);
    let c = line((5.0, -10.0), (5.0, far), 1.0, true, Rect::new(0, -40, 40, 30));
    assert_eq!((c.get(5, -20), c.get(4, -20), c.get(6, -20)), (255, 0, 0));
    // Against the sampled reference: as near as zeno comes with any edge of
    // some hundred pixels.
    for (dx, dy) in [(1.0, 1.0), (3.0, -1.0), (-2.0, 7.0), (-40.0, -3.0)] {
        let (p1, p2) = ((20.0 - dx * 5e7, 15.0 - dy * 5e7), (20.0 + dx * 5e7, 15.0 + dy * 5e7));
        let c = line(p1, p2, 3.0, true, limit);
        let quad = quad(p1, p2, 1.5, 0.0).unwrap();
        for y in 0..30 {
            for x in 0..40 {
                let (want, got) = (sampled(&quad, x, y), i32::from(c.get(x, y)));
                assert!((got - want).abs() <= 32, "{dx},{dy} pixel {x},{y}: {got} vs {want}");
            }
        }
    }
    // An ellipse around the limit covers it, and its far edge is a line.
    let c = ellipse((-1e9, -1e9, 2e9, 2e9), &Matrix::IDENTITY, true, limit);
    assert!(c.area == limit && c.alpha.iter().all(|&a| a == 255));
    let c = ellipse((-2e9, -1e9, 2e9 + 10.0, 2e9), &Matrix::IDENTITY, true, limit);
    assert_eq!((c.get(8, 15), c.get(12, 15)), (255, 0));
    // The hole of a rotated frame stays a hole.
    let r = Matrix { m11: 0.6, m12: 0.8, m21: -0.8, m22: 0.6, dx: 0.0, dy: 0.0 };
    assert_eq!(total(&frame((-1e9, -1e9, 2e9, 2e9), Width::Device(5.0), &r, true, limit)), 0);
    // Numbers past any use end too.
    for v in [1e30, -1e30, 3e38] {
        line((0.0, 0.0), (v, 7.0), 1.0, true, limit);
        line((v, v), (-v, 3.0), v.abs(), false, limit);
        ellipse((-v.abs(), 0.0, 2.0 * v.abs(), 9.0), &r, true, limit);
    }
}
