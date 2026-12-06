//! Draws the room, the robot, its state and the firing neurons in an
//! 80x24 terminal. Only ASCII is drawn, so the layout holds in any locale
//! (box-drawing and arrow characters are double-width in some CJK setups).

use rustyworm::sim::{Sim, Step, Stimulus};
use rustyworm::world::World;
use std::f64::consts::PI;
use std::fmt::Write;

pub const COLS: usize = 80;
/// Room cells: 50 columns of 10 cm by 15 rows of 20 cm (a 5 m x 3 m room).
pub const ROOM_COLS: usize = 50;
pub const ROOM_ROWS: usize = 15;
pub const CELL_W: f64 = 10.0;
pub const CELL_H: f64 = 20.0;

const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const MAGENTA: &str = "\x1b[35m";
const CYAN: &str = "\x1b[36m";

/// One character cell with its colour.
#[derive(Clone)]
struct Cell {
    ch: char,
    color: &'static str,
}

struct Canvas {
    cells: Vec<Vec<Cell>>,
}

impl Canvas {
    fn new(rows: usize) -> Canvas {
        Canvas { cells: vec![vec![Cell { ch: ' ', color: "" }; COLS]; rows] }
    }

    fn put(&mut self, row: usize, col: usize, ch: char, color: &'static str) {
        if row < self.cells.len() && col < COLS {
            self.cells[row][col] = Cell { ch, color };
        }
    }

    fn text(&mut self, row: usize, col: usize, s: &str, color: &'static str) {
        for (i, ch) in s.chars().enumerate() {
            self.put(row, col + i, ch, color);
        }
    }

    fn finish(&self) -> String {
        let mut out = String::from("\x1b[H");
        for (r, line) in self.cells.iter().enumerate() {
            let mut color = "";
            for c in line {
                if c.color != color {
                    out.push_str(RESET);
                    out.push_str(c.color);
                    color = c.color;
                }
                out.push(c.ch);
            }
            out.push_str(RESET);
            if r + 1 < self.cells.len() {
                out.push_str("\r\n");
            }
        }
        out
    }
}

fn cell_of(world: &World, x: f64, y: f64) -> (i64, i64) {
    let col = (x / CELL_W).floor() as i64;
    let row = ((world.height - y) / CELL_H).floor() as i64;
    (col, row)
}

/// Direction of the robot's nose: octant offset and glyph.
fn nose(heading: f64) -> (i64, i64, char) {
    let oct = ((heading / (PI / 4.0)).round() as i64).rem_euclid(8);
    match oct {
        0 => (1, 0, '>'),
        1 => (1, -1, '/'),
        2 => (0, -1, '^'),
        3 => (-1, -1, '\\'),
        4 => (-1, 0, '<'),
        5 => (-1, 1, '/'),
        6 => (0, 1, 'v'),
        _ => (1, 1, '\\'),
    }
}

fn bar(value: i32, width: usize) -> String {
    let n = ((value.unsigned_abs() as usize) * width / 150).min(width);
    let fill = if value < 0 { '-' } else { '+' };
    let mut s: String = std::iter::repeat(fill).take(n).collect();
    s.extend(std::iter::repeat(' ').take(width - n));
    s
}

pub struct View {
    pub sim_speed: f64,
    pub paused: bool,
    pub message: String,
}

