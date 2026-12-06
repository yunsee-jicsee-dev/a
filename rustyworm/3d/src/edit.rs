//! Changing a map by hand: placing and erasing blocks, food and the start,
//! with undo and redo.
//!
//! The ground rules hold after every change: a ground cell holds at most
//! one of a layer-0 block, food and the start, and no layer-0 block is put
//! where the robot is (the caller says where that is).

use crate::map::{Map, SmellMode, Start, LAYERS, PALETTE_LEN};
use crate::pick::Hit;
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Block,
    Food,
    Start,
}

/// What the mouse puts down: a tool, a block colour and a column height.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Brush {
    pub tool: Tool,
    pub colour: u8,
    /// 1..=8 blocks.
    pub height: u8,
}

/// How many changes can be undone.
pub const MAX_UNDO: usize = 1000;

/// What an edit did: cells changed, cells skipped, and a note to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub changed: usize,
    pub skipped: usize,
    pub message: Option<String>,
}

impl Outcome {
    fn note(text: &str) -> Outcome {
        Outcome { message: Some(text.to_string()), ..Outcome::default() }
    }
}

/// One cell (or setting) before and after a change.
#[derive(Clone, Debug)]
enum Edit {
    Block { x: usize, layer: usize, z: usize, before: Option<u8>, after: Option<u8> },
    Food { x: usize, z: usize, before: bool, after: bool },
    Start { before: Start, after: Start },
    Smell { before: SmellMode, after: SmellMode },
    Whole { before: Box<Map>, after: Box<Map> },
}

/// Everything one action changed: one undo step.
type Change = Vec<Edit>;

pub struct Editor {
    pub map: Map,
    /// Changed since it was last saved or opened.
    pub dirty: bool,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
}

/// The inclusive range between two numbers, clamped below `len`.
fn span(a: usize, b: usize, len: usize) -> std::ops::RangeInclusive<usize> {
    let hi = a.max(b).min(len.saturating_sub(1));
    a.min(b).min(hi)..=hi
}

impl Editor {
    pub fn new(map: Map) -> Editor {
        Editor { map, dirty: false, undo: VecDeque::new(), redo: Vec::new() }
    }

