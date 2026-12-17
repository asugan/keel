/// A 2D orthographic camera: which part of the world ends up on screen.
///
/// World coordinates have `y` pointing down, like screen pixels. With
/// [`Camera2d::screen`], one world unit is one pixel and `(0, 0)` is the top
/// left corner of the target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2d {
    /// World point shown at the centre of the target.
    pub center: [f32; 2],
    /// Size of the visible world area at `zoom == 1.0`. It is stretched to
    /// fill the whole target, so keep its aspect ratio equal to the target's.
    pub viewport: [f32; 2],
    /// Magnification: `2.0` shows half the area, twice as large.
    pub zoom: f32,
}

impl Camera2d {
    /// A camera that shows `viewport` world units centred on `center`.
    pub fn new(center: [f32; 2], viewport: [f32; 2]) -> Self {
        Self {
            center,
            viewport,
            zoom: 1.0,
        }
    }

    /// One world unit per pixel of a `width` × `height` target, with
    /// `(0, 0)` at its top left corner.
    pub fn screen(width: u32, height: u32) -> Self {
        let (w, h) = (width as f32, height as f32);
        Self::new([w / 2.0, h / 2.0], [w, h])
    }

    /// The visible world rectangle as `(top_left, bottom_right)`.
    pub fn visible_area(&self) -> ([f32; 2], [f32; 2]) {
        let half = [
            self.viewport[0] / (2.0 * self.zoom),
            self.viewport[1] / (2.0 * self.zoom),
        ];
        (
            [self.center[0] - half[0], self.center[1] - half[1]],
            [self.center[0] + half[0], self.center[1] + half[1]],
        )
    }

    /// Maps a world point to normalised device coordinates: `-1..1` on both
    /// axes, `y` up.
    pub fn world_to_ndc(&self, p: [f32; 2]) -> [f32; 2] {
        let [sx, sy, ox, oy] = self.uniform();
        [p[0] * sx + ox, p[1] * sy + oy]
    }

    /// Inverse of [`Camera2d::world_to_ndc`]. Use it to turn a cursor
    /// position into a world position.
    pub fn ndc_to_world(&self, ndc: [f32; 2]) -> [f32; 2] {
        let [sx, sy, ox, oy] = self.uniform();
        [(ndc[0] - ox) / sx, (ndc[1] - oy) / sy]
    }

    /// Scale and offset applied in the vertex shader:
    /// `ndc = world * scale + offset`.
    pub(crate) fn uniform(&self) -> [f32; 4] {
        let sx = 2.0 * self.zoom / self.viewport[0];
        let sy = -2.0 * self.zoom / self.viewport[1];
        [sx, sy, -self.center[0] * sx, -self.center[1] * sy]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_camera_maps_corners_to_ndc() {
        let cam = Camera2d::screen(200, 100);
        assert_eq!(cam.world_to_ndc([0.0, 0.0]), [-1.0, 1.0]);
        assert_eq!(cam.world_to_ndc([200.0, 100.0]), [1.0, -1.0]);
        assert_eq!(cam.world_to_ndc([100.0, 50.0]), [0.0, 0.0]);
        assert_eq!(cam.visible_area(), ([0.0, 0.0], [200.0, 100.0]));
    }

    #[test]
    fn zoom_shrinks_the_visible_area_around_the_centre() {
        let mut cam = Camera2d::new([10.0, 20.0], [100.0, 50.0]);
        cam.zoom = 2.0;
        assert_eq!(cam.visible_area(), ([-15.0, 7.5], [35.0, 32.5]));
        assert_eq!(cam.world_to_ndc([35.0, 32.5]), [1.0, -1.0]);
    }

    #[test]
    fn ndc_round_trips() {
        let mut cam = Camera2d::new([3.0, -7.0], [64.0, 36.0]);
        cam.zoom = 1.5;
        let p = [12.5, 4.25];
        let back = cam.ndc_to_world(cam.world_to_ndc(p));
        assert!((back[0] - p[0]).abs() < 1e-4 && (back[1] - p[1]).abs() < 1e-4);
    }
}
