//! Turning a map (and the robot on it) into quads for the renderer.
//!
//! World units are blocks: cell (x, layer, z) spans [x, x+1] × [layer,
//! layer+1] × [z, z+1], with y up. East is +x and south is +z.

use crate::map::{Map, BLOCK_CM, LAYERS};
use crate::math::{v3, V3};
use crate::render::{Pattern, Quad};
use crate::robot::{robot, ROBOT_SCALE};
use crate::world3d::Body;
use rustyworm::sim::NOSE_DISTANCE;
use rustyworm::world::ROBOT_RADIUS;
use std::collections::{BTreeSet, HashSet};

pub const BLOCK_BORDER: f32 = 0.06;
pub const BLOCK_BORDER_K: f32 = 0.75;
const FENCE_RGB: [f32; 3] = [0.35, 0.36, 0.40];
const FENCE_THICK: f32 = 0.3;
const FOOD_RGB: [f32; 3] = [0.55, 0.95, 0.35];
const FOOD_WIDE: f32 = 0.36;
const FOOD_HIGH: f32 = 0.3;
const START_RGB: [f32; 3] = [1.0, 0.85, 0.2];
const BEAM_NEAR_RGB: [f32; 3] = [1.0, 0.2, 0.15];
const BEAM_FAR_RGB: [f32; 3] = [0.3, 0.95, 1.0];
/// Half the width of the sonar beam's two quads.
const BEAM_HALF: f32 = 0.015;

/// A block cell: (x, layer, z).
type Cell = (usize, usize, usize);

/// A preview of what releasing the mouse button would do.
#[derive(Clone, Debug, PartialEq)]
pub enum Ghost {
    None,
    Blocks { cells: Vec<(usize, usize, usize)>, colour: u8 },
    Erase { cells: Vec<(usize, usize, usize)> },
    Food { x: usize, z: usize },
    Start { x: usize, z: usize, dir: u8 },
}

/// Faces of a box to leave out.
#[derive(Clone, Copy, Default)]
pub struct Skip {
    pub top: bool,
    pub bottom: bool,
    pub east: bool,
    pub west: bool,
    pub south: bool,
    pub north: bool,
}

pub struct SceneInput<'a> {
    pub map: &'a Map,
    pub eaten: &'a BTreeSet<(usize, usize)>,
    pub body: Option<&'a Body>,
    /// The sonar reading (cm) to draw as a beam from the robot's eyes.
    pub beam: Vec<(f32, f64)>,
    pub show_start: bool,
    pub ghost: &'a Ghost,
}

/// A palette colour as renderer colour.
pub fn rgb(c: [u8; 3]) -> [f32; 3] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

/// An axis-aligned box from `lo` to `hi`.
pub fn add_box(out: &mut Vec<Quad>, lo: V3, hi: V3, rgb: [f32; 3], border: f32, border_k: f32, skip: Skip) {
    let (x0, y0, z0) = (lo.x, lo.y, lo.z);
    let (x1, y1, z1) = (hi.x, hi.y, hi.z);
    let faces = [
        (skip.top, [v3(x0, y1, z0), v3(x1, y1, z0), v3(x1, y1, z1), v3(x0, y1, z1)], v3(0.0, 1.0, 0.0)),
        (skip.bottom, [v3(x0, y0, z1), v3(x1, y0, z1), v3(x1, y0, z0), v3(x0, y0, z0)], v3(0.0, -1.0, 0.0)),
        (skip.east, [v3(x1, y0, z0), v3(x1, y0, z1), v3(x1, y1, z1), v3(x1, y1, z0)], v3(1.0, 0.0, 0.0)),
        (skip.west, [v3(x0, y0, z1), v3(x0, y0, z0), v3(x0, y1, z0), v3(x0, y1, z1)], v3(-1.0, 0.0, 0.0)),
        (skip.south, [v3(x1, y0, z1), v3(x0, y0, z1), v3(x0, y1, z1), v3(x1, y1, z1)], v3(0.0, 0.0, 1.0)),
        (skip.north, [v3(x0, y0, z0), v3(x1, y0, z0), v3(x1, y1, z0), v3(x0, y1, z0)], v3(0.0, 0.0, -1.0)),
    ];
    for (skipped, p, n) in faces {
        if !skipped {
            out.push(Quad { p, n, rgb, border, border_k, pattern: Pattern::Flat });
        }
    }
}

