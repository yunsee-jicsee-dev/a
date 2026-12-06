//! The robot loop of the GoPiGo connectome: sense, stimulate, run the
//! connectome, then drive the wheels from the left and right muscle sums.

use crate::brain::{Brain, FOOD, FOOD_LEFT, FOOD_RIGHT, NOSE_TOUCH};
use crate::world::{Motion, World};

/// The sonar distance (cm) under which the nose counts as touched.
pub const NOSE_DISTANCE: f64 = 30.0;
/// Time one sonar reading takes (s).
const SONAR_TIME: f64 = 0.05;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stimulus {
    Food,
    Nose,
}

/// One instruction for the body, from the original motorcontrol().
#[derive(Clone, Copy, Debug)]
pub enum Step {
    Speed(u32),
    Go(Motion),
    Wait(f64),
}

/// The wheel instructions for one pair of muscle sums, as in the original.
pub fn motor_plan(left: i32, right: i32) -> Vec<Step> {
    use Motion::*;
    use Step::*;
    let speed = (left.abs() + right.abs()).clamp(75, 150) as u32;
    let mut plan = vec![Speed(speed)];
    let ratio = |a: i32, b: i32| a as f64 / b as f64;
    if left == 0 && right == 0 {
        plan.push(Go(Stop));
    } else if right <= 0 && left < 0 {
        plan.push(Speed(150));
        let r = ratio(right, left);
        if r <= 0.6 {
            plan.extend([Go(LeftRot), Wait(0.8)]);
        } else if r >= 2.0 {
            plan.extend([Go(RightRot), Wait(0.8)]);
        }
        plan.extend([Go(Bwd), Wait(0.5)]);
    } else if right <= 0 && left >= 0 {
        plan.extend([Go(RightRot), Wait(0.8)]);
    } else if right >= 0 && left <= 0 {
        plan.extend([Go(LeftRot), Wait(0.8)]);
    } else if right >= 0 && left > 0 {
        let r = ratio(right, left);
        if r <= 0.6 {
            plan.extend([Go(LeftRot), Wait(0.8)]);
        } else if r >= 2.0 {
            plan.extend([Go(RightRot), Wait(0.8)]);
        }
        plan.extend([Go(Fwd), Wait(0.5)]);
    } else {
        plan.push(Go(Stop));
    }
    plan
}

/// Which food cells the smell reaches: all of them, as in the original, or
/// only the half on the side the food is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Smell {
    Both,
    Left,
    Right,
}

/// What happened in one pass of the robot loop.
pub struct Tick {
    pub stimulus: Stimulus,
    pub smell: Smell,
    pub sonar: f64,
    pub left: i32,
    pub right: i32,
    pub plan: Vec<Step>,
}

/// The brain and its loop, apart from any world: senses in, wheel plan out.
/// The terminal version and the 3D version both drive the robot with it.
pub struct Mind {
    pub brain: Brain,
    pub last: Option<Tick>,
    pub nose_ticks: u64,
    pub food_ticks: u64,
}

impl Default for Mind {
    fn default() -> Mind {
        Mind::new()
    }
}

impl Mind {
    pub fn new() -> Mind {
        Mind { brain: Brain::new(), last: None, nose_ticks: 0, food_ticks: 0 }
    }

    /// One pass of the robot loop, given the sonar reading (cm) and which
    /// side the food smell comes from: stimulate, run the connectome and
    /// return the wheel plan (which the caller plays out over time).
    ///
    /// The original also cycles a food timer (food for 4 passes, then 37
    /// passes that do nothing and take no time); those empty passes are
    /// skipped here, so food is sensed whenever the nose is free.
    pub fn think(&mut self, sonar: f64, smell: Smell) -> &Tick {
        let stimulus = if sonar < NOSE_DISTANCE { Stimulus::Nose } else { Stimulus::Food };
        match stimulus {
            Stimulus::Nose => {
                self.nose_ticks += 1;
                self.brain.stimulate(&NOSE_TOUCH)
            }
            Stimulus::Food => {
                self.food_ticks += 1;
                match smell {
                    Smell::Both => self.brain.stimulate(&FOOD),
                    Smell::Left => self.brain.stimulate(&FOOD_LEFT),
                    Smell::Right => self.brain.stimulate(&FOOD_RIGHT),
                }
            }
        }
        let (left, right) = self.brain.tick();
        let mut plan = vec![Step::Wait(SONAR_TIME)];
        plan.extend(motor_plan(left, right));
        if stimulus == Stimulus::Food {
            // The original sleeps half a second after each food pass.
            plan.push(Step::Wait(0.5));
        }
        self.last = Some(Tick { stimulus, smell, sonar, left, right, plan });
        self.last.as_ref().unwrap()
    }
}

/// The terminal version: the mind in the terminal's room.
pub struct Sim {
    pub mind: Mind,
    pub world: World,
}

impl Sim {
    pub fn new(world: World) -> Sim {
        Sim { mind: Mind::new(), world }
    }

    /// Read the sonar and think, with the original's smell on both sides.
    pub fn think(&mut self) -> &Tick {
        let sonar = self.world.sonar();
        self.mind.think(sonar, Smell::Both)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Motion::*;

    fn moves(l: i32, r: i32) -> Vec<Motion> {
        motor_plan(l, r).into_iter().filter_map(|s| if let Step::Go(m) = s { Some(m) } else { None }).collect()
    }

    #[test]
    fn wheel_rules_follow_the_original() {
        assert_eq!(moves(0, 0), vec![Stop]);
        assert_eq!(moves(50, 50), vec![Fwd]);
        assert_eq!(moves(100, 20), vec![LeftRot, Fwd]); // right/left <= 0.6
        assert_eq!(moves(20, 100), vec![RightRot, Fwd]); // right/left >= 2
        assert_eq!(moves(-50, -50), vec![Bwd]);
        assert_eq!(moves(-100, -20), vec![LeftRot, Bwd]);
        assert_eq!(moves(10, -10), vec![RightRot]);
        assert_eq!(moves(-10, 10), vec![LeftRot]);
        assert_eq!(moves(0, 5), vec![LeftRot]);
        assert!(matches!(motor_plan(500, 0)[0], Step::Speed(150)));
        assert!(matches!(motor_plan(1, 1)[0], Step::Speed(75)));
    }

    #[test]
    fn nose_wins_over_smell() {
        let mut m = Mind::new();
        assert_eq!(m.think(10.0, Smell::Left).stimulus, Stimulus::Nose);
    }

    #[test]
    fn left_smell_drives_left_cells_only() {
        use crate::brain::{Brain, FOOD_LEFT};
        let mut m = Mind::new();
        let mut b = Brain::new();
        for _ in 0..40 {
            let t = m.think(300.0, Smell::Left);
            let (l, r) = (t.left, t.right);
            b.stimulate(&FOOD_LEFT);
            assert_eq!(b.tick(), (l, r));
        }
        assert_eq!(m.last.as_ref().unwrap().smell, Smell::Left);
    }
}
