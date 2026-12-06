//! The worm's nervous system: a port of the GoPiGo connectome algorithm.
//!
//! Every cell (neuron or muscle) holds an accumulated weight in two slots,
//! "this" and "next". Stimulating a cell, or firing it, adds that cell's
//! outgoing synapse weights to the "next" slot of every postsynaptic cell.
//! On each tick every non-muscle cell whose "this" value is beyond the
//! threshold (either sign) fires and has its "next" value cleared; then the
//! body-wall muscles are summed into a left and a right motor value and
//! cleared, and "next" is copied into "this".

use std::collections::HashMap;

/// The connectome data, extracted from Connectome/GoPiGo (see data/).
pub const CONNECTOME_TSV: &str = include_str!("../data/connectome.tsv");

/// Name prefixes that mark a muscle: muscles never fire.
const MUSCLE_PREFIXES: [&str; 5] = ["MVU", "MVL", "MDL", "MVR", "MDR"];

/// Sensory neurons the original stimulates while the nose touches something.
pub const NOSE_TOUCH: [&str; 10] = [
    "FLPR", "FLPL", "ASHL", "ASHR", "IL1VL", "IL1VR", "OLQDL", "OLQDR", "OLQVR", "OLQVL",
];
/// Chemosensory neurons the original stimulates as "food".
pub const FOOD: [&str; 8] = ["ADFL", "ADFR", "ASGR", "ASGL", "ASIL", "ASIR", "ASJR", "ASJL"];
/// The left half of FOOD, for smell that comes from the left.
pub const FOOD_LEFT: [&str; 4] = ["ADFL", "ASGL", "ASIL", "ASJL"];
/// The right half of FOOD, for smell that comes from the right.
pub const FOOD_RIGHT: [&str; 4] = ["ADFR", "ASGR", "ASIR", "ASJR"];

pub struct Brain {
    pub names: Vec<String>,
    index: HashMap<String, usize>,
    /// Outgoing synapses of each cell: (postsynaptic cell, weight).
    out: Vec<Vec<(usize, i32)>>,
    pub is_muscle: Vec<bool>,
    state: [Vec<i32>; 2],
    this: usize,
    left_muscles: Vec<usize>,
    right_muscles: Vec<usize>,
    pub threshold: i32,
    /// Cells that fired during the last tick.
    pub fired: Vec<bool>,
    /// Muscle values summed by the last tick (before they were cleared).
    pub muscle_out: Vec<i32>,
    pub ticks: u64,
}

impl Brain {
    pub fn new() -> Brain {
        Brain::from_tsv(CONNECTOME_TSV).expect("embedded connectome is valid")
    }