pub fn draw(sim: &Sim, view: &View) -> String {
    let world = &sim.world;
    let brain = &sim.mind.brain;
    let mut cv = Canvas::new(24);

    // Title.
    let title = format!(
        " RustyWorm - a C. elegans brain drives a robot   t={:6.1}s  x{}{}",
        world.time,
        view.sim_speed,
        if view.paused { "  PAUSED" } else { "" }
    );
    cv.text(0, 0, &title, BOLD);

    // Room frame and contents.
    let (top, left) = (1usize, 0usize);
    for c in 0..ROOM_COLS + 2 {
        cv.put(top, left + c, '-', DIM);
        cv.put(top + ROOM_ROWS + 1, left + c, '-', DIM);
    }
    for r in 0..ROOM_ROWS + 2 {
        let ch = if r == 0 || r == ROOM_ROWS + 1 { '+' } else { '|' };
        cv.put(top + r, left, ch, DIM);
        cv.put(top + r, left + ROOM_COLS + 1, ch, DIM);
    }
    let inside = |col: i64, row: i64| -> Option<(usize, usize)> {
        if col >= 0 && row >= 0 && (col as usize) < ROOM_COLS && (row as usize) < ROOM_ROWS {
            Some((top + 1 + row as usize, left + 1 + col as usize))
        } else {
            None
        }
    };
    for row in 0..ROOM_ROWS {
        for col in 0..ROOM_COLS {
            let x0 = col as f64 * CELL_W;
            let y1 = world.height - row as f64 * CELL_H;
            let y0 = y1 - CELL_H;
            let filled = world.boxes.iter().any(|b| {
                b.x0 < x0 + CELL_W - 1.0 && b.x1 > x0 + 1.0 && b.y0 < y1 - 1.0 && b.y1 > y0 + 1.0
            });
            if filled {
                cv.put(top + 1 + row, left + 1 + col, '#', BLUE);
            }
        }
    }
    for &(x, y) in &world.trail {
        let (c, r) = cell_of(world, x, y);
        if let Some((rr, cc)) = inside(c, r) {
            cv.put(rr, cc, '.', DIM);
        }
    }
    // Sonar beam.
    let sonar = world.sonar();
    let reach = sonar.min(120.0);
    let mut d = 12.0;
    while d < reach + 10.0 {
        let px = world.x + world.heading.cos() * d;
        let py = world.y + world.heading.sin() * d;
        let (c, r) = cell_of(world, px, py);
        if let Some((rr, cc)) = inside(c, r) {
            let color = if sonar < rustyworm::sim::NOSE_DISTANCE { RED } else { CYAN };
            if cv.cells[rr][cc].ch != '#' {
                cv.put(rr, cc, ':', color);
            }
        }
        d += 5.0;
    }
    let (c, r) = cell_of(world, world.x, world.y);
    let (dc, dr, glyph) = nose(world.heading);
    if let Some((rr, cc)) = inside(c, r) {
        cv.put(rr, cc, 'O', BOLD);
    }
    if let Some((rr, cc)) = inside(c + dc, r + dr) {
        cv.put(rr, cc, glyph, YELLOW);
    }

    // Side panel.
    let px = ROOM_COLS + 4;
    let mut panel: Vec<(String, &'static str)> = Vec::new();
    let mut line = |_: &mut Canvas, s: &str, color: &'static str| panel.push((s.to_string(), color));
    match sim.mind.last.as_ref() {
        Some(t) => {
            let (label, color) = match t.stimulus {
                Stimulus::Food => ("FOOD smell", GREEN),
                Stimulus::Nose => ("NOSE TOUCH", RED),
            };
            line(&mut cv, &format!("sense  {}", label), color);
            line(&mut cv, &format!("sonar  {:3.0} cm", t.sonar), "");
            line(&mut cv, "", "");
            line(&mut cv, &format!("left   {:+5}", t.left), "");
            line(&mut cv, &format!(" [{}]", bar(t.left, 18)), if t.left < 0 { MAGENTA } else { GREEN });
            line(&mut cv, &format!("right  {:+5}", t.right), "");
            line(&mut cv, &format!(" [{}]", bar(t.right, 18)), if t.right < 0 { MAGENTA } else { GREEN });
            line(&mut cv, "", "");
            let moves: Vec<&str> = t
                .plan
                .iter()
                .filter_map(|s| if let Step::Go(m) = s { Some(m.label()) } else { None })
                .collect();
            line(&mut cv, &format!("wheels {}", moves.join(", ")), YELLOW);
        }
        None => {
            line(&mut cv, "waking up...", "");
            for _ in 0..8 {
                line(&mut cv, "", "");
            }
        }
    }
    line(&mut cv, &format!("now    {} @ {}", world.motion.label(), world.speed), "");
    line(&mut cv, "", "");
    let neurons = brain.is_muscle.iter().filter(|m| !**m).count();
    line(&mut cv, &format!("fired  {:3} / {} cells", brain.fired_count(), neurons), "");
    line(&mut cv, &format!("ticks  {}", brain.ticks), DIM);
    line(&mut cv, &format!("food {} / nose {}", sim.mind.food_ticks, sim.mind.nose_ticks), DIM);
    line(&mut cv, &format!("moved {:.1} m, bumps {}", world.odometer / 100.0, world.bumps), DIM);
    for (i, (s, color)) in panel.iter().enumerate() {
        cv.text(2 + i, px, s, color);
    }

    // Neuron map: every non-muscle cell, in connectome order.
    let map_top = top + ROOM_ROWS + 2;
    cv.text(map_top, 0, " neurons:  * fired  + / - charging  . quiet", DIM);
    let width = COLS - 2;
    let mut k = 0;
    for i in 0..brain.len() {
        if brain.is_muscle[i] {
            continue;
        }
        let (r, c) = (map_top + 1 + k / width, 1 + k % width);
        let v = brain.value(i);
        if brain.fired[i] {
            cv.put(r, c, '*', YELLOW);
        } else if v.abs() > brain.threshold / 2 {
            cv.put(r, c, if v > 0 { '+' } else { '-' }, if v > 0 { GREEN } else { MAGENTA });
        } else {
            cv.put(r, c, '.', DIM);
        }
        k += 1;
    }
    let fired: Vec<&str> = (0..brain.len())
        .filter(|&i| brain.fired[i])
        .map(|i| brain.names[i].as_str())
        .collect();
    let mut bottom = String::new();
    if !view.message.is_empty() {
        bottom.push_str(&view.message);
    } else {
        let _ = write!(bottom, " q quit  space pause  +/- speed  r new room  d default room | ");
        bottom.push_str(&fired.join(" "));
    }
    bottom.truncate(COLS - 1);
    cv.text(23, 0, &bottom, DIM);
    cv.finish()
}
