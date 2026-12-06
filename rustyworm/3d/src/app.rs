//! The app: the map being built, the robot run on it, the cameras and the
//! panels, driven by events from a front-end (the Pi's window or the web
//! page), which shows the frames it draws.

use crate::camera::{CamMode, Follow, Orbit, FOV_DEG, FOV_STEP_DEG, MAX_FOV_DEG, MIN_FOV_DEG};
use crate::dialog::{self, skipped_note, Act, Dialog, OpenItem, Pending};
use crate::edit::{Brush, Editor, Outcome, Tool};
use crate::world3d::ROBOT_VIEWS;
use crate::font::{darken, fill, outline, text, text_width, CHAR_H, CHAR_W};
use crate::map::{Map, SmellMode, Start, BLOCK_CM, DEFAULT_FLOOR, DEFAULT_SIZE, LAYERS, PALETTE_LEN};
use crate::mapfile::{clean_name, from_text, to_text, valid_name};
use crate::math::{v3, V3};
use crate::pick::{pick, place_cell, plane_cell, Hit};
use crate::platform::Platform;
use crate::render::{Cam, Frame, Quad};
use crate::run::Run;
use crate::samples::{sample, sample_text, SAMPLE_NAMES};
use crate::scene::{build, Ghost, SceneInput};
use crate::ui::{layout, Layout, Rect, BAR_H, BLACK, GOLD, GREY, HEIGHT_LABEL, HINT_H, TOOL_LABELS, TOP_H, WHITE};
use rustyworm::sim::{Smell, Stimulus};
use std::f64::consts::FRAC_PI_4;

/// The picture sizes and how much each is scaled up on screen.
pub const PRESETS: [(usize, usize, usize); 6] = [(320, 200, 2), (480, 300, 2), (640, 400, 1), (800, 500, 1), (960, 600, 1), (1280, 800, 1)];
/// The most real time one update counts (s).
pub const MAX_DT: f64 = 0.25;
/// The least real time between two frames in watch mode (s).
pub const FRAME_SECS: f64 = 1.0 / 30.0;
/// Real time from the first unsaved change to the autosave (s).
pub const AUTOSAVE_SECS: f64 = 30.0;
/// How long a message stays on screen (s).
pub const MESSAGE_SECS: f64 = 3.0;
/// How far the mouse may move between press and release and still click.
pub const DRAG_PX: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Build,
    Watch,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    Tab,
    Enter,
    Esc,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    F1,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
}

/// The mouse buttons held down while the mouse moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Held {
    pub left: bool,
    pub middle: bool,
    pub right: bool,
}

impl Held {
    pub const NONE: Held = Held { left: false, middle: false, right: false };

    /// Only `button` held.
    pub fn only(button: Button) -> Held {
        let mut h = Held::NONE;
        match button {
            Button::Left => h.left = true,
            Button::Middle => h.middle = true,
            Button::Right => h.right = true,
        }
        h
    }

    pub fn has(self, button: Button) -> bool {
        match button {
            Button::Left => self.left,
            Button::Middle => self.middle,
            Button::Right => self.right,
        }
    }
}

/// Something the person did. Positions are render pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `held`: the buttons down during the move.
    Move { x: i32, y: i32, held: Held },
    Down { button: Button, x: i32, y: i32, mods: Mods },
    Up { button: Button, x: i32, y: i32, mods: Mods },
    /// Positive steps are the wheel turned away from the person.
    Wheel { steps: i32, x: i32, y: i32, mods: Mods },
    Key { key: Key, mods: Mods },
    /// The text of a file the person chose to import.
    Import(String),
    /// The window is being closed.
    Close,
}

pub struct Options {
    /// Index into PRESETS.
    pub preset: Option<usize>,
    pub watch: bool,
    pub map: Option<Map>,
    /// The saved name the map came from.
    pub map_file: Option<String>,
    pub default_preset: usize,
}

/// A mouse gesture in progress, from press to release.
#[derive(Clone, Copy, Debug)]
enum Drag {
    None,
    /// Left with the block tool: fill from `a` to `b` on `layer`.
    Place { layer: usize, a: (usize, usize), b: (usize, usize) },
    /// Shift+left: clear from `a` to `b` on the layers from `from_layer` up,
    /// following the mouse on the plane at height `plane`.
    Erase { from_layer: usize, plane: f32, a: (usize, usize), b: (usize, usize) },
    /// Left with the food tool, on that ground cell.
    Food { x: usize, z: usize },
    /// Left with the start tool: pressed on `a`, now over `b`.
    Start { a: (usize, usize), b: (usize, usize) },
    /// Right: erase what was under the press, or turn once it moves.
    Right { press: (i32, i32), last: (i32, i32), turning: bool, hit: Option<Hit> },
    /// Middle or shift+right: slide the orbit.
    Pan { button: Button, last: (i32, i32) },
}

impl Drag {
    fn button(&self) -> Option<Button> {
        match self {
            Drag::None => None,
            Drag::Place { .. } | Drag::Erase { .. } | Drag::Food { .. } | Drag::Start { .. } => Some(Button::Left),
            Drag::Right { .. } => Some(Button::Right),
            Drag::Pan { button, .. } => Some(*button),
        }
    }
}

const GREEN: [u8; 3] = [96, 220, 112];
const RED: [u8; 3] = [236, 92, 80];
const TOOLS: [Tool; 3] = [Tool::Block, Tool::Food, Tool::Start];
const MIN_SPEED: f64 = 0.25;
const MAX_SPEED: f64 = 64.0;
const MAX_HEIGHT: u8 = 8;
/// Orbit turn per pixel of right-drag (rad).
const TURN_PER_PX: f32 = 0.01;
/// Orbit slide per pixel of middle-drag, per block of camera distance.
const PAN_PER_PX: f32 = 0.05 / 10.0;
const LINE_H: i32 = CHAR_H + 1;
/// A muscle sum this big fills its bar in the panel.
const BAR_FULL: f32 = 250.0;
const BUILD_HINTS: [&str; 2] = ["L place  R erase  R-drag turn", "L place  R erase"];
const WATCH_HINTS: [&str; 2] = ["Space pause  +/- speed  R reset  C camera  S smell  Tab build", "Spc pause  +/- speed  R reset  Tab build"];

pub struct App {
    platform: Box<dyn Platform>,
    editor: Editor,
    run: Run,
    mode: Mode,
    paused: bool,
    speed: f64,
    brush: Brush,
    orbit: Orbit,
    follow: Follow,
    cam_mode: CamMode,
    beam: bool,
    /// The camera's view angle in degrees: `,` narrows it, `.` widens it.
    fov: f32,
    drag: Drag,
    ghost: Ghost,
    /// Where the mouse was last seen.
    mouse: Option<(i32, i32)>,
    message: String,
    message_left: f64,
    /// Real time since the last watch-mode frame.
    frame_clock: f64,
    /// The run moved since the last watch-mode frame.
    moved: bool,
    preset: usize,
    frame: Frame,
    quads: Vec<Quad>,
    wants: bool,
    quit: bool,
    dialog: Dialog,
    /// The saved name the map was opened from or last saved under.
    file_name: Option<String>,
    /// Real time since the first change the autosave does not have yet.
    unkept: Option<f64>,
}

/// A follow camera already behind the robot.
fn follow_robot(run: &Run) -> Follow {
    let b = &run.body;
    Follow::new((b.x / BLOCK_CM) as f32, (b.z / BLOCK_CM) as f32, b.heading as f32)
}

/// The ground cell under the cell a block would go in, or else where the
/// ray meets the floor.
fn ground_cell(map: &Map, eye: V3, dir: V3) -> Option<(usize, usize)> {
    match pick(map, eye, dir).and_then(|h| place_cell(map, h)) {
        Some((x, _, z)) => Some((x, z)),
        None => plane_cell(map, eye, dir, 0.0),
    }
}

/// The start's direction after a press on `a` and a release on `b`:
/// towards `b` in 45° steps; one step round when clicking the start itself.
fn start_dir(s: Start, a: (usize, usize), b: (usize, usize)) -> u8 {
    if a != b {
        let angle = (a.1 as f64 - b.1 as f64).atan2(b.0 as f64 - a.0 as f64);
        (angle / FRAC_PI_4).round().rem_euclid(8.0) as u8
    } else if (s.x, s.z) == a {
        (s.dir + 1) % 8
    } else {
        s.dir
    }
}

/// The blocks (and, from layer 0, the food) that erasing the rectangle
/// from `from_layer` up removes.
fn erase_cells(m: &Map, a: (usize, usize), b: (usize, usize), from_layer: usize) -> Vec<(usize, usize, usize)> {
    let mut cells = Vec::new();
    for z in a.1.min(b.1)..=a.1.max(b.1) {
        for x in a.0.min(b.0)..=a.0.max(b.0) {
            cells.extend((from_layer..LAYERS).filter(|&l| m.block(x, l, z).is_some()).map(|l| (x, l, z)));
            if from_layer == 0 && m.has_food(x, z) {
                cells.push((x, 0, z));
            }
        }
    }
    cells
}

/// `s` cut to at most `n` characters, ending in ".." when cut.
fn shorten(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else if n <= 2 {
        s.chars().take(n).collect()
    } else {
        s.chars().take(n - 2).chain("..".chars()).collect()
    }
}

/// What the settings file remembers between runs.
#[derive(Default)]
struct Kept {
    /// Index into PRESETS.
    preset: Option<usize>,
    file: Option<String>,
    dirty: bool,
    /// The view angle, in degrees.
    fov: Option<f32>,
    /// The robot's sonar view angle, in degrees.
    robot_view: Option<f64>,
}

/// Read the settings text (`preset N`, `file NAME` or `file -`, `dirty
/// 0|1`, `fov DEGREES`, `robot_view DEGREES`); lines that make no sense are passed over.
fn read_kept(text: &str) -> Kept {
    let mut k = Kept::default();
    for line in text.lines() {
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["preset", n] => k.preset = n.parse::<usize>().ok().filter(|n| (1..=PRESETS.len()).contains(n)).map(|n| n - 1),
            ["file", "-"] => k.file = None,
            ["file", n] => k.file = valid_name(n).then(|| n.to_string()),
            ["dirty", d] => k.dirty = d == "1",
            ["robot_view", v] => k.robot_view = v.parse::<f64>().ok().filter(|v| ROBOT_VIEWS.contains(v)),
            ["fov", f] => k.fov = f.parse::<f32>().ok().filter(|f| (MIN_FOV_DEG..=MAX_FOV_DEG).contains(f)),
            _ => {}
        }
    }
    k
}

