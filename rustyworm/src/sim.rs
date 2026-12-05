//! The robot loop of the GoPiGo connectome: sense, stimulate, run the
//! connectome, then drive the wheels from the left and right muscle sums.

use crate::brain::{Brain, FOOD, NOSE_TOUCH};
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

/// What happened in one pass of the robot loop.
pub struct Tick {
    pub stimulus: Stimulus,
    pub sonar: f64,
    pub left: i32,
    pub right: i32,
    pub plan: Vec<Step>,
}

pub struct Sim {
    pub brain: Brain,
    pub world: World,
    pub last: Option<Tick>,
    pub nose_ticks: u64,
    pub food_ticks: u64,
}

impl Sim {
    pub fn new(world: World) -> Sim {
        Sim { brain: Brain::new(), world, last: None, nose_ticks: 0, food_ticks: 0 }
    }

    /// Sense and think: read the sonar, stimulate, run the connectome and
    /// return the wheel plan (which the caller plays out over time).
    ///
    /// The original also cycles a food timer (food for 4 passes, then 37
    /// passes that do nothing and take no time); those empty passes are
    /// skipped here, so food is sensed whenever the nose is free.
    pub fn think(&mut self) -> &Tick {
        let sonar = self.world.sonar();
        let stimulus = if sonar < NOSE_DISTANCE { Stimulus::Nose } else { Stimulus::Food };
        match stimulus {
            Stimulus::Nose => {
                self.nose_ticks += 1;
                self.brain.stimulate(&NOSE_TOUCH)
            }
            Stimulus::Food => {
                self.food_ticks += 1;
                self.brain.stimulate(&FOOD)
            }
        }
        let (left, right) = self.brain.tick();
        let mut plan = vec![Step::Wait(SONAR_TIME)];
        plan.extend(motor_plan(left, right));
        if stimulus == Stimulus::Food {
            // The original sleeps half a second after each food pass.
            plan.push(Step::Wait(0.5));
        }
        self.last = Some(Tick { stimulus, sonar, left, right, plan });
        self.last.as_ref().unwrap()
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
}
