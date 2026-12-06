//! The robot's body on the block grid: the terminal version's driving,
//! sonar and bumping, with layer-0 blocks and the map edge as the walls.
//!
//! Units are cm and seconds. The ground is the (x, z) plane seen from
//! above; the heading is in radians from +x, LeftRot increases it, and
//! forward is (cos h, -sin h).

use crate::map::{Map, BLOCK_CM};
use rustyworm::world::{Motion, CM_PER_S_PER_SPEED, DEG_PER_S_PER_SPEED, ROBOT_RADIUS, SONAR_MAX};
use std::collections::BTreeSet;
use std::f64::consts::PI;

/// Food is eaten when its cell centre is this close to the robot's centre.
pub const FOOD_REACH_CM: f64 = ROBOT_RADIUS + 4.0;

#[derive(Clone, PartialEq, Debug)]
pub struct Body {
    pub x: f64,
    pub z: f64,
    pub heading: f64,
    pub motion: Motion,
    pub speed: u32,
    pub odometer: f64,
    pub bumps: u64,
    /// The sonar's view angle in degrees: 0 is one straight line; wider
    /// hears the nearest thing anywhere in that cone.
    pub view_deg: f64,
}

/// The view angles `V` steps through, in degrees.
pub const ROBOT_VIEWS: [f64; 5] = [0.0, 15.0, 30.0, 60.0, 90.0];

impl Body {
    /// Standing still on the map's start, with the terminal version's speed.
    pub fn at_start(map: &Map) -> Body {
        let (x, z) = map.start_cm();
        Body { x, z, heading: map.start_heading(), motion: Motion::Stop, speed: 120, odometer: 0.0, bumps: 0, view_deg: 0.0 }
    }

    pub fn forward(&self) -> (f64, f64) {
        (self.heading.cos(), -self.heading.sin())
    }

    /// Distance (cm) from the front of the robot to the first layer-0 block
    /// or map edge within the view angle; SONAR_MAX if nothing is in range.
    pub fn sonar(&self, map: &Map) -> f64 {
        self.view_rays().map(|a| self.ray(map, a)).fold(SONAR_MAX, f64::min)
    }

    /// The beam to draw, each line as (angle from the heading, cm): the
    /// reading straight ahead and, with a view angle, the cone's two edges.
    pub fn beam(&self, map: &Map) -> Vec<(f32, f64)> {
        let mut lines = vec![(0.0, self.sonar(map))];
        if self.view_deg > 0.0 {
            let half = (self.view_deg / 2.0).to_radians();
            lines.extend([-half, half].map(|a| (a as f32, self.ray(map, a))));
        }
        lines
    }

    /// The angles (radians from the heading) the sonar listens along: one,
    /// or about one every 2.5 degrees across the view, at most 9 a side.
    fn view_rays(&self) -> impl Iterator<Item = f64> {
        let half = self.view_deg / 2.0;
        let n = (half / 2.5).ceil().min(9.0) as i32;
        (-n..=n).map(move |i| if n == 0 { 0.0 } else { (half * i as f64 / n as f64).to_radians() })
    }

    /// Distance (cm) along one ray, `angle` radians from the heading.
    fn ray(&self, map: &Map, angle: f64) -> f64 {
        let h = self.heading + angle;
        let (fx, fz) = (h.cos(), -h.sin());
        let mut d = 0.0;
        while d < SONAR_MAX {
            let px = self.x + fx * (ROBOT_RADIUS + d);
            let pz = self.z + fz * (ROBOT_RADIUS + d);
            if solid(map, px, pz) {
                return d;
            }
            d += 1.0;
        }
        SONAR_MAX
    }

    /// Advance by dt seconds of the current motion; a move that would hit
    /// something does not happen and counts as a bump.
    pub fn step(&mut self, map: &Map, dt: f64) {
        let v = self.speed as f64 * CM_PER_S_PER_SPEED;
        let w = (self.speed as f64 * DEG_PER_S_PER_SPEED).to_radians();
        match self.motion {
            Motion::Stop => {}
            Motion::LeftRot => self.heading += w * dt,
            Motion::RightRot => self.heading -= w * dt,
            Motion::Fwd | Motion::Bwd => {
                let s = if self.motion == Motion::Fwd { v * dt } else { -v * dt };
                let (fx, fz) = self.forward();
                let (nx, nz) = (self.x + fx * s, self.z + fz * s);
                if blocked(map, nx, nz) {
                    self.bumps += 1;
                } else {
                    self.x = nx;
                    self.z = nz;
                    self.odometer += s.abs();
                }
            }
        }
        self.heading = self.heading.rem_euclid(2.0 * PI);
    }

    /// Eat the food within reach that is not eaten yet; returns how many.
    pub fn eat(&self, map: &Map, eaten: &mut BTreeSet<(usize, usize)>) -> u32 {
        let mut n = 0;
        for (x, z) in map.foods() {
            let (cx, cz) = ((x as f64 + 0.5) * BLOCK_CM, (z as f64 + 0.5) * BLOCK_CM);
            if (cx - self.x).hypot(cz - self.z) <= FOOD_REACH_CM && eaten.insert((x, z)) {
                n += 1;
            }
        }
        n
    }