/// The first of `base`, `base-2`, `base-3`, … that is not taken.
fn free_name(base: &str, taken: &[String]) -> String {
    (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base}-{i}") }).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// Before a map named on the command line is opened, keep the autosave's
/// unsaved work as a saved map. Returns the message, and whether it was
/// kept (only then may the autosave be written over).
fn keep_unsaved(platform: &mut dyn Platform) -> Option<(String, bool)> {
    let text = platform.read_autosave()?;
    from_text(&text).ok()?;
    let name = free_name("recovered", &platform.list_maps());
    Some(match platform.write_map(&name, &text) {
        Ok(()) => (format!("unsaved work from last time kept as {name}"), true),
        Err(e) => (format!("can't keep unsaved work from last time: {e}"), false),
    })
}

fn speed_text(s: f64) -> String {
    if s.fract() == 0.0 {
        format!("{s:.0}")
    } else {
        format!("{s}")
    }
}

impl App {
    /// Start with the map given (keeping any unsaved work from last time as
    /// a saved map first), else last time's map, else `classic`.
    pub fn new(mut platform: Box<dyn Platform>, opts: Options) -> App {
        let kept = platform.read_settings().map(|s| read_kept(&s)).unwrap_or_default();
        let preset = opts.preset.or(kept.preset).unwrap_or(opts.default_preset).min(PRESETS.len() - 1);
        let mut note = None;
        let (map, file_name, dirty) = match opts.map {
            Some(map) => {
                if kept.dirty {
                    note = keep_unsaved(platform.as_mut());
                }
                (map, opts.map_file, false)
            }
            None => match platform.read_autosave().and_then(|t| from_text(&t).ok()) {
                Some(l) => (l.map, kept.file, kept.dirty),
                None => (sample("classic").unwrap_or_else(|| Map::new("untitled", DEFAULT_SIZE, DEFAULT_SIZE)), None, false),
            },
        };
        let (w, h, _) = PRESETS[preset];
        platform.set_title(&format!("RustyWorm 3D - {}", map.name));
        let mut run = Run::new(&map);
        run.body.view_deg = kept.robot_view.unwrap_or(0.0);
        let mut app = App {
            frame: Frame::new(w, h, platform.format()),
            orbit: Orbit::framing(map.width, map.depth),
            follow: follow_robot(&run),
            editor: Editor::new(map),
            platform,
            run,
            mode: if opts.watch { Mode::Watch } else { Mode::Build },
            paused: false,
            speed: 2.0,
            brush: Brush { tool: Tool::Block, colour: 0, height: 1 },
            cam_mode: CamMode::Orbit,
            beam: true,
            fov: kept.fov.unwrap_or(FOV_DEG),
            drag: Drag::None,
            ghost: Ghost::None,
            mouse: None,
            message: String::new(),
            message_left: 0.0,
            frame_clock: 0.0,
            moved: false,
            preset,
            quads: Vec::new(),
            wants: true,
            quit: false,
            dialog: Dialog::None,
            file_name,
            unkept: None,
        };
        app.editor.dirty = dirty;
        if let Some((text, kept)) = note {
            if kept {
                app.keep();
            }
            app.say(&text);
        }
        app
    }

    pub fn event(&mut self, ev: Event) {
        let (orbit, cam_mode) = (self.orbit, self.cam_mode);
        let is_move = matches!(ev, Event::Move { .. });
        match ev {
            Event::Import(text) => self.import_text(text),
            Event::Close => self.ask_quit(true),
            ev if self.dialog != Dialog::None => self.dialog_event(ev),
            Event::Move { x, y, held } => self.mouse_move(x, y, held),
            Event::Down { button, x, y, mods } => self.mouse_down(button, x, y, mods),
            Event::Up { button, x, y, .. } => self.mouse_up(button, x, y),
            Event::Wheel { steps, x, y, .. } => self.wheel(steps, x, y),
            Event::Key { key, mods } => self.key(key, mods),
        }
        let ghost_changed = self.refresh_ghost();
        if !is_move || ghost_changed || self.orbit != orbit || self.cam_mode != cam_mode {
            self.wants = true;
        }
    }

    pub fn update(&mut self, real_dt: f64) {
        let real = if real_dt.is_finite() && real_dt > 0.0 { real_dt } else { 0.0 };
        let dt = real.min(MAX_DT);
        if !self.message.is_empty() {
            self.message_left -= dt;
            if self.message_left <= 0.0 {
                self.message.clear();
                self.wants = true;
            }
        }
        if let Some(t) = self.unkept.as_mut() {
            *t += real;
            if *t >= AUTOSAVE_SECS {
                self.keep();
            }
        }
        if self.mode != Mode::Watch || self.paused || self.dialog != Dialog::None {
            return;
        }
        let before = (self.run.time, self.run.thoughts);
        self.run.advance(&self.editor.map, dt * self.speed);
        if (self.run.time, self.run.thoughts) != before {
            self.moved = true;
            if matches!(self.drag, Drag::None) {
                self.refresh_ghost();
            }
        }
        if self.cam_mode == CamMode::Follow {
            let b = &self.run.body;
            self.follow.update((b.x / BLOCK_CM) as f32, (b.z / BLOCK_CM) as f32, b.heading as f32, dt as f32);
        }
        self.frame_clock += dt;
        if self.frame_clock >= FRAME_SECS {
            self.frame_clock = (self.frame_clock - FRAME_SECS).min(FRAME_SECS / 2.0);
            if self.moved {
                self.moved = false;
                self.wants = true;
            }
        }
    }

    pub fn wants_frame(&self) -> bool {
        self.wants
    }

    pub fn draw(&mut self) -> &Frame {
        self.wants = false;
        let cam = self.cam();
        self.quads.clear();
        let map = &self.editor.map;
        let beam = if self.beam { self.run.body.beam(map) } else { Vec::new() };
        let input = SceneInput { map, eaten: &self.run.eaten, body: Some(&self.run.body), beam, show_start: true, ghost: &self.ghost };
        build(&input, &mut self.quads);
        self.frame.render(&self.quads, &cam, self.platform.threads());
        self.draw_overlay();
        if let Some(v) = self.dialog.view(&self.editor.map.palette, self.platform.can_quit()) {
            let p = dialog::place(&v, self.frame.w as i32, self.frame.h as i32);
            dialog::draw(&mut self.frame, &v, &p);
        }
        &self.frame
    }

    pub fn preset(&self) -> (usize, usize, usize) {
        PRESETS[self.preset]
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    pub fn brush(&self) -> Brush {
        self.brush
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// The message on screen, "" when there is none.
    pub fn status(&self) -> &str {
        &self.message
    }

    /// The preview of what releasing the mouse button would do.
    pub fn ghost(&self) -> &Ghost {
        &self.ghost
    }

    pub fn quit(&self) -> bool {
        self.quit
    }

    pub fn dialog(&self) -> &Dialog {
        &self.dialog
    }

    /// Called once before the program ends: keeps the map, unsaved
    /// changes and all, for next time.
    pub fn shutdown(&mut self) {
        self.keep();
    }

    /// Where a point (in blocks) shows in the picture, with the current
    /// camera; None if it is behind the camera.
    pub fn cell_to_screen(&self, x: f32, y: f32, z: f32) -> Option<(i32, i32)> {
        let (sx, sy) = self.cam().project(v3(x, y, z))?;
        (sx.is_finite() && sy.is_finite()).then(|| (sx.floor() as i32, sy.floor() as i32))
    }

    /// The camera in use, looking at the middle of the view (between the
    /// bars and beside the panel). The orbit's fog starts at its target and
    /// ends a map's diagonal (plus 10) beyond, so the map stays clear however
    /// far out it is framed; the follow camera keeps the spike's fog.
    fn cam(&self) -> Cam {
        let (w, h, _) = PRESETS[self.preset];
        let v = self.current_layout().view;
        let (cx, cy) = (v.x as f32 + v.w as f32 * 0.5, v.y as f32 + v.h as f32 * 0.5);
        match self.cam_mode {
            CamMode::Orbit => {
                let m = &self.editor.map;
                let diag = (m.width as f32).hypot(m.depth as f32);
                Cam::look(self.orbit.eye(), self.orbit.target, self.fov, w, h).centred(cx, cy).fog(self.orbit.dist, diag + 10.0)
            }
            CamMode::Follow => Cam::look(self.follow.eye, self.follow.target, self.fov, w, h).centred(cx, cy),
        }
    }

    /// The camera's eye and the ray through the middle of pixel (x, y).
    fn ray_at(&self, x: i32, y: i32) -> (V3, V3) {
        let c = self.cam();
        (c.eye(), c.ray(x as f32 + 0.5, y as f32 + 0.5))
    }

    fn current_layout(&self) -> Layout {
        let (w, h, _) = PRESETS[self.preset];
        layout(w as i32, h as i32, self.mode)
    }

    fn say(&mut self, text: &str) {
        self.message = text.to_string();
        self.message_left = MESSAGE_SECS;
    }

    fn mouse_down(&mut self, button: Button, x: i32, y: i32, mods: Mods) {
        self.mouse = Some((x, y));
        self.drag = Drag::None;
        let lay = self.current_layout();
        if button == Button::Left && self.bar_click(&lay, x, y) {
            return;
        }
        if !lay.view.contains(x, y) {
            return;
        }
        let (eye, dir) = self.ray_at(x, y);
        let map = &self.editor.map;
        self.drag = match (button, mods.shift) {
            (Button::Left, false) => {
                let Some((cx, l, cz)) = pick(map, eye, dir).and_then(|h| place_cell(map, h)) else { return };
                match self.brush.tool {
                    Tool::Block => Drag::Place { layer: l, a: (cx, cz), b: (cx, cz) },
                    Tool::Food => Drag::Food { x: cx, z: cz },
                    Tool::Start => Drag::Start { a: (cx, cz), b: (cx, cz) },
                }
            }
            (Button::Left, true) => match pick(map, eye, dir) {
                Some(Hit::Floor { x, z }) => Drag::Erase { from_layer: 0, plane: 0.0, a: (x, z), b: (x, z) },
                Some(Hit::Block { x, layer, z, .. }) => Drag::Erase { from_layer: layer, plane: layer as f32 + 1.0, a: (x, z), b: (x, z) },
                None => Drag::None,
            },
            (Button::Right, false) => Drag::Right { press: (x, y), last: (x, y), turning: false, hit: pick(map, eye, dir) },
            (Button::Right, true) | (Button::Middle, _) => Drag::Pan { button, last: (x, y) },
        };
    }

    /// A left press on the palette bar; false if it missed every button.
    fn bar_click(&mut self, lay: &Layout, x: i32, y: i32) -> bool {
        if let Some(i) = lay.swatches.iter().position(|r| r.contains(x, y)) {
            self.brush.colour = i as u8;
            self.brush.tool = Tool::Block;
        } else if let Some(i) = lay.tools.iter().position(|r| r.contains(x, y)) {
            self.brush.tool = TOOLS[i];
        } else if lay.height_down.contains(x, y) {
            self.brush.height = self.brush.height.saturating_sub(1).max(1);
        } else if lay.height_up.contains(x, y) {
            self.brush.height = (self.brush.height + 1).min(MAX_HEIGHT);
        } else {
            return false;
        }
        true
    }

    fn mouse_move(&mut self, x: i32, y: i32, held: Held) {
        // A drag whose button is up lost its release (the window lost focus
        // mid-drag, say): it ends without doing anything.
        if self.drag.button().is_some_and(|b| !held.has(b)) {
            self.drag = Drag::None;
        }
        self.mouse = Some((x, y));
        if matches!(self.drag, Drag::None) {
            return;
        }
        let (eye, dir) = self.ray_at(x, y);
        let map = &self.editor.map;
        match &mut self.drag {
            Drag::Place { layer, b, .. } => {
                if let Some(c) = plane_cell(map, eye, dir, *layer as f32) {
                    *b = c;
                }
            }
            Drag::Erase { plane, b, .. } => {
                if let Some(c) = plane_cell(map, eye, dir, *plane) {
                    *b = c;
                }
            }
            Drag::Start { b, .. } => {
                if let Some(c) = ground_cell(map, eye, dir) {
                    *b = c;
                }
            }
            Drag::Right { press, last, turning, .. } => {
                *turning |= (x - press.0).abs() > DRAG_PX || (y - press.1).abs() > DRAG_PX;
                if *turning {
                    self.orbit.turn((x - last.0) as f32 * TURN_PER_PX, (y - last.1) as f32 * TURN_PER_PX);
                    *last = (x, y);
                    self.cam_mode = CamMode::Orbit;
                }
            }
            Drag::Pan { last, .. } => {
                let k = PAN_PER_PX * self.orbit.dist;
                self.orbit.pan(-(x - last.0) as f32 * k, (y - last.1) as f32 * k);
                *last = (x, y);
                self.cam_mode = CamMode::Orbit;
            }
            Drag::Food { .. } | Drag::None => {}
        }
    }

    fn mouse_up(&mut self, button: Button, x: i32, y: i32) {
        if self.drag.button() != Some(button) {
            return;
        }
        self.mouse_move(x, y, Held::only(button));
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        let start_before = self.editor.map.start;
        let body = &self.run.body;
        let robot = |cx: usize, cz: usize| body.overlaps_cell(cx, cz);
        let out = match drag {
            Drag::Place { layer, a, b } => self.editor.place_blocks(a, b, layer, self.brush.colour, self.brush.height, &robot),
            Drag::Erase { from_layer, a, b, .. } => self.editor.erase_blocks(a, b, from_layer),
            Drag::Food { x, z } => self.editor.place_food(x, z),
            Drag::Start { a, b } => {
                let dir = start_dir(self.editor.map.start, a, b);
                self.editor.set_start(a.0, a.1, dir)
            }
            Drag::Right { turning: false, hit: Some(hit), .. } => self.editor.erase_at(hit),
            _ => return,
        };
        if let Drag::Food { x, z } = drag {
            if out.changed > 0 {
                // New food where some was eaten before is new food.
                self.run.eaten.remove(&(x, z));
            }
        }
        self.after_edit(out, start_before);
    }

    fn wheel(&mut self, steps: i32, x: i32, y: i32) {
        let lay = self.current_layout();
        let (first, last) = (lay.swatches[0], lay.swatches[PALETTE_LEN - 1]);
        let row = Rect { w: last.x + last.w - first.x, ..first };
        if row.contains(x, y) {
            self.brush.colour = (self.brush.colour as i32 - steps).rem_euclid(PALETTE_LEN as i32) as u8;
        } else if lay.view.contains(x, y) {
            self.orbit.zoom(steps as f32);
            self.cam_mode = CamMode::Orbit;
        }
    }

    fn key(&mut self, key: Key, mods: Mods) {
        match key {
            Key::Tab => {
                self.drag = Drag::None;
                self.mode = if self.mode == Mode::Build { Mode::Watch } else { Mode::Build };
                self.frame_clock = 0.0;
            }
            Key::Esc => self.drag = Drag::None,
            Key::Left | Key::Right | Key::Up | Key::Down => {
                let (dx, dy) = match key {
                    Key::Left => (-1.0, 0.0),
                    Key::Right => (1.0, 0.0),
                    Key::Up => (0.0, 1.0),
                    _ => (0.0, -1.0),
                };
                if mods.shift {
                    self.orbit.pan(dx, dy);
                } else {
                    self.orbit.turn(10f32.to_radians() * dx, 5f32.to_radians() * dy);
                }
                self.cam_mode = CamMode::Orbit;
            }
            Key::PageUp | Key::PageDown => {
                self.orbit.zoom(if key == Key::PageUp { 1.0 } else { -1.0 });
                self.cam_mode = CamMode::Orbit;
            }
            Key::Home => {
                self.orbit = Orbit::framing(self.editor.map.width, self.editor.map.depth);
                self.cam_mode = CamMode::Orbit;
            }
            Key::Char(c) => self.char_key(c, mods),
            Key::F1 => self.open_dialog(Dialog::Help),
            Key::Enter | Key::Backspace | Key::Delete => {}
        }
    }

    fn char_key(&mut self, c: char, mods: Mods) {
        let c = c.to_ascii_lowercase();
        if mods.ctrl {
            match c {
                'z' | 'y' => self.undo_redo(c == 'y' || mods.shift),
                's' => self.save(mods.shift, None),
                'o' => self.show_open(),
                'e' => {
                    let name = self.file_name.clone().unwrap_or_else(|| clean_name(&self.editor.map.name));
                    let text = self.platform.export(&name, &to_text(&self.editor.map));
                    self.say(&text);
                }
                'i' => {
                    let text = self.platform.import();
                    self.say(&text);
                }
                _ => {}
            }
            return;
        }
        match c {
            '1'..='6' => self.set_preset(c as usize - '1' as usize),
            '[' => self.brush.colour = (self.brush.colour + PALETTE_LEN as u8 - 1) % PALETTE_LEN as u8,
            ']' => self.brush.colour = (self.brush.colour + 1) % PALETTE_LEN as u8,
            's' => {
                let start = self.editor.map.start;
                let out = self.editor.toggle_smell();
                self.after_edit(out, start);
            }
            'c' => {
                self.cam_mode = match self.cam_mode {
                    CamMode::Orbit => {
                        self.follow = follow_robot(&self.run);
                        CamMode::Follow
                    }
                    CamMode::Follow => CamMode::Orbit,
                };
                self.say(if self.cam_mode == CamMode::Follow { "camera: follow" } else { "camera: orbit" });
            }
            'b' => {
                self.beam = !self.beam;
                self.say(if self.beam { "sonar beam on" } else { "sonar beam off" });
            }
            ',' | '<' | '.' | '>' => {
                let step = if matches!(c, '.' | '>') { FOV_STEP_DEG } else { -FOV_STEP_DEG };
                self.fov = (self.fov + step).clamp(MIN_FOV_DEG, MAX_FOV_DEG);
                self.say(&format!("view angle {}", self.fov));
            }
            'v' => {
                let now = ROBOT_VIEWS.iter().position(|&v| v == self.run.body.view_deg);
                let view = ROBOT_VIEWS[now.map_or(0, |i| (i + 1) % ROBOT_VIEWS.len())];
                self.run.body.view_deg = view;
                self.say(&format!("robot view {view}"));
            }
            ' ' if self.mode == Mode::Watch => self.paused = !self.paused,
            '+' | '=' => self.set_speed(self.speed * 2.0),
            '-' | '_' => self.set_speed(self.speed / 2.0),
            'r' => {
                self.reset_run();
                self.say("back to the start");
            }
            'h' => self.open_dialog(Dialog::Help),
            'm' => {
                let m = &self.editor.map;
                let d = Dialog::Settings { name: m.name.clone(), width: m.width, depth: m.depth, floor: m.floor, field: 0, new_map: false };
                self.open_dialog(d);
            }
            'q' => self.ask_quit(false),
            _ => {}
        }
    }

    fn set_preset(&mut self, i: usize) {
        if i >= PRESETS.len() || i == self.preset {
            return;
        }
        self.preset = i;
        let (w, h, _) = PRESETS[i];
        self.frame = Frame::new(w, h, self.platform.format());
        self.drag = Drag::None;
        self.mouse = None;
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(MIN_SPEED, MAX_SPEED);
        self.say(&format!("speed x{}", speed_text(self.speed)));
    }

    fn undo_redo(&mut self, redo: bool) {
        let start = self.editor.map.start;
        let body = &self.run.body;
        let robot = |x: usize, z: usize| body.overlaps_cell(x, z);
        let out = if redo { self.editor.redo(&robot) } else { self.editor.undo(&robot) };
        self.after_edit(out, start);
    }

    fn after_edit(&mut self, out: Outcome, start_before: Start) {
        if out.changed > 0 && self.unkept.is_none() {
            self.unkept = Some(0.0);
        }
        match out.message {
            Some(m) => self.say(&m),
            None if out.changed > 0 => self.message.clear(),
            None => {}
        }
        self.after_map_change(start_before);
    }

    /// Keep the run sensible after the map changed: back to the start if
    /// the robot is off the map, or if the start moved before it thought.
    fn after_map_change(&mut self, start_before: Start) {
        let m = &self.editor.map;
        let b = &self.run.body;
        let (w, d) = (m.width as f64 * BLOCK_CM, m.depth as f64 * BLOCK_CM);
        let off = !(b.x >= 0.0 && b.z >= 0.0 && b.x <= w && b.z <= d);
        if off || (m.start != start_before && self.run.thoughts == 0) {
            self.reset_run();
        }
    }

    fn reset_run(&mut self) {
        self.run.reset(&self.editor.map);
        self.follow = follow_robot(&self.run);
    }

    /// Recompute the preview; returns whether it changed.
    fn refresh_ghost(&mut self) -> bool {
        let g = self.compute_ghost();
        if g == self.ghost {
            return false;
        }
        self.ghost = g;
        true
    }

    fn compute_ghost(&self) -> Ghost {
        if self.dialog != Dialog::None {
            return Ghost::None;
        }
        match self.drag {
            Drag::Place { layer, a, b } => self.block_ghost(a, b, layer),
            Drag::Erase { from_layer, a, b, .. } => Ghost::Erase { cells: erase_cells(&self.editor.map, a, b, from_layer) },
            Drag::Food { x, z } => self.food_ghost(x, z),
            Drag::Start { a, b } => self.start_ghost(a, b),
            Drag::Right { .. } | Drag::Pan { .. } => Ghost::None,
            Drag::None => self.hover_ghost(),
        }
    }

    fn hover_ghost(&self) -> Ghost {
        let Some((mx, my)) = self.mouse else { return Ghost::None };
        if !self.current_layout().view.contains(mx, my) {
            return Ghost::None;
        }
        let (eye, dir) = self.ray_at(mx, my);
        let map = &self.editor.map;
        let Some((x, l, z)) = pick(map, eye, dir).and_then(|h| place_cell(map, h)) else { return Ghost::None };
        match self.brush.tool {
            Tool::Block => self.block_ghost((x, z), (x, z), l),
            Tool::Food => self.food_ghost(x, z),
            Tool::Start => self.start_ghost((x, z), (x, z)),
        }
    }

    /// The cells placing would fill: not those holding a block already
    /// (they would only change colour), nor the ground cells it skips.
    fn block_ghost(&self, a: (usize, usize), b: (usize, usize), layer: usize) -> Ghost {
        let m = &self.editor.map;
        let top = (layer + self.brush.height as usize).min(LAYERS);
        let mut cells = Vec::new();
        for z in a.1.min(b.1)..=a.1.max(b.1) {
            for x in a.0.min(b.0)..=a.0.max(b.0) {
                for l in layer..top {
                    let skipped = l == 0 && (m.has_food(x, z) || (m.start.x, m.start.z) == (x, z) || self.run.body.overlaps_cell(x, z));
                    if m.block(x, l, z).is_none() && !skipped {
                        cells.push((x, l, z));
                    }
                }
            }
        }
        if cells.is_empty() {
            Ghost::None
        } else {
            Ghost::Blocks { cells, colour: self.brush.colour }
        }
    }

    fn food_ghost(&self, x: usize, z: usize) -> Ghost {
        let m = &self.editor.map;
        let free = m.block(x, 0, z).is_none() && !m.has_food(x, z) && (m.start.x, m.start.z) != (x, z);
        if free {
            Ghost::Food { x, z }
        } else {
            Ghost::None
        }
    }

    fn start_ghost(&self, a: (usize, usize), b: (usize, usize)) -> Ghost {
        let m = &self.editor.map;
        if m.block(a.0, 0, a.1).is_some() || m.has_food(a.0, a.1) {
            return Ghost::None;
        }
        Ghost::Start { x: a.0, z: a.1, dir: start_dir(m.start, a, b) }
    }

    /// Show a dialog; it cancels any gesture in progress.
    fn open_dialog(&mut self, d: Dialog) {
        self.drag = Drag::None;
        self.dialog = d;
    }

    fn dialog_event(&mut self, ev: Event) {
        match ev {
            Event::Move { x, y, .. } => self.mouse = Some((x, y)),
            Event::Down { button, x, y, .. } => {
                self.mouse = Some((x, y));
                if self.dialog == Dialog::Help {
                    self.dialog = Dialog::None;
                } else if button == Button::Left {
                    self.dialog_click(x, y);
                }
            }
            Event::Wheel { steps, .. } => self.dialog.wheel(steps),
            Event::Key { key, mods } => {
                let act = self.dialog.key(key, mods);
                self.act(act);
            }
            _ => {}
        }
    }

    fn dialog_click(&mut self, x: i32, y: i32) {
        let Some(v) = self.dialog.view(&self.editor.map.palette, self.platform.can_quit()) else { return };
        let (w, h, _) = PRESETS[self.preset];
        let p = dialog::place(&v, w as i32, h as i32);
        if let Some(&(i, _)) = p.rows.iter().find(|(_, r)| r.contains(x, y)) {
            let act = self.dialog.click_row(i);
            self.act(act);
        }
    }

    /// Do what a dialog asked.
    fn act(&mut self, act: Act) {
        if !matches!(act, Act::None) {
            self.dialog = Dialog::None;
        }
        match act {
            Act::None | Act::Close => {}
            Act::Choose(item) if self.editor.dirty => self.ask_first(Pending::Open(item)),
            Act::Choose(item) => self.open_item(item),
            Act::SaveAs { name, then, overwrite } => {
                let other = self.file_name.as_deref() != Some(name.as_str());
                if !overwrite && other && self.platform.list_maps().contains(&name) {
                    self.dialog = Dialog::Overwrite { name, then };
                } else {
                    self.save_as(&name, then);
                }
            }
            Act::SaveFirst(then) => self.save(false, Some(then)),
            Act::Proceed(then) => self.proceed(then),
            Act::Apply { name, width, depth, floor, new_map } => self.apply_settings(name, width, depth, floor, new_map),
        }
    }

    /// Ask whether to save the unsaved changes before `then`.
    fn ask_first(&mut self, then: Pending) {
        let name = shorten(&self.editor.map.name, 24);
        let text = match then {
            Pending::Quit => format!("save {name} before quitting?"),
            _ => format!("save changes to {name} first?"),
        };
        self.open_dialog(Dialog::Confirm { text, then });
    }

    fn proceed(&mut self, then: Pending) {
        match then {
            Pending::Open(item) => self.open_item(item),
            Pending::Quit => self.quit = true,
            Pending::Import(text) => self.load(&text, None, None),
        }
    }

    fn show_open(&mut self) {
        let mut items = vec![OpenItem::NewMap];
        items.extend(SAMPLE_NAMES.iter().map(|&n| OpenItem::Sample(n)));
        let mut saved = self.platform.list_maps();
        saved.sort();
        items.extend(saved.into_iter().map(OpenItem::Saved));
        self.open_dialog(Dialog::Open { items, sel: 0 });
    }

    fn open_item(&mut self, item: OpenItem) {
        match item {
            OpenItem::NewMap => {
                let d = Dialog::Settings { name: "untitled".into(), width: DEFAULT_SIZE, depth: DEFAULT_SIZE, floor: DEFAULT_FLOOR, field: 0, new_map: true };
                self.open_dialog(d);
            }
            OpenItem::Sample(n) => match sample_text(n) {
                Some(text) => self.load(text, Some(n), None),
                None => self.say(&format!("there is no built-in map called {n}")),
            },
            OpenItem::Saved(n) => match self.platform.read_map(&n) {
                Ok(text) => self.load(&text, Some(&n), Some(n.clone())),
                Err(e) => self.say(&format!("can't open {n}: {e}")),
            },
        }
    }

    /// Open a map's text: one from the list called `from`, or with None an
    /// import, which stays unsaved. Every warning goes to the log.
    fn load(&mut self, text: &str, from: Option<&str>, file_name: Option<String>) {
        match from_text(text) {
            Err(e) => match from {
                Some(n) => self.say(&format!("can't open {n}: {e}")),
                None => self.say(&format!("can't import: {e}")),
            },
            Ok(l) => {
                let label = from.map_or_else(|| l.map.name.clone(), str::to_string);
                for w in &l.warnings {
                    self.platform.log(&format!("{label}: {w}"));
                }
                let verb = if from.is_some() { "opened" } else { "imported" };
                let note = format!("{verb} {label}{}", skipped_note(&l.warnings));
                self.set_map(l.map, file_name, from.is_none());
                self.say(&note);
            }
        }
    }

    /// Start afresh on another map: no undo, the run at its start and the
    /// whole map in view.
    fn set_map(&mut self, map: Map, file_name: Option<String>, dirty: bool) {
        self.dialog = Dialog::None;
        self.drag = Drag::None;
        self.orbit = Orbit::framing(map.width, map.depth);
        self.editor = Editor::new(map);
        self.editor.dirty = dirty;
        self.file_name = file_name;
        self.reset_run();
        self.set_title();
        self.keep();
    }

    fn set_title(&mut self) {
        let title = format!("RustyWorm 3D - {}", self.editor.map.name);
        self.platform.set_title(&title);
    }

    /// Save under the file name, or ask for one (always with `ask`); then
    /// carry on with `then`.
    fn save(&mut self, ask: bool, then: Option<Pending>) {
        match self.file_name.clone() {
            Some(name) if !ask => self.save_as(&name, then),
            _ => {
                let text = clean_name(&self.editor.map.name);
                self.open_dialog(Dialog::Name { text, then, selected: true });
            }
        }
    }

    fn save_as(&mut self, name: &str, then: Option<Pending>) {
        let mut map = self.editor.map.clone();
        map.name = name.to_string();
        match self.platform.write_map(name, &to_text(&map)) {
            Ok(()) => {
                // Where nothing lasts past this page, the map stays unsaved:
                // only an export keeps it.
                let lasts = self.platform.keeps();
                self.editor.map.name = name.to_string();
                self.editor.dirty = !lasts;
                self.file_name = Some(name.to_string());
                self.set_title();
                self.keep();
                if lasts {
                    self.say(&format!("saved {name}"));
                } else {
                    self.say(&format!("kept {name} until this page closes - press Ctrl+E to export it"));
                }
                if let Some(then) = then {
                    self.proceed(then);
                }
            }
            Err(e) => self.say(&format!("can't save: {e}")),
        }
    }

    /// The settings dialog's Enter: a new map, or this one changed (one
    /// undo step). A renamed map is saved as a new file.
    fn apply_settings(&mut self, name: String, width: usize, depth: usize, floor: [u8; 2], new_map: bool) {
        if new_map {
            let mut m = Map::new(&name, width, depth);
            m.floor = floor;
            self.set_map(m, None, false);
            self.say(&format!("new map {width}x{depth}"));
            return;
        }
        let old = &self.editor.map;
        let (renamed, resized, start) = (name != old.name, (width, depth) != (old.width, old.depth), old.start);
        let mut m = old.resized(width, depth);
        m.name = name;
        m.floor = floor;
        let out = self.editor.replace_map(m);
        if renamed {
            self.file_name = None;
            self.set_title();
        }
        if resized {
            self.orbit = Orbit::framing(width, depth);
        }
        self.after_edit(out, start);
    }

    fn import_text(&mut self, text: String) {
        match from_text(&text) {
            Err(e) => self.say(&format!("can't import: {e}")),
            Ok(_) if self.editor.dirty => self.ask_first(Pending::Import(text)),
            Ok(_) => self.load(&text, None, None),
        }
    }

    /// Quit, asking first about unsaved changes; closing the window while
    /// that is asked quits (shutdown still keeps the work).
    fn ask_quit(&mut self, closing: bool) {
        if !self.platform.can_quit() {
            return;
        }
        let asked = matches!(self.dialog, Dialog::Confirm { then: Pending::Quit, .. });
        if !self.editor.dirty || (closing && asked) {
            self.quit = true;
        } else {
            self.ask_first(Pending::Quit);
        }
    }

    /// Write the autosave and the settings: what the next start opens.
    fn keep(&mut self) {
        self.unkept = None;
        let file = self.file_name.as_deref().unwrap_or("-");
        let settings = format!("preset {}\nfile {file}\ndirty {}\nfov {}\nrobot_view {}\n", self.preset + 1, u8::from(self.editor.dirty), self.fov, self.run.body.view_deg);
        let written = self.platform.write_autosave(&to_text(&self.editor.map)).and_then(|()| self.platform.write_settings(&settings));
        if let Err(e) = written {
            let text = format!("can't autosave: {e}");
            self.platform.log(&text);
            self.say(&text);
        }
    }

    /// The top line, shortening the map's name to keep it within
    /// `max_w` pixels.
    fn top_line(&self, max_w: i32) -> String {
        let m = &self.editor.map;
        let (head, tail) = match self.mode {
            Mode::Build => {
                let smell = match m.smell {
                    SmellMode::Original => "original",
                    SmellMode::LeftRight => "left/right",
                };
                let star = if self.editor.dirty { "*" } else { "" };
                ("BUILD  ", format!("{star}  {}x{}  smell: {smell}", m.width, m.depth))
            }
            Mode::Watch => ("WATCH  ", format!("  t={:.1}s  x{}", self.run.time, speed_text(self.speed))),
        };
        let room = (max_w / CHAR_W).max(0) as usize;
        let name_room = room.saturating_sub(head.len() + tail.chars().count());
        format!("{head}{}{tail}", shorten(&m.name, name_room))
    }

    fn draw_overlay(&mut self) {
        let lay = self.current_layout();
        let (w, h) = (self.frame.w as i32, self.frame.h as i32);
        let top_w = lay.panel.map_or(w, |p| p.x);
        let title = self.top_line(top_w - 6);
        darken(&mut self.frame, 0, 0, top_w, TOP_H);
        text(&mut self.frame, 3, 2, &title, WHITE);
        let bottom = match self.mode {
            Mode::Build => {
                let hint = "Tab watch  H help";
                let x = top_w - 3 - text_width(hint);
                if x >= 3 + text_width(&title) + 2 * CHAR_W {
                    text(&mut self.frame, x, 2, hint, GREY);
                }
                self.draw_bar(&lay);
                h - BAR_H
            }
            Mode::Watch => {
                if let Some(p) = lay.panel {
                    self.draw_panel(p);
                }
                if self.paused {
                    let label = "PAUSED";
                    let x = lay.view.x + (lay.view.w - text_width(label)) / 2;
                    darken(&mut self.frame, x - 3, TOP_H + 2, text_width(label) + 6, CHAR_H + 3);
                    text(&mut self.frame, x, TOP_H + 4, label, GOLD);
                }
                darken(&mut self.frame, 0, h - HINT_H, w, HINT_H);
                if let Some(hint) = WATCH_HINTS.iter().find(|s| text_width(s) <= w - 6) {
                    text(&mut self.frame, 3, h - HINT_H + 2, hint, GREY);
                }
                h - HINT_H
            }
        };
        if !self.message.is_empty() {
            let y = bottom - CHAR_H - 4;
            darken(&mut self.frame, 0, y - 2, text_width(&self.message) + 6, CHAR_H + 3);
            text(&mut self.frame, 3, y, &self.message, GOLD);
        }
    }

    fn draw_bar(&mut self, lay: &Layout) {
        let (w, h) = (self.frame.w as i32, self.frame.h as i32);
        let f = &mut self.frame;
        darken(f, 0, h - BAR_H, w, BAR_H);
        for (r, &c) in lay.swatches.iter().zip(self.editor.map.palette.iter()) {
            fill(f, r.x, r.y, r.w, r.h, c);
            outline(f, r.x, r.y, r.w, r.h, BLACK);
        }
        let s = lay.swatches[self.brush.colour as usize % PALETTE_LEN];
        outline(f, s.x - 1, s.y - 1, s.w + 2, s.h + 2, WHITE);
        for ((r, label), tool) in lay.tools.iter().zip(TOOL_LABELS).zip(TOOLS) {
            let on = self.brush.tool == tool;
            if on {
                fill(f, r.x, r.y, r.w, r.h, GOLD);
            }
            text(f, r.x + 2, r.y + 1, label, if on { BLACK } else { WHITE });
        }
        let (d, u) = (lay.height_down, lay.height_up);
        text(f, d.x - text_width(HEIGHT_LABEL) - 3, d.y + 1, HEIGHT_LABEL, WHITE);
        for (r, label) in [(d, "-"), (u, "+")] {
            outline(f, r.x, r.y, r.w, r.h, GREY);
            text(f, r.x + 2, r.y + 1, label, WHITE);
        }
        text(f, d.x + d.w + 2, d.y + 1, &self.brush.height.to_string(), GOLD);
        let end = u.x + u.w + 2 * CHAR_W;
        if let Some(hint) = BUILD_HINTS.iter().find(|s| w - 3 - text_width(s) >= end) {
            text(f, w - 3 - text_width(hint), d.y + 1, hint, GREY);
        }
    }

    fn panel_lines(&self) -> Vec<String> {
        let run = &self.run;
        let brain = &run.mind.brain;
        let m = &self.editor.map;
        let t = run.last();
        let sense = match t {
            None => "-".to_string(),
            Some(t) if t.stimulus == Stimulus::Nose => "NOSE".to_string(),
            Some(t) => format!(
                "FOOD ({})",
                match t.smell {
                    Smell::Both => "both",
                    Smell::Left => "left",
                    Smell::Right => "right",
                }
            ),
        };
        let neurons = brain.is_muscle.iter().filter(|&&muscle| !muscle).count();
        let eaten = run.eaten.iter().filter(|&&(x, z)| m.has_food(x, z)).count();
        vec![
            format!("sense  {sense}"),
            t.map_or("sonar  -".to_string(), |t| format!("sonar  {:.0} cm", t.sonar)),
            format!("left  {:+5}", t.map_or(0, |t| t.left)),
            format!("right {:+5}", t.map_or(0, |t| t.right)),
            format!("wheels {} @{}", run.body.motion.label(), run.body.speed),
            format!("fired  {} / {neurons}", brain.fired_count()),
            format!("ticks  {}", brain.ticks),
            format!("food   {eaten}/{}", m.food_count()),
            format!("bumps  {}", run.body.bumps),
            format!("moved  {:.1} m", run.body.odometer / 100.0),
        ]
    }

    fn draw_panel(&mut self, p: Rect) {
        let lines = self.panel_lines();
        let sums = self.run.last().map_or((0, 0), |t| (t.left, t.right));
        let f = &mut self.frame;
        darken(f, p.x, p.y, p.w, p.h);
        let x = p.x + 4;
        for (i, s) in lines.iter().enumerate() {
            text(f, x, p.y + 3 + i as i32 * LINE_H, s, WHITE);
        }
        // Bars after the left and right muscle sums (lines 2 and 3).
        let bx = x + 12 * CHAR_W;
        let bw = p.x + p.w - 4 - bx;
        for (row, v) in [(2, sums.0), (3, sums.1)] {
            let y = p.y + 3 + row * LINE_H + 1;
            outline(f, bx, y, bw, CHAR_H - 2, GREY);
            let n = ((v.unsigned_abs() as f32 / BAR_FULL).min(1.0) * (bw - 2) as f32).round() as i32;
            fill(f, bx + 1, y + 1, n, CHAR_H - 4, if v >= 0 { GREEN } else { RED });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Tool;
    use crate::map::{SmellMode, Start, BLOCK_CM};
    use crate::dialog::{OpenItem, Pending};
    use crate::map::DEFAULT_FLOOR;
    use crate::mapfile::{to_text, HEADER};
    use crate::platform::{MemoryPlatform, MemoryStore};
    use crate::run::DT;
    use crate::samples::sample_text;
    use crate::ui::{layout, Layout, Rect};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn app() -> (App, Rc<RefCell<MemoryStore>>) {
        let store = Rc::new(RefCell::new(MemoryStore::default()));
        let opts = Options { preset: Some(2), watch: false, map: Some(Map::new("t", 24, 24)), map_file: None, default_preset: 2 };
        (App::new(Box::new(MemoryPlatform::shared(store.clone())), opts), store)
    }

    /// The pixel showing the floor at the middle of cell (x, z).
    fn at(a: &App, x: usize, z: usize) -> (i32, i32) {
        at_y(a, x, z, 0.0)
    }

    /// The pixel showing the middle of cell (x, z) at height y.
    fn at_y(a: &App, x: usize, z: usize, y: f32) -> (i32, i32) {
        a.cell_to_screen(x as f32 + 0.5, y, z as f32 + 0.5).unwrap()
    }

    fn key(a: &mut App, k: Key) {
        a.event(Event::Key { key: k, mods: Mods::default() });
    }

    fn ctrl(a: &mut App, c: char, shift: bool) {
        a.event(Event::Key { key: Key::Char(c), mods: Mods { shift, ctrl: true } });
    }

    fn click(a: &mut App, button: Button, x: i32, y: i32) {
        let m = Mods::default();
        a.event(Event::Down { button, x, y, mods: m });
        a.event(Event::Up { button, x, y, mods: m });
    }

    fn drag(a: &mut App, button: Button, from: (i32, i32), to: (i32, i32), mods: Mods) {
        a.event(Event::Down { button, x: from.0, y: from.1, mods });
        a.event(Event::Move { x: to.0, y: to.1, held: Held::only(button) });
        a.event(Event::Up { button, x: to.0, y: to.1, mods });
    }

    fn lay(a: &App) -> Layout {
        let (w, h, _) = a.preset();
        layout(w as i32, h as i32, a.mode())
    }

    fn centre(r: Rect) -> (i32, i32) {
        (r.x + r.w / 2, r.y + r.h / 2)
    }

    fn shift() -> Mods {
        Mods { shift: true, ctrl: false }
    }

    fn fill(a: &mut App, from: (usize, usize), to: (usize, usize), height: u8) {
        a.editor.place_blocks(from, to, 0, 0, height, &|_, _| false);
    }

    #[test]
    fn click_places_block() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 3, 3);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.editor().map.block(3, 0, 3), Some(a.brush().colour));
        assert_eq!(a.editor().map.block_count(), 1);
    }

    #[test]
    fn drag_fills_rectangle() {
        let (mut a, _) = app();
        let (from, to) = (at(&a, 2, 2), at(&a, 4, 3));
        drag(&mut a, Button::Left, from, to, Mods::default());
        assert_eq!(a.editor().map.block_count(), 6);
        assert!(a.editor().map.block(2, 0, 2).is_some() && a.editor().map.block(4, 0, 3).is_some());
    }

    #[test]
    fn shift_drag_erases() {
        let (mut a, _) = app();
        fill(&mut a, (2, 2), (4, 3), 1);
        assert_eq!(a.editor().map.block_count(), 6);
        let (from, to) = (at_y(&a, 2, 2, 1.0), at_y(&a, 4, 3, 1.0));
        drag(&mut a, Button::Left, from, to, shift());
        assert_eq!(a.editor().map.block_count(), 0);
    }

    #[test]
    fn hover_shows_ghost() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 3, 3);
        a.event(Event::Move { x, y, held: Held::NONE });
        assert_eq!(a.ghost(), &Ghost::Blocks { cells: vec![(3, 0, 3)], colour: a.brush().colour });
        let (bx, by) = centre(lay(&a).swatches[0]);
        a.event(Event::Move { x: bx, y: by, held: Held::NONE });
        assert_eq!(a.ghost(), &Ghost::None);
    }

    #[test]
    fn erase_ghost_matches_erase() {
        let (mut a, _) = app();
        fill(&mut a, (2, 2), (5, 4), 2);
        assert_eq!(a.editor().map.block_count(), 24);
        let before = a.editor().map.clone();
        let (from, to) = (at_y(&a, 3, 3, 2.0), at_y(&a, 5, 4, 2.0));
        a.event(Event::Down { button: Button::Left, x: from.0, y: from.1, mods: shift() });
        a.event(Event::Move { x: to.0, y: to.1, held: Held::only(Button::Left) });
        let mut want: Vec<(usize, usize, usize)> = (3..=5).flat_map(|x| (3..=4).map(move |z| (x, 1, z))).collect();
        want.sort();
        let Ghost::Erase { cells } = a.ghost().clone() else { panic!("{:?}", a.ghost()) };
        let mut got = cells;
        got.sort();
        assert_eq!(got, want);
        a.event(Event::Up { button: Button::Left, x: to.0, y: to.1, mods: shift() });
        let m = &a.editor().map;
        for x in 0..24 {
            for l in 0..4 {
                for z in 0..24 {
                    let gone = want.contains(&(x, l, z));
                    assert_eq!(m.block(x, l, z), if gone { None } else { before.block(x, l, z) }, "({x},{l},{z})");
                }
            }
        }
    }

    #[test]
    fn erase_ghost_shows_food_from_the_floor() {
        let (mut a, _) = app();
        a.editor.place_food(3, 3);
        // Behind (3,3) as the camera sees it, so it hides nothing.
        fill(&mut a, (2, 3), (2, 3), 1);
        let (from, to) = (at(&a, 3, 3), at(&a, 3, 4));
        a.event(Event::Down { button: Button::Left, x: from.0, y: from.1, mods: shift() });
        a.event(Event::Move { x: to.0, y: to.1, held: Held::only(Button::Left) });
        assert_eq!(a.ghost(), &Ghost::Erase { cells: vec![(3, 0, 3)] });
        a.event(Event::Up { button: Button::Left, x: to.0, y: to.1, mods: shift() });
        assert!(!a.editor().map.has_food(3, 3));
        assert!(a.editor().map.block(2, 0, 3).is_some());
    }

    #[test]
    fn right_click_erases_right_drag_turns() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 5, 5);
        click(&mut a, Button::Left, x, y);
        assert!(a.editor().map.block(5, 0, 5).is_some());
        click(&mut a, Button::Right, x, y);
        assert!(a.editor().map.block(5, 0, 5).is_none());
        click(&mut a, Button::Left, x, y);
        let m = Mods::default();
        a.event(Event::Down { button: Button::Right, x, y, mods: m });
        a.event(Event::Move { x: x + 60, y, held: Held::only(Button::Right) });
        a.event(Event::Up { button: Button::Right, x: x + 60, y, mods: m });
        assert!(a.editor().map.block(5, 0, 5).is_some());
        assert_ne!(a.cell_to_screen(5.5, 0.0, 5.5), Some((x, y)));
    }

    #[test]
    fn middle_drag_pans() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 5, 5);
        drag(&mut a, Button::Middle, (x, y), (x + 30, y + 20), Mods::default());
        // The map moves the way the mouse went (faster than the mouse).
        let moved = a.cell_to_screen(5.5, 0.0, 5.5).unwrap();
        assert!(moved.0 > x + 20 && moved.1 > y + 10, "{moved:?} vs {x},{y}");
        assert_eq!(a.editor().map.block_count(), 0);
    }

    #[test]
    fn palette_click_selects_colour() {
        let (mut a, _) = app();
        a.brush.tool = Tool::Food;
        let (x, y) = centre(lay(&a).swatches[5]);
        click(&mut a, Button::Left, x, y);
        assert_eq!((a.brush().colour, a.brush().tool), (5, Tool::Block));
        let (x, y) = centre(lay(&a).height_up);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.brush().height, 2);
        for _ in 0..10 {
            click(&mut a, Button::Left, x, y);
        }
        assert_eq!(a.brush().height, 8);
        let (x, y) = centre(lay(&a).height_down);
        for _ in 0..10 {
            click(&mut a, Button::Left, x, y);
        }
        assert_eq!(a.brush().height, 1);
        assert_eq!(a.editor().map.block_count(), 0);
    }

    #[test]
    fn wheel_zooms_or_cycles_colour() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 12, 12);
        let before = at(&a, 3, 3);
        a.event(Event::Wheel { steps: 2, x, y, mods: Mods::default() });
        assert_ne!(at(&a, 3, 3), before);
        let (x, y) = centre(lay(&a).swatches[0]);
        a.event(Event::Wheel { steps: -1, x, y, mods: Mods::default() });
        assert_eq!(a.brush().colour, 1);
        a.event(Event::Wheel { steps: 2, x, y, mods: Mods::default() });
        assert_eq!(a.brush().colour, 15);
    }

    #[test]
    fn food_tool_switches_smell() {
        let (mut a, _) = app();
        let (x, y) = centre(lay(&a).tools[1]);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.brush().tool, Tool::Food);
        let (x, y) = at(&a, 6, 6);
        a.event(Event::Move { x, y, held: Held::NONE });
        assert_eq!(a.ghost(), &Ghost::Food { x: 6, z: 6 });
        click(&mut a, Button::Left, x, y);
        assert!(a.editor().map.has_food(6, 6));
        assert_eq!(a.editor().map.smell, SmellMode::LeftRight);
        assert!(a.status().contains("left/right"), "{}", a.status());
    }

    #[test]
    fn start_drag_sets_heading() {
        let (mut a, _) = app();
        let (x, y) = centre(lay(&a).tools[2]);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.brush().tool, Tool::Start);
        let (p55, p53, p75) = (at(&a, 5, 5), at(&a, 5, 3), at(&a, 7, 5));
        drag(&mut a, Button::Left, p55, p53, Mods::default());
        assert_eq!(a.editor().map.start, Start { x: 5, z: 5, dir: 2 });
        drag(&mut a, Button::Left, p55, p75, Mods::default());
        assert_eq!(a.editor().map.start, Start { x: 5, z: 5, dir: 0 });
        click(&mut a, Button::Left, p55.0, p55.1);
        assert_eq!(a.editor().map.start, Start { x: 5, z: 5, dir: 1 });
        let p88 = at(&a, 8, 8);
        click(&mut a, Button::Left, p88.0, p88.1);
        assert_eq!(a.editor().map.start, Start { x: 8, z: 8, dir: 1 });
    }

    #[test]
    fn robot_follows_start_until_it_thinks() {
        let (mut a, _) = app();
        a.brush.tool = Tool::Start;
        let p = at(&a, 5, 5);
        click(&mut a, Button::Left, p.0, p.1);
        assert_eq!((a.run().body.x, a.run().body.z), (5.5 * BLOCK_CM, 5.5 * BLOCK_CM));
        key(&mut a, Key::Tab);
        a.update(0.25);
        key(&mut a, Key::Tab);
        assert!(a.run().thoughts > 0);
        let body = a.run().body.clone();
        let p = at(&a, 9, 9);
        click(&mut a, Button::Left, p.0, p.1);
        assert_eq!(a.editor().map.start.x, 9);
        assert_eq!(a.run().body, body);
    }

    #[test]
    fn tab_runs_and_pauses_robot() {
        let (mut a, _) = app();
        key(&mut a, Key::Tab);
        assert_eq!(a.mode(), Mode::Watch);
        for _ in 0..20 {
            a.update(0.25);
        }
        let t = a.run().time;
        assert!(t > 10.0 - DT - 1e-9 && t <= 10.0 + 1e-9, "{t}");
        key(&mut a, Key::Tab);
        assert_eq!(a.mode(), Mode::Build);
        a.update(0.25);
        assert_eq!(a.run().time, t);
    }

    #[test]
    fn space_r_and_speed_keys() {
        let (mut a, _) = app();
        key(&mut a, Key::Tab);
        a.update(0.25);
        let t = a.run().time;
        assert!(t > 0.0);
        key(&mut a, Key::Char(' '));
        a.update(0.25);
        assert_eq!(a.run().time, t);
        key(&mut a, Key::Char(' '));
        a.update(0.25);
        assert!(a.run().time > t);
        key(&mut a, Key::Char('+'));
        assert_eq!(a.speed(), 4.0);
        key(&mut a, Key::Char('-'));
        key(&mut a, Key::Char('-'));
        assert_eq!(a.speed(), 1.0);
        for _ in 0..10 {
            key(&mut a, Key::Char('-'));
        }
        assert_eq!(a.speed(), 0.25);
        for _ in 0..10 {
            key(&mut a, Key::Char('='));
        }
        assert_eq!(a.speed(), 64.0);
        key(&mut a, Key::Char('R'));
        assert_eq!((a.run().time, a.run().thoughts), (0.0, 0));
    }

    #[test]
    fn number_keys_change_preset() {
        let (mut a, _) = app();
        key(&mut a, Key::Char('1'));
        assert_eq!(a.preset(), (320, 200, 2));
        assert_eq!(a.draw().w, 320);
        key(&mut a, Key::Char('6'));
        assert_eq!(a.preset(), (1280, 800, 1));
        key(&mut a, Key::Char('7'));
        assert_eq!(a.preset(), (1280, 800, 1));
    }

    #[test]
    fn undo_redo_keys() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 3, 3);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.editor().map.block_count(), 1);
        ctrl(&mut a, 'z', false);
        assert_eq!(a.editor().map.block_count(), 0);
        ctrl(&mut a, 'y', false);
        assert_eq!(a.editor().map.block_count(), 1);
        ctrl(&mut a, 'Z', false);
        assert_eq!(a.editor().map.block_count(), 0);
        ctrl(&mut a, 'Z', true);
        assert_eq!(a.editor().map.block_count(), 1);
        key(&mut a, Key::Char('z'));
        assert_eq!(a.editor().map.block_count(), 1);
    }

    #[test]
    fn cannot_place_on_robot() {
        let (mut a, _) = app();
        assert_eq!(a.editor().map.start, Start { x: 12, z: 12, dir: 0 });
        let (x, y) = at(&a, 12, 12);
        click(&mut a, Button::Left, x, y);
        assert_eq!(a.editor().map.block(12, 0, 12), None);
        assert!(a.status().contains("robot"), "{}", a.status());
    }

    #[test]
    fn huge_dt_is_capped() {
        let (mut a, _) = app();
        key(&mut a, Key::Tab);
        key(&mut a, Key::Char('+'));
        a.update(600.0);
        assert!(a.run().time <= MAX_DT * 4.0 + 1e-9);
        a.update(f64::NAN);
        a.update(-1.0);
        assert!(a.run().time <= MAX_DT * 4.0 + 1e-9);
    }

    #[test]
    fn interrupted_drag_is_harmless() {
        let (mut a, _) = app();
        let m = Mods::default();
        let (x, y) = at(&a, 3, 3);
        let (x2, y2) = at(&a, 6, 6);
        a.event(Event::Up { button: Button::Left, x, y, mods: m });
        a.event(Event::Down { button: Button::Left, x, y, mods: m });
        key(&mut a, Key::Tab);
        a.event(Event::Up { button: Button::Left, x, y, mods: m });
        assert_eq!(a.editor().map.block_count(), 0);
        key(&mut a, Key::Tab);
        a.event(Event::Down { button: Button::Left, x, y, mods: m });
        a.event(Event::Down { button: Button::Left, x: x2, y: y2, mods: m });
        a.event(Event::Up { button: Button::Left, x: x2, y: y2, mods: m });
        assert_eq!((a.editor().map.block_count(), a.editor().map.block(6, 0, 6).is_some()), (1, true));
        a.event(Event::Down { button: Button::Left, x, y, mods: m });
        key(&mut a, Key::Esc);
        a.event(Event::Up { button: Button::Left, x, y, mods: m });
        assert_eq!(a.editor().map.block_count(), 1);
    }

    #[test]
    fn a_lost_release_ends_the_drag_without_an_edit() {
        // The release never arrives (the window lost focus mid-drag): the
        // next move has no button held.
        let (mut a, _) = app();
        let m = Mods::default();
        let (from, to) = (at(&a, 3, 3), at(&a, 8, 8));
        a.event(Event::Down { button: Button::Left, x: from.0, y: from.1, mods: m });
        a.event(Event::Move { x: to.0, y: to.1, held: Held::only(Button::Left) });
        a.event(Event::Move { x: to.0, y: to.1, held: Held::NONE });
        assert!(matches!(a.ghost(), Ghost::Blocks { cells, .. } if cells.len() == 1), "{:?}", a.ghost());
        // A later release without a press (pressed outside the window).
        a.event(Event::Up { button: Button::Left, x: to.0, y: to.1, mods: m });
        assert_eq!((a.editor().map.block_count(), a.editor().dirty), (0, false));
        // A right drag that lost its release turns the camera no more.
        a.event(Event::Down { button: Button::Right, x: 300, y: 200, mods: m });
        a.event(Event::Move { x: 340, y: 200, held: Held::only(Button::Right) });
        let turned = a.orbit;
        a.event(Event::Move { x: 400, y: 200, held: Held::NONE });
        a.event(Event::Move { x: 460, y: 200, held: Held::NONE });
        assert_eq!(a.orbit, turned);
        a.event(Event::Up { button: Button::Right, x: 460, y: 200, mods: m });
        assert_eq!(a.editor().map.block_count(), 0);
    }

    #[test]
    fn far_off_mouse_positions_are_harmless() {
        // A drag that leaves the window still reports where the mouse is
        // (X11 while a button is held, the browser's window-wide handlers).
        let (mut a, _) = app();
        let m = Mods::default();
        let (x, y) = at(&a, 3, 3);
        let far = [(-40000, -40000), (40000, 40000), (-1, 5), (5, -1), (640, 400), (100000, -100000)];
        for button in [Button::Left, Button::Middle, Button::Right] {
            for &(fx, fy) in &far {
                a.event(Event::Down { button, x: fx, y: fy, mods: m });
                a.event(Event::Move { x: fx / 2, y: fy / 2, held: Held::only(button) });
                a.event(Event::Up { button, x: fx, y: fy, mods: m });
                a.event(Event::Wheel { steps: 1, x: fx, y: fy, mods: m });
                a.event(Event::Down { button, x, y, mods: m });
                a.event(Event::Move { x: fx, y: fy, held: Held::only(button) });
                a.event(Event::Up { button, x: fx, y: fy, mods: m });
                a.draw();
            }
        }
        assert_eq!(a.editor().map.block(3, 0, 3).is_some(), a.editor().map.block_count() > 0);
    }

    #[test]
    fn keys_turn_pan_zoom_and_frame() {
        let (mut a, _) = app();
        let home = at(&a, 3, 3);
        for (k, mods) in [(Key::Left, Mods::default()), (Key::Up, Mods::default()), (Key::Right, shift()), (Key::PageUp, Mods::default())] {
            let before = at(&a, 3, 3);
            a.event(Event::Key { key: k, mods });
            assert_ne!(at(&a, 3, 3), before, "{k:?}");
        }
        key(&mut a, Key::Home);
        assert_eq!(at(&a, 3, 3), home);
    }

    #[test]
    fn camera_beam_and_smell_keys() {
        let (mut a, _) = app();
        let ahead = |a: &App| a.cell_to_screen(15.5, 0.0, 12.5);
        let orbit_view = ahead(&a);
        key(&mut a, Key::Char('c'));
        assert!(ahead(&a).is_some() && ahead(&a) != orbit_view);
        key(&mut a, Key::Char('C'));
        assert_eq!(ahead(&a), orbit_view);
        assert!(a.beam);
        key(&mut a, Key::Char('b'));
        assert!(!a.beam);
        key(&mut a, Key::Char('s'));
        assert_eq!(a.editor().map.smell, SmellMode::LeftRight);
        key(&mut a, Key::Char('['));
        assert_eq!(a.brush().colour, 15);
        key(&mut a, Key::Char(']'));
        key(&mut a, Key::Char(']'));
        assert_eq!(a.brush().colour, 1);
    }

    /// How far apart the map's corner and middle are on screen.
    fn spread(a: &App) -> i32 {
        let (e, c) = (a.cell_to_screen(23.5, 0.0, 23.5).unwrap(), a.cell_to_screen(12.0, 0.0, 12.0).unwrap());
        (e.0 - c.0).abs() + (e.1 - c.1).abs()
    }

    #[test]
    fn view_angle_keys_widen_and_narrow_the_view() {
        let (mut a, _) = app();
        let normal = spread(&a);
        key(&mut a, Key::Char('.'));
        assert!(spread(&a) < normal, "a wider view shows the map smaller");
        assert_eq!(a.status(), "view angle 60");
        for _ in 0..20 {
            key(&mut a, Key::Char('.'));
        }
        assert_eq!(a.status(), "view angle 90");
        for _ in 0..20 {
            key(&mut a, Key::Char(','));
        }
        assert_eq!(a.status(), "view angle 30");
        assert!(spread(&a) > normal);
    }

    #[test]
    fn v_cycles_the_robots_view_angle_and_a_reset_keeps_it() {
        let (mut a, _) = app();
        key(&mut a, Key::Char('v'));
        assert_eq!(a.status(), "robot view 15");
        key(&mut a, Key::Char('v'));
        key(&mut a, Key::Char('r'));
        assert_eq!(a.run.body.view_deg, 30.0);
        for _ in 0..3 {
            key(&mut a, Key::Char('v'));
        }
        assert_eq!(a.run.body.view_deg, 0.0);
    }

    #[test]
    fn the_robots_view_angle_is_kept_for_the_next_start() {
        let (mut a, store) = app();
        key(&mut a, Key::Char('v'));
        a.shutdown();
        let b = App::new(Box::new(MemoryPlatform::shared(store)), opts_none());
        assert_eq!(b.run.body.view_deg, 15.0);
    }

    #[test]
    fn the_view_angle_is_kept_for_the_next_start() {
        let (mut a, store) = app();
        let normal = spread(&a);
        key(&mut a, Key::Char(','));
        a.shutdown();
        let b = App::new(Box::new(MemoryPlatform::shared(store)), opts_none());
        assert!(spread(&b) > normal, "the narrower view comes back");
    }

    #[test]
    fn quit_needs_a_platform_that_can() {
        let (mut a, _) = app();
        key(&mut a, Key::Char('q'));
        assert!(!a.quit());
        let mut p = MemoryPlatform::new();
        p.quit_allowed = true;
        let opts = Options { preset: Some(2), watch: true, map: Some(Map::new("t", 24, 24)), map_file: None, default_preset: 2 };
        let mut a = App::new(Box::new(p), opts);
        assert_eq!(a.mode(), Mode::Watch);
        key(&mut a, Key::Char('Q'));
        assert!(a.quit());
    }

    #[test]
    fn build_mode_idles() {
        let (mut a, _) = app();
        assert!(a.wants_frame());
        a.draw();
        a.update(0.1);
        assert!(!a.wants_frame());
        key(&mut a, Key::Char(']'));
        assert!(a.wants_frame());
        a.draw();
        key(&mut a, Key::Tab);
        a.update(0.1);
        assert!(a.wants_frame());
    }

    #[test]
    fn watch_frames_are_paced() {
        let (mut a, _) = app();
        key(&mut a, Key::Tab);
        a.draw();
        a.update(0.01);
        assert!(!a.wants_frame());
        a.update(0.03);
        assert!(a.wants_frame());
        a.draw();
        key(&mut a, Key::Char(' '));
        a.draw();
        for _ in 0..10 {
            a.update(0.1);
        }
        assert!(!a.wants_frame());
    }

    #[test]
    fn message_times_out() {
        let (mut a, _) = app();
        key(&mut a, Key::Char('s'));
        assert!(!a.status().is_empty());
        a.draw();
        let mut t = 0.0;
        while t < MESSAGE_SECS - 0.3 {
            a.update(0.25);
            t += 0.25;
        }
        assert!(!a.status().is_empty() && !a.wants_frame());
        for _ in 0..3 {
            a.update(0.25);
        }
        assert!(a.status().is_empty() && a.wants_frame());
    }

    #[test]
    fn orbit_fog_keeps_the_map_clear() {
        let (mut a, _) = app();
        let blue = |a: &mut App, x: usize, z: usize| {
            let (sx, sy) = at(a, x, z);
            let f = a.draw();
            f.px[sy as usize * f.w + sx as usize] & 0xFF
        };
        // Two cells of the same floor colour on the near half: no fog.
        let near = blue(&mut a, 22, 22);
        assert_eq!(near, blue(&mut a, 20, 20));
        // The far corner: a little haze at most.
        let far = blue(&mut a, 0, 0);
        assert!(far > near && far <= near + 40, "{far} vs {near}");
    }

    #[test]
    fn framing_fits_build_view() {
        for (i, (w, h, _)) in PRESETS.into_iter().enumerate() {
            let v = layout(w as i32, h as i32, Mode::Build).view;
            for (mw, md) in [(8, 8), (24, 24), (64, 16), (16, 64), (8, 64), (64, 8), (64, 64)] {
                let opts = Options { preset: Some(i), watch: false, map: Some(Map::new("t", mw, md)), map_file: None, default_preset: 2 };
                let a = App::new(Box::new(MemoryPlatform::new()), opts);
                assert_eq!(a.orbit, Orbit::framing(mw, md));
                for (x, y, z) in [(0, 0, 0), (1, 0, 0), (0, 0, 1), (1, 0, 1), (0, 1, 0), (1, 1, 0), (0, 1, 1), (1, 1, 1)] {
                    let p = ((x * mw) as f32, y as f32, (z * md) as f32);
                    let (sx, sy) = a.cell_to_screen(p.0, p.1, p.2).unwrap();
                    assert!(v.contains(sx, sy), "{w}x{h}, map {mw}x{md}: {p:?} at {sx},{sy}, view {v:?}");
                }
            }
        }
    }

    #[test]
    fn top_line_fits_with_a_long_name() {
        let name = "a-very-long-map-name-of-32-chars";
        assert_eq!(name.len(), 32);
        for watch in [false, true] {
            let opts = Options { preset: Some(0), watch, map: Some(Map::new(name, 64, 64)), map_file: None, default_preset: 2 };
            let mut a = App::new(Box::new(MemoryPlatform::new()), opts);
            a.speed = 0.25;
            a.paused = true;
            let room = lay(&a).panel.map_or(320, |p| p.x) - 6;
            let line = a.top_line(room);
            assert!(text_width(&line) <= room, "{line}");
            assert!(line.contains(if watch { "x0.25" } else { "smell: original" }) && line.contains(".."), "{line}");
            assert!(a.top_line(1000).contains(name));
        }
    }

    #[test]
    fn views_are_centred() {
        for watch in [false, true] {
            let opts = Options { preset: Some(0), watch, map: Some(Map::new("t", 24, 24)), map_file: None, default_preset: 2 };
            let a = App::new(Box::new(MemoryPlatform::new()), opts);
            let v = lay(&a).view;
            let (sx, sy) = a.cell_to_screen(12.0, 0.0, 12.0).unwrap();
            assert!((sx - (v.x + v.w / 2)).abs() <= 1 && (sy - (v.y + v.h / 2)).abs() <= 1, "watch {watch}: {sx},{sy} in {v:?}");
        }
    }

    #[test]
    fn layout_fits_all_presets() {
        let meets = |a: &Rect, b: &Rect| a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
        for (w, h, _) in PRESETS {
            let (w, h) = (w as i32, h as i32);
            for m in [Mode::Build, Mode::Watch] {
                let l = layout(w, h, m);
                let mut all = vec![l.view, l.height_down, l.height_up];
                all.extend(l.swatches);
                all.extend(l.tools);
                all.extend(l.panel);
                for r in &all {
                    assert!(r.x >= 0 && r.y >= 0 && r.w >= 0 && r.h >= 0 && r.x + r.w <= w && r.y + r.h <= h, "{w}x{h} {m:?}: {r:?}");
                }
                let buttons: Vec<Rect> = l.swatches.iter().chain(l.tools.iter()).chain([&l.height_down, &l.height_up]).copied().collect();
                for (i, a) in buttons.iter().enumerate() {
                    assert!(!meets(a, &l.view), "{w}x{h} {m:?}: {a:?} is over the view");
                    for b in &buttons[i + 1..] {
                        assert!(!meets(a, b), "{w}x{h} {m:?}: {a:?} meets {b:?}");
                    }
                }
                assert!(l.view.h > h / 2 && l.view.w > w / 2, "{w}x{h} {m:?}: {:?}", l.view);
                match m {
                    Mode::Build => {
                        assert!(buttons.iter().all(|r| r.w > 0 && r.h > 0));
                        assert!(l.panel.is_none());
                    }
                    Mode::Watch => {
                        assert!(buttons.iter().all(|r| r.w == 0 || r.h == 0));
                        let p = l.panel.unwrap();
                        assert!(p.w > 0 && p.h > 0 && !meets(&p, &l.view));
                    }
                }
            }
        }
    }

    #[test]
    fn draws_every_preset_both_modes() {
        for (i, &(w, h, _)) in PRESETS.iter().enumerate() {
            let (mut a, _) = app();
            key(&mut a, Key::Char(char::from(b'1' + i as u8)));
            for _ in 0..2 {
                let f = a.draw();
                assert_eq!((f.w, f.h, f.px.len()), (w, h, w * h));
                let first = f.px[0];
                assert!(f.px.iter().any(|&p| p != first), "{w}x{h} {:?} is one colour", a.mode());
                key(&mut a, Key::Tab);
                a.update(0.25);
            }
        }
    }

    fn app_with_store() -> (App, Rc<RefCell<MemoryStore>>) {
        app()
    }

    fn opts_none() -> Options {
        Options { preset: None, watch: false, map: None, map_file: None, default_preset: 2 }
    }

    /// A click with the block tool on the floor of cell (x, z).
    fn place(a: &mut App, x: usize, z: usize) {
        let (sx, sy) = at(a, x, z);
        click(a, Button::Left, sx, sy);
    }

    fn typ(a: &mut App, s: &str) {
        for c in s.chars() {
            key(a, Key::Char(c));
        }
    }

    /// In the open dialog, move the selection down to `item`.
    fn select(a: &mut App, item: OpenItem) {
        for _ in 0..100 {
            let Dialog::Open { items, sel } = a.dialog() else { panic!("{:?}", a.dialog()) };
            if items[*sel] == item {
                return;
            }
            key(a, Key::Down);
        }
        panic!("{item:?} is not in the list");
    }

    fn quitting_app() -> (App, Rc<RefCell<MemoryStore>>) {
        let store = Rc::new(RefCell::new(MemoryStore::default()));
        let mut p = MemoryPlatform::shared(store.clone());
        p.quit_allowed = true;
        let opts = Options { preset: Some(2), watch: false, map: Some(Map::new("t", 24, 24)), map_file: None, default_preset: 2 };
        (App::new(Box::new(p), opts), store)
    }

    #[test]
    fn first_run_opens_classic() {
        let a = App::new(Box::new(MemoryPlatform::new()), opts_none());
        assert_eq!(a.editor().map.name, "classic");
        assert_eq!((a.file_name.as_deref(), a.editor().dirty, a.dialog()), (None, false, &Dialog::None));
        assert_eq!(a.preset(), PRESETS[2]);
        // So does an autosave that is not a map.
        let store = Rc::new(RefCell::new(MemoryStore { autosave: Some("garbage".into()), ..Default::default() }));
        let b = App::new(Box::new(MemoryPlatform::shared(store)), opts_none());
        assert_eq!(b.editor().map.name, "classic");
    }

    #[test]
    fn save_new_map_asks_name() {
        let (mut a, store) = app();
        place(&mut a, 3, 3);
        assert!(a.editor().dirty);
        ctrl(&mut a, 's', false);
        assert_eq!(a.dialog(), &Dialog::Name { text: "t".into(), then: None, selected: true });
        typ(&mut a, "box-1 한");
        key(&mut a, Key::Enter);
        assert_eq!(a.dialog(), &Dialog::None);
        assert!(!a.editor().dirty);
        assert_eq!(a.status(), "saved box-1");
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref()), ("box-1", Some("box-1")));
        let s = store.borrow();
        let text = &s.maps["box-1"];
        assert!(text.starts_with(HEADER) && text.contains("name box-1\n") && text.contains("block 3 0 3 0\n"), "{text}");
        assert_eq!(s.title, "RustyWorm 3D - box-1");
        // The autosave follows, so a crash can't bring back older work.
        assert_eq!(s.settings.as_deref(), Some("preset 3\nfile box-1\ndirty 0\nfov 55\nrobot_view 0\n"));
        assert_eq!(s.autosave.as_ref(), Some(text));
    }

    #[test]
    fn save_existing_writes_directly() {
        let (mut a, store) = app();
        place(&mut a, 3, 3);
        ctrl(&mut a, 's', false);
        typ(&mut a, "box-1");
        key(&mut a, Key::Enter);
        place(&mut a, 5, 5);
        assert!(a.editor().dirty);
        ctrl(&mut a, 's', false);
        assert_eq!(a.dialog(), &Dialog::None);
        assert!(!a.editor().dirty);
        assert!(store.borrow().maps["box-1"].contains("block 5 0 5 0\n"));
        // Ctrl+Shift+S asks for a name all the same.
        ctrl(&mut a, 'S', true);
        assert_eq!(a.dialog(), &Dialog::Name { text: "box-1".into(), then: None, selected: true });
    }

    #[test]
    fn open_lists_samples_and_saved() {
        let (mut a, store) = app();
        store.borrow_mut().maps.insert("zz".into(), sample_text("maze").unwrap().into());
        ctrl(&mut a, 'o', false);
        let want = vec![
            OpenItem::NewMap,
            OpenItem::Sample("classic"),
            OpenItem::Sample("maze"),
            OpenItem::Sample("food-test"),
            OpenItem::Sample("playground"),
            OpenItem::Saved("zz".into()),
        ];
        assert_eq!(a.dialog(), &Dialog::Open { items: want, sel: 0 });
        a.orbit.zoom(3.0);
        select(&mut a, OpenItem::Saved("zz".into()));
        key(&mut a, Key::Enter);
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref()), ("maze", Some("zz")));
        assert_eq!(a.status(), "opened zz");
        assert_eq!(a.orbit, Orbit::framing(a.editor().map.width, a.editor().map.depth));
        assert_eq!(a.dialog(), &Dialog::None);
    }

    #[test]
    fn open_with_unsaved_changes_asks() {
        let (mut a, _) = app();
        place(&mut a, 3, 3);
        ctrl(&mut a, 'o', false);
        select(&mut a, OpenItem::Sample("maze"));
        key(&mut a, Key::Enter);
        assert!(matches!(a.dialog(), Dialog::Confirm { then: Pending::Open(OpenItem::Sample("maze")), .. }), "{:?}", a.dialog());
        key(&mut a, Key::Esc);
        assert_eq!(a.dialog(), &Dialog::None);
        assert_eq!(a.editor().map.name, "t");
        assert!(a.editor().map.block(3, 0, 3).is_some() && a.editor().dirty);
        ctrl(&mut a, 'o', false);
        select(&mut a, OpenItem::Sample("maze"));
        key(&mut a, Key::Enter);
        key(&mut a, Key::Char('n'));
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref(), a.editor().dirty), ("maze", None, false));
        assert_eq!(a.status(), "opened maze");
    }

    #[test]
    fn confirm_yes_without_file_name_goes_through_name() {
        let (mut a, store) = app();
        place(&mut a, 3, 3);
        ctrl(&mut a, 'o', false);
        select(&mut a, OpenItem::Sample("maze"));
        key(&mut a, Key::Enter);
        key(&mut a, Key::Char('y'));
        assert_eq!(a.dialog(), &Dialog::Name { text: "t".into(), then: Some(Pending::Open(OpenItem::Sample("maze"))), selected: true });
        typ(&mut a, "keep");
        key(&mut a, Key::Enter);
        assert!(store.borrow().maps["keep"].contains("block 3 0 3 0\n"));
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref()), ("maze", None));
        assert_eq!(a.dialog(), &Dialog::None);
    }

    #[test]
    fn new_map_from_open() {
        let (mut a, _) = app();
        fill(&mut a, (2, 2), (3, 3), 1);
        a.editor.dirty = false;
        a.file_name = Some("t".into());
        ctrl(&mut a, 'o', false);
        key(&mut a, Key::Enter);
        let fresh = Dialog::Settings { name: "untitled".into(), width: 24, depth: 24, floor: DEFAULT_FLOOR, field: 0, new_map: true };
        assert_eq!(a.dialog(), &fresh);
        key(&mut a, Key::Down);
        for _ in 0..4 {
            key(&mut a, Key::Right);
        }
        assert!(matches!(a.dialog(), Dialog::Settings { width: 28, field: 1, .. }), "{:?}", a.dialog());
        key(&mut a, Key::Enter);
        let m = &a.editor().map;
        assert_eq!((m.name.as_str(), m.width, m.depth, m.block_count()), ("untitled", 28, 24, 0));
        assert_eq!((a.file_name.as_deref(), a.editor().dirty, a.dialog()), (None, false, &Dialog::None));
        assert!(!a.editor().can_undo());
        assert_eq!(a.orbit, Orbit::framing(28, 24));
    }

    #[test]
    fn settings_resize_is_undoable() {
        let (mut a, _) = app();
        key(&mut a, Key::Char('m'));
        let now = Dialog::Settings { name: "t".into(), width: 24, depth: 24, floor: DEFAULT_FLOOR, field: 0, new_map: false };
        assert_eq!(a.dialog(), &now);
        key(&mut a, Key::Down);
        for _ in 0..8 {
            key(&mut a, Key::Left);
        }
        key(&mut a, Key::Enter);
        assert_eq!((a.editor().map.width, a.editor().map.depth), (16, 24));
        assert!(a.editor().dirty);
        assert_eq!(a.orbit, Orbit::framing(16, 24));
        ctrl(&mut a, 'z', false);
        assert_eq!(a.editor().map.width, 24);
    }

    #[test]
    fn autosave_restores_unsaved_work() {
        let (mut a, store) = app_with_store();
        place(&mut a, 3, 3);
        a.update(0.25);
        for i in 0..124 {
            if i == 100 {
                assert!(store.borrow().autosave.is_none(), "too early");
            }
            a.update(0.25);
        }
        assert!(store.borrow().autosave.is_some());
        let b = App::new(Box::new(MemoryPlatform::shared(store.clone())), opts_none());
        assert_eq!(b.editor().map.block(3, 0, 3), a.editor().map.block(3, 0, 3));
        assert!(b.editor().map.block(3, 0, 3).is_some());
        assert!(b.editor().dirty);
        assert_eq!(b.editor().map.name, "t");
    }

    #[test]
    fn settings_remember_preset() {
        let (mut a, store) = app();
        key(&mut a, Key::Char('1'));
        a.shutdown();
        let b = App::new(Box::new(MemoryPlatform::shared(store.clone())), opts_none());
        assert_eq!(b.preset(), (320, 200, 2));
        // A size given on the command line wins.
        let c = App::new(Box::new(MemoryPlatform::shared(store.clone())), Options { preset: Some(3), ..opts_none() });
        assert_eq!(c.preset(), PRESETS[3]);
        // Settings that make no sense are passed over.
        store.borrow_mut().settings = Some("preset 9\nfile ../x\ndirty yes\nzzz\n".into());
        let d = App::new(Box::new(MemoryPlatform::shared(store.clone())), opts_none());
        assert_eq!((d.preset(), d.file_name.as_deref(), d.editor().dirty), (PRESETS[2], None, false));
    }

    #[test]
    fn export_calls_platform() {
        let (mut a, store) = app();
        ctrl(&mut a, 'e', false);
        let s = store.borrow();
        assert_eq!(s.exported.len(), 1);
        assert_eq!(s.exported[0].0, "t");
        assert!(s.exported[0].1.starts_with(HEADER));
        assert_eq!(a.status(), "exported t.rwmap");
    }

    #[test]
    fn import_replaces_or_keeps() {
        let (mut a, store) = app();
        ctrl(&mut a, 'i', false);
        assert_eq!((store.borrow().imports, a.status()), (1, "choose a map file to import"));
        a.event(Event::Import("hello".into()));
        assert!(a.status().contains("not a RustyWorm map"), "{}", a.status());
        assert_eq!((a.editor().map.name.as_str(), a.editor().map.width, a.editor().dirty), ("t", 24, false));
        a.event(Event::Import("rustyworm-map 1\nsize 10 10\nfrobnicate\n".into()));
        assert_eq!((a.editor().map.width, a.editor().map.depth), (10, 10));
        assert!(a.editor().dirty && a.file_name.is_none());
        assert!(a.status().contains("skipped lines 3"), "{}", a.status());
        assert!(store.borrow().log.iter().any(|l| l.contains("line 3")), "{:?}", store.borrow().log);
        a.event(Event::Import(sample_text("maze").unwrap().into()));
        assert!(matches!(a.dialog(), Dialog::Confirm { then: Pending::Import(_), .. }), "{:?}", a.dialog());
        key(&mut a, Key::Char('n'));
        assert_eq!(a.editor().map.name, "maze");
        assert_eq!(a.status(), "imported maze");
    }

    #[test]
    fn cli_map_keeps_unsaved_autosave() {
        let store = Rc::new(RefCell::new(MemoryStore::default()));
        let mut m = sample("maze").unwrap();
        m.set_block(1, 5, 1, Some(3));
        let text = to_text(&m);
        {
            let mut s = store.borrow_mut();
            s.autosave = Some(text.clone());
            s.settings = Some("preset 4\nfile -\ndirty 1\n".into());
            s.maps.insert("recovered".into(), "older".into());
        }
        let cli = || Options { preset: None, watch: false, map: sample("classic"), map_file: Some("classic".into()), default_preset: 2 };
        let a = App::new(Box::new(MemoryPlatform::shared(store.clone())), cli());
        assert_eq!(store.borrow().maps["recovered-2"], text);
        assert_eq!(store.borrow().maps["recovered"], "older");
        assert!(a.status().contains("recovered-2"), "{}", a.status());
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref(), a.editor().dirty), ("classic", Some("classic"), false));
        assert_eq!(a.preset(), PRESETS[3]);
        // Kept once: the next start has nothing left to keep.
        let _b = App::new(Box::new(MemoryPlatform::shared(store.clone())), cli());
        assert_eq!(store.borrow().maps.len(), 2);
    }

    #[test]
    fn shrink_resets_robot_outside() {
        let (mut a, _) = app();
        a.brush.tool = Tool::Start;
        place(&mut a, 20, 20);
        assert_eq!(a.editor().map.start, Start { x: 20, z: 20, dir: 0 });
        assert_eq!((a.run().body.x, a.run().body.z), a.editor().map.start_cm());
        key(&mut a, Key::Tab);
        a.update(0.25);
        key(&mut a, Key::Tab);
        assert!(a.run().thoughts > 0);
        key(&mut a, Key::Char('m'));
        key(&mut a, Key::Down);
        for _ in 0..8 {
            key(&mut a, Key::Left);
        }
        key(&mut a, Key::Enter);
        let m = &a.editor().map;
        assert_eq!(m.width, 16);
        assert!(m.start.x < 16 && m.start.z < 24);
        assert_eq!((a.run().body.x, a.run().body.z), m.start_cm());
    }

    #[test]
    fn failed_save_keeps_map_dirty() {
        let (mut a, store) = app();
        store.borrow_mut().fail_writes = true;
        place(&mut a, 3, 3);
        ctrl(&mut a, 's', false);
        typ(&mut a, "x");
        key(&mut a, Key::Enter);
        assert!(a.status().contains("can't save"), "{}", a.status());
        assert!(a.editor().dirty);
        assert_eq!((a.file_name.as_deref(), a.editor().map.name.as_str()), (None, "t"));
        assert!(store.borrow().maps.is_empty());
    }

    #[test]
    fn a_save_that_lasts_only_this_visit_stays_unsaved() {
        let (mut a, store) = app();
        store.borrow_mut().keeps_nothing = true;
        place(&mut a, 3, 3);
        ctrl(&mut a, 's', false);
        typ(&mut a, "x");
        key(&mut a, Key::Enter);
        assert_eq!(a.status(), "kept x until this page closes - press Ctrl+E to export it");
        assert!(a.editor().dirty, "nothing lasts, so the map is still unsaved");
        assert!(a.top_line(1000).contains("x*"), "{}", a.top_line(1000));
        assert!(store.borrow().maps.contains_key("x"), "it can be opened again on this visit");
        // The next Ctrl+S keeps it again under the same name, without asking.
        place(&mut a, 4, 4);
        ctrl(&mut a, 's', false);
        assert!(matches!(a.dialog(), Dialog::None), "{:?}", a.dialog());
        assert!(a.editor().dirty);
        assert!(store.borrow().maps["x"].contains("block 4 0 4"), "{}", store.borrow().maps["x"]);
    }

    #[test]
    fn quit_asks_when_dirty() {
        let (mut a, _) = quitting_app();
        place(&mut a, 3, 3);
        key(&mut a, Key::Char('q'));
        assert!(matches!(a.dialog(), Dialog::Confirm { then: Pending::Quit, .. }), "{:?}", a.dialog());
        assert!(!a.quit());
        key(&mut a, Key::Char('n'));
        assert!(a.quit());
    }

    #[test]
    fn yes_to_quit_saves_first() {
        let (mut a, store) = quitting_app();
        place(&mut a, 3, 3);
        key(&mut a, Key::Char('q'));
        key(&mut a, Key::Char('y'));
        typ(&mut a, "last");
        assert!(!a.quit());
        key(&mut a, Key::Enter);
        assert!(a.quit() && store.borrow().maps.contains_key("last"));
    }

    #[test]
    fn closing_twice_quits() {
        let (mut a, store) = quitting_app();
        place(&mut a, 3, 3);
        a.event(Event::Close);
        assert!(matches!(a.dialog(), Dialog::Confirm { then: Pending::Quit, .. }) && !a.quit());
        a.event(Event::Close);
        assert!(a.quit());
        // Nothing is lost: shutdown keeps the work for next time.
        a.shutdown();
        assert!(store.borrow().settings.as_deref().unwrap().contains("dirty 1"));
    }

    #[test]
    fn dialogs_pause_the_run() {
        let (mut a, _) = app();
        key(&mut a, Key::Tab);
        key(&mut a, Key::Char('h'));
        assert_eq!(a.dialog(), &Dialog::Help);
        for _ in 0..4 {
            a.update(0.25);
        }
        assert_eq!(a.run().time, 0.0);
        key(&mut a, Key::Char('x'));
        assert_eq!(a.dialog(), &Dialog::None);
        a.update(0.25);
        assert!(a.run().time > 0.0);
        // F1 opens it too, and a click closes it.
        key(&mut a, Key::F1);
        assert_eq!(a.dialog(), &Dialog::Help);
        click(&mut a, Button::Left, 5, 5);
        assert_eq!(a.dialog(), &Dialog::None);
    }

    #[test]
    fn dialogs_cancel_gestures_and_take_keys() {
        let (mut a, _) = app();
        let (x, y) = at(&a, 3, 3);
        a.event(Event::Move { x, y, held: Held::NONE });
        a.event(Event::Down { button: Button::Left, x, y, mods: Mods::default() });
        key(&mut a, Key::Char('m'));
        assert_eq!(a.ghost(), &Ghost::None);
        // Keys go to the dialog: '1' and Tab change nothing else.
        key(&mut a, Key::Char('1'));
        key(&mut a, Key::Tab);
        assert_eq!((a.preset(), a.mode()), (PRESETS[2], Mode::Build));
        key(&mut a, Key::Esc);
        a.event(Event::Up { button: Button::Left, x, y, mods: Mods::default() });
        assert_eq!(a.editor().map.block_count(), 0);
        assert_eq!(a.editor().map.name, "t");
    }

    #[test]
    fn overwrite_asks_first() {
        let (mut a, store) = app();
        store.borrow_mut().maps.insert("box".into(), "old".into());
        place(&mut a, 3, 3);
        ctrl(&mut a, 's', false);
        typ(&mut a, "box");
        key(&mut a, Key::Enter);
        assert_eq!(a.dialog(), &Dialog::Overwrite { name: "box".into(), then: None });
        key(&mut a, Key::Char('n'));
        assert_eq!(a.dialog(), &Dialog::Name { text: "box".into(), then: None, selected: true });
        key(&mut a, Key::Enter);
        key(&mut a, Key::Char('y'));
        assert!(store.borrow().maps["box"].contains("block 3 0 3 0\n"));
        // Saving again under its own name asks nothing.
        place(&mut a, 5, 5);
        ctrl(&mut a, 'S', true);
        key(&mut a, Key::Enter);
        assert_eq!(a.dialog(), &Dialog::None);
        assert!(store.borrow().maps["box"].contains("block 5 0 5 0\n"));
    }

    #[test]
    fn click_on_a_row_opens_it() {
        let (mut a, _) = app();
        ctrl(&mut a, 'o', false);
        let v = a.dialog().view(&a.editor().map.palette, false).unwrap();
        let (w, h, _) = a.preset();
        let p = dialog::place(&v, w as i32, h as i32);
        let maze = p.rows.iter().find(|(i, _)| v.rows[*i].text.starts_with("maze")).unwrap().1;
        click(&mut a, Button::Left, maze.x + 3, maze.y + 3);
        assert_eq!(a.editor().map.name, "maze");
        assert_eq!(a.dialog(), &Dialog::None);
    }

    #[test]
    fn renamed_map_asks_for_a_file_name() {
        let (mut a, store) = app();
        place(&mut a, 3, 3);
        ctrl(&mut a, 's', false);
        typ(&mut a, "a");
        key(&mut a, Key::Enter);
        key(&mut a, Key::Char('m'));
        key(&mut a, Key::Backspace);
        typ(&mut a, "b");
        key(&mut a, Key::Enter);
        assert_eq!((a.editor().map.name.as_str(), a.file_name.as_deref()), ("b", None));
        assert_eq!(store.borrow().title, "RustyWorm 3D - b");
        ctrl(&mut a, 's', false);
        assert_eq!(a.dialog(), &Dialog::Name { text: "b".into(), then: None, selected: true });
    }

    #[test]
    fn dialogs_draw_on_every_preset() {
        let opens: [fn(&mut App); 4] = [|a| key(a, Key::Char('h')), |a| key(a, Key::Char('m')), |a| ctrl(a, 'o', false), |a| ctrl(a, 's', false)];
        for i in 0..PRESETS.len() {
            let (mut a, _) = app();
            key(&mut a, Key::Char(char::from(b'1' + i as u8)));
            let plain = a.draw().px.clone();
            for open in opens {
                open(&mut a);
                assert_ne!(a.dialog(), &Dialog::None);
                assert!(a.wants_frame());
                let shown = a.dialog().clone();
                assert_ne!(a.draw().px, plain, "{i}: {shown:?}");
                key(&mut a, Key::Esc);
                assert_eq!(a.dialog(), &Dialog::None);
            }
        }
    }
}
