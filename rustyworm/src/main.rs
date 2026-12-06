//! RustyWorm: the C. elegans connectome driving a simulated two-wheeled robot,
//! in a terminal. A Rust port of the GoPiGo connectome (Busbice et al.).

mod render;

use rustyworm::{brain, sim, world};
use sim::{Sim, Step, Stimulus};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use world::World;

const USAGE: &str = "\
RustyWorm - a C. elegans connectome drives a robot in a terminal room

usage: rustyworm [options]

  (no options)        watch it live in the terminal (80x24 or larger)
  --speed X           start at X times real time (default 2)
  --random-room       start in a room of random boxes
  --seed N            seed for random rooms (default: the clock)
  --headless SECONDS  no screen: simulate that long and print one line a pass
  --brain-trace N     no body: run N connectome ticks with a fixed stimulus
                      pattern and print the motor sums (for testing)
  -h, --help          this text

keys while it runs: q quit, space pause, + / - speed, r new random room,
d default room";

struct Options {
    speed: f64,
    random_room: bool,
    seed: u64,
    headless: Option<f64>,
    brain_trace: Option<u64>,
}

fn parse_args() -> Result<Options, String> {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mut o = Options { speed: 2.0, random_room: false, seed, headless: None, brain_trace: None };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{} needs a value", name));
        match a.as_str() {
            "-h" | "--help" => {
                println!("{}", USAGE);
                std::process::exit(0);
            }
            "--speed" => o.speed = value(&a)?.parse().map_err(|_| "bad --speed")?,
            "--random-room" => o.random_room = true,
            "--seed" => o.seed = value(&a)?.parse().map_err(|_| "bad --seed")?,
            "--headless" => o.headless = Some(value(&a)?.parse().map_err(|_| "bad --headless")?),
            "--brain-trace" => {
                o.brain_trace = Some(value(&a)?.parse().map_err(|_| "bad --brain-trace")?)
            }
            _ => return Err(format!("unknown option {}\n\n{}", a, USAGE)),
        }
    }
    if !(o.speed > 0.0) {
        return Err("--speed must be above 0".into());
    }
    Ok(o)
}

fn make_world(o: &Options) -> World {
    let mut w = World::new(
        render::ROOM_COLS as f64 * render::CELL_W,
        render::ROOM_ROWS as f64 * render::CELL_H,
        o.seed,
    );
    if o.random_room {
        w.random_room();
    }
    w
}

/// Stimulus pattern for --brain-trace: nose touch on ticks 3 and 4 of every 7.
fn trace_is_nose(tick: u64) -> bool {
    matches!(tick % 7, 3 | 4)
}

fn brain_trace(n: u64) {
    let mut b = brain::Brain::new();
    for t in 0..n {
        if trace_is_nose(t) {
            b.stimulate(&brain::NOSE_TOUCH);
        } else {
            b.stimulate(&brain::FOOD);
        }
        let (l, r) = b.tick();
        println!("{} {} {} {}", t, l, r, b.fired_count());
    }
}

fn headless(o: &Options, seconds: f64) {
    let mut s = Sim::new(make_world(o));
    while s.world.time < seconds {
        let time = s.world.time;
        let tick = s.think();
        let plan = tick.plan.clone();
        let (stimulus, sonar, left, right) = (tick.stimulus, tick.sonar, tick.left, tick.right);
        let line = format!(
            "t={:7.2} {} sonar {:3.0} L {:+5} R {:+5} fired {:3}",
            time,
            if stimulus == Stimulus::Nose { "NOSE" } else { "FOOD" },
            sonar,
            left,
            right,
            s.mind.brain.fired_count()
        );
        play(&mut s, &plan, &mut |_| true);
        println!(
            "{} -> {:10} at ({:5.1},{:5.1}) heading {:3.0}",
            line,
            s.world.motion.label(),
            s.world.x,
            s.world.y,
            s.world.heading.to_degrees()
        );
    }
    println!(
        "done: {:.1} s, {} ticks (food {}, nose {}), moved {:.2} m, {} bumps",
        s.world.time,
        s.mind.brain.ticks,
        s.mind.food_ticks,
        s.mind.nose_ticks,
        s.world.odometer / 100.0,
        s.world.bumps
    );
}

