//! The block map: a grid of 20 cm cells, 16 layers of blocks, food on the
//! ground and one start cell.
//!
//! Only layer 0 matters to the robot; higher layers are decoration it can
//! pass under. There is no gravity.

/// The side of one block, in cm.
pub const BLOCK_CM: f64 = 20.0;
pub const MIN_SIZE: usize = 8;
pub const MAX_SIZE: usize = 64;
pub const DEFAULT_SIZE: usize = 24;
pub const LAYERS: usize = 16;
pub const PALETTE_LEN: usize = 16;

pub type Rgb = [u8; 3];

/// The colours a new map starts with: the spike's colours plus a few.
pub const DEFAULT_PALETTE: [Rgb; PALETTE_LEN] = [
    [0x9e, 0xa3, 0xad], // 0 stone
    [0xd9, 0x66, 0x59], // 1 brick
    [0xf2, 0xd9, 0x59], // 2 gold
    [0x73, 0xad, 0x7a], // 3 moss
    [0xa8, 0x80, 0x57], // 4 wood
    [0xf2, 0x99, 0x40], // 5 orange
    [0x59, 0x8c, 0xf2], // 6 blue
    [0xb3, 0x73, 0xe6], // 7 violet
    [0x4d, 0xcc, 0xbf], // 8 teal
    [0xeb, 0xeb, 0xe0], // 9 white
    [0x40, 0x42, 0x4a], // 10 charcoal
    [0xcc, 0x33, 0x33], // 11 red
    [0xf5, 0x9e, 0x94], // 12 pink
    [0xdb, 0xcc, 0x9e], // 13 sand
    [0x8f, 0xbd, 0x75], // 14 grass
    [0x82, 0xb0, 0x6b], // 15 dark grass
];

/// The two palette colours of the floor checker (the spike's grass).
pub const DEFAULT_FLOOR: [u8; 2] = [14, 15];

/// How food is smelled: as in the original (all food cells, always), or by
/// the side the food is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SmellMode {
    Original,
    LeftRight,
}

/// Where the robot starts: a cell and a direction in 45° steps (0 = +x,
/// counting anticlockwise seen from above, so 2 = 90° faces -z).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Start {
    pub x: usize,
    pub z: usize,
    pub dir: u8,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Map {
    pub name: String,
    pub width: usize,
    pub depth: usize,
    pub palette: [Rgb; PALETTE_LEN],
    pub floor: [u8; 2],
    pub smell: SmellMode,
    pub start: Start,
    /// width × depth × LAYERS; 0 is empty, c + 1 is palette colour c.
    cells: Vec<u8>,
    /// width × depth.
    food: Vec<bool>,
}

impl Map {
    /// An empty map; the sizes are clamped to 8..=64.
    pub fn new(name: &str, width: usize, depth: usize) -> Map {
        let width = width.clamp(MIN_SIZE, MAX_SIZE);
        let depth = depth.clamp(MIN_SIZE, MAX_SIZE);
        Map {
            name: name.to_string(),
            width,
            depth,
            palette: DEFAULT_PALETTE,
            floor: DEFAULT_FLOOR,
            smell: SmellMode::Original,
            start: Start { x: width / 2, z: depth / 2, dir: 0 },
            cells: vec![0; width * depth * LAYERS],
            food: vec![false; width * depth],
        }
    }

    pub fn in_bounds(&self, x: i64, layer: i64, z: i64) -> bool {
        x >= 0 && z >= 0 && layer >= 0 && (x as u64) < self.width as u64 && (z as u64) < self.depth as u64 && layer < LAYERS as i64
    }

    fn index(&self, x: usize, layer: usize, z: usize) -> Option<usize> {
        (x < self.width && z < self.depth && layer < LAYERS).then(|| (layer * self.depth + z) * self.width + x)
    }

    pub fn block(&self, x: usize, layer: usize, z: usize) -> Option<u8> {
        let i = self.index(x, layer, z)?;
        self.cells[i].checked_sub(1)
    }

    /// Put a block (or clear the cell with None). Cells outside the map and
    /// colours outside the palette are ignored.
    pub fn set_block(&mut self, x: usize, layer: usize, z: usize, colour: Option<u8>) {
        let Some(i) = self.index(x, layer, z) else { return };
        match colour {
            None => self.cells[i] = 0,
            Some(c) if (c as usize) < PALETTE_LEN => self.cells[i] = c + 1,
            Some(_) => {}
        }
    }

    pub fn has_food(&self, x: usize, z: usize) -> bool {
        x < self.width && z < self.depth && self.food[z * self.width + x]
    }

    pub fn set_food(&mut self, x: usize, z: usize, on: bool) {
        if x < self.width && z < self.depth {
            self.food[z * self.width + x] = on;
        }
    }

    /// Every food cell as (x, z), in (z, x) order.
    pub fn foods(&self) -> Vec<(usize, usize)> {
        let w = self.width;
        self.food.iter().enumerate().filter(|(_, &f)| f).map(|(i, _)| (i % w, i / w)).collect()
    }

    pub fn food_count(&self) -> usize {
        self.food.iter().filter(|&&f| f).count()
    }

    pub fn block_count(&self) -> usize {
        self.cells.iter().filter(|&&c| c != 0).count()
    }

    /// Whether the robot meets ground here: outside the map, or a block on
    /// layer 0.
    pub fn ground_solid(&self, x: i64, z: i64) -> bool {
        !self.in_bounds(x, 0, z) || self.block(x as usize, 0, z as usize).is_some()
    }