    /// Keep a change that has already been made to the map.
    fn commit(&mut self, change: Change) {
        if change.is_empty() {
            return;
        }
        self.undo.push_back(change);
        while self.undo.len() > MAX_UNDO {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.dirty = true;
    }

    /// Make one edit on the map, forwards (after) or backwards (before).
    fn apply(map: &mut Map, e: &Edit, forward: bool) {
        fn side<T>(forward: bool, before: T, after: T) -> T {
            if forward {
                after
            } else {
                before
            }
        }
        match e {
            Edit::Block { x, layer, z, before, after } => map.set_block(*x, *layer, *z, side(forward, *before, *after)),
            Edit::Food { x, z, before, after } => map.set_food(*x, *z, side(forward, *before, *after)),
            Edit::Start { before, after } => map.start = side(forward, *before, *after),
            Edit::Smell { before, after } => map.smell = side(forward, *before, *after),
            Edit::Whole { before, after } => *map = if forward { (**after).clone() } else { (**before).clone() },
        }
    }

    /// Fill the rectangle between two corners (in any order) on `layer`,
    /// `height` layers up (cut off at the top layer). Layer-0 cells holding
    /// food or the start, or where the robot is, are skipped. One undo step.
    pub fn place_blocks(
        &mut self,
        a: (usize, usize),
        b: (usize, usize),
        layer: usize,
        colour: u8,
        height: u8,
        robot: &dyn Fn(usize, usize) -> bool,
    ) -> Outcome {
        if layer >= LAYERS || colour as usize >= PALETTE_LEN {
            return Outcome::default();
        }
        let top = (layer + height.max(1) as usize).min(LAYERS);
        let (mut out, mut change) = (Outcome::default(), Change::new());
        let (mut on_robot, mut on_other) = (false, false);
        for z in span(a.1, b.1, self.map.depth) {
            for x in span(a.0, b.0, self.map.width) {
                for l in layer..top {
                    if l == 0 {
                        // The robot first: it stands on the start until it moves.
                        if robot(x, z) {
                            out.skipped += 1;
                            on_robot = true;
                            continue;
                        }
                        let start = self.map.start.x == x && self.map.start.z == z;
                        if self.map.has_food(x, z) || start {
                            out.skipped += 1;
                            on_other = true;
                            continue;
                        }
                    }
                    let before = self.map.block(x, l, z);
                    if before != Some(colour) {
                        self.map.set_block(x, l, z, Some(colour));
                        change.push(Edit::Block { x, layer: l, z, before, after: Some(colour) });
                        out.changed += 1;
                    }
                }
            }
        }
        if on_robot {
            out.message = Some("can't place: the robot is there".to_string());
        } else if on_other {
            out.message = Some("can't place on food or the start".to_string());
        }
        self.commit(change);
        out
    }

    /// Clear the blocks on layers from `from_layer` up in the rectangle, and
    /// the food too when `from_layer` is 0. One undo step.
    pub fn erase_blocks(&mut self, a: (usize, usize), b: (usize, usize), from_layer: usize) -> Outcome {
        let (mut out, mut change) = (Outcome::default(), Change::new());
        for z in span(a.1, b.1, self.map.depth) {
            for x in span(a.0, b.0, self.map.width) {
                for l in from_layer..LAYERS {
                    if let Some(c) = self.map.block(x, l, z) {
                        self.map.set_block(x, l, z, None);
                        change.push(Edit::Block { x, layer: l, z, before: Some(c), after: None });
                        out.changed += 1;
                    }
                }
                if from_layer == 0 && self.map.has_food(x, z) {
                    self.map.set_food(x, z, false);
                    change.push(Edit::Food { x, z, before: true, after: false });
                    out.changed += 1;
                }
            }
        }
        self.commit(change);
        out
    }

    /// Erase what the mouse points at: a block, or the food on a floor cell.
    pub fn erase_at(&mut self, hit: Hit) -> Outcome {
        let mut change = Change::new();
        match hit {
            Hit::Block { x, layer, z, .. } => {
                if let Some(c) = self.map.block(x, layer, z) {
                    self.map.set_block(x, layer, z, None);
                    change.push(Edit::Block { x, layer, z, before: Some(c), after: None });
                }
            }
            Hit::Floor { x, z } => {
                if self.map.has_food(x, z) {
                    self.map.set_food(x, z, false);
                    change.push(Edit::Food { x, z, before: true, after: false });
                }
            }
        }
        let out = Outcome { changed: change.len(), ..Outcome::default() };
        self.commit(change);
        out
    }

    /// Put food on a ground cell. The first food on a map that smells the
    /// original way switches it to left/right smell, in the same undo step.
    pub fn place_food(&mut self, x: usize, z: usize) -> Outcome {
        if x >= self.map.width || z >= self.map.depth || self.map.has_food(x, z) {
            return Outcome::default();
        }
        if self.map.block(x, 0, z).is_some() {
            return Outcome::note("can't put food on a block");
        }
        if self.map.start.x == x && self.map.start.z == z {
            return Outcome::note("can't put food on the start");
        }
        let mut out = Outcome { changed: 1, ..Outcome::default() };
        let mut change = vec![Edit::Food { x, z, before: false, after: true }];
        if self.map.food_count() == 0 && self.map.smell == SmellMode::Original {
            change.push(Edit::Smell { before: SmellMode::Original, after: SmellMode::LeftRight });
            self.map.smell = SmellMode::LeftRight;
            out.message = Some("smell: left/right (food placed)".to_string());
        }
        self.map.set_food(x, z, true);
        self.commit(change);
        out
    }

    /// Move the start (and turn it to `dir`, 45° steps).
    pub fn set_start(&mut self, x: usize, z: usize, dir: u8) -> Outcome {
        if x >= self.map.width || z >= self.map.depth {
            return Outcome::default();
        }
        if self.map.block(x, 0, z).is_some() {
            return Outcome::note("can't put the start on a block");
        }
        if self.map.has_food(x, z) {
            return Outcome::note("can't put the start on food");
        }
        let after = Start { x, z, dir: dir % 8 };
        let before = self.map.start;
        if after == before {
            return Outcome::default();
        }
        self.map.start = after;
        self.commit(vec![Edit::Start { before, after }]);
        Outcome { changed: 1, ..Outcome::default() }
    }

    /// Switch between the original smell and left/right smell.
    pub fn toggle_smell(&mut self) -> Outcome {
        let before = self.map.smell;
        let after = match before {
            SmellMode::Original => SmellMode::LeftRight,
            SmellMode::LeftRight => SmellMode::Original,
        };
        self.map.smell = after;
        self.commit(vec![Edit::Smell { before, after }]);
        let text = if after == SmellMode::LeftRight { "smell: left/right" } else { "smell: original" };
        Outcome { changed: 1, skipped: 0, message: Some(text.to_string()) }
    }

    /// Replace the whole map (new settings or size) as one undo step.
    pub fn replace_map(&mut self, map: Map) -> Outcome {
        if map == self.map {
            return Outcome::default();
        }
        let before = Box::new(std::mem::replace(&mut self.map, map));
        self.commit(vec![Edit::Whole { before, after: Box::new(self.map.clone()) }]);
        Outcome { changed: 1, ..Outcome::default() }
    }

    /// Whether going to one side of a change would put a layer-0 block
    /// where the robot is.
    fn blocks_robot(change: &Change, forward: bool, robot: &dyn Fn(usize, usize) -> bool) -> bool {
        change.iter().any(|e| match e {
            Edit::Block { x, layer: 0, z, before, after } => (if forward { after } else { before }).is_some() && robot(*x, *z),
            Edit::Whole { before, after } => {
                let m = if forward { after } else { before };
                (0..m.depth).any(|z| (0..m.width).any(|x| m.block(x, 0, z).is_some() && robot(x, z)))
            }
            _ => false,
        })
    }

    pub fn undo(&mut self, robot: &dyn Fn(usize, usize) -> bool) -> Outcome {
        let Some(change) = self.undo.back() else { return Outcome::note("nothing to undo") };
        if Self::blocks_robot(change, false, robot) {
            return Outcome::note("can't undo: the robot is in the way");
        }
        let change = self.undo.pop_back().unwrap();
        for e in change.iter().rev() {
            Self::apply(&mut self.map, e, false);
        }
        let out = Outcome { changed: change.len(), ..Outcome::default() };
        self.redo.push(change);
        self.dirty = true;
        out
    }

    pub fn redo(&mut self, robot: &dyn Fn(usize, usize) -> bool) -> Outcome {
        let Some(change) = self.redo.last() else { return Outcome::note("nothing to redo") };
        if Self::blocks_robot(change, true, robot) {
            return Outcome::note("can't redo: the robot is in the way");
        }
        let change = self.redo.pop().unwrap();
        for e in change.iter() {
            Self::apply(&mut self.map, e, true);
        }
        let out = Outcome { changed: change.len(), ..Outcome::default() };
        self.undo.push_back(change);
        self.dirty = true;
        out
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Map, SmellMode, Start};
    use crate::pick::{Face, Hit};

    fn ed() -> Editor {
        Editor::new(Map::new("t", 24, 24))
    }

    fn none(_: usize, _: usize) -> bool {
        false
    }

    #[test]
    fn column_with_height_and_undo() {
        let mut e = ed();
        assert_eq!(e.place_blocks((2, 2), (2, 2), 0, 4, 3, &none).changed, 3);
        assert!(e.dirty);
        assert_eq!(e.map.block(2, 2, 2), Some(4));
        e.undo(&none);
        assert_eq!(e.map.block_count(), 0);
        e.redo(&none);
        assert_eq!(e.map.block_count(), 3);
    }

    #[test]
    fn rectangle_any_corner_order() {
        let mut e = ed();
        e.place_blocks((3, 2), (1, 1), 0, 0, 1, &none);
        assert_eq!(e.map.block_count(), 6);
    }

    #[test]
    fn height_clipped_at_top() {
        let mut e = ed();
        assert_eq!(e.place_blocks((1, 1), (1, 1), 14, 0, 5, &none).changed, 2);
    }

    #[test]
    fn skips_robot_food_and_start() {
        let mut e = ed();
        e.map.set_food(1, 1, true);
        let s = e.map.start;
        let o = e.place_blocks((0, 0), (2, 2), 0, 0, 1, &|x, z| (x, z) == (2, 2));
        assert_eq!((o.changed, o.skipped), (7, 2));
        assert!(o.message.unwrap().contains("robot"));
        let o = e.place_blocks((s.x, s.z), (s.x, s.z), 0, 0, 1, &none);
        assert_eq!(o.changed, 0);
    }

    #[test]
    fn food_rules_and_smell_switch() {
        let mut e = ed();
        e.place_blocks((4, 4), (4, 4), 0, 0, 1, &none);
        assert_eq!(e.place_food(4, 4).changed, 0);
        let o = e.place_food(6, 6);
        assert_eq!(e.map.smell, SmellMode::LeftRight);
        assert!(o.message.unwrap().contains("left/right"));
        e.undo(&none);
        assert_eq!((e.map.has_food(6, 6), e.map.smell), (false, SmellMode::Original));
        e.redo(&none);
        assert_eq!(e.map.smell, SmellMode::LeftRight);
        e.toggle_smell();
        e.place_food(7, 7);
        assert_eq!(e.map.smell, SmellMode::Original);
    }

    #[test]
    fn start_rules() {
        let mut e = ed();
        e.map.set_food(3, 3, true);
        assert_eq!(e.set_start(3, 3, 2).changed, 0);
        assert_eq!(e.set_start(5, 5, 2).changed, 1);
        assert_eq!(e.map.start, Start { x: 5, z: 5, dir: 2 });
        e.undo(&none);
        assert_eq!(e.map.start, Start { x: 12, z: 12, dir: 0 });
    }

    #[test]
    fn undo_refused_when_robot_in_the_way() {
        let mut e = ed();
        e.place_blocks((4, 4), (4, 4), 0, 0, 1, &none);
        e.erase_blocks((4, 4), (4, 4), 0);
        let o = e.undo(&|x, z| (x, z) == (4, 4));
        assert!(o.message.unwrap().contains("robot"));
        assert_eq!(e.map.block(4, 0, 4), None);
        assert!(e.can_undo());
    }

    #[test]
    fn erase_from_layer() {
        let mut e = ed();
        e.place_blocks((2, 2), (2, 2), 0, 0, 4, &none);
        e.erase_blocks((2, 2), (2, 2), 2);
        assert_eq!((e.map.block(2, 1, 2), e.map.block(2, 2, 2)), (Some(0), None));
        e.erase_at(Hit::Block { x: 2, layer: 0, z: 2, face: Face::Top });
        // No gravity: the block above stays where it is.
        assert_eq!((e.map.block(2, 0, 2), e.map.block(2, 1, 2)), (None, Some(0)));
    }

    #[test]
    fn undo_keeps_last_thousand() {
        let mut e = ed();
        for i in 0..1005 {
            e.place_blocks((i % 20, i / 20 % 20), (i % 20, i / 20 % 20), i / 400, 0, 1, &none);
        }
        let mut n = 0;
        while e.can_undo() {
            e.undo(&none);
            n += 1;
        }
        assert_eq!(n, 1000);
    }

    #[test]
    fn resize_is_one_step() {
        let mut e = ed();
        let m = e.map.resized(16, 16);
        e.replace_map(m);
        assert_eq!(e.map.width, 16);
        e.undo(&none);
        assert_eq!(e.map.width, 24);
    }
}