/// Everything there is to see: floor, fence, blocks, food, the start
/// arrow, the robot and its sonar beam, and the ghost.
pub fn build(input: &SceneInput, out: &mut Vec<Quad>) {
    let m = input.map;
    let (w, d) = (m.width as f32, m.depth as f32);
    let pal = |c: u8| rgb(m.palette[c as usize % m.palette.len()]);

    // Floor: one checkered quad.
    out.push(Quad {
        p: [v3(0.0, 0.0, 0.0), v3(w, 0.0, 0.0), v3(w, 0.0, d), v3(0.0, 0.0, d)],
        n: v3(0.0, 1.0, 0.0),
        rgb: pal(m.floor[0]),
        border: 0.02,
        border_k: 0.9,
        pattern: Pattern::Checker { tiles_u: w, tiles_v: d, rgb2: pal(m.floor[1]) },
    });

    // Fence: a low wall just outside the map.
    let t = FENCE_THICK;
    let fence = |out: &mut Vec<Quad>, lo: V3, hi: V3| add_box(out, lo, hi, FENCE_RGB, 0.03, 0.85, Skip { bottom: true, ..Skip::default() });
    fence(out, v3(-t, 0.0, -t), v3(0.0, 1.0, d + t));
    fence(out, v3(w, 0.0, -t), v3(w + t, 1.0, d + t));
    fence(out, v3(0.0, 0.0, -t), v3(w, 1.0, 0.0));
    fence(out, v3(0.0, 0.0, d), v3(w, 1.0, d + t));

    // The ghost's cells, to merge with the blocks around them.
    let (ghost_cells, erase): (HashSet<Cell>, HashSet<Cell>) = match input.ghost {
        Ghost::Blocks { cells, .. } => (cells.iter().copied().collect(), HashSet::new()),
        Ghost::Erase { cells } => (HashSet::new(), cells.iter().copied().collect()),
        _ => (HashSet::new(), HashSet::new()),
    };
    let solid = |x: i64, l: i64, z: i64| -> bool {
        m.in_bounds(x, l, z) && m.block(x as usize, l as usize, z as usize).is_some()
    };
    let skip_for = |x: usize, l: usize, z: usize, also: &dyn Fn(i64, i64, i64) -> bool| {
        let (xi, li, zi) = (x as i64, l as i64, z as i64);
        let near = |dx: i64, dl: i64, dz: i64| solid(xi + dx, li + dl, zi + dz) || also(xi + dx, li + dl, zi + dz);
        Skip {
            top: near(0, 1, 0),
            bottom: l == 0 || near(0, -1, 0),
            east: near(1, 0, 0),
            west: near(-1, 0, 0),
            south: near(0, 0, 1),
            north: near(0, 0, -1),
        }
    };

    // Blocks.
    for l in 0..LAYERS {
        for z in 0..m.depth {
            for x in 0..m.width {
                let Some(c) = m.block(x, l, z) else { continue };
                let mut colour = pal(c);
                if erase.contains(&(x, l, z)) {
                    colour = colour.map(|v| v * 0.4);
                    colour[0] += 0.6;
                }
                let lo = v3(x as f32, l as f32, z as f32);
                add_box(out, lo, lo.add(v3(1.0, 1.0, 1.0)), colour, BLOCK_BORDER, BLOCK_BORDER_K, skip_for(x, l, z, &|_, _, _| false));
            }
        }
    }

    // Food.
    for (x, z) in m.foods() {
        if input.eaten.contains(&(x, z)) {
            continue;
        }
        let mut colour = FOOD_RGB;
        if erase.contains(&(x, 0, z)) {
            colour = colour.map(|v| v * 0.4);
            colour[0] += 0.6;
        }
        food_box(out, x, z, colour, 0.12, 0.8);
    }

    if input.show_start {
        start_arrow(out, m.start.x, m.start.z, m.start.dir, START_RGB);
    }

    if let Some(body) = input.body {
        let (bx, bz, h) = ((body.x / BLOCK_CM) as f32, (body.z / BLOCK_CM) as f32, body.heading as f32);
        robot(bx, bz, h, out);
        for &(off, cm) in &input.beam {
            beam(out, bx, bz, h + off, cm);
        }
    }

    match input.ghost {
        Ghost::Blocks { cells, colour } => {
            let c = pal(*colour).map(|v| v * 0.5 + 0.5);
            for &(x, l, z) in cells {
                let lo = v3(x as f32, l as f32, z as f32);
                let others = |xx: i64, ll: i64, zz: i64| {
                    xx >= 0 && ll >= 0 && zz >= 0 && ghost_cells.contains(&(xx as usize, ll as usize, zz as usize))
                };
                add_box(out, lo, lo.add(v3(1.0, 1.0, 1.0)), c, BLOCK_BORDER, 0.4, skip_for(x, l, z, &others));
            }
        }
        Ghost::Food { x, z } => food_box(out, *x, *z, FOOD_RGB.map(|v| v * 0.5 + 0.5), 0.12, 0.4),
        Ghost::Start { x, z, dir } => start_arrow(out, *x, *z, *dir, START_RGB.map(|v| v * 0.5 + 0.5)),
        Ghost::Erase { .. } | Ghost::None => {}
    }
}

