//! A room for the worm robot: walls, box obstacles, a sonar and a two-wheeled
//! body that drives like the GoPiGo (forward, back, spin left, spin right).
//!
//! Units are centimetres and seconds; y grows upward, angles are radians
//! counter-clockwise from +x.

use std::f64::consts::PI;

pub const ROBOT_RADIUS: f64 = 10.0;
/// Farthest distance the sonar reports (cm).
pub const SONAR_MAX: f64 = 300.0;
/// Forward speed per unit of motor speed (cm/s): speed 150 is about 18 cm/s.
pub const CM_PER_S_PER_SPEED: f64 = 0.12;
/// Spin rate per unit of motor speed (deg/s): speed 150 is about 120 deg/s.
pub const DEG_PER_S_PER_SPEED: f64 = 0.8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    Stop,
    Fwd,
    Bwd,
    LeftRot,
    RightRot,
}

impl Motion {
    pub fn label(self) -> &'static str {
        match self {
            Motion::Stop => "stop",
            Motion::Fwd => "forward",
            Motion::Bwd => "back",
            Motion::LeftRot => "spin left",
            Motion::RightRot => "spin right",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }

    fn distance_to(&self, x: f64, y: f64) -> f64 {
        let dx = (self.x0 - x).max(0.0).max(x - self.x1);
        let dy = (self.y0 - y).max(0.0).max(y - self.y1);
        (dx * dx + dy * dy).sqrt()
    }
}

pub struct World {
    pub width: f64,
    pub height: f64,
    pub boxes: Vec<Rect>,
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub motion: Motion,
    pub speed: u32,
    pub time: f64,
    pub odometer: f64,
    pub bumps: u64,
    pub trail: Vec<(f64, f64)>,
    rng: u64,
}

impl World {
    pub fn new(width: f64, height: f64, seed: u64) -> World {
        let mut w = World {
            width,
            height,
            boxes: Vec::new(),
            x: width * 0.2,
            y: height * 0.5,
            heading: 0.0,
            motion: Motion::Stop,
            speed: 120,
            time: 0.0,
            odometer: 0.0,
            bumps: 0,
            trail: Vec::new(),
            rng: seed.max(1),
        };
        w.default_room();
        w
    }

    fn random(&mut self) -> f64 {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A fixed room: a pillar, a long shelf and a corner table.
    pub fn default_room(&mut self) {
        let (w, h) = (self.width, self.height);
        self.boxes = vec![
            Rect { x0: w * 0.45, y0: h * 0.40, x1: w * 0.52, y1: h * 0.62 },
            Rect { x0: w * 0.70, y0: h * 0.00, x1: w * 0.76, y1: h * 0.35 },
            Rect { x0: w * 0.20, y0: h * 0.80, x1: w * 0.38, y1: h * 1.00 },
        ];
    }

    /// Scatter a few random boxes, keeping clear of the robot.
    pub fn random_room(&mut self) {
        self.boxes.clear();
        let count = 3 + (self.random() * 4.0) as usize;
        let mut tries = 0;
        while self.boxes.len() < count && tries < 200 {
            tries += 1;
            let bw = 30.0 + self.random() * 80.0;
            let bh = 30.0 + self.random() * 80.0;
            let x0 = self.random() * (self.width - bw);
            let y0 = self.random() * (self.height - bh);
            let r = Rect { x0, y0, x1: x0 + bw, y1: y0 + bh };
            if r.distance_to(self.x, self.y) > ROBOT_RADIUS * 4.0 {
                self.boxes.push(r);
            }
        }
    }

    pub fn blocked(&self, x: f64, y: f64) -> bool {
        let r = ROBOT_RADIUS;
        if x < r || y < r || x > self.width - r || y > self.height - r {
            return true;
        }
        self.boxes.iter().any(|b| b.distance_to(x, y) < r)
    }

    pub fn solid(&self, x: f64, y: f64) -> bool {
        x <= 0.0 || y <= 0.0 || x >= self.width || y >= self.height
            || self.boxes.iter().any(|b| b.contains(x, y))
    }

    /// Distance (cm) from the front of the robot to the first thing ahead,
    /// like the GoPiGo's ultrasonic sensor; SONAR_MAX if nothing is in range.
    pub fn sonar(&self) -> f64 {
        let (dx, dy) = (self.heading.cos(), self.heading.sin());
        let mut d = 0.0;
        while d < SONAR_MAX {
            let px = self.x + dx * (ROBOT_RADIUS + d);
            let py = self.y + dy * (ROBOT_RADIUS + d);
            if self.solid(px, py) {
                return d;
            }
            d += 1.0;
        }
        SONAR_MAX
    }

    pub fn command(&mut self, motion: Motion) {
        self.motion = motion;
    }

    pub fn set_speed(&mut self, speed: u32) {
        self.speed = speed.min(255);
    }

    /// Advance the body by dt seconds of the current motion.
    pub fn step(&mut self, dt: f64) {
        self.time += dt;
        let v = self.speed as f64 * CM_PER_S_PER_SPEED;
        let w = (self.speed as f64 * DEG_PER_S_PER_SPEED).to_radians();
        match self.motion {
            Motion::Stop => {}
            Motion::LeftRot => self.heading += w * dt,
            Motion::RightRot => self.heading -= w * dt,
            Motion::Fwd | Motion::Bwd => {
                let s = if self.motion == Motion::Fwd { v * dt } else { -v * dt };
                let nx = self.x + self.heading.cos() * s;
                let ny = self.y + self.heading.sin() * s;
                if self.blocked(nx, ny) {
                    self.bumps += 1;
                } else {
                    self.x = nx;
                    self.y = ny;
                    self.odometer += s.abs();
                }
            }
        }
        self.heading = self.heading.rem_euclid(2.0 * PI);
        let last = self.trail.last().copied();
        if last.map_or(true, |(lx, ly)| (lx - self.x).hypot(ly - self.y) > 4.0) {
            self.trail.push((self.x, self.y));
            if self.trail.len() > 400 {
                self.trail.remove(0);
            }
        }
    }
}
