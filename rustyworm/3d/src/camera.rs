//! The two ways of looking: orbiting the map, and following the robot.
//! Units are blocks; angles are radians.

use crate::math::{v3, V3};

/// The vertical field of view of every camera.
pub const FOV_DEG: f32 = 55.0;
/// The view angle `,` and `.` set: MIN_FOV_DEG to MAX_FOV_DEG, FOV_STEP_DEG at a time.
pub const MIN_FOV_DEG: f32 = 30.0;
pub const MAX_FOV_DEG: f32 = 90.0;
pub const FOV_STEP_DEG: f32 = 5.0;
const MIN_PITCH_DEG: f32 = 10.0;
const MAX_PITCH_DEG: f32 = 89.0;
const MIN_DIST: f32 = 3.0;
const MAX_DIST: f32 = 150.0;
/// The framing distance is FRAMING_K × diagonal + 4. The whole map must fit
/// in build mode's view, between the top line (12 px) and the palette bar
/// (26 px), with the camera aimed at the view's middle, on every picture
/// size: at 1.05 the near corner of a 64×64 map fell 12 px into the bar at
/// 320×200 and 1.15 still touched it; 1.25 leaves about 7 px.
const FRAMING_K: f32 = 1.25;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CamMode {
    Orbit,
    Follow,
}

/// A camera circling a point on the ground.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Orbit {
    pub target: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
}

impl Orbit {
    /// A view of a whole w×d map: from 35° round and 50° up, at
    /// `FRAMING_K` × the map's diagonal + 4 blocks from its centre.
    pub fn framing(w: usize, d: usize) -> Orbit {
        let (w, d) = (w as f32, d as f32);
        Orbit {
            target: v3(w / 2.0, 0.0, d / 2.0),
            yaw: 35f32.to_radians(),
            pitch: 50f32.to_radians(),
            dist: (FRAMING_K * (w * w + d * d).sqrt() + 4.0).clamp(MIN_DIST, MAX_DIST),
        }
    }

    pub fn eye(&self) -> V3 {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        self.target.add(v3(cp * self.yaw.cos(), sp, cp * self.yaw.sin()).mul(self.dist))
    }

    /// Turn round the target and tilt, staying between 10° and 89° up.
    pub fn turn(&mut self, dyaw: f32, dpitch: f32) {
        if dyaw.is_finite() {
            self.yaw = (self.yaw + dyaw).rem_euclid(std::f32::consts::TAU);
        }
        if dpitch.is_finite() {
            self.pitch = (self.pitch + dpitch).clamp(MIN_PITCH_DEG.to_radians(), MAX_PITCH_DEG.to_radians());
        }
    }

    /// Slide the target along the ground, `right` and `forward` as seen on
    /// the screen, in blocks.
    pub fn pan(&mut self, right: f32, forward: f32) {
        if !(right.is_finite() && forward.is_finite()) {
            return;
        }
        let f = v3(-self.yaw.cos(), 0.0, -self.yaw.sin());
        let r = v3(-f.z, 0.0, f.x);
        self.target = self.target.add(r.mul(right)).add(f.mul(forward));
    }

    /// Move in (positive steps) or out, 10% per step, staying between 3
    /// and 150 blocks away.
    pub fn zoom(&mut self, steps: f32) {
        if steps.is_finite() {
            self.dist = (self.dist * 0.9f32.powf(steps)).clamp(MIN_DIST, MAX_DIST);
        }
    }
}

/// A camera riding behind the robot: 4 blocks back, 2.5 up, looking 1.5
/// ahead, easing towards that place at 4 per second.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Follow {
    pub eye: V3,
    pub target: V3,
}

impl Follow {
    pub fn new(x: f32, z: f32, heading: f32) -> Follow {
        let (eye, target) = follow_wanted(x, z, heading);
        Follow { eye, target }
    }

    pub fn update(&mut self, x: f32, z: f32, heading: f32, dt: f32) {
        let (eye, target) = follow_wanted(x, z, heading);
        let a = if dt.is_finite() && dt > 0.0 { 1.0 - (-4.0 * dt).exp() } else { 0.0 };
        self.eye = self.eye.add(eye.sub(self.eye).mul(a));
        self.target = self.target.add(target.sub(self.target).mul(a));
    }
}

fn follow_wanted(x: f32, z: f32, heading: f32) -> (V3, V3) {
    let f = v3(heading.cos(), 0.0, -heading.sin());
    let at = v3(x, 0.0, z);
    (at.sub(f.mul(4.0)).add(v3(0.0, 2.5, 0.0)), at.add(f.mul(1.5)).add(v3(0.0, 0.3, 0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;
    use crate::render::Cam;

    #[test]
    fn framing_sees_whole_map() {
        for (w, d) in [(8, 8), (24, 24), (64, 16), (64, 64)] {
            let o = Orbit::framing(w, d);
            let c = Cam::look(o.eye(), o.target, FOV_DEG, 640, 400);
            for p in [v3(0., 0., 0.), v3(w as f32, 0., 0.), v3(0., 0., d as f32), v3(w as f32, 0., d as f32)] {
                let (x, y) = c.project(p).unwrap();
                assert!((0. ..640.).contains(&x) && (0. ..400.).contains(&y), "{w}x{d}: {p:?} at {x},{y}");
            }
        }
    }

    #[test]
    fn orbit_limits() {
        let mut o = Orbit::framing(24, 24);
        o.turn(0., 10.);
        assert!(o.pitch <= 89f32.to_radians() + 1e-6);
        o.turn(0., -10.);
        assert!(o.pitch >= 10f32.to_radians() - 1e-6);
        o.zoom(-100.);
        assert!(o.dist <= 150.);
        o.zoom(100.);
        assert!(o.dist >= 3.);
    }
}
