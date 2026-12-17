//! Positions, circles and rectangles for game rules.
//!
//! Points and vectors are `[f32; 2]`, like everywhere else in Keel. Every
//! function here uses only `+ - * /`, `sqrt` and rounding, which IEEE 754
//! defines exactly, so the results are the same bits natively and in the
//! browser and replays stay valid across platforms. `f32::sin`, `cos`,
//! `atan2`, `hypot` and `powf` come from the platform's maths library and
//! may differ in the last bit between platforms; use [`rotate`] and
//! [`sin_cos`] in simulation code instead.

use std::f64::consts::FRAC_PI_2;

/// The length of `v`.
pub fn length(v: [f32; 2]) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// The distance between two points.
pub fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    length([b[0] - a[0], b[1] - a[1]])
}

/// The squared distance between two points; cheaper than [`distance`] for
/// comparisons.
pub fn distance_squared(a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    d[0] * d[0] + d[1] * d[1]
}

/// `v` scaled to length 1, or `[0, 0]` if it has no length.
pub fn normalize(v: [f32; 2]) -> [f32; 2] {
    let len = length(v);
    if len > 0.0 {
        [v[0] / len, v[1] / len]
    } else {
        [0.0, 0.0]
    }
}

/// The unit vector from `from` towards `to`, or `[0, 0]` if they are the
/// same point.
pub fn direction(from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    normalize([to[0] - from[0], to[1] - from[1]])
}

/// `v` shortened to at most `max`, keeping its direction: diagonal input
/// `[1, 1]` becomes `[0.707, 0.707]` with `max` 1, `[0.5, 0]` stays.
pub fn clamp_length(v: [f32; 2], max: f32) -> [f32; 2] {
    let len = length(v);
    if len > max && len > 0.0 {
        let s = max / len;
        [v[0] * s, v[1] * s]
    } else {
        v
    }
}

/// `from` moved straight towards `to` by at most `step`, landing on `to`
/// instead of passing it: a chaser moving `speed * dt` per tick.
pub fn move_towards(from: [f32; 2], to: [f32; 2], step: f32) -> [f32; 2] {
    let d = [to[0] - from[0], to[1] - from[1]];
    let len = length(d);
    if len <= step || len == 0.0 {
        to
    } else {
        let s = step / len;
        [from[0] + d[0] * s, from[1] + d[1] * s]
    }
}

/// `v` turned by `radians`; positive turns clockwise on screen (`y` points
/// down). The same bits on every platform, unlike `f32::sin` and `cos`.
pub fn rotate(v: [f32; 2], radians: f32) -> [f32; 2] {
    let (sin, cos) = sin_cos(radians);
    [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos]
}

/// `(sin, cos)` of `radians`, the same bits on every platform. Accurate to
/// about 1e-7 for angles within a few thousand radians of 0.
pub fn sin_cos(radians: f32) -> (f32, f32) {
    let x = f64::from(radians);
    let quadrant = (x / FRAC_PI_2).round();
    let r = x - quadrant * FRAC_PI_2;
    let (s, c) = (sin_poly(r), cos_poly(r));
    // `quadrant` is a whole number; reduce it to 0..4.
    let (s, c) = match (quadrant % 4.0 + 4.0) % 4.0 {
        0.0 => (s, c),
        1.0 => (c, -s),
        2.0 => (-s, -c),
        _ => (-c, s),
    };
    (s as f32, c as f32)
}

/// Taylor series for |r| <= pi/4, plenty for f32 results.
fn sin_poly(r: f64) -> f64 {
    let r2 = r * r;
    r * (1.0
        - r2 / 6.0 * (1.0 - r2 / 20.0 * (1.0 - r2 / 42.0 * (1.0 - r2 / 72.0 * (1.0 - r2 / 110.0)))))
}

fn cos_poly(r: f64) -> f64 {
    let r2 = r * r;
    1.0 - r2 / 2.0 * (1.0 - r2 / 12.0 * (1.0 - r2 / 30.0 * (1.0 - r2 / 56.0 * (1.0 - r2 / 90.0))))
}

/// A circle, for hit tests: actors, projectiles, pickup ranges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub center: [f32; 2],
    pub radius: f32,
}

impl Circle {
    pub fn new(center: [f32; 2], radius: f32) -> Self {
        Self { center, radius }
    }

    /// Whether the circles overlap. Circles that only touch do not:
    /// the distance between the centres must be less than the sum of the
    /// radii.
    pub fn overlaps(&self, other: &Circle) -> bool {
        let reach = self.radius + other.radius;
        distance_squared(self.center, other.center) < reach * reach
    }

