//! Robot A: the GoPiGo-like body from the approved mock, built from quads.
//!
//! Sizes are in blocks, as in the spec's table (forward f, side s), and the
//! whole robot is scaled by ROBOT_SCALE so that it stays inside its 0.5
//! block collision circle except for the very front of the eyes.

use crate::math::{v3, V3};
use crate::render::{Pattern, Quad};

pub const ROBOT_SCALE: f32 = 0.9;
pub const BODY_RGB: [f32; 3] = [0.93, 0.47, 0.22];
pub const PLATE_RGB: [f32; 3] = [0.92, 0.92, 0.88];
pub const WHEEL_RGB: [f32; 3] = [0.20, 0.20, 0.22];
pub const WHEEL_CAP_RGB: [f32; 3] = [0.45, 0.45, 0.48];
pub const BOARD_RGB: [f32; 3] = [0.16, 0.26, 0.46];
pub const EYE_RGB: [f32; 3] = [0.80, 0.82, 0.85];
pub const EYE_CAP_RGB: [f32; 3] = [0.35, 0.37, 0.40];

const UP: V3 = v3(0.0, 1.0, 0.0);
const SEGMENTS: usize = 14;

/// A face whose normal is turned to point along `hint` (outward).
fn face(out: &mut Vec<Quad>, p: [V3; 4], hint: V3, rgb: [f32; 3], border: f32, k: f32) {
    let mut n = p[1].sub(p[0]).cross(p[2].sub(p[0]));
    if n.dot(n) < 1e-12 {
        n = p[2].sub(p[0]).cross(p[3].sub(p[0]));
    }
    let mut n = n.norm();
    if n.dot(hint) < 0.0 {
        n = n.mul(-1.0);
    }
    out.push(Quad { p, n, rgb, border, border_k: k, pattern: Pattern::Flat });
}

/// A box turned to face `f` (unit, horizontal), centred on `base`, standing
/// on heights y0..y1; no bottom.
#[allow(clippy::too_many_arguments)]
fn obox(out: &mut Vec<Quad>, base: V3, f: V3, len: f32, wid: f32, y0: f32, y1: f32, rgb: [f32; 3], border: f32, k: f32) {
    let s = f.cross(UP).norm();
    let c = |a: f32, b: f32, y: f32| base.add(f.mul(a)).add(s.mul(b)).add(v3(0.0, y, 0.0));
    let (a0, a1, b0, b1) = (-len / 2.0, len / 2.0, -wid / 2.0, wid / 2.0);
    face(out, [c(a0, b0, y1), c(a1, b0, y1), c(a1, b1, y1), c(a0, b1, y1)], UP, rgb, border, k);
    face(out, [c(a1, b0, y0), c(a1, b1, y0), c(a1, b1, y1), c(a1, b0, y1)], f, rgb, border, k);
    face(out, [c(a0, b1, y0), c(a0, b0, y0), c(a0, b0, y1), c(a0, b1, y1)], f.mul(-1.0), rgb, border, k);
    face(out, [c(a1, b1, y0), c(a0, b1, y0), c(a0, b1, y1), c(a1, b1, y1)], s, rgb, border, k);
    face(out, [c(a0, b0, y0), c(a1, b0, y0), c(a1, b0, y1), c(a0, b0, y1)], s.mul(-1.0), rgb, border, k);
}

/// A closed cylinder along the horizontal unit axis `ax`, centred at `c`.
fn cylinder(out: &mut Vec<Quad>, c: V3, ax: V3, r: f32, half: f32, rgb: [f32; 3], cap: [f32; 3]) {
    let e1 = UP;
    let e2 = ax.cross(e1).norm();
    let pt = |i: usize, side: f32| {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        c.add(e1.mul(a.cos() * r)).add(e2.mul(a.sin() * r)).add(ax.mul(side * half))
    };
    for i in 0..SEGMENTS {
        let j = (i + 1) % SEGMENTS;
        let am = (i as f32 + 0.5) / SEGMENTS as f32 * std::f32::consts::TAU;
        let hint = e1.mul(am.cos()).add(e2.mul(am.sin()));
        face(out, [pt(i, -1.0), pt(j, -1.0), pt(j, 1.0), pt(i, 1.0)], hint, rgb, 0.0, 1.0);
        for side in [-1.0f32, 1.0] {
            let cc = c.add(ax.mul(side * half));
            face(out, [cc, pt(i, side), pt(j, side), pt(j, side)], ax.mul(side), cap, 0.0, 1.0);
        }
    }
}

/// The robot standing at (x, z) (in blocks) and facing `heading` (radians,
/// as the body's heading: forward is (cos h, -sin h)).
pub fn robot(x: f32, z: f32, heading: f32, out: &mut Vec<Quad>) {
    let k = ROBOT_SCALE;
    let base = v3(x, 0.0, z);
    let f = v3(heading.cos(), 0.0, -heading.sin());
    let s = f.cross(UP).norm();
    let at = |fwd: f32, side: f32, y: f32| base.add(f.mul(fwd * k)).add(s.mul(side * k)).add(v3(0.0, y * k, 0.0));
    obox(out, at(0.0, 0.0, 0.0), f, 0.92 * k, 0.56 * k, 0.10 * k, 0.40 * k, BODY_RGB, 0.04, 0.8);
    obox(out, at(-0.05, 0.0, 0.0), f, 0.70 * k, 0.46 * k, 0.40 * k, 0.45 * k, PLATE_RGB, 0.05, 0.85);
    for side in [-1.0f32, 1.0] {
        cylinder(out, at(0.0, 0.34 * side, 0.17), s, 0.17 * k, 0.05 * k, WHEEL_RGB, WHEEL_CAP_RGB);
    }
    obox(out, at(0.475, 0.0, 0.0), f, 0.05 * k, 0.36 * k, 0.20 * k, 0.38 * k, BOARD_RGB, 0.0, 1.0);
    for side in [-1.0f32, 1.0] {
        cylinder(out, at(0.52, 0.09 * side, 0.29), f, 0.065 * k, 0.04 * k, EYE_RGB, EYE_CAP_RGB);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robot_fits_its_circle() {
        let mut q = Vec::new();
        robot(5.0, 5.0, 0.7, &mut q);
        // The eye fronts reach 0.523 after scaling.
        for p in q.iter().flat_map(|q| q.p) {
            assert!(((p.x - 5.0).powi(2) + (p.z - 5.0).powi(2)).sqrt() <= 0.53 && p.y >= -1e-4 && p.y <= 0.45, "{p:?}");
        }
    }

    #[test]
    fn robot_faces_heading() {
        let mut q = Vec::new();
        robot(0.0, 0.0, 0.0, &mut q);
        let eyes: Vec<_> = q.iter().filter(|q| q.rgb == EYE_RGB).flat_map(|q| q.p).collect();
        assert!(!eyes.is_empty() && eyes.iter().all(|p| p.x > 0.35));
    }
}
