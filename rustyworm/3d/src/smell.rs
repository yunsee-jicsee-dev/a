//! The left/right smell experiment: two nostrils at the front corners of
//! the robot, each summing how strongly it smells the food that is left.
//! Only which food cells are stimulated changes; the brain does the rest.

use crate::map::SmellMode;
use crate::world3d::Body;
use rustyworm::sim::Smell;

/// Smell strength falls by e for every DECAY_CM of distance.
pub const DECAY_CM: f64 = 100.0;
/// One side wins only if it smells more than (1 + TIE) times the other.
pub const TIE: f64 = 0.01;

/// The left and right nostril: 8 cm ahead of the centre, 6 cm to each side.
pub fn nostrils(body: &Body) -> [(f64, f64); 2] {
    let (fx, fz) = body.forward();
    let (lx, lz) = (-body.heading.sin(), -body.heading.cos());
    let (cx, cz) = (body.x + fx * 8.0, body.z + fz * 8.0);
    [(cx + lx * 6.0, cz + lz * 6.0), (cx - lx * 6.0, cz - lz * 6.0)]
}

/// Which food cells to stimulate, given the centres (cm) of the food left.
pub fn smell(body: &Body, foods: &[(f64, f64)], mode: SmellMode) -> Smell {
    if mode == SmellMode::Original {
        return Smell::Both;
    }
    let [left, right] = nostrils(body);
    let strength = |(nx, nz): (f64, f64)| -> f64 {
        foods.iter().map(|&(x, z)| (-(x - nx).hypot(z - nz) / DECAY_CM).exp()).sum()
    };
    let (l, r) = (strength(left), strength(right));
    if l > (1.0 + TIE) * r {
        Smell::Left
    } else if r > (1.0 + TIE) * l {
        Smell::Right
    } else {
        Smell::Both
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::SmellMode;
    use crate::world3d::Body;
    use rustyworm::sim::Smell;
    use rustyworm::world::Motion;

    fn body_at(x: f64, z: f64, h_deg: f64) -> Body {
        Body { x, z, heading: h_deg.to_radians(), motion: Motion::Stop, speed: 150, odometer: 0.0, bumps: 0, view_deg: 0.0 }
    }

    #[test]
    fn smell_sides() {
        let b = body_at(200.0, 200.0, 0.0);
        let lr = SmellMode::LeftRight;
        assert_eq!(smell(&b, &[(200.0, 100.0)], lr), Smell::Left);
        assert_eq!(smell(&b, &[(200.0, 300.0)], lr), Smell::Right);
        assert_eq!(smell(&b, &[(400.0, 200.0)], lr), Smell::Both);
        assert_eq!(smell(&b, &[], lr), Smell::Both);
        assert_eq!(smell(&b, &[(200.0, 100.0)], SmellMode::Original), Smell::Both);
    }
}