    /// Whether `point` is inside the circle or on its edge, e.g. a pickup
    /// "within 18 px": `Circle::new(player, 18.0).contains(crystal)`.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        distance_squared(self.center, point) <= self.radius * self.radius
    }
}

/// An axis-aligned rectangle with its top left corner at `position` (`y`
/// points down), the same corner `Draw::rect` takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub position: [f32; 2],
    pub size: [f32; 2],
}

impl Rect {
    pub fn new(position: [f32; 2], size: [f32; 2]) -> Self {
        Self { position, size }
    }

    /// The bottom right corner.
    pub fn max(&self) -> [f32; 2] {
        [
            self.position[0] + self.size[0],
            self.position[1] + self.size[1],
        ]
    }

    pub fn center(&self) -> [f32; 2] {
        [
            self.position[0] + self.size[0] / 2.0,
            self.position[1] + self.size[1] / 2.0,
        ]
    }

    /// Whether `point` is inside: the top and left edges count, the bottom
    /// and right do not, so rectangles side by side never both contain a
    /// point.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        let max = self.max();
        (0..2).all(|i| point[i] >= self.position[i] && point[i] < max[i])
    }

    /// `circle`'s centre moved the least so the whole circle is inside, e.g.
    /// `player = arena.keep_inside(Circle::new(player, 6.0))`. A circle wider
    /// than the rectangle is centred on that axis.
    pub fn keep_inside(&self, circle: Circle) -> [f32; 2] {
        let max = self.max();
        [0, 1].map(|i| {
            let lo = self.position[i] + circle.radius;
            let hi = max[i] - circle.radius;
            if lo > hi {
                (self.position[i] + max[i]) / 2.0
            } else {
                circle.center[i].clamp(lo, hi)
            }
        })
    }
}

