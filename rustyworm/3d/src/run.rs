//! One robot run on a map: the body, the mind, the food eaten so far and
//! the wheel plan being played out, advanced by simulated seconds.

use crate::map::{Map, BLOCK_CM};
use crate::smell::smell;
use crate::world3d::Body;
use rustyworm::sim::{Mind, Smell, Step, Stimulus, Tick};
use rustyworm::world::Motion;
use std::collections::{BTreeSet, VecDeque};

/// The longest piece of time the body moves in one go (s), as in the
/// terminal version.
pub const DT: f64 = 0.05;

pub struct Run {
    pub body: Body,
    pub mind: Mind,
    pub eaten: BTreeSet<(usize, usize)>,
    pub time: f64,
    pub thoughts: u64,
    queue: VecDeque<Step>,
    wait_left: f64,
    budget: f64,
}

impl Run {
    pub fn new(map: &Map) -> Run {
        Run {
            body: Body::at_start(map),
            mind: Mind::new(),
            eaten: BTreeSet::new(),
            time: 0.0,
            thoughts: 0,
            queue: VecDeque::new(),
            wait_left: 0.0,
            budget: 0.0,
        }
    }

    /// Back to the start: the robot on its start cell, every food back, a
    /// fresh brain.
    pub fn reset(&mut self, map: &Map) {
        let view = self.body.view_deg;
        *self = Run::new(map);
        self.body.view_deg = view;
    }

    /// Play the run forward by `sim_seconds`. The result is the same however
    /// the time is split across calls: the body always moves in the same
    /// pieces, and time left over waits for the next call.
    pub fn advance(&mut self, map: &Map, sim_seconds: f64) {
        if sim_seconds.is_finite() && sim_seconds > 0.0 {
            self.budget += sim_seconds;
        }
        loop {
            if self.wait_left > 1e-9 {
                let chunk = self.wait_left.min(DT);
                // 1e-9 absorbs float drift, so every split runs the same.
                if self.budget + 1e-9 < chunk {
                    break;
                }
                self.body.step(map, chunk);
                self.body.eat(map, &mut self.eaten);
                self.wait_left -= chunk;
                self.budget -= chunk;
                self.time += chunk;
            } else {
                match self.queue.pop_front() {
                    Some(Step::Speed(v)) => self.body.speed = v.min(255),
                    Some(Step::Go(m)) => self.body.motion = m,
                    Some(Step::Wait(t)) => self.wait_left = t,
                    None => {
                        let s = smell(&self.body, &self.foods_left(map), map.smell);
                        let tick = self.mind.think(self.body.sonar(map), s);
                        self.queue.extend(tick.plan.iter().copied());
                        self.thoughts += 1;
                    }
                }
            }
        }
    }

    /// What the brain last sensed and decided.
    pub fn last(&self) -> Option<&Tick> {
        self.mind.last.as_ref()
    }

    /// The centres (cm) of the food not eaten yet.
    pub fn foods_left(&self, map: &Map) -> Vec<(f64, f64)> {
        map.foods()
            .into_iter()
            .filter(|c| !self.eaten.contains(c))
            .map(|(x, z)| ((x as f64 + 0.5) * BLOCK_CM, (z as f64 + 0.5) * BLOCK_CM))
            .collect()
    }
}

/// Run the robot on a map for `seconds` without a window, writing one line
/// per thought (with where its wheel plan took the robot) and a summary.
pub fn headless(map: &Map, seconds: f64, out: &mut dyn std::io::Write) -> std::io::Result<()> {
    let mut r = Run::new(map);
    r.advance(map, 0.0);
    let mut line = thought_line(&r);
    let mut seen = r.thoughts;
    while r.time < seconds {
        r.advance(map, DT);
        if r.thoughts != seen {
            // The previous plan just finished: the body is where it left it.
            writeln!(
                out,
                "{} at ({:6.1},{:6.1}) heading {:3.0} eaten {}",
                line,
                r.body.x,
                r.body.z,
                r.body.heading.to_degrees(),
                r.eaten.len()
            )?;
            line = thought_line(&r);
            seen = r.thoughts;
        }
    }
    writeln!(
        out,
        "done: {:.1} s, {} thoughts, moved {:.2} m, {} bumps, ate {} of {}",
        r.time,
        r.thoughts,
        r.body.odometer / 100.0,
        r.body.bumps,
        r.eaten.len(),
        map.food_count()
    )
}

/// "t=… FOOD smell left sonar … L … R … -> forward" for the latest thought.
fn thought_line(r: &Run) -> String {
    let Some(t) = r.last() else { return String::new() };
    let motion = t
        .plan
        .iter()
        .rev()
        .find_map(|s| if let Step::Go(m) = s { Some(*m) } else { None })
        .unwrap_or(Motion::Stop);
    format!(
        "t={:7.2} {} smell {} sonar {:3.0} L {:+5} R {:+5} -> {}",
        r.time,
        if t.stimulus == Stimulus::Nose { "NOSE" } else { "FOOD" },
        match t.smell {
            Smell::Both => "both",
            Smell::Left => "left",
            Smell::Right => "right",
        },
        t.sonar,
        t.left,
        t.right,
        motion.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{sample, SAMPLE_NAMES};
    use crate::world3d::blocked;

    #[test]
    fn run_is_frame_rate_independent() {
        let m = sample("classic").unwrap();
        let (mut a, mut b, mut c) = (Run::new(&m), Run::new(&m), Run::new(&m));
        a.advance(&m, 60.0);
        for _ in 0..1200 {
            b.advance(&m, 0.05);
        }
        for s in [0.013, 7.0, 0.5, 22.487, 30.0] {
            c.advance(&m, s);
        }
        for r in [&b, &c] {
            assert_eq!((r.body.x, r.body.z, r.body.heading, r.thoughts), (a.body.x, a.body.z, a.body.heading, a.thoughts));
        }
    }

    #[test]
    fn robot_moves_and_stays_out_of_walls() {
        for n in SAMPLE_NAMES {
            let m = sample(n).unwrap();
            let mut r = Run::new(&m);
            for _ in 0..360 {
                r.advance(&m, 0.5);
                assert!(!blocked(&m, r.body.x, r.body.z), "{n}");
            }
            assert!(r.thoughts > 20 && r.body.odometer > 50.0, "{n}");
        }
    }

    #[test]
    fn reset_restores_start_and_food() {
        let m = sample("food-test").unwrap();
        let mut r = Run::new(&m);
        r.eaten.insert((13, 6));
        r.advance(&m, 20.0);
        r.reset(&m);
        assert!(
            r.eaten.is_empty()
                && r.time == 0.0
                && r.thoughts == 0
                && r.mind.last.is_none()
                && r.body.bumps == 0
                && r.body.odometer == 0.0
        );
        assert_eq!((r.body.x, r.body.z), m.start_cm());
    }

    #[test]
    fn headless_prints_summary() {
        let m = sample("classic").unwrap();
        let mut out = Vec::new();
        headless(&m, 10.0, &mut out).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.lines().last().unwrap().starts_with("done:"));
    }
}