    /// Whether the robot's circle overlaps that cell's square (touching is
    /// not overlapping).
    pub fn overlaps_cell(&self, x: usize, z: usize) -> bool {
        circle_meets_cell(self.x, self.z, x, z)
    }
}

fn circle_meets_cell(x: f64, z: f64, cx: usize, cz: usize) -> bool {
    let (x0, z0) = (cx as f64 * BLOCK_CM, cz as f64 * BLOCK_CM);
    let dx = (x0 - x).max(0.0).max(x - (x0 + BLOCK_CM));
    let dz = (z0 - z).max(0.0).max(z - (z0 + BLOCK_CM));
    dx * dx + dz * dz < ROBOT_RADIUS * ROBOT_RADIUS
}

/// Whether a robot centred at (x, z) would overlap the map edge or a
/// layer-0 block. Touching exactly is free.
pub fn blocked(map: &Map, x: f64, z: f64) -> bool {
    let r = ROBOT_RADIUS;
    let (w, d) = (map.width as f64 * BLOCK_CM, map.depth as f64 * BLOCK_CM);
    if !(x >= r && z >= r && x <= w - r && z <= d - r) {
        return true;
    }
    let cells = |lo: f64, hi: f64| (lo / BLOCK_CM).floor().max(0.0) as usize..=(hi / BLOCK_CM).floor() as usize;
    for cz in cells(z - r, z + r) {
        for cx in cells(x - r, x + r) {
            if map.block(cx, 0, cz).is_some() && circle_meets_cell(x, z, cx, cz) {
                return true;
            }
        }
    }
    false
}

/// Whether a sonar point is inside the map edge or a layer-0 block.
fn solid(map: &Map, x: f64, z: f64) -> bool {
    let (w, d) = (map.width as f64 * BLOCK_CM, map.depth as f64 * BLOCK_CM);
    if !(x > 0.0 && z > 0.0 && x < w && z < d) {
        return true;
    }
    map.block((x / BLOCK_CM) as usize, 0, (z / BLOCK_CM) as usize).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Map;
    use rustyworm::world::Motion;
    use std::collections::BTreeSet;

    fn room(w: usize) -> Map {
        Map::new("t", w, w)
    }

    fn body_at(x: f64, z: f64, h_deg: f64) -> Body {
        Body { x, z, heading: h_deg.to_radians(), motion: Motion::Stop, speed: 150, odometer: 0.0, bumps: 0, view_deg: 0.0 }
    }

    #[test]
    fn sonar_hits_block_ahead() {
        let mut m = room(24);
        m.set_block(10, 0, 5, Some(0));
        assert!((body_at(110.0, 110.0, 0.0).sonar(&m) - 80.0).abs() <= 1.0);
    }

    #[test]
    fn a_wider_view_hears_a_block_off_to_the_side() {
        let mut m = room(24);
        m.set_block(10, 0, 7, Some(0));
        let mut b = body_at(110.0, 110.0, 0.0);
        let straight = b.sonar(&m);
        b.view_deg = 15.0;
        assert_eq!(b.sonar(&m), straight, "15 degrees is too narrow to reach it");
        b.view_deg = 60.0;
        assert!(b.sonar(&m) < straight - 50.0, "{straight} {}", b.sonar(&m));
    }

    #[test]
    fn sonar_sees_edge_not_food_or_upper_blocks() {
        let mut m = room(16);
        m.set_block(8, 1, 5, Some(0));
        m.set_food(9, 5, true);
        assert!((body_at(110.0, 110.0, 0.0).sonar(&m) - 200.0).abs() <= 1.0);
    }

    #[test]
    fn cannot_drive_through_block() {
        let mut m = room(24);
        m.set_block(7, 0, 5, Some(0));
        let mut b = body_at(110.0, 110.0, 0.0);
        b.motion = Motion::Fwd;
        for _ in 0..100 {
            b.step(&m, 0.05);
        }
        assert!(b.x <= 130.0 + 1e-9 && b.bumps > 0);
    }

    #[test]
    fn cannot_leave_map() {
        let m = room(24);
        let mut b = body_at(30.0, 110.0, 180.0);
        b.motion = Motion::Fwd;
        for _ in 0..100 {
            b.step(&m, 0.05);
        }
        assert!(b.x >= 10.0);
    }

    #[test]
    fn turning_left_faces_north() {
        let m = room(24);
        let mut b = body_at(200.0, 200.0, 0.0);
        b.motion = Motion::LeftRot;
        for _ in 0..15 {
            b.step(&m, 0.05);
        }
        let (fx, fz) = b.forward();
        assert!(fx.abs() < 0.02 && (fz + 1.0).abs() < 0.02);
    }

    #[test]
    fn eats_food_on_touch() {
        let mut m = room(24);
        m.set_food(7, 5, true);
        let mut b = body_at(110.0, 110.0, 0.0);
        b.motion = Motion::Fwd;
        let mut e = BTreeSet::new();
        for _ in 0..60 {
            b.step(&m, 0.05);
            b.eat(&m, &mut e);
        }
        assert!(e.contains(&(7, 5)));
        assert!(m.has_food(7, 5));
    }
}