    pub fn from_tsv(text: &str) -> Result<Brain, String> {
        let mut names = Vec::new();
        let mut index = HashMap::new();
        let mut syns = Vec::new();
        for (n, line) in text.lines().enumerate() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            match (f[0], f.len()) {
                ("cell", 2) => {
                    index.insert(f[1].to_string(), names.len());
                    names.push(f[1].to_string());
                }
                ("syn", 4) => {
                    let w: i32 = f[3].parse().map_err(|_| format!("line {}: bad weight", n + 1))?;
                    syns.push((f[1].to_string(), f[2].to_string(), w));
                }
                _ => return Err(format!("line {}: cannot read {:?}", n + 1, line)),
            }
        }
        let mut out = vec![Vec::new(); names.len()];
        for (pre, post, w) in syns {
            let p = *index.get(&pre).ok_or(format!("unknown cell {}", pre))?;
            let q = *index.get(&post).ok_or(format!("unknown cell {}", post))?;
            out[p].push((q, w));
        }
        let is_muscle = names
            .iter()
            .map(|s| MUSCLE_PREFIXES.iter().any(|p| s.starts_with(p)))
            .collect();
        // Body-wall muscles 07..23 drive locomotion. The original's right-hand
        // list names MDL21 and MVL21 by mistake; here MDR21 and MVR21 are used.
        let pick = |sides: [&str; 2]| -> Vec<usize> {
            let mut v = Vec::new();
            for side in sides {
                for k in 7..=23 {
                    if let Some(&i) = index.get(&format!("{}{:02}", side, k)) {
                        v.push(i);
                    }
                }
            }
            v
        };
        let left_muscles = pick(["MDL", "MVL"]);
        let right_muscles = pick(["MDR", "MVR"]);
        let n = names.len();
        Ok(Brain {
            names,
            index,
            out,
            is_muscle,
            state: [vec![0; n], vec![0; n]],
            this: 0,
            left_muscles,
            right_muscles,
            threshold: 30,
            fired: vec![false; n],
            muscle_out: vec![0; n],
            ticks: 0,
        })
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn cell(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    /// The current accumulated value of a cell.
    pub fn value(&self, i: usize) -> i32 {
        self.state[self.this][i]
    }

    fn propagate(&mut self, from: usize) {
        let next = 1 - self.this;
        for &(to, w) in &self.out[from] {
            self.state[next][to] += w;
        }
    }

    /// Stimulate cells by name, as the original's dendriteAccumulate().
    pub fn stimulate(&mut self, cells: &[&str]) {
        for name in cells {
            if let Some(i) = self.cell(name) {
                self.propagate(i);
            }
        }
    }

    /// Run one step of the connectome; returns the (left, right) motor sums.
    pub fn tick(&mut self) -> (i32, i32) {
        let next = 1 - self.this;
        for i in 0..self.len() {
            self.fired[i] = false;
            if !self.is_muscle[i] && self.state[self.this][i].abs() > self.threshold {
                self.fired[i] = true;
                self.propagate(i);
                self.state[next][i] = 0;
            }
        }
        let (mut left, mut right) = (0, 0);
        for &m in &self.left_muscles {
            self.muscle_out[m] = self.state[next][m];
            left += self.state[next][m];
            self.state[next][m] = 0;
        }
        for &m in &self.right_muscles {
            self.muscle_out[m] = self.state[next][m];
            right += self.state[next][m];
            self.state[next][m] = 0;
        }
        let copy = self.state[next].clone();
        self.state[self.this] = copy;
        self.this = next;
        self.ticks += 1;
        (left, right)
    }

    pub fn fired_count(&self) -> usize {
        self.fired.iter().filter(|&&f| f).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the --brain-trace stimulus pattern and checks the motor sums and
    /// firing counts against tools/reference_check.py.
    #[test]
    fn matches_reference_implementation() {
        let expect: [(i32, i32, usize); 15] = [
            (0, 0, 0), (0, 0, 0), (0, 0, 2), (0, 0, 5), (0, 2, 5), (1, 2, 8), (34, 32, 6),
            (69, 69, 15), (2, 2, 12), (125, 121, 19), (-28, -24, 18), (106, 104, 28),
            (-118, -117, 19), (129, 127, 20), (5, 10, 26),
        ];
        let mut b = Brain::new();
        let mut last = (0, 0, 0);
        for t in 0..5000u64 {
            b.stimulate(if matches!(t % 7, 3 | 4) { &NOSE_TOUCH[..] } else { &FOOD[..] });
            let (l, r) = b.tick();
            last = (l, r, b.fired_count());
            if (t as usize) < expect.len() {
                assert_eq!(last, expect[t as usize], "tick {}", t);
            }
        }
        assert_eq!(last, (-30, -32, 38), "tick 4999");
    }

    #[test]
    fn connectome_size() {
        let b = Brain::new();
        assert_eq!(b.len(), 397);
        assert_eq!(b.out.iter().map(|v| v.len()).sum::<usize>(), 3733);
        assert_eq!(b.is_muscle.iter().filter(|m| !**m).count(), 301);
        assert_eq!((b.left_muscles.len(), b.right_muscles.len()), (34, 34));
    }
}
