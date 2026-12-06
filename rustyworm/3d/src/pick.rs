//! What the mouse points at: a ray from the camera walked through the
//! block grid.
//!
//! Units are blocks; cell (x, layer, z) spans [x, x+1] × [layer, layer+1] ×
//! [z, z+1]. East is +x and south is +z.

use crate::map::{Map, LAYERS};
use crate::math::V3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Top,
    Bottom,
    East,
    West,
    South,
    North,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Block { x: usize, layer: usize, z: usize, face: Face },
    Floor { x: usize, z: usize },
}

/// The first block face or floor cell the ray meets inside the map (an
/// Amanatides–Woo walk through the box [0,W]×[0,LAYERS]×[0,D]).
pub fn pick(map: &Map, origin: V3, dir: V3) -> Option<Hit> {
    let len = dir.len();
    if len.is_nan() || len <= 1e-9 || !(origin.x.is_finite() && origin.y.is_finite() && origin.z.is_finite()) {
        return None;
    }
    let o = [origin.x, origin.y, origin.z];
    let d = [dir.x, dir.y, dir.z];
    let size = [map.width as f32, LAYERS as f32, map.depth as f32];

    // Where the ray enters the map's box.
    let (mut t0, mut t1) = (0.0f32, f32::INFINITY);
    let mut enter_axis = None;
    for a in 0..3 {
        if d[a].abs() < 1e-12 {
            if o[a] < 0.0 || o[a] > size[a] {
                return None;
            }
            continue;
        }
        let (mut ta, mut tb) = ((0.0 - o[a]) / d[a], (size[a] - o[a]) / d[a]);
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        if ta > t0 {
            t0 = ta;
            enter_axis = Some(a);
        }
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }

    // The face a ray moving along axis a enters a cell through.
    let entry_face = |a: usize| match (a, d[a] > 0.0) {
        (0, true) => Face::West,
        (0, false) => Face::East,
        (1, true) => Face::Bottom,
        (1, false) => Face::Top,
        (_, true) => Face::North,
        (_, false) => Face::South,
    };
    let mut face = entry_face(enter_axis.unwrap_or_else(|| {
        // Starting inside the box: the axis the ray moves along most.
        (0..3).max_by(|&a, &b| d[a].abs().total_cmp(&d[b].abs())).unwrap()
    }));

    let mut cell = [0i64; 3];
    let mut step = [0i64; 3];
    let mut t_max = [f32::INFINITY; 3];
    let mut t_delta = [f32::INFINITY; 3];
    for a in 0..3 {
        let p = o[a] + d[a] * t0;
        cell[a] = (p.floor() as i64).clamp(0, size[a] as i64 - 1);
        if d[a] > 0.0 {
            step[a] = 1;
            t_max[a] = (cell[a] as f32 + 1.0 - o[a]) / d[a];
            t_delta[a] = 1.0 / d[a];
        } else if d[a] < 0.0 {
            step[a] = -1;
            t_max[a] = (cell[a] as f32 - o[a]) / d[a];
            t_delta[a] = -1.0 / d[a];
        }
    }

    let limit = map.width + map.depth + LAYERS + 3;
    for _ in 0..limit {
        let (x, l, z) = (cell[0] as usize, cell[1] as usize, cell[2] as usize);
        if map.block(x, l, z).is_some() {
            return Some(Hit::Block { x, layer: l, z, face });
        }
        let a = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        if !t_max[a].is_finite() {
            return None;
        }
        cell[a] += step[a];
        t_max[a] += t_delta[a];
        face = entry_face(a);
        if a == 1 && cell[1] < 0 {
            return Some(Hit::Floor { x, z });
        }
        if cell[a] < 0 || cell[a] >= size[a] as i64 {
            return None;
        }
    }
    None
}

/// Where a new block would go: on a floor cell, or in the cell across the
/// face that was hit, if that is inside the map.
pub fn place_cell(map: &Map, hit: Hit) -> Option<(usize, usize, usize)> {
    match hit {
        Hit::Floor { x, z } => Some((x, 0, z)),
        Hit::Block { x, layer, z, face } => {
            let (dx, dl, dz) = match face {
                Face::Top => (0, 1, 0),
                Face::Bottom => (0, -1, 0),
                Face::East => (1, 0, 0),
                Face::West => (-1, 0, 0),
                Face::South => (0, 0, 1),
                Face::North => (0, 0, -1),
            };
            let (nx, nl, nz) = (x as i64 + dx, layer as i64 + dl, z as i64 + dz);
            map.in_bounds(nx, nl, nz).then_some((nx as usize, nl as usize, nz as usize))
        }
    }
}

/// The cell under the point where the ray meets the horizontal plane at
/// height y, clamped into the map; None if the ray never meets it.
pub fn plane_cell(map: &Map, origin: V3, dir: V3, y: f32) -> Option<(usize, usize)> {
    if dir.y.abs() < 1e-9 {
        return None;
    }
    let t = (y - origin.y) / dir.y;
    if !t.is_finite() || t < 0.0 {
        return None;
    }
    let (px, pz) = (origin.x + dir.x * t, origin.z + dir.z * t);
    if !(px.is_finite() && pz.is_finite()) {
        return None;
    }
    let x = (px.floor().max(0.0) as usize).min(map.width - 1);
    let z = (pz.floor().max(0.0) as usize).min(map.depth - 1);
    Some((x, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Map;
    use crate::math::v3;

    fn down() -> V3 {
        v3(0., -1., 0.)
    }

    #[test]
    fn straight_down_hits_floor() {
        let m = Map::new("t", 8, 8);
        assert_eq!(pick(&m, v3(3.5, 10., 4.5), down()), Some(Hit::Floor { x: 3, z: 4 }));
    }

    #[test]
    fn straight_down_hits_top() {
        let mut m = Map::new("t", 8, 8);
        m.set_block(3, 0, 4, Some(0));
        assert_eq!(pick(&m, v3(3.5, 10., 4.5), down()), Some(Hit::Block { x: 3, layer: 0, z: 4, face: Face::Top }));
    }

    #[test]
    fn side_ray_hits_west_face() {
        let mut m = Map::new("t", 8, 8);
        m.set_block(5, 0, 4, Some(0));
        assert_eq!(pick(&m, v3(-3., 0.5, 4.5), v3(1., 0., 0.)), Some(Hit::Block { x: 5, layer: 0, z: 4, face: Face::West }));
    }

    #[test]
    fn upward_ray_misses() {
        let m = Map::new("t", 8, 8);
        assert_eq!(pick(&m, v3(3.5, 1., 4.5), v3(0., 1., 0.)), None);
    }

    #[test]
    fn place_cells() {
        let m = Map::new("t", 8, 8);
        assert_eq!(place_cell(&m, Hit::Block { x: 3, layer: 0, z: 4, face: Face::Top }), Some((3, 1, 4)));
        assert_eq!(place_cell(&m, Hit::Block { x: 5, layer: 0, z: 4, face: Face::West }), Some((4, 0, 4)));
        assert_eq!(place_cell(&m, Hit::Block { x: 7, layer: 0, z: 4, face: Face::East }), None);
        assert_eq!(place_cell(&m, Hit::Block { x: 1, layer: 15, z: 1, face: Face::Top }), None);
    }

    #[test]
    fn plane_cell_clamps() {
        let m = Map::new("t", 8, 8);
        assert_eq!(plane_cell(&m, v3(3.5, 10., 4.5), down(), 2.0), Some((3, 4)));
        assert_eq!(plane_cell(&m, v3(30.5, 10., 4.5), down(), 0.0), Some((7, 4)));
    }
}