fn food_box(out: &mut Vec<Quad>, x: usize, z: usize, colour: [f32; 3], border: f32, k: f32) {
    let (cx, cz) = (x as f32 + 0.5, z as f32 + 0.5);
    let h = FOOD_WIDE / 2.0;
    add_box(out, v3(cx - h, 0.0, cz - h), v3(cx + h, FOOD_HIGH, cz + h), colour, border, k, Skip { bottom: true, ..Skip::default() });
}

/// A flat arrow on the floor of a cell, pointing in a 45° direction.
fn start_arrow(out: &mut Vec<Quad>, x: usize, z: usize, dir: u8, colour: [f32; 3]) {
    let a = dir as f32 * std::f32::consts::FRAC_PI_4;
    let f = v3(a.cos(), 0.0, -a.sin());
    let s = v3(a.sin(), 0.0, a.cos());
    let c = v3(x as f32 + 0.5, 0.02, z as f32 + 0.5);
    let p = |fw: f32, sd: f32| c.add(f.mul(fw)).add(s.mul(sd));
    let up = v3(0.0, 1.0, 0.0);
    let flat = |p: [V3; 4]| Quad { p, n: up, rgb: colour, border: 0.0, border_k: 1.0, pattern: Pattern::Flat };
    out.push(flat([p(-0.38, -0.09), p(0.05, -0.09), p(0.05, 0.09), p(-0.38, 0.09)]));
    out.push(flat([p(0.05, -0.27), p(0.42, 0.0), p(0.05, 0.27), p(0.05, 0.27)]));
}

/// The sonar beam: from the front of the robot to what it hit, as a
/// horizontal and a vertical strip, each drawn from both sides.
fn beam(out: &mut Vec<Quad>, x: f32, z: f32, heading: f32, cm: f64) {
    let colour = if cm < NOSE_DISTANCE { BEAM_NEAR_RGB } else { BEAM_FAR_RGB };
    let f = v3(heading.cos(), 0.0, -heading.sin());
    let s = v3(heading.sin(), 0.0, heading.cos());
    let up = v3(0.0, 1.0, 0.0);
    let r = (ROBOT_RADIUS / BLOCK_CM) as f32;
    let y = 0.29 * ROBOT_SCALE;
    let a = v3(x, y, z).add(f.mul(r));
    let b = a.add(f.mul((cm / BLOCK_CM) as f32));
    let strip = |out: &mut Vec<Quad>, side: V3, n: V3| {
        let p = [a.sub(side), b.sub(side), b.add(side), a.add(side)];
        for n in [n, n.mul(-1.0)] {
            out.push(Quad { p, n, rgb: colour, border: 0.0, border_k: 1.0, pattern: Pattern::Flat });
        }
    };
    strip(out, s.mul(BEAM_HALF), up);
    strip(out, up.mul(BEAM_HALF), s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Map;
    use std::collections::BTreeSet;

    fn count(m: &Map, eaten: &BTreeSet<(usize, usize)>) -> usize {
        let mut q = Vec::new();
        build(&SceneInput { map: m, eaten, body: None, beam: Vec::new(), show_start: false, ghost: &Ghost::None }, &mut q);
        q.len()
    }

    #[test]
    fn neighbour_faces_are_culled() {
        let e = BTreeSet::new();
        let mut m = Map::new("t", 8, 8);
        let base = count(&m, &e);
        m.set_block(2, 0, 2, Some(0));
        assert_eq!(count(&m, &e) - base, 5);
        m.set_block(3, 0, 2, Some(0));
        assert_eq!(count(&m, &e) - base, 8);
    }

    #[test]
    fn floating_block_has_bottom() {
        let e = BTreeSet::new();
        let mut m = Map::new("t", 8, 8);
        let base = count(&m, &e);
        m.set_block(2, 3, 2, Some(0));
        assert_eq!(count(&m, &e) - base, 6);
    }

    #[test]
    fn eaten_food_not_drawn() {
        let mut m = Map::new("t", 8, 8);
        m.set_food(1, 1, true);
        let mut e = BTreeSet::new();
        let a = count(&m, &e);
        e.insert((1, 1));
        assert_eq!(a - count(&m, &e), 5);
    }
}