/// The item nearest to `from`, the first one on a tie, so keeping a list in
/// spawn order breaks ties by spawn order. `position` gives an item's
/// position. `None` if there are no items.
///
/// ```
/// use keel_core::geom::nearest;
///
/// struct Enemy { position: [f32; 2], hp: u32 }
/// let enemies = [
///     Enemy { position: [10.0, 0.0], hp: 0 },
///     Enemy { position: [0.0, 20.0], hp: 5 },
///     Enemy { position: [-20.0, 0.0], hp: 5 },
/// ];
/// // The index too, to change the enemy afterwards.
/// let target = nearest(
///     [0.0, 0.0],
///     enemies.iter().enumerate().filter(|(_, e)| e.hp > 0),
///     |(_, e)| e.position,
/// );
/// assert_eq!(target.map(|(i, _)| i), Some(1)); // the dead one is skipped; 1 came first
/// ```
pub fn nearest<T>(
    from: [f32; 2],
    items: impl IntoIterator<Item = T>,
    position: impl Fn(&T) -> [f32; 2],
) -> Option<T> {
    let mut best: Option<(f32, T)> = None;
    for item in items {
        let d = distance_squared(from, position(&item));
        if best.as_ref().is_none_or(|(b, _)| d < *b) {
            best = Some((d, item));
        }
    }
    best.map(|(_, item)| item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_directions() {
        assert_eq!(length([3.0, 4.0]), 5.0);
        assert_eq!(distance([1.0, 1.0], [4.0, 5.0]), 5.0);
        assert_eq!(distance_squared([1.0, 1.0], [4.0, 5.0]), 25.0);
        assert_eq!(normalize([0.0, -2.0]), [0.0, -1.0]);
        assert_eq!(normalize([0.0, 0.0]), [0.0, 0.0]);
        assert_eq!(direction([1.0, 1.0], [1.0, 1.0]), [0.0, 0.0]);
        assert_eq!(direction([1.0, 1.0], [4.0, 5.0]), [0.6, 0.8]);
    }

    #[test]
    fn clamp_length_only_shortens() {
        let d = clamp_length([1.0, 1.0], 1.0);
        assert!((length(d) - 1.0).abs() < 1e-6);
        assert_eq!(d[0], d[1]);
        assert_eq!(clamp_length([0.5, 0.0], 1.0), [0.5, 0.0]);
        assert_eq!(clamp_length([0.0, 0.0], 0.0), [0.0, 0.0]);
        assert_eq!(clamp_length([30.0, 40.0], 10.0), [6.0, 8.0]);
    }

    #[test]
    fn move_towards_never_overshoots() {
        assert_eq!(move_towards([0.0, 0.0], [10.0, 0.0], 4.0), [4.0, 0.0]);
        assert_eq!(move_towards([8.0, 0.0], [10.0, 0.0], 4.0), [10.0, 0.0]);
        assert_eq!(move_towards([3.0, 3.0], [3.0, 3.0], 1.0), [3.0, 3.0]);
        assert_eq!(move_towards([0.0, 0.0], [0.0, -5.0], 0.0), [0.0, 0.0]);
    }

    #[test]
    fn sin_cos_matches_std_closely() {
        let mut x = -40.0f32;
        while x < 40.0 {
            let (s, c) = sin_cos(x);
            assert!(
                (s - x.sin()).abs() < 2e-7,
                "sin({x}) = {s}, std {}",
                x.sin()
            );
            assert!(
                (c - x.cos()).abs() < 2e-7,
                "cos({x}) = {c}, std {}",
                x.cos()
            );
            x += 0.013;
        }
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
    }

    /// The exact bits, so a change to the formula that would break replays
    /// recorded with an older Keel shows up here.
    #[test]
    fn sin_cos_bits_are_fixed() {
        let bits = |x: f32| {
            let (s, c) = sin_cos(x);
            (s.to_bits(), c.to_bits())
        };
        assert_eq!(bits(12f32.to_radians()), (0x3e54_e6ce, 0x3f7a_67e2));
        assert_eq!(bits(-2.5), (0xbf19_3578, 0xbf4d_17bf));
        assert_eq!(bits(100.0), (0xbf01_a12e, 0x3f5c_c0ee));
    }

    #[test]
    fn rotate_turns_clockwise_on_screen() {
        let r = rotate([1.0, 0.0], std::f32::consts::FRAC_PI_2);
        assert!(r[0].abs() < 1e-7 && (r[1] - 1.0).abs() < 1e-7, "{r:?}");
        let r = rotate([0.0, -1.0], std::f32::consts::PI);
        assert!(r[0].abs() < 1e-7 && (r[1] - 1.0).abs() < 1e-7, "{r:?}");
    }

    #[test]
    fn touching_circles_do_not_overlap() {
        let a = Circle::new([0.0, 0.0], 5.0);
        assert!(a.overlaps(&Circle::new([7.0, 0.0], 3.0)));
        assert!(!a.overlaps(&Circle::new([8.0, 0.0], 3.0)));
        assert!(!a.overlaps(&Circle::new([6.0, 8.0], 4.0)));
        assert!(a.overlaps(&a));
    }

    #[test]
    fn contains_includes_the_edge() {
        let pickup = Circle::new([0.0, 0.0], 18.0);
        assert!(pickup.contains([18.0, 0.0]));
        assert!(!pickup.contains([18.0, 0.01]));
    }

    #[test]
    fn rects_contain_their_top_left_edges_only() {
        let r = Rect::new([10.0, 20.0], [30.0, 40.0]);
        assert_eq!(r.max(), [40.0, 60.0]);
        assert_eq!(r.center(), [25.0, 40.0]);
        assert!(r.contains([10.0, 20.0]));
        assert!(!r.contains([40.0, 30.0]));
        assert!(!r.contains([20.0, 60.0]));
        assert!(!r.contains([9.9, 30.0]));
    }

    #[test]
    fn keep_inside_moves_the_circle_in() {
        let arena = Rect::new([0.0, 30.0], [480.0, 240.0]);
        assert_eq!(
            arena.keep_inside(Circle::new([-5.0, 300.0], 6.0)),
            [6.0, 264.0]
        );
        assert_eq!(
            arena.keep_inside(Circle::new([100.0, 100.0], 6.0)),
            [100.0, 100.0]
        );
        let narrow = Rect::new([0.0, 0.0], [10.0, 100.0]);
        assert_eq!(narrow.keep_inside(Circle::new([0.0, 0.0], 6.0)), [5.0, 6.0]);
    }

    #[test]
    fn nearest_prefers_the_first_on_a_tie() {
        let points = [[5.0, 0.0], [0.0, 5.0], [-3.0, 0.0], [0.0, -3.0]];
        assert_eq!(nearest([0.0, 0.0], points, |p| *p), Some([-3.0, 0.0]));
        let index = nearest([0.0, 0.0], 0..points.len(), |&i| points[i]);
        assert_eq!(index, Some(2));
        assert_eq!(nearest([0.0, 0.0], Vec::<[f32; 2]>::new(), |p| *p), None);
    }
}