/// Play out a wheel plan over simulated time. `frame` is called after every
/// small time step; it returns false to stop early.
fn play(s: &mut Sim, plan: &[Step], frame: &mut dyn FnMut(&mut Sim) -> bool) -> bool {
    const DT: f64 = 0.05;
    for step in plan {
        match *step {
            Step::Speed(v) => s.world.set_speed(v),
            Step::Go(m) => s.world.command(m),
            Step::Wait(t) => {
                let mut left = t;
                while left > 1e-9 {
                    let dt = left.min(DT);
                    s.world.step(dt);
                    left -= dt;
                    if !frame(s) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Puts the terminal in raw mode and the alternate screen; undoes it on drop.
struct Terminal {
    saved: Option<String>,
}

impl Terminal {
    fn start() -> Terminal {
        let saved = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        let _ = Command::new("stty")
            .args(["-icanon", "-echo", "-isig", "min", "1"])
            .stdin(Stdio::inherit())
            .status();
        print!("\x1b[?1049h\x1b[?25l\x1b[2J");
        let _ = std::io::stdout().flush();
        Terminal { saved }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        print!("\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
        let mut cmd = Command::new("stty");
        match &self.saved {
            Some(s) => cmd.arg(s),
            None => cmd.arg("sane"),
        };
        let _ = cmd.stdin(Stdio::inherit()).status();
    }
}

fn live(o: &Options) {
    let term = Terminal::start();
    let (tx, rx) = mpsc::channel::<u8>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut b = [0u8; 1];
        while let Ok(1) = stdin.read(&mut b) {
            if tx.send(b[0]).is_err() {
                break;
            }
        }
    });

    let mut s = Sim::new(make_world(o));
    let mut view = render::View { sim_speed: o.speed, paused: false, message: String::new() };
    let mut quit = false;
    let mut out = std::io::stdout();
    // Wall-clock pacing: each simulated step waits dt / speed.
    let mut next_frame = Instant::now();
    // Redraw at most ~20 times a second, however fast the simulation runs.
    let mut last_draw: Option<Instant> = None;

    let handle_keys = |s: &mut Sim, view: &mut render::View| -> bool {
        while let Ok(k) = rx.try_recv() {
            match k {
                b'q' | b'Q' | 3 | 27 => return false,
                b' ' => view.paused = !view.paused,
                b'+' | b'=' => view.sim_speed = (view.sim_speed * 2.0).min(64.0),
                b'-' | b'_' => view.sim_speed = (view.sim_speed / 2.0).max(0.25),
                b'r' | b'R' => {
                    s.world.random_room();
                    s.world.trail.clear();
                }
                b'd' | b'D' => {
                    s.world.default_room();
                    s.world.trail.clear();
                }
                _ => {}
            }
        }
        true
    };

    while !quit {
        let plan = s.think().plan.clone();
        let mut frame = |s: &mut Sim| -> bool {
            loop {
                if !handle_keys(s, &mut view) {
                    return false;
                }
                if view.paused || last_draw.map_or(true, |t| t.elapsed() >= Duration::from_millis(50)) {
                    let _ = out.write_all(render::draw(s, &view).as_bytes());
                    let _ = out.flush();
                    last_draw = Some(Instant::now());
                }
                if !view.paused {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
                next_frame = Instant::now();
            }
            next_frame += Duration::from_secs_f64(0.05 / view.sim_speed);
            let now = Instant::now();
            if next_frame > now {
                std::thread::sleep(next_frame - now);
            } else if now - next_frame > Duration::from_millis(250) {
                next_frame = now; // fell behind (slow Pi): don't try to catch up
            }
            true
        };
        if !play(&mut s, &plan, &mut frame) {
            quit = true;
        }
    }
    drop(term);
    println!(
        "RustyWorm: {:.1} s simulated, {} connectome ticks, moved {:.2} m.",
        s.world.time,
        s.mind.brain.ticks,
        s.world.odometer / 100.0
    );
}

fn main() {
    let o = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(2);
        }
    };
    if let Some(n) = o.brain_trace {
        brain_trace(n);
    } else if let Some(t) = o.headless {
        headless(&o, t);
    } else if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        eprintln!("rustyworm: not a terminal; use --headless SECONDS for text output");
        std::process::exit(2);
    } else {
        live(&o);
    }
}