    /// No layer-0 block, no food and not the start: free for any of them.
    pub fn ground_free(&self, x: usize, z: usize) -> bool {
        x < self.width
            && z < self.depth
            && self.block(x, 0, z).is_none()
            && !self.has_food(x, z)
            && !(self.start.x == x && self.start.z == z)
    }

    /// The start may hold neither a layer-0 block nor food. If it is outside
    /// the map or on either, move it to the nearest cell with neither (ties:
    /// smaller z, then smaller x). With no such cell, clamp it into the map
    /// and leave it. Returns whether the start moved.
    pub fn fix_start(&mut self) -> bool {
        let (sx, sz) = (self.start.x, self.start.z);
        let ok = |m: &Map, x: usize, z: usize| m.block(x, 0, z).is_none() && !m.has_food(x, z);
        if sx < self.width && sz < self.depth && ok(self, sx, sz) {
            return false;
        }
        let mut best: Option<(u64, usize, usize)> = None;
        for z in 0..self.depth {
            for x in 0..self.width {
                if !ok(self, x, z) {
                    continue;
                }
                let dx = x.abs_diff(sx) as u64;
                let dz = z.abs_diff(sz) as u64;
                let d = dx * dx + dz * dz;
                // Scanning in (z, x) order keeps the first of equal distances.
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, x, z));
                }
            }
        }
        let (x, z) = match best {
            Some((_, x, z)) => (x, z),
            None => (sx.min(self.width - 1), sz.min(self.depth - 1)),
        };
        self.start.x = x;
        self.start.z = z;
        (x, z) != (sx, sz)
    }

    /// The same map in a new size (clamped to 8..=64): what fits is kept,
    /// then the start is fixed.
    pub fn resized(&self, width: usize, depth: usize) -> Map {
        let mut m = Map::new(&self.name, width, depth);
        m.palette = self.palette;
        m.floor = self.floor;
        m.smell = self.smell;
        m.start = self.start;
        for z in 0..self.depth.min(m.depth) {
            for x in 0..self.width.min(m.width) {
                for layer in 0..LAYERS {
                    m.set_block(x, layer, z, self.block(x, layer, z));
                }
                m.set_food(x, z, self.has_food(x, z));
            }
        }
        m.fix_start();
        m
    }

    /// The centre of the start cell, in cm.
    pub fn start_cm(&self) -> (f64, f64) {
        ((self.start.x as f64 + 0.5) * BLOCK_CM, (self.start.z as f64 + 0.5) * BLOCK_CM)
    }

    /// The start direction in radians.
    pub fn start_heading(&self) -> f64 {
        (self.start.dir as f64 * 45.0).to_radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapfile::{from_text, to_text};

    #[test]
    fn new_map_defaults() {
        let m = Map::new("t", 24, 24);
        assert_eq!((m.width, m.depth, m.block_count(), m.food_count()), (24, 24, 0, 0));
        assert_eq!(m.start, Start { x: 12, z: 12, dir: 0 });
        assert_eq!(m.smell, SmellMode::Original);
    }

    #[test]
    fn new_map_clamps_size() {
        let m = Map::new("t", 3, 100);
        assert_eq!((m.width, m.depth), (8, 64));
    }

    #[test]
    fn ground_is_layer_zero_and_edges() {
        let mut m = Map::new("t", 24, 24);
        m.set_block(3, 1, 3, Some(0));
        assert!(!m.ground_solid(3, 3));
        m.set_block(1, 0, 2, Some(5));
        assert!(m.ground_solid(1, 2));
        assert!(m.ground_solid(-1, 0) && m.ground_solid(24, 0) && m.ground_solid(0, 24));
    }

    #[test]
    fn resize_keeps_fitting_blocks_and_moves_start() {
        let mut m = Map::new("t", 24, 24);
        m.set_block(2, 0, 2, Some(1));
        m.set_block(20, 0, 20, Some(1));
        m.start = Start { x: 20, z: 20, dir: 0 };
        let r = m.resized(16, 16);
        assert_eq!(r.block(2, 0, 2), Some(1));
        assert_eq!(r.block_count(), 1);
        assert!(r.start.x < 16 && r.start.z < 16 && !r.ground_solid(r.start.x as i64, r.start.z as i64));
    }

    #[test]
    fn start_with_no_free_cell() {
        let mut m = Map::new("t", 8, 8);
        for x in 0..8 {
            for z in 0..8 {
                m.set_block(x, 0, z, Some(0));
            }
        }
        let t = to_text(&m);
        let l = from_text(&t).unwrap();
        assert!(l.map.start.x < 8 && l.map.start.z < 8);
        let _ = m.resized(8, 8);
    }

    #[test]
    fn round_trip() {
        let mut m = Map::new("rt", 20, 12);
        m.set_block(1, 0, 2, Some(3));
        m.set_block(4, 1, 5, Some(15));
        m.set_block(19, 15, 11, Some(0));
        m.set_food(7, 8, true);
        m.set_food(0, 0, true);
        m.start = Start { x: 3, z: 4, dir: 6 };
        m.smell = SmellMode::LeftRight;
        m.palette[7] = [1, 2, 3];
        m.floor = [2, 3];
        assert_eq!(from_text(&to_text(&m)).unwrap().map, m);
    }
}
