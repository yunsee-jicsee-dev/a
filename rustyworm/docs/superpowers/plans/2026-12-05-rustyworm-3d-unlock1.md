# RustyWorm 3D — Unlock 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build unlock 1 of RustyWorm 3D: a CPU-drawn block world where you build, customize, save and load maps and release the verified connectome-driven robot, shipped as a static Raspberry Pi X11 program and as a single-file web version that share one Rust core.

**Architecture:** The terminal crate `rustyworm/` becomes a library (brain, wheel rules, a sense-to-plan `Mind`) plus its unchanged binary. The new crate `rustyworm/3d/` holds a platform-free core: map, physics, editor, renderer and UI, wrapped in an event-driven `App` that draws into a pixel buffer. The same crate also holds the native X11 front-end binary. `rustyworm/3d/web/` wraps the same core as a `wasm32-unknown-unknown` cdylib driven by a hand-written HTML/JS shell.

**Tech Stack:** Rust 2021 (rustc 1.97), x11rb 0.14 (native only, pure Rust), WebAssembly without wasm-bindgen, Python 3 (build helper), Node + Playwright/Chromium (web end-to-end test), Xvfb + ImageMagick `import` (native smoke test).

**Spec:** `rustyworm/docs/superpowers/specs/2026-12-05-rustyworm-3d-design.md`

## 한눈에 보기

1. 터미널판의 뇌 루프를 떼어 내 3D판과 같이 씁니다. 동작이 그대로인지 기록을 비교해 확인합니다.
2. 맵 모델, 맵 파일 형식, 기본 맵 4개를 만듭니다.
3. 격자 세상의 물리(초음파, 충돌, 먹이), 좌우 냄새, 로봇 실행을 만듭니다.
4. 스파이크의 그리기 엔진과 글꼴을 옮겨 옵니다.
5. 장면(블록, 바닥, 테두리, 먹이, 출발점, 미리 보기)과 로봇 A 모델을 만듭니다.
6. 마우스로 칸 고르기와 카메라를 만듭니다.
7. 편집 기능과 되돌리기를 만듭니다.
8. 앱 본체(모드, 마우스와 키, 패널)를 만듭니다.
9. 창들(도움말, 열기, 저장, 맵 설정, 확인)과 자동 저장을 만듭니다.
10. 파이판: X11 창, 파일 저장, 명령줄, 속도 측정
11. 웹판: 브라우저용 빌드, HTML 파일 하나, 브라우저 시험
12. 배포: 파이용 실행 파일, 웹 파일과 Claude 링크, README, 스파이크 삭제

## Global Constraints

- Everything lives under `rustyworm/`. License GPL-2.0-only. Branch `claude-and-jicsee/keen-meitner-0gtsta`.
- The brain is unchanged: `cargo test -p rustyworm` keeps passing and the terminal `--headless` output stays byte-identical (Task 1 golden files).
- Nothing outside the brain steers the robot. Smell only chooses which food neurons are stimulated (`FOOD`, `FOOD_LEFT` or `FOOD_RIGHT`).
- Native dependency: only `x11rb = "0.14"`, gated off wasm. No C libraries. Static musl builds for `aarch64-unknown-linux-musl` and `armv7-unknown-linux-musleabihf` with `RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld -C target-feature=+crt-static"`.
- Web: `wasm32-unknown-unknown`, no wasm-bindgen or npm. The output is one self-contained HTML file, `rustyworm/dist/rustyworm3d.html`, that also works from `file://`.
- Core code never calls `std::time`, `std::fs`, or `std::thread` when threads ≤ 1. The front-end passes those in.
- Units: 1 block = 20 cm. Reuse `rustyworm::world` constants: robot radius 10 cm, sonar max 300 cm, 0.12 cm/s and 0.8°/s per speed unit. Nose touch below 30 cm.
- Simulation: sim speed default ×2, range ×0.25–×64. Plans play in 0.05 s chunks.
- Map: 8–64 blocks a side (new map 24×24), 16 layers, a 16-colour palette per map, one start (45° steps), at most one food per ground cell, undo 1,000 steps.
- Size presets `[(320,200,2),(480,300,2),(640,400,1),(800,500,1),(960,600,1),(1280,800,1)]` on keys `1`–`6`. Native default is key `3` (640×400); web default is key `5` (960×600).
- Screen text is ASCII English in the 5×7 font. README text is Korean.
- Native maps: `~/rustyworm-maps/NAME.rwmap`, names matching `[A-Za-z0-9_-]{1,32}`. Saves are atomic and keep a `.bak`. Autosave every 30 s and on exit; resume the last map on start; the first run opens `classic`.
- Memory stays under 100 MB. A Zero 2 W must be able to run preset 1.
- Every commit message ends with the session's attribution trailer from the conversation.

## Review Focus

1. **Map files from other people.** Files from Windows (CRLF line endings, UTF-8 BOM, trailing spaces) and hand-edited or truncated files must open with warnings and never crash. Tests: Task 2 `crlf_and_bom_are_accepted`, `never_panics_on_garbage`.
2. **Long gaps between frames** (busy Pi, hidden browser tab, laptop sleep), especially at ×64: the app must not freeze while catching up. Test: Task 8 `huge_dt_is_capped`.
3. **Interrupted mouse gestures over VNC:** a button released outside the window, a release without a press, or Tab or a dialog opening mid-drag. None may leave a stuck drag or make a stray edit. Test: Task 8 `interrupted_drag_is_harmless`.
4. **Storage that fails** (full or read-only SD card, browser storage full or blocked in a sandboxed frame): show a message, keep the map in memory and marked unsaved, and never damage the existing file. Tests: Task 9 `failed_save_keeps_map_dirty`, Task 10 `write_failure_leaves_old_file`.
5. **A map with no free ground cell for the start,** or a start buried by a resize: the map opens and the robot spawns without a panic. Test: Task 2 `start_with_no_free_cell`.

---

### Task 1: Share the brain loop (library split and `Mind`)

**Files:**
- Create: `rustyworm/src/lib.rs`, `rustyworm/tests/headless_golden.rs`, `rustyworm/tests/golden/default_90s.txt`, `rustyworm/tests/golden/random7_90s.txt`
- Modify: `rustyworm/Cargo.toml` (add `[workspace]` with `exclude = ["spike3d"]`), `rustyworm/src/main.rs` (use the library; keep `mod render;`), `rustyworm/src/render.rs` (imports, `sim.mind.*` paths), `rustyworm/src/sim.rs`, `rustyworm/src/brain.rs`, `rustyworm/src/world.rs`

**Interfaces:**
- Produces:
```rust
// rustyworm::brain
pub const FOOD_LEFT: [&str; 4] = ["ADFL", "ASGL", "ASIL", "ASJL"];
pub const FOOD_RIGHT: [&str; 4] = ["ADFR", "ASGR", "ASIR", "ASJR"];
// rustyworm::world (make public, values unchanged)
pub const CM_PER_S_PER_SPEED: f64 = 0.12;
pub const DEG_PER_S_PER_SPEED: f64 = 0.8;
// rustyworm::sim
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Smell { Both, Left, Right }
pub struct Tick { pub stimulus: Stimulus, pub smell: Smell, pub sonar: f64, pub left: i32, pub right: i32, pub plan: Vec<Step> }
pub struct Mind { pub brain: Brain, pub last: Option<Tick>, pub nose_ticks: u64, pub food_ticks: u64 }
impl Mind {
    pub fn new() -> Mind;
    /// Today's Sim::think with the senses passed in: nose if sonar < NOSE_DISTANCE,
    /// else food through FOOD / FOOD_LEFT / FOOD_RIGHT by `smell`.
    pub fn think(&mut self, sonar: f64, smell: Smell) -> &Tick;
}
pub struct Sim { pub mind: Mind, pub world: World } // think() = mind.think(world.sonar(), Smell::Both)
```

- [ ] **Step 1: Record golden outputs with the current, untouched binary**

```bash
cd rustyworm && cargo build --release && mkdir -p tests/golden
./target/release/rustyworm --headless 90 > tests/golden/default_90s.txt
./target/release/rustyworm --headless 90 --random-room --seed 7 > tests/golden/random7_90s.txt
```

- [ ] **Step 2: Pin today's output** in `tests/headless_golden.rs`, then run `cargo test`. Expected: PASS.
```rust
fn run(args: &[&str]) -> String {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_rustyworm")).args(args).output().unwrap();
    assert!(o.status.success());
    String::from_utf8(o.stdout).unwrap()
}
#[test] fn default_room_unchanged() { assert_eq!(run(&["--headless", "90"]), include_str!("golden/default_90s.txt")); }
#[test] fn random_room_unchanged() { assert_eq!(run(&["--headless", "90", "--random-room", "--seed", "7"]), include_str!("golden/random7_90s.txt")); }
```
- [ ] **Step 3: Write the failing `Mind` tests** in `src/sim.rs`, then run `cargo test`. Expected: FAIL to compile (no `Mind`, `Smell` or `FOOD_LEFT` yet).
```rust
#[test] fn nose_wins_over_smell() { let mut m = Mind::new(); assert_eq!(m.think(10.0, Smell::Left).stimulus, Stimulus::Nose); }
#[test] fn left_smell_drives_left_cells_only() {
    let mut m = Mind::new(); let mut b = Brain::new();
    for _ in 0..40 {
        let t = m.think(300.0, Smell::Left); let (l, r) = (t.left, t.right);
        b.stimulate(&FOOD_LEFT); assert_eq!(b.tick(), (l, r));
    }
    assert_eq!(m.last.as_ref().unwrap().smell, Smell::Left);
}
```

- [ ] **Step 4: Implement the split.**
  - Add `src/lib.rs` (`pub mod brain; pub mod sim; pub mod world;`).
  - `main.rs` uses `rustyworm::{brain, sim, world}`.
  - Add `Smell`, `Mind` and `Tick.smell`. Make `Sim` a wrapper over `Mind`.
  - Update `s.brain`, `s.last`, `s.food_ticks` and `s.nose_ticks` to go through `s.mind` in `main.rs` and `render.rs`.
  - Add `[workspace]` with `exclude = ["spike3d"]` to `Cargo.toml`.
- [ ] **Step 5: Run `cargo test && cargo build --release`.** Expected: all tests PASS, including both golden files byte-for-byte.
- [ ] **Step 6: Commit** `rustyworm: share the brain loop as a library (Mind), outputs unchanged`.

---

### Task 2: Map model, map files and sample maps

**Files:**
- Create: `rustyworm/3d/Cargo.toml` (package `rustyworm3d`, edition 2021, GPL-2.0-only, dependency `rustyworm = { path = ".." }`), `rustyworm/3d/src/lib.rs`, `rustyworm/3d/src/map.rs`, `rustyworm/3d/src/mapfile.rs`, `rustyworm/3d/src/samples.rs`, `rustyworm/3d/maps/classic.rwmap`, `maze.rwmap`, `food-test.rwmap`, `playground.rwmap`
- Modify: `rustyworm/Cargo.toml` (`[workspace] members = ["3d"]`)

**Interfaces:**
- Produces:
```rust
// map.rs
pub const BLOCK_CM: f64 = 20.0;
pub const MIN_SIZE: usize = 8; pub const MAX_SIZE: usize = 64; pub const DEFAULT_SIZE: usize = 24;
pub const LAYERS: usize = 16; pub const PALETTE_LEN: usize = 16;
pub type Rgb = [u8; 3];
pub const DEFAULT_PALETTE: [Rgb; 16]; // 0 stone #9ea3ad, 1 brick #d96659, 2 gold #f2d959, 3 moss #73ad7a, 4 wood #a88057,
                                      // 5 orange #f29940, 6 blue #598cf2, 7 violet #b373e6, 8 teal #4dccbf, 9 white #ebebe0,
                                      // 10 charcoal #40424a, 11 red #cc3333, 12 pink #f59e94, 13 sand #dbcc9e,
                                      // 14 grass #8fbd75, 15 dark grass #82b06b (the spike's colours plus a few)
pub const DEFAULT_FLOOR: [u8; 2] = [14, 15]; // the spike's grass checker
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum SmellMode { Original, LeftRight }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Start { pub x: usize, pub z: usize, pub dir: u8 } // dir 0..8, 45° steps, 0 = +x
#[derive(Clone, PartialEq, Debug)]
pub struct Map { pub name: String, pub width: usize, pub depth: usize, pub palette: [Rgb; 16], pub floor: [u8; 2], pub smell: SmellMode, pub start: Start, /* private cells, food */ }
impl Map {
    pub fn new(name: &str, width: usize, depth: usize) -> Map; // sizes clamped to 8..=64; start (w/2, d/2, 0); Original
    pub fn in_bounds(&self, x: i64, layer: i64, z: i64) -> bool;
    pub fn block(&self, x: usize, layer: usize, z: usize) -> Option<u8>;
    pub fn set_block(&mut self, x: usize, layer: usize, z: usize, colour: Option<u8>);
    pub fn has_food(&self, x: usize, z: usize) -> bool;
    pub fn set_food(&mut self, x: usize, z: usize, on: bool);
    pub fn foods(&self) -> Vec<(usize, usize)>;
    pub fn food_count(&self) -> usize;
    pub fn block_count(&self) -> usize;
    pub fn ground_solid(&self, x: i64, z: i64) -> bool; // outside the map, or layer 0 holds a block
    pub fn ground_free(&self, x: usize, z: usize) -> bool; // no layer-0 block, no food, not the start
    pub fn fix_start(&mut self) -> bool; // if the start is out of bounds or on a layer-0 block or food, move it to the
                                         // nearest cell with neither (ties: smaller z, then x); returns true if moved;
                                         // with no such cell, clamp into bounds and leave it
    pub fn resized(&self, width: usize, depth: usize) -> Map; // keeps what fits, then fix_start()
    pub fn start_cm(&self) -> (f64, f64);  // cell centre in cm
    pub fn start_heading(&self) -> f64;    // dir × 45°, radians
}
// mapfile.rs
pub const HEADER: &str = "rustyworm-map 1";
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub struct Warning { pub line: usize, pub text: String } // Display: "line K: text" (just text when line is 0)
pub struct Loaded { pub map: Map, pub warnings: Vec<Warning> } // sorted by line
pub fn to_text(map: &Map) -> String;
pub fn from_text(text: &str) -> Result<Loaded, String>;
pub fn valid_name(name: &str) -> bool; // 1..=32 chars of [A-Za-z0-9_-]
pub fn clean_name(name: &str) -> String; // invalid chars → '-', trimmed to 32, empty → "untitled"
// samples.rs
pub const SAMPLE_NAMES: [&str; 4] = ["classic", "maze", "food-test", "playground"];
pub fn sample_text(name: &str) -> Option<&'static str>; // include_str!("../maps/NAME.rwmap")
pub fn sample(name: &str) -> Option<Map>;
```
File format, one item per line:

```
rustyworm-map 1
name NAME
size W D
floor C1 C2
palette I #rrggbb
smell original|left-right
start X Z DEG
food X Z
block X LAYER Z C
```
Parsing rules:
- Read in two passes, so that `size` applies wherever it appears.
- Strip a leading BOM. Accept CRLF line endings. Skip `#` comments and blank lines.
- The first meaningful line must be `rustyworm-map N`:
  - Missing → `Err("not a RustyWorm map")`.
  - N > 1 → `Err("this map was made by a newer RustyWorm (format N)")`.
- Text longer than `MAX_BYTES` → `Err`.
- An unknown keyword, a bad number or an out-of-range value → warning `line K: …`, and the line is skipped.
- Lines apply in file order once `size` is known. A `food` line on a cell with a layer-0 block, or a layer-0 `block` line on a cell with food, → warning, skipped (the later line loses).
- A missing `name` → `untitled`, with no warning.
- `start` takes degrees, as in the spec example (`start 12 12 90`); `dir` = DEG / 45. A DEG that is not a multiple of 45 is rounded to the nearest step, with a warning.
- A missing `size` → 24×24 with a warning.
- Invalid name characters → `clean_name`, with a warning.
- `fix_start()` → a warning if it moved the start.

`to_text` writes every palette line, then food in (z, x) order, then blocks in (layer, z, x) order.

**Sample maps:**
- **classic:** 25×15, start (5,7,0), no food, Original smell.
  - pillar: x 11..=12, z 6..=9, 3 high
  - shelf: x 17..=18, z 0..=5, 2 high
  - table: x 5..=9, z 12..=14, 1 high
- **maze:** 16×16, one-high walls with paths that can be walked.
- **food-test:** 20×12, start (3,6,0), food (13,6), smell left-right.
- **playground:** 24×24. The spike's pillars, brick L-wall, stairs, hedge and table, without the spike's border wall; food at the centre.

- [ ] **Step 1: Write the failing tests** in `map.rs`, `mapfile.rs` and `samples.rs`.

```rust
#[test] fn new_map_defaults() { let m = Map::new("t", 24, 24); assert_eq!((m.width, m.depth, m.block_count(), m.food_count()), (24, 24, 0, 0)); assert_eq!(m.start, Start { x: 12, z: 12, dir: 0 }); assert_eq!(m.smell, SmellMode::Original); }
#[test] fn new_map_clamps_size() { let m = Map::new("t", 3, 100); assert_eq!((m.width, m.depth), (8, 64)); }
#[test] fn ground_is_layer_zero_and_edges() { let mut m = Map::new("t", 24, 24); m.set_block(3, 1, 3, Some(0)); assert!(!m.ground_solid(3, 3)); m.set_block(1, 0, 2, Some(5)); assert!(m.ground_solid(1, 2)); assert!(m.ground_solid(-1, 0) && m.ground_solid(24, 0) && m.ground_solid(0, 24)); }
#[test] fn resize_keeps_fitting_blocks_and_moves_start() { let mut m = Map::new("t", 24, 24); m.set_block(2, 0, 2, Some(1)); m.set_block(20, 0, 20, Some(1)); m.start = Start { x: 20, z: 20, dir: 0 }; let r = m.resized(16, 16); assert_eq!(r.block(2, 0, 2), Some(1)); assert_eq!(r.block_count(), 1); assert!(r.start.x < 16 && r.start.z < 16 && !r.ground_solid(r.start.x as i64, r.start.z as i64)); }
#[test] fn start_with_no_free_cell() { let mut m = Map::new("t", 8, 8); for x in 0..8 { for z in 0..8 { m.set_block(x, 0, z, Some(0)); } } let t = to_text(&m); let l = from_text(&t).unwrap(); assert!(l.map.start.x < 8 && l.map.start.z < 8); let _ = m.resized(8, 8); }
#[test] fn round_trip() { /* blocks on layers 0,1,15, food, start (3,4,6), LeftRight, palette[7] = [1,2,3], floor [2,3] */ assert_eq!(from_text(&to_text(&m)).unwrap().map, m); }
#[test] fn rejects_non_map() { assert!(from_text("hello").is_err()); }
#[test] fn rejects_newer_format() { assert!(from_text("rustyworm-map 2\n").unwrap_err().contains("newer")); }
#[test] fn skips_bad_lines_with_warnings() { let l = from_text("rustyworm-map 1\nsize 10 10\nblock 1 0 1 3\nblock 99 0 1 3\nfrobnicate 1\nblock x y z\n").unwrap(); assert_eq!(l.map.block_count(), 1); assert_eq!(l.warnings.iter().map(|w| w.line).collect::<Vec<_>>(), vec![4, 5, 6]); }
#[test] fn conflicting_lines_are_skipped() { let l = from_text("rustyworm-map 1\nsize 10 10\nblock 2 0 2 1\nfood 2 2\nfood 3 3\nblock 3 0 3 1\nblock 3 1 3 1\n").unwrap(); assert_eq!(l.map.foods(), vec![(3, 3)]); assert_eq!((l.map.block(2, 0, 2), l.map.block(3, 0, 3), l.map.block(3, 1, 3)), (Some(1), None, Some(1))); assert_eq!(l.warnings.iter().map(|w| w.line).collect::<Vec<_>>(), vec![4, 6]); }
#[test] fn size_after_blocks_still_works() { let l = from_text("rustyworm-map 1\nblock 9 0 9 1\nsize 12 12\n").unwrap(); assert_eq!(l.map.block(9, 0, 9), Some(1)); }
#[test] fn crlf_and_bom_are_accepted() { let l = from_text("\u{feff}rustyworm-map 1\r\nsize 10 10 \r\nblock 1 0 1 2\r\n").unwrap(); assert!(l.warnings.is_empty()); assert_eq!(l.map.block(1, 0, 1), Some(2)); }
#[test] fn oversized_rejected() { assert!(from_text(&"#".repeat(MAX_BYTES + 1)).is_err()); }
#[test] fn never_panics_on_garbage() { /* 500 inputs from a fixed xorshift: header + 1..20 lines of random tokens drawn from keywords, numbers (incl. negative, huge), '#rrggbb', junk. Every Ok map keeps the ground rules: no cell has both food and a layer-0 block, and the start cell has neither while any cell is free of both. */ }
#[test] fn names() { assert!(valid_name("my-room_2")); for n in ["", "a b", "한글", &"x".repeat(33)] { assert!(!valid_name(n)); } assert_eq!(clean_name("my room"), "my-room"); }
#[test] fn samples_load_cleanly() { for n in SAMPLE_NAMES { let l = from_text(sample_text(n).unwrap()).unwrap(); assert!(l.warnings.is_empty(), "{n}: {:?}", l.warnings); assert_eq!(l.map.name, n); } }
#[test] fn classic_matches_terminal_room() { let m = sample("classic").unwrap(); assert_eq!((m.width, m.depth), (25, 15)); for (x, z) in [(11, 6), (12, 9), (17, 0), (18, 5), (5, 12), (9, 14)] { assert!(m.ground_solid(x, z)); } assert_eq!(m.start, Start { x: 5, z: 7, dir: 0 }); }
#[test] fn food_test_layout() { let m = sample("food-test").unwrap(); assert_eq!(m.foods(), vec![(13, 6)]); assert_eq!(m.start, Start { x: 3, z: 6, dir: 0 }); assert_eq!(m.smell, SmellMode::LeftRight); }
```

- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL to compile (modules empty).
- [ ] **Step 3: Implement `map.rs`, `mapfile.rs`, `samples.rs` and the four `.rwmap` files.** Store cells as a `Vec<u8>` of `width*depth*LAYERS`, where 0 = empty and c+1 = colour c.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: map model, .rwmap format, four sample maps`.

---

### Task 3: Grid physics, smell and robot runs

**Files:**
- Create: `rustyworm/3d/src/world3d.rs`, `rustyworm/3d/src/smell.rs`, `rustyworm/3d/src/run.rs`

**Interfaces:**
- Consumes: Task 1 `Mind`, `Smell`, `Step`, `Tick`, `Motion` and the world constants; Task 2 `Map`.
- Produces:
```rust
// world3d.rs   (cm; heading in radians, 0 = +x, LeftRot increases it, forward = (cos h, -sin h) in (x, z))
pub const FOOD_REACH_CM: f64 = 14.0; // ROBOT_RADIUS + 4
pub struct Body { pub x: f64, pub z: f64, pub heading: f64, pub motion: Motion, pub speed: u32, pub odometer: f64, pub bumps: u64 }
impl Body {
    pub fn at_start(map: &Map) -> Body;              // start_cm, start_heading, Stop, speed 120
    pub fn forward(&self) -> (f64, f64);
    pub fn sonar(&self, map: &Map) -> f64;           // terminal World::sonar on the grid: 1 cm steps from the front
    pub fn step(&mut self, map: &Map, dt: f64);      // terminal World::step with grid collision
    pub fn eat(&self, map: &Map, eaten: &mut BTreeSet<(usize, usize)>) -> u32; // uneaten food whose cell centre is within FOOD_REACH_CM
    pub fn overlaps_cell(&self, x: usize, z: usize) -> bool; // robot circle overlaps that cell's square (touching is not overlapping)
}
pub fn blocked(map: &Map, x: f64, z: f64) -> bool;   // circle of ROBOT_RADIUS overlaps the edge or a layer-0 block; touching exactly is free
// smell.rs
pub const DECAY_CM: f64 = 100.0;  pub const TIE: f64 = 0.01;
pub fn nostrils(body: &Body) -> [(f64, f64); 2];      // left, right: centre + forward·8 ± left·6 (left = (-sin h, -cos h))
pub fn smell(body: &Body, foods: &[(f64, f64)], mode: SmellMode) -> Smell; // Σ exp(-d/DECAY_CM) per nostril; >(1+TIE)× wins; else Both
// run.rs
pub const DT: f64 = 0.05;
pub struct Run { pub body: Body, pub mind: Mind, pub eaten: BTreeSet<(usize, usize)>, pub time: f64, pub thoughts: u64, /* plan queue, wait_left, budget */ }
impl Run {
    pub fn new(map: &Map) -> Run;
    pub fn reset(&mut self, map: &Map);
    pub fn advance(&mut self, map: &Map, sim_seconds: f64);
    pub fn last(&self) -> Option<&Tick>;
    pub fn foods_left(&self, map: &Map) -> Vec<(f64, f64)>; // cm centres of uneaten food
}
pub fn headless(map: &Map, seconds: f64, out: &mut dyn std::io::Write) -> std::io::Result<()>;
// one line per thought: "t={:7.2} {NOSE|FOOD} smell {both|left|right} sonar {:3.0} L {:+5} R {:+5} -> {motion} at ({:6.1},{:6.1}) heading {:3.0} eaten {}"
// last line: "done: {t:.1} s, {thoughts} thoughts, moved {m:.2} m, {bumps} bumps, ate {n} of {total}"
```
`advance` must give the same result however the time is split across calls:
```
budget += sim_seconds
loop:
  if wait_left > 1e-9:
      chunk = min(wait_left, DT); if budget + 1e-9 < chunk: break   # 1e-9 absorbs float drift, so every split runs the same
      body.step(map, chunk); body.eat(map, &mut eaten); wait_left -= chunk; budget -= chunk; time += chunk
  else match queue.pop_front():
      Speed(v) → body.speed = v.min(255); Go(m) → body.motion = m; Wait(t) → wait_left = t
      None → let s = smell(&body, &foods_left(map), map.smell); let tick = mind.think(body.sonar(map), s);
             queue.extend(tick.plan.clone()); thoughts += 1
```

- [ ] **Step 1: Write the failing tests.**
```rust
fn room(w: usize) -> Map { Map::new("t", w, w) }
fn body_at(x: f64, z: f64, h_deg: f64) -> Body { Body { x, z, heading: h_deg.to_radians(), motion: Motion::Stop, speed: 150, odometer: 0.0, bumps: 0 } }
#[test] fn sonar_hits_block_ahead() { let mut m = room(24); m.set_block(10, 0, 5, Some(0)); assert!((body_at(110.0, 110.0, 0.0).sonar(&m) - 80.0).abs() <= 1.0); }
#[test] fn sonar_sees_edge_not_food_or_upper_blocks() { let mut m = room(16); m.set_block(8, 1, 5, Some(0)); m.set_food(9, 5, true); assert!((body_at(110.0, 110.0, 0.0).sonar(&m) - 200.0).abs() <= 1.0); }
#[test] fn cannot_drive_through_block() { let mut m = room(24); m.set_block(7, 0, 5, Some(0)); let mut b = body_at(110.0, 110.0, 0.0); b.motion = Motion::Fwd; for _ in 0..100 { b.step(&m, 0.05); } assert!(b.x <= 130.0 + 1e-9 && b.bumps > 0); }
#[test] fn cannot_leave_map() { let m = room(24); let mut b = body_at(30.0, 110.0, 180.0); b.motion = Motion::Fwd; for _ in 0..100 { b.step(&m, 0.05); } assert!(b.x >= 10.0); }
#[test] fn turning_left_faces_north() { let m = room(24); let mut b = body_at(200.0, 200.0, 0.0); b.motion = Motion::LeftRot; for _ in 0..15 { b.step(&m, 0.05); } let (fx, fz) = b.forward(); assert!(fx.abs() < 0.02 && (fz + 1.0).abs() < 0.02); }
#[test] fn eats_food_on_touch() { let mut m = room(24); m.set_food(7, 5, true); let mut b = body_at(110.0, 110.0, 0.0); b.motion = Motion::Fwd; let mut e = BTreeSet::new(); for _ in 0..60 { b.step(&m, 0.05); b.eat(&m, &mut e); } assert!(e.contains(&(7, 5))); assert!(m.has_food(7, 5)); }
#[test] fn smell_sides() { let b = body_at(200.0, 200.0, 0.0); let lr = SmellMode::LeftRight;
    assert_eq!(smell(&b, &[(200.0, 100.0)], lr), Smell::Left); assert_eq!(smell(&b, &[(200.0, 300.0)], lr), Smell::Right);
    assert_eq!(smell(&b, &[(400.0, 200.0)], lr), Smell::Both); assert_eq!(smell(&b, &[], lr), Smell::Both);
    assert_eq!(smell(&b, &[(200.0, 100.0)], SmellMode::Original), Smell::Both); }
#[test] fn run_is_frame_rate_independent() { let m = sample("classic").unwrap(); let (mut a, mut b, mut c) = (Run::new(&m), Run::new(&m), Run::new(&m));
    a.advance(&m, 60.0); for _ in 0..1200 { b.advance(&m, 0.05); } for s in [0.013, 7.0, 0.5, 22.487, 30.0] { c.advance(&m, s); }
    for r in [&b, &c] { assert_eq!((r.body.x, r.body.z, r.body.heading, r.thoughts), (a.body.x, a.body.z, a.body.heading, a.thoughts)); } }
#[test] fn robot_moves_and_stays_out_of_walls() { for n in SAMPLE_NAMES { let m = sample(n).unwrap(); let mut r = Run::new(&m); for _ in 0..360 { r.advance(&m, 0.5); assert!(!blocked(&m, r.body.x, r.body.z), "{n}"); } assert!(r.thoughts > 20 && r.body.odometer > 50.0, "{n}"); } }
#[test] fn reset_restores_start_and_food() { let m = sample("food-test").unwrap(); let mut r = Run::new(&m); r.eaten.insert((13, 6)); r.advance(&m, 20.0); r.reset(&m); assert!(r.eaten.is_empty() && r.time == 0.0 && r.thoughts == 0 && r.mind.last.is_none() && r.body.bumps == 0 && r.body.odometer == 0.0); assert_eq!((r.body.x, r.body.z), m.start_cm()); }
#[test] fn headless_prints_summary() { let m = sample("classic").unwrap(); let mut out = Vec::new(); headless(&m, 10.0, &mut out).unwrap(); let s = String::from_utf8(out).unwrap(); assert!(s.lines().last().unwrap().starts_with("done:")); }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL (missing items).
- [ ] **Step 3: Implement** `world3d.rs`, `smell.rs` and `run.rs` as specified. `sonar`, `step` and the trail-free movement mirror `rustyworm/src/world.rs`, with `blocked` and the solid test on the grid.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: grid physics, left/right smell, frame-rate-independent runs`.

---

### Task 4: Renderer and font (moved from the spike)

**Files:**
- Create: `rustyworm/3d/src/math.rs`, `rustyworm/3d/src/render.rs`, `rustyworm/3d/src/font.rs`
- Source to move: `rustyworm/spike3d/src/main.rs`
  - `V3`: lines 52–100
  - `Quad`: 102–111
  - `Cam`: 262–284
  - `SV`/`Tri`/`emit`: 285–352
  - `pack`: 353–359
  - `render_band`/`raster`: 360–425
  - `Frame`: 426–465
  - `upscale2`: 490–504
  - font: 505–612

**Interfaces:**
- Produces:
```rust
// math.rs
#[derive(Clone, Copy, PartialEq, Debug, Default)] pub struct V3 { pub x: f32, pub y: f32, pub z: f32 }
pub const fn v3(x: f32, y: f32, z: f32) -> V3;
impl V3 { pub fn add(self, o: V3) -> V3; pub fn sub(self, o: V3) -> V3; pub fn mul(self, k: f32) -> V3; pub fn dot(self, o: V3) -> f32; pub fn cross(self, o: V3) -> V3; pub fn norm(self) -> V3; pub fn len(self) -> f32; }
// render.rs  (block units; spike's lighting, outline, fog 24/22, sky gradient, near plane 0.2)
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Pattern { Flat, Checker { tiles_u: f32, tiles_v: f32, rgb2: [f32; 3] } }
#[derive(Clone, Copy, Debug)] pub struct Quad { pub p: [V3; 4], pub n: V3, pub rgb: [f32; 3], pub border: f32, pub border_k: f32, pub pattern: Pattern }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct PixelFormat { pub r_shift: u32, pub g_shift: u32, pub b_shift: u32, pub alpha: u32 }
impl PixelFormat {
    pub const XRGB: PixelFormat; // {16, 8, 0, 0}: X11 TrueColor
    pub const XBGR: PixelFormat; // {0, 8, 16, 0}: X11 with red_mask 0xff (the spike's `bgr`)
    pub const RGBA: PixelFormat; // {0, 8, 16, 0xFF00_0000}: canvas ImageData
    pub fn pack(self, rgb: [f32; 3]) -> u32; // components 0..=255
    pub fn pack8(self, rgb: [u8; 3]) -> u32;
}
pub struct Cam { /* eye, right, up, fwd, f, cx, cy */ }
impl Cam {
    pub fn look(eye: V3, target: V3, fov_deg: f32, w: usize, h: usize) -> Cam;
    pub fn eye(&self) -> V3;
    pub fn project(&self, p: V3) -> Option<(f32, f32)>; // None behind the near plane
    pub fn ray(&self, sx: f32, sy: f32) -> V3;          // unit direction through pixel (sx, sy)
}
pub struct Frame { pub w: usize, pub h: usize, pub px: Vec<u32>, pub format: PixelFormat, /* zbuf, sky */ }
impl Frame { pub fn new(w: usize, h: usize, format: PixelFormat) -> Frame; pub fn render(&mut self, quads: &[Quad], cam: &Cam, threads: usize); }
pub fn upscale2(src: &[u32], w: usize, h: usize, dst: &mut Vec<u32>);
// font.rs  (spike 5×7 glyphs, 6×9 cell)
pub const CHAR_W: i32 = 6; pub const CHAR_H: i32 = 9;
pub fn text(f: &mut Frame, x: i32, y: i32, s: &str, rgb: [u8; 3]); // clips; unknown chars draw as '?'
pub fn text_width(s: &str) -> i32;
pub fn fill(f: &mut Frame, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]);
pub fn darken(f: &mut Frame, x: i32, y: i32, w: i32, h: i32); // ((p >> 1) & 0x7F7F7F7F) | alpha
pub fn outline(f: &mut Frame, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]);
```
`Checker`: the tile is `floor(u·tiles_u) + floor(v·tiles_v)`; even → `rgb`, odd → `rgb2`. The border is measured on `fract(u·tiles_u)` and `fract(v·tiles_v)`.

- [ ] **Step 1: Write the failing tests** in `render.rs` and `font.rs`.
```rust
fn wall() -> Vec<Quad> { /* one 2×2 quad facing the camera at z = -5 */ }
#[test] fn renders_quad_in_front() { let mut f = Frame::new(64, 40, PixelFormat::XRGB); let c = Cam::look(v3(0.,0.,0.), v3(0.,0.,-1.), 55.0, 64, 40); let sky_mid = { f.render(&[], &c, 1); f.px[20 * 64 + 32] }; f.render(&wall(), &c, 1); assert_ne!(f.px[20 * 64 + 32], sky_mid); assert_eq!(f.px[0], { let mut g = Frame::new(64, 40, PixelFormat::XRGB); g.render(&[], &c, 1); g.px[0] }); }
#[test] fn threads_do_not_change_pixels() { /* same scene at 1 and 4 threads → identical px */ }
#[test] fn rgba_has_alpha() { assert_eq!(PixelFormat::RGBA.pack8([255, 0, 0]), 0xFF00_00FF); assert_eq!(PixelFormat::XRGB.pack8([255, 0, 0]), 0x00FF_0000); }
#[test] fn project_and_ray_agree() { let c = Cam::look(v3(3., 8., 9.), v3(0., 0., 0.), 55.0, 640, 400); let p = v3(1., 0.5, -2.); let (sx, sy) = c.project(p).unwrap(); let d = c.ray(sx, sy); let to = p.sub(c.eye()); assert!(to.norm().sub(d).len() < 1e-3); }
#[test] fn checker_alternates() { /* floor quad 4×4 tiles seen from above: pixels in tile (0,0) and (1,0) differ, (0,0) and (1,1) equal */ }
#[test] fn text_draws_and_clips() { let mut f = Frame::new(20, 10, PixelFormat::XRGB); text(&mut f, 1, 1, "A", [255,255,255]); assert!(f.px.iter().any(|&p| p == 0x00FF_FFFF)); text(&mut f, 18, 8, "WWW", [255,255,255]); text(&mut f, -50, -50, "x", [1,2,3]); }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Move the spike code** into the three modules.
  - Replace `bgr: bool` with `PixelFormat`.
  - Add `Pattern::Checker`, `Cam::look`, `Cam::project` and `Cam::ray`.
  - `Frame::render` takes quads and the camera and does the spike's `emit` internally.
  - Keep the spike's single-thread path, so threads ≤ 1 never spawn.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: CPU renderer and font from the spike`.

---

### Task 5: Scene building and the robot A model

**Files:**
- Create: `rustyworm/3d/src/scene.rs`, `rustyworm/3d/src/robot.rs`

**Interfaces:**
- Consumes: Task 2 `Map`; Task 3 `Body`; Task 4 `Quad`, `V3`.
- Produces:
```rust
// scene.rs  (world block units: cell (x, layer, z) spans [x, x+1] × [layer, layer+1] × [z, z+1])
pub const BLOCK_BORDER: f32 = 0.06; pub const BLOCK_BORDER_K: f32 = 0.75;
#[derive(Clone, Debug, PartialEq)]
pub enum Ghost { None, Blocks { cells: Vec<(usize, usize, usize)>, colour: u8 }, Erase { cells: Vec<(usize, usize, usize)> }, Food { x: usize, z: usize }, Start { x: usize, z: usize, dir: u8 } }
#[derive(Clone, Copy, Default)] pub struct Skip { pub top: bool, pub bottom: bool, pub east: bool, pub west: bool, pub south: bool, pub north: bool }
pub struct SceneInput<'a> { pub map: &'a Map, pub eaten: &'a BTreeSet<(usize, usize)>, pub body: Option<&'a Body>, pub beam: Option<f64>, pub show_start: bool, pub ghost: &'a Ghost }
pub fn build(input: &SceneInput, out: &mut Vec<Quad>);
pub fn add_box(out: &mut Vec<Quad>, lo: V3, hi: V3, rgb: [f32; 3], border: f32, border_k: f32, skip: Skip);
pub fn rgb(c: [u8; 3]) -> [f32; 3];
// robot.rs
pub const ROBOT_SCALE: f32 = 0.9;
pub const EYE_RGB: [f32; 3] = [0.80, 0.82, 0.85]; // likewise BODY_RGB, PLATE_RGB, WHEEL_RGB, WHEEL_CAP_RGB, BOARD_RGB, EYE_CAP_RGB
pub fn robot(x: f32, z: f32, heading: f32, out: &mut Vec<Quad>); // x, z in blocks; heading as Body
```
What `build` emits:
- **Floor:** one floor quad over the map with `Checker { tiles_u: W, tiles_v: D, rgb2: palette[floor[1]] }`, `rgb` = palette[floor[0]], border 0.02, k 0.9.
- **Fence:** a fence 0.3 blocks thick and 1 high outside each edge, colour (0.35, 0.36, 0.40).
- **Blocks:** palette colour, `BLOCK_BORDER` and `BLOCK_BORDER_K`. Skip a face whose neighbour cell holds a block. Layer-0 blocks never get a bottom face.
- **Food:** uneaten food as a 0.36 wide, 0.3 high cube (5 faces), in the spike's colour (0.55, 0.95, 0.35).
- **Start arrow:** only when `show_start` is set, as flat quads at y 0.02, colour (1.0, 0.85, 0.2).
- **Robot:** when there is a body.
- **Sonar beam:** when `beam` is set, two thin quads (horizontal and vertical) from the eyes, length `beam` cm / 20. Red when under 30 cm, cyan otherwise.
- **Ghost cells:**
  - `Blocks`: palette colour ×0.5 + 0.5, border_k 0.4.
  - `Erase`: those blocks tinted rgb×0.4 + (0.6, 0, 0).

Robot geometry follows the table in spec §5.4, scaled by `ROBOT_SCALE` and built like the approved mock:
- An oriented box helper centred on its `f` offset, and a closed 14-segment cylinder. The table's offsets are cylinder centres, so the eyes span f 0.48–0.56.
- Borders: body 0.04 / k 0.8, top plate 0.05 / k 0.85, other parts none.
- Eye lens caps are (0.35, 0.37, 0.40).

- [ ] **Step 1: Write the failing tests.**
```rust
fn count(m: &Map, eaten: &BTreeSet<(usize, usize)>) -> usize { let mut q = Vec::new(); build(&SceneInput { map: m, eaten, body: None, beam: None, show_start: false, ghost: &Ghost::None }, &mut q); q.len() }
#[test] fn neighbour_faces_are_culled() { let e = BTreeSet::new(); let mut m = Map::new("t", 8, 8); let base = count(&m, &e); m.set_block(2, 0, 2, Some(0)); assert_eq!(count(&m, &e) - base, 5); m.set_block(3, 0, 2, Some(0)); assert_eq!(count(&m, &e) - base, 8); }
#[test] fn floating_block_has_bottom() { let e = BTreeSet::new(); let mut m = Map::new("t", 8, 8); let base = count(&m, &e); m.set_block(2, 3, 2, Some(0)); assert_eq!(count(&m, &e) - base, 6); }
#[test] fn eaten_food_not_drawn() { let mut m = Map::new("t", 8, 8); m.set_food(1, 1, true); let mut e = BTreeSet::new(); let a = count(&m, &e); e.insert((1, 1)); assert_eq!(a - count(&m, &e), 5); }
#[test] fn robot_fits_its_circle() { let mut q = Vec::new(); robot(5.0, 5.0, 0.7, &mut q); for p in q.iter().flat_map(|q| q.p) { assert!(((p.x - 5.0).powi(2) + (p.z - 5.0).powi(2)).sqrt() <= 0.53 && p.y >= -1e-4 && p.y <= 0.45); } } // eye fronts reach 0.523 after scaling
#[test] fn robot_faces_heading() { let mut q = Vec::new(); robot(0.0, 0.0, 0.0, &mut q); let eyes: Vec<_> = q.iter().filter(|q| q.rgb == EYE_RGB).flat_map(|q| q.p).collect(); assert!(!eyes.is_empty() && eyes.iter().all(|p| p.x > 0.35)); }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement** `scene.rs` and `robot.rs`.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS. Render `sample("playground")` with the robot to a PPM through a temporary test helper, convert it with ImageMagick (`convert shot.ppm shot.png`), and look at it.
- [ ] **Step 5: Commit** `rustyworm3d: scene from maps, robot A model`.

---

### Task 6: Picking and cameras

**Files:**
- Create: `rustyworm/3d/src/pick.rs`, `rustyworm/3d/src/camera.rs`

**Interfaces:**
- Produces:
```rust
// pick.rs   (block units)
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Face { Top, Bottom, East, West, South, North } // East = +x, South = +z
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Hit { Block { x: usize, layer: usize, z: usize, face: Face }, Floor { x: usize, z: usize } }
pub fn pick(map: &Map, origin: V3, dir: V3) -> Option<Hit>;    // Amanatides–Woo DDA over the map box [0,W]×[0,LAYERS]×[0,D]; floor plane y = 0
pub fn place_cell(map: &Map, hit: Hit) -> Option<(usize, usize, usize)>; // Floor → (x,0,z); Block → neighbour across `face` if in bounds
pub fn plane_cell(map: &Map, origin: V3, dir: V3, y: f32) -> Option<(usize, usize)>; // where the ray meets plane y, clamped to the map
// camera.rs
pub struct Orbit { pub target: V3, pub yaw: f32, pub pitch: f32, pub dist: f32 }
impl Orbit {
    pub fn framing(w: usize, d: usize) -> Orbit; // target = map centre, yaw 35°, pitch 50°, dist = 0.9 × diagonal + 4
    pub fn eye(&self) -> V3;
    pub fn turn(&mut self, dyaw: f32, dpitch: f32); // pitch clamped to [10°, 89°]
    pub fn pan(&mut self, right: f32, forward: f32); // blocks, along the ground
    pub fn zoom(&mut self, steps: f32);              // dist × 0.9^steps, clamped [3, 150]
}
pub struct Follow { pub eye: V3, pub target: V3 }
impl Follow { pub fn new(x: f32, z: f32, heading: f32) -> Follow; pub fn update(&mut self, x: f32, z: f32, heading: f32, dt: f32); } // 4 behind, 2.5 up, look 1.5 ahead; exponential smoothing 4/s
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum CamMode { Orbit, Follow }
pub const FOV_DEG: f32 = 55.0;
```

- [ ] **Step 1: Write the failing tests.**
```rust
fn down() -> V3 { v3(0., -1., 0.) }
#[test] fn straight_down_hits_floor() { let m = Map::new("t", 8, 8); assert_eq!(pick(&m, v3(3.5, 10., 4.5), down()), Some(Hit::Floor { x: 3, z: 4 })); }
#[test] fn straight_down_hits_top() { let mut m = Map::new("t", 8, 8); m.set_block(3, 0, 4, Some(0)); assert_eq!(pick(&m, v3(3.5, 10., 4.5), down()), Some(Hit::Block { x: 3, layer: 0, z: 4, face: Face::Top })); }
#[test] fn side_ray_hits_west_face() { let mut m = Map::new("t", 8, 8); m.set_block(5, 0, 4, Some(0)); assert_eq!(pick(&m, v3(-3., 0.5, 4.5), v3(1., 0., 0.)), Some(Hit::Block { x: 5, layer: 0, z: 4, face: Face::West })); }
#[test] fn upward_ray_misses() { let m = Map::new("t", 8, 8); assert_eq!(pick(&m, v3(3.5, 1., 4.5), v3(0., 1., 0.)), None); }
#[test] fn place_cells() { let m = Map::new("t", 8, 8);
    assert_eq!(place_cell(&m, Hit::Block { x: 3, layer: 0, z: 4, face: Face::Top }), Some((3, 1, 4)));
    assert_eq!(place_cell(&m, Hit::Block { x: 5, layer: 0, z: 4, face: Face::West }), Some((4, 0, 4)));
    assert_eq!(place_cell(&m, Hit::Block { x: 7, layer: 0, z: 4, face: Face::East }), None);
    assert_eq!(place_cell(&m, Hit::Block { x: 1, layer: 15, z: 1, face: Face::Top }), None); }
#[test] fn plane_cell_clamps() { let m = Map::new("t", 8, 8); assert_eq!(plane_cell(&m, v3(3.5, 10., 4.5), down(), 2.0), Some((3, 4))); assert_eq!(plane_cell(&m, v3(30.5, 10., 4.5), down(), 0.0), Some((7, 4))); }
#[test] fn framing_sees_whole_map() { for (w, d) in [(8, 8), (24, 24), (64, 16), (64, 64)] { let o = Orbit::framing(w, d); let c = Cam::look(o.eye(), o.target, FOV_DEG, 640, 400); for p in [v3(0.,0.,0.), v3(w as f32,0.,0.), v3(0.,0.,d as f32), v3(w as f32,0.,d as f32)] { let (x, y) = c.project(p).unwrap(); assert!(x >= 0. && x < 640. && y >= 0. && y < 400.); } } }
#[test] fn orbit_limits() { let mut o = Orbit::framing(24, 24); o.turn(0., 10.); assert!(o.pitch <= 89f32.to_radians() + 1e-6); o.turn(0., -10.); assert!(o.pitch >= 10f32.to_radians() - 1e-6); o.zoom(-100.); assert!(o.dist <= 150.); o.zoom(100.); assert!(o.dist >= 3.); }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement** `pick.rs` and `camera.rs`. If `framing_sees_whole_map` fails for 64×16 at the given distance formula, raise the factor until it passes, and keep the formula in a doc comment.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: mouse picking and cameras`.

---

### Task 7: Editor and undo

**Files:**
- Create: `rustyworm/3d/src/edit.rs`

**Interfaces:**
- Consumes: Task 2 `Map`, `Start`, `SmellMode`; Task 6 `Hit`.
- Produces:
```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Tool { Block, Food, Start }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Brush { pub tool: Tool, pub colour: u8, pub height: u8 } // height 1..=8
pub const MAX_UNDO: usize = 1000;
#[derive(Clone, Debug, Default, PartialEq)] pub struct Outcome { pub changed: usize, pub skipped: usize, pub message: Option<String> }
pub struct Editor { pub map: Map, pub dirty: bool, /* undo, redo: Vec<Change>; Change = Vec<Edit>; Edit = Block{..before,after} | Food{..} | Start{..} | Smell{..} | Whole{before: Box<Map>, after: Box<Map>} */ }
impl Editor {
    pub fn new(map: Map) -> Editor;
    /// Inclusive rectangle (any corner order) on `layer`, `height` layers up (clipped at LAYERS).
    /// Skips layer-0 cells holding food or the start, and cells where robot(x, z) is true. One undo step.
    pub fn place_blocks(&mut self, a: (usize, usize), b: (usize, usize), layer: usize, colour: u8, height: u8, robot: &dyn Fn(usize, usize) -> bool) -> Outcome;
    /// Clears blocks at layers >= from_layer in the rectangle, and food too when from_layer == 0.
    pub fn erase_blocks(&mut self, a: (usize, usize), b: (usize, usize), from_layer: usize) -> Outcome;
    pub fn erase_at(&mut self, hit: Hit) -> Outcome; // a block → remove it; a floor cell with food → remove the food
    pub fn place_food(&mut self, x: usize, z: usize) -> Outcome; // refused on a layer-0 block or the start
    pub fn set_start(&mut self, x: usize, z: usize, dir: u8) -> Outcome; // refused on a layer-0 block or food
    pub fn toggle_smell(&mut self) -> Outcome;
    pub fn replace_map(&mut self, map: Map) -> Outcome; // settings and resize, as one undo step
    pub fn undo(&mut self, robot: &dyn Fn(usize, usize) -> bool) -> Outcome; // refused when it would put a layer-0 block on the robot
    pub fn redo(&mut self, robot: &dyn Fn(usize, usize) -> bool) -> Outcome;
    pub fn can_undo(&self) -> bool; pub fn can_redo(&self) -> bool;
}
```
Messages (substrings that tests check):
- A skip because of the robot → `"robot"`.
- The first food on an `Original` map switches it to `LeftRight` in the same undo step → `"smell: left/right (food placed)"`.
- A refused undo → `"can't undo: the robot is in the way"`.

Any change sets `dirty = true` and clears the redo stack. Keep at most `MAX_UNDO` steps, dropping the oldest.

- [ ] **Step 1: Write the failing tests.**
```rust
fn ed() -> Editor { Editor::new(Map::new("t", 24, 24)) }
fn none(_: usize, _: usize) -> bool { false }
#[test] fn column_with_height_and_undo() { let mut e = ed(); assert_eq!(e.place_blocks((2, 2), (2, 2), 0, 4, 3, &none).changed, 3); assert!(e.dirty); assert_eq!(e.map.block(2, 2, 2), Some(4)); e.undo(&none); assert_eq!(e.map.block_count(), 0); e.redo(&none); assert_eq!(e.map.block_count(), 3); }
#[test] fn rectangle_any_corner_order() { let mut e = ed(); e.place_blocks((3, 2), (1, 1), 0, 0, 1, &none); assert_eq!(e.map.block_count(), 6); }
#[test] fn height_clipped_at_top() { let mut e = ed(); assert_eq!(e.place_blocks((1, 1), (1, 1), 14, 0, 5, &none).changed, 2); }
#[test] fn skips_robot_food_and_start() { let mut e = ed(); e.map.set_food(1, 1, true); let s = e.map.start; let o = e.place_blocks((0, 0), (2, 2), 0, 0, 1, &|x, z| (x, z) == (2, 2)); assert_eq!((o.changed, o.skipped), (7, 2)); assert!(o.message.unwrap().contains("robot")); let o = e.place_blocks((s.x, s.z), (s.x, s.z), 0, 0, 1, &none); assert_eq!(o.changed, 0); }
#[test] fn food_rules_and_smell_switch() { let mut e = ed(); e.place_blocks((4, 4), (4, 4), 0, 0, 1, &none); assert_eq!(e.place_food(4, 4).changed, 0); let o = e.place_food(6, 6); assert_eq!(e.map.smell, SmellMode::LeftRight); assert!(o.message.unwrap().contains("left/right")); e.undo(&none); assert_eq!((e.map.has_food(6, 6), e.map.smell), (false, SmellMode::Original)); e.redo(&none); assert_eq!(e.map.smell, SmellMode::LeftRight); e.toggle_smell(); e.place_food(7, 7); assert_eq!(e.map.smell, SmellMode::Original); }
#[test] fn start_rules() { let mut e = ed(); e.map.set_food(3, 3, true); assert_eq!(e.set_start(3, 3, 2).changed, 0); assert_eq!(e.set_start(5, 5, 2).changed, 1); assert_eq!(e.map.start, Start { x: 5, z: 5, dir: 2 }); e.undo(&none); assert_eq!(e.map.start, Start { x: 12, z: 12, dir: 0 }); }
#[test] fn undo_refused_when_robot_in_the_way() { let mut e = ed(); e.place_blocks((4, 4), (4, 4), 0, 0, 1, &none); e.erase_blocks((4, 4), (4, 4), 0); let o = e.undo(&|x, z| (x, z) == (4, 4)); assert!(o.message.unwrap().contains("robot")); assert_eq!(e.map.block(4, 0, 4), None); assert!(e.can_undo()); }
#[test] fn erase_from_layer() { let mut e = ed(); e.place_blocks((2, 2), (2, 2), 0, 0, 4, &none); e.erase_blocks((2, 2), (2, 2), 2); assert_eq!((e.map.block(2, 1, 2), e.map.block(2, 2, 2)), (Some(0), None)); e.erase_at(Hit::Block { x: 2, layer: 0, z: 2, face: Face::Top }); assert_eq!((e.map.block(2, 0, 2), e.map.block(2, 1, 2)), (None, Some(0))); } // no gravity
#[test] fn undo_keeps_last_thousand() { let mut e = ed(); for i in 0..1005 { e.place_blocks((i % 20, i / 20 % 20), (i % 20, i / 20 % 20), i / 400, 0, 1, &none); } let mut n = 0; while e.can_undo() { e.undo(&none); n += 1; } assert_eq!(n, 1000); }
#[test] fn resize_is_one_step() { let mut e = ed(); let m = e.map.resized(16, 16); e.replace_map(m); assert_eq!(e.map.width, 16); e.undo(&none); assert_eq!(e.map.width, 24); }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement `edit.rs`.**
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: editor with undo/redo`.

---

### Task 8: App core: modes, mouse, keys, panels

**Files:**
- Create: `rustyworm/3d/src/platform.rs`, `rustyworm/3d/src/ui.rs`, `rustyworm/3d/src/app.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
```rust
// platform.rs
pub trait Platform {
    fn list_maps(&mut self) -> Vec<String>;
    fn read_map(&mut self, name: &str) -> Result<String, String>;
    fn write_map(&mut self, name: &str, text: &str) -> Result<(), String>;
    fn read_autosave(&mut self) -> Option<String>;
    fn write_autosave(&mut self, text: &str) -> Result<(), String>;
    fn read_settings(&mut self) -> Option<String>;
    fn write_settings(&mut self, text: &str) -> Result<(), String>;
    fn export(&mut self, name: &str, text: &str) -> String; // returns the message to show
    fn import(&mut self) -> String;                         // starts an import; the text arrives later as Event::Import
    fn threads(&self) -> usize;
    fn can_quit(&self) -> bool;
    fn set_title(&mut self, title: &str);
    fn log(&mut self, text: &str);                          // native: stderr; web: browser console
}
#[derive(Default)] pub struct MemoryStore { pub maps: BTreeMap<String, String>, pub autosave: Option<String>, pub settings: Option<String>, pub exported: Vec<(String, String)>, pub imports: usize, pub title: String, pub log: Vec<String>, pub fail_writes: bool }
pub struct MemoryPlatform { pub store: Rc<RefCell<MemoryStore>>, pub quit_allowed: bool } // implements Platform; threads() = 1; fail_writes makes every write Err
impl MemoryPlatform { pub fn new() -> MemoryPlatform; pub fn shared(store: Rc<RefCell<MemoryStore>>) -> MemoryPlatform; } // quit_allowed false
// ui.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Rect { pub fn contains(&self, x: i32, y: i32) -> bool; }
pub struct Layout { pub view: Rect, pub swatches: [Rect; 16], pub tools: [Rect; 3], pub height_down: Rect, pub height_up: Rect, pub panel: Option<Rect> }
pub fn layout(w: i32, h: i32, mode: Mode) -> Layout; // Build: two bottom rows (swatches, then tools + "height - N +"); Watch: right stats panel, no bar
// app.rs
pub const PRESETS: [(usize, usize, usize); 6] = [(320, 200, 2), (480, 300, 2), (640, 400, 1), (800, 500, 1), (960, 600, 1), (1280, 800, 1)];
pub const MAX_DT: f64 = 0.25; pub const FRAME_SECS: f64 = 1.0 / 30.0; pub const AUTOSAVE_SECS: f64 = 30.0; pub const MESSAGE_SECS: f64 = 3.0; pub const DRAG_PX: i32 = 4;
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Mode { Build, Watch }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Button { Left, Middle, Right }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Key { Char(char), Tab, Enter, Esc, Backspace, Delete, Left, Right, Up, Down, PageUp, PageDown, Home, F1 }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)] pub struct Mods { pub shift: bool, pub ctrl: bool }
#[derive(Clone, Debug, PartialEq)] pub enum Event { Move { x: i32, y: i32 }, Down { button: Button, x: i32, y: i32, mods: Mods }, Up { button: Button, x: i32, y: i32, mods: Mods }, Wheel { steps: i32, x: i32, y: i32, mods: Mods }, Key { key: Key, mods: Mods }, Import(String), Close }
pub struct Options { pub preset: Option<usize>, pub watch: bool, pub map: Option<Map>, pub map_file: Option<String>, pub default_preset: usize } // preset index 0..6; map_file = saved name the map came from
pub struct App { /* platform, editor, file_name: Option<String>, run, mode, paused, speed, brush, orbit, follow, cam_mode, beam, drag, ghost, dialog (Task 9), message, timers, frame, quads, wants */ }
impl App {
    pub fn new(platform: Box<dyn Platform>, opts: Options) -> App;
    pub fn event(&mut self, ev: Event);          // x, y in render pixels
    pub fn update(&mut self, real_dt: f64);      // dt capped at MAX_DT; watch & unpaused & no dialog → run.advance(map, dt × speed)
    pub fn wants_frame(&self) -> bool;
    pub fn draw(&mut self) -> &Frame;
    pub fn preset(&self) -> (usize, usize, usize);
    pub fn mode(&self) -> Mode;
    pub fn editor(&self) -> &Editor;
    pub fn run(&self) -> &Run;
    pub fn brush(&self) -> Brush;
    pub fn speed(&self) -> f64;
    pub fn status(&self) -> &str;                // current message, "" when none
    pub fn ghost(&self) -> &Ghost;               // the preview of what releasing the button would do
    pub fn quit(&self) -> bool;
    pub fn shutdown(&mut self);                  // writes autosave + settings (Task 9)
    pub fn cell_to_screen(&self, x: f32, y: f32, z: f32) -> Option<(i32, i32)>; // block units → render pixel, current camera
}
```
**Behaviour** (the tests below pin the main points):

**Start state:** Build mode (Watch with `Options.watch`), brush Block / colour 0 / height 1, Orbit camera at `Orbit::framing`, beam on, speed ×2.

**Mouse in the view, both modes:**
- **Left, Block tool:**
  - Press: `pick` from `Cam::ray`.
  - Drag: the rectangle runs from that `place_cell` to `plane_cell` at the same layer. The ghost shows every cell.
  - Release: `place_blocks` with the brush height.
- **Shift+Left:** the same gesture erases with `erase_blocks`.
  - On the floor, `from_layer` = 0 and the drag follows plane y = 0.
  - On a block, `from_layer` is that block's layer and the drag follows plane y = `from_layer` + 1.
  - The `Erase` ghost lists exactly the blocks (and, from layer 0, the food) that the release removes.
- **Gestures:**
  - A Down while a gesture is in progress cancels it (no edit) and starts the new one.
  - Tab, Esc and any dialog also cancel it.
  - An Up with no gesture in progress does nothing.
- **Left, Food tool:** a click places food on the x and z of `place_cell`.
- **Left, Start tool:**
  - Pressing on cell A and releasing on cell B ≠ A sets `dir` to the 45° step nearest `atan2(-(Bz-Az), Bx-Ax)`.
  - Releasing on A itself rotates the start +1 step if the start is already at A; otherwise it places the start keeping its dir.
- **Right:**
  - A release within `DRAG_PX` of the press erases with `erase_at`.
  - Moving further turns the orbit by 0.01 rad per pixel, and that release does nothing else.
- **Shift+Right or Middle drag:** pan by 0.05 × dist / 10 per pixel.
- **Wheel:** zoom by `steps`. Over the swatch row, the wheel cycles the colour instead.
- **Palette bar (Build only):**
  - Clicking a swatch sets the colour and the Block tool.
  - The tool buttons set the tool.
  - `-`/`+` set the height, clamped to 1..=8.
- **The robot:** a layer-0 cell that the robot body overlaps (`Body::overlaps_cell`) is blocked in both modes.
- **After any map change** (edit, undo, redo, settings, open, import), reset the run if either holds:
  - the robot's centre is outside the map;
  - the start changed while the run has not thought yet (`thoughts == 0`).
- **Redraws:** `wants_frame()` is true after any change that alters the picture: an event, a message timing out, or a Watch-mode update that advanced the run. In Build mode with nothing happening it stays false. In Watch mode it turns true at most once per `FRAME_SECS` (1/30 s) of real time, so both front-ends draw at most 30 frames a second.

**Keys:** letters match in either case, with or without Ctrl.

| Key | Action |
|---|---|
| `Tab` | Toggle mode |
| `1`–`6` | Preset |
| Ctrl+`z` / Ctrl+`y` / Ctrl+Shift+`z` | Undo / redo |
| `[` / `]` | Previous / next colour |
| `s` | Smell toggle |
| `c` | Camera Orbit ↔ Follow |
| `b` | Sonar beam |
| `Space` | Pause (Watch) |
| `+` or `=` / `-` | Speed ×2 / ÷2, clamped to [0.25, 64] |
| `r` | Reset the run (Watch) |
| Arrows | Turn: yaw ±10°, pitch ±5° |
| Shift+arrows | Pan 1 block |
| PageUp / PageDown | Zoom ±1 |
| `Home` | `Orbit::framing` |
| `Esc` | Cancel the drag |
| `q` | Quit when `can_quit()` (Task 9 adds the unsaved-changes question) |

**Drawing:**
- **Build top line:** `BUILD name[*] WxD smell: original|left/right`.
- **Watch top line:** `WATCH name t=…s x…`.
- **Watch panel:** sense (`FOOD (both|left|right)` or `NOSE`), sonar cm, L/R sums with bars, wheels, fired `brain.fired_count()` / non-muscle cells (from `brain.is_muscle`, 301), ticks, food eaten/total, bumps, moved m.
- **Bottom hint line:** the key hints for the current mode.
- **Message line:** shown for `MESSAGE_SECS` above the bar.

- [ ] **Step 1: Write the failing tests** in `app.rs`. The helpers build an App with `MemoryPlatform`, `Map::new("t", 24, 24)` and preset index 2.
- `at(&a, x, z)` is `cell_to_screen(x + 0.5, 0.0, z + 0.5)`.
- `at_y(&a, x, z, y)` aims at height y instead, such as the top of a block.
```rust
#[test] fn click_places_block() { let (mut a, _) = app(); let (x, y) = at(&a, 3, 3); click(&mut a, Button::Left, x, y); assert_eq!(a.editor().map.block(3, 0, 3), Some(a.brush().colour)); }
#[test] fn drag_fills_rectangle() { /* Down at (2,2), Move to (4,3), Up there → 6 blocks */ }
#[test] fn shift_drag_erases() { /* fill (2,2)-(4,3); shift-drag from at_y(2,2,1.0) to at_y(4,3,1.0) → 0 blocks */ }
#[test] fn hover_shows_ghost() { let (mut a, _) = app(); let (x, y) = at(&a, 3, 3); a.event(Event::Move { x, y }); assert_eq!(a.ghost(), &Ghost::Blocks { cells: vec![(3, 0, 3)], colour: a.brush().colour }); }
#[test] fn erase_ghost_matches_erase() { /* fill (2,2)-(5,4) at height 2; shift Down at_y(3,3,2.0), Move to at_y(5,4,2.0) → Ghost::Erase with the 6 layer-1 cells of (3,3)-(5,4); Up → exactly those cells are now empty and every other block is unchanged */ }
#[test] fn right_click_erases_right_drag_turns() { /* place (5,5); right click on it → gone; place again; right Down, Move +60 px, Up → still there, cell_to_screen(5,5) changed */ }
#[test] fn palette_click_selects_colour() { /* click layout(...).swatches[5] centre → brush colour 5, tool Block */ }
#[test] fn food_tool_switches_smell() { /* tool Food, click (6,6) → has_food, smell LeftRight, status contains "left/right" */ }
#[test] fn start_drag_sets_heading() { /* tool Start: press (5,5) release (7,5) → dir 0; press (5,5) release (5,3) → dir 2 */ }
#[test] fn tab_runs_and_pauses_robot() { let (mut a, _) = app(); key(&mut a, Key::Tab); for _ in 0..20 { a.update(0.25); } let t = a.run().time; assert!(t > 10.0 - DT - 1e-9 && t <= 10.0 + 1e-9); key(&mut a, Key::Tab); a.update(0.25); assert_eq!(a.run().time, t); }
#[test] fn space_r_and_speed_keys() { /* Watch: ' ' pauses (time frozen); ' ' resumes; '+' → 4.0; '-' twice → 1.0; 'r' → time 0 */ }
#[test] fn number_keys_change_preset() { let (mut a, _) = app(); key(&mut a, Key::Char('1')); assert_eq!(a.preset(), (320, 200, 2)); assert_eq!(a.draw().w, 320); }
#[test] fn undo_redo_keys() { /* place, Ctrl+z → empty, Ctrl+y → back */ }
#[test] fn cannot_place_on_robot() { /* robot at start (12,12): click on cell (12,12) → no block, status contains "robot" */ }
#[test] fn huge_dt_is_capped() { let (mut a, _) = app(); key(&mut a, Key::Tab); key(&mut a, Key::Char('+')); a.update(600.0); assert!(a.run().time <= MAX_DT * 4.0 + 1e-9); }
#[test] fn interrupted_drag_is_harmless() { let (mut a, _) = app(); let m = Mods::default(); let (x, y) = at(&a, 3, 3); let (x2, y2) = at(&a, 6, 6);
    a.event(Event::Up { button: Button::Left, x, y, mods: m }); a.event(Event::Down { button: Button::Left, x, y, mods: m }); key(&mut a, Key::Tab); a.event(Event::Up { button: Button::Left, x, y, mods: m }); assert_eq!(a.editor().map.block_count(), 0);
    key(&mut a, Key::Tab); a.event(Event::Down { button: Button::Left, x, y, mods: m }); a.event(Event::Down { button: Button::Left, x: x2, y: y2, mods: m }); a.event(Event::Up { button: Button::Left, x: x2, y: y2, mods: m });
    assert_eq!((a.editor().map.block_count(), a.editor().map.block(6, 0, 6).is_some()), (1, true)); }
#[test] fn build_mode_idles() { let (mut a, _) = app(); a.draw(); a.update(0.1); assert!(!a.wants_frame()); key(&mut a, Key::Char(']')); assert!(a.wants_frame()); a.draw(); key(&mut a, Key::Tab); a.update(0.1); assert!(a.wants_frame()); }
#[test] fn framing_fits_build_view() { /* each preset; maps (8,8), (24,24), (64,16), (64,64): the 8 corners of the box [0,W]×[0,1]×[0,D] seen from Orbit::framing project inside layout(w, h, Mode::Build).view. If not, enlarge the framing distance in camera.rs, not the bars. */ }
#[test] fn layout_fits_all_presets() { for (w, h, _) in PRESETS { for m in [Mode::Build, Mode::Watch] { /* every rect inside 0..w × 0..h, swatches pairwise disjoint and disjoint from tools */ } } }
#[test] fn draws_every_preset_both_modes() { /* each preset, each mode: draw() has the preset size and is not all one colour */ }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement** `platform.rs` (trait + `MemoryPlatform`), `ui.rs` and `app.rs` (no dialogs yet; `q` sets quit when `can_quit()`).
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: App core (build/watch modes, mouse and key editing, panels)`.

---

### Task 9: Dialogs and persistence

**Files:**
- Create: `rustyworm/3d/src/dialog.rs`
- Modify: `rustyworm/3d/src/app.rs`, `rustyworm/3d/src/platform.rs` (`fail_writes`)

**Interfaces:**
- Consumes: Task 8 `App`, `Platform`, `MemoryStore`.
- Produces:
```rust
// dialog.rs
#[derive(Clone, Debug, PartialEq)] pub enum OpenItem { NewMap, Sample(&'static str), Saved(String) }
#[derive(Clone, Debug, PartialEq)] pub enum Pending { Open(OpenItem), Quit, Import(String) }
#[derive(Clone, Debug, PartialEq)] pub enum Dialog {
    None, Help,
    Open { items: Vec<OpenItem>, sel: usize },
    Name { text: String, then: Option<Pending> },
    Settings { name: String, width: usize, depth: usize, floor: [u8; 2], field: usize, new_map: bool }, // fields: 0 name,1 width,2 depth,3 floor1,4 floor2
    Confirm { text: String, then: Pending },  // y = save first, n = don't save, Esc = cancel
}
impl App { pub fn dialog(&self) -> &Dialog; }
```

**Behaviour:** while a dialog is open it takes every key and click, and the run does not advance.

- **Help** (`h` or `F1`) lists every key and closes on any key or click.
- **Open** (Ctrl+`o`):
  - Items: `NewMap`, the 4 samples, then `list_maps()` sorted.
  - Up/Down or the wheel moves the selection; Enter or a click on a row opens it; Esc closes.
  - Opening with `dirty` set first shows `Confirm`.
  - `NewMap` opens `Settings` with `new_map: true`, `untitled`, 24×24.
  - Opening a saved map sets `file_name`. A sample sets `file_name: None`.
  - Both reset the run and the orbit. The message is `opened NAME`, plus `, skipped lines 4, 7` (at most 5 numbers, then `...`) when the file had warnings. Every warning also goes to `platform.log`.
- **Save** (Ctrl+`s`):
  - With a `file_name`, it writes right away. Otherwise `Name` opens, pre-filled with `clean_name(map.name)`.
  - Ctrl+Shift+`s` always opens `Name`.
  - `Name` accepts only `[A-Za-z0-9_-]`, up to 32 characters, with Backspace. Enter on an existing different name → `Confirm` "overwrite NAME?".
  - On success, set `map.name` and `file_name`, `dirty = false`, title `RustyWorm 3D - NAME`, message `saved NAME`.
  - On `Err(e)`: message `can't save: e`, and `dirty` stays.
- **Settings** (`m`):
  - Up/Down choose a field.
  - Left/Right change the value: width/depth by ±1, or ±8 with Shift, clamped to 8..=64; floor colours ±1, wrapping mod 16.
  - Typing edits the name.
  - Enter → `editor.replace_map(...)` (or a new `Editor` for `new_map`). Reset the run if the robot is now outside the map or `new_map`.
- **Confirm:**
  - `y` saves first. With no file name, that goes through `Name` carrying `then`.
  - `n` continues without saving.
  - Esc cancels.
- **Quit** (`q` or `Event::Close`): if `dirty`, show `Confirm{then: Quit}`, else quit.
- **Export** (Ctrl+`e`) → `platform.export(name, to_text)`, and its message is shown.
- **Import:**
  - Ctrl+`i` → `platform.import()`.
  - `Event::Import(text)` → `from_text`. On `Err` the message is shown and the map is kept. On `Ok` the map is replaced (through `Confirm` if dirty) with `file_name: None` and `dirty = true`, and the message is `imported NAME` with the same skipped-lines suffix.
- **Autosave:** once `AUTOSAVE_SECS` of real time have passed since the first unsaved edit, and in `shutdown()`:
  - write `to_text(map)` to `write_autosave`;
  - write the settings text `preset N\nfile NAME|-\ndirty 0|1\n` (N is the size key, 1–6).
- **Startup:**
  - With `Options.map` set, open it with `file_name` = `Options.map_file`. If the autosave holds unsaved work (`dirty 1`), first keep it:
    - write it with `write_map` under the first free name of `recovered`, `recovered-2`, …;
    - show `unsaved work from last time kept as NAME`.
  - Otherwise, if the autosave parses, use it, with `file_name` and `dirty` taken from settings. If not, use `sample("classic")`.
  - The preset comes from `Options.preset` if set, else from settings, else from `Options.default_preset`.

- [ ] **Step 1: Write the failing tests.** In each, `store` is the `Rc<RefCell<MemoryStore>>` behind the app's `MemoryPlatform`.
```rust
#[test] fn first_run_opens_classic() { let a = App::new(Box::new(MemoryPlatform::new()), Options { preset: None, watch: false, map: None, map_file: None, default_preset: 2 }); assert_eq!(a.editor().map.name, "classic"); }
#[test] fn save_new_map_asks_name() { /* place block; ctrl+s → Dialog::Name; type "box-1" and ' ' and '한'; Enter → store.maps["box-1"] starts with HEADER; !dirty; status "saved box-1" */ }
#[test] fn save_existing_writes_directly() { /* after the above, place again, ctrl+s → no dialog, store updated */ }
#[test] fn open_lists_samples_and_saved() { /* store.maps has "zz"; ctrl+o → items == [NewMap, Sample×4, Saved("zz")] */ }
#[test] fn open_with_unsaved_changes_asks() { /* dirty; ctrl+o; select Sample("maze"); Enter → Confirm; Esc → same map; repeat, 'n' → maze, file_name None */ }
#[test] fn confirm_yes_without_file_name_goes_through_name() { /* dirty untitled; ctrl+o → maze → Enter → 'y' → Name; type "keep"; Enter → saved "keep" then maze opened */ }
#[test] fn new_map_from_open() { /* ctrl+o, Enter on NewMap → Settings; Down (width), Right×4 → 28; Enter → 28×24, 0 blocks */ }
#[test] fn settings_resize_is_undoable() { /* 'm', Down, Left×8 → 16; Enter → width 16; ctrl+z → 24 */ }
#[test] fn autosave_restores_unsaved_work() { let (mut a, store) = app_with_store(); place(&mut a, 3, 3); a.update(0.25); for _ in 0..124 { a.update(0.25); } assert!(store.borrow().autosave.is_some()); let b = App::new(Box::new(MemoryPlatform::shared(store.clone())), opts_none()); assert_eq!(b.editor().map.block(3, 0, 3), a.editor().map.block(3, 0, 3)); assert!(b.editor().dirty); }
#[test] fn settings_remember_preset() { /* '1'; shutdown(); new App on same store → preset (320,200,2) */ }
#[test] fn export_calls_platform() { /* ctrl+e → store.exported[0].1 starts with HEADER */ }
#[test] fn import_replaces_or_keeps() { /* Event::Import(garbage) → status contains "not a RustyWorm map", map unchanged; Event::Import("rustyworm-map 1\nsize 10 10\nfrobnicate\n") on the clean map → 10×10, dirty, status contains "skipped lines 3", store.log holds the warning; Event::Import(sample_text("maze")) → Confirm; 'n' → map name "maze" */ }
#[test] fn cli_map_keeps_unsaved_autosave() { /* store.autosave = maze text plus one block, settings "preset 3\nfile -\ndirty 1\n"; App::new with Options.map = sample("classic") → store.maps["recovered"] == that autosave text, status contains "recovered", editor map is classic */ }
#[test] fn shrink_resets_robot_outside() { /* Start tool click (20,20) → robot centre at start_cm(); 'm', Down, Left×8, Enter → width 16, start inside, robot centre == start_cm() again */ }
#[test] fn failed_save_keeps_map_dirty() { /* store.fail_writes = true; place; ctrl+s; type "x"; Enter → status contains "can't save", dirty, store.maps empty */ }
#[test] fn quit_asks_when_dirty() { /* MemoryPlatform{quit_allowed: true}; place; 'q' → Confirm, !quit(); 'n' → quit() */ }
#[test] fn dialogs_pause_the_run() { /* Watch, 'h' → update(0.25)×4 → run time unchanged */ }
```
- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement** `dialog.rs`, the dialog drawing (centred darkened panel, selected row inverted) and the flows in `app.rs`.
- [ ] **Step 4: Run `cargo test -p rustyworm3d`.** Expected: PASS.
- [ ] **Step 5: Commit** `rustyworm3d: open/save/settings/help dialogs, autosave and resume`.

---

### Task 10: Native Pi front-end

**Files:**
- Create: `rustyworm/3d/src/main.rs`, `rustyworm/3d/src/native/mod.rs`, `rustyworm/3d/src/native/xwin.rs`, `rustyworm/3d/src/native/files.rs`, `rustyworm/3d/src/native/bench.rs`, `rustyworm/3d/examples/xpoke.rs`
- Modify: `rustyworm/3d/Cargo.toml`: `[target.'cfg(not(target_arch = "wasm32"))'.dependencies] x11rb = "0.14"`, and the same section for `dev-dependencies` with `features = ["xtest"]`. Only `xpoke` needs XTEST, so the shipped binary leaves it out.
- Source to move: the spike's `Xwin` (`spike3d/src/main.rs` lines 613–741) and bench (831–869, 870–1034).
- `main.rs` declares `mod native;`. The native code lives in the binary crate, so the library stays platform-free and the wasm build never sees it.

**Interfaces:**
- Consumes: `App`, `Options`, `Event`, `Key`, `Mods`, `Button`, `Platform`, `MemoryPlatform`, `run::headless`, `samples`, `mapfile`.
- Produces:
```rust
// native/xwin.rs
pub struct Xwin { /* conn, win, gc, format: PixelFormat, keymap */ }
impl Xwin {
    pub fn open(w: usize, h: usize, title: &str) -> Result<Xwin, String>; // needs depth 24 / 32 bpp; error text says so
    pub fn resize(&self, w: usize, h: usize) -> Result<(), String>;
    pub fn set_title(&self, t: &str);
    pub fn present(&self, px: &[u32], w: usize, h: usize) -> Result<(), String>;
    pub fn poll(&mut self, scale: usize) -> Vec<Event>;  // KeyPress, ButtonPress/Release (4/5 = wheel), MotionNotify, WM_DELETE → Close; coordinates ÷ scale
    pub fn format(&self) -> PixelFormat;
}
pub fn translate_key(keysyms: &[u32], shift: bool) -> Option<Key>; // shift picks keysyms[1] when present; 0xfe20 ISO_Left_Tab → Tab
// native/files.rs
pub struct NativePlatform { dir: PathBuf, title: Rc<RefCell<String>> }
impl NativePlatform { pub fn new() -> NativePlatform; pub fn with_dir(dir: PathBuf) -> NativePlatform; } // new: $HOME/rustyworm-maps
// Platform impl: list = *.rwmap not starting with '.', sorted; write = NAME.rwmap.tmp → (NAME.rwmap → NAME.rwmap.bak) → rename;
// autosave ".autosave.rwmap"; settings ".settings"; export → "maps are files in ~/rustyworm-maps (NAME.rwmap)";
// import → "copy .rwmap files into ~/rustyworm-maps, then open them with Ctrl+O"; threads = available_parallelism; can_quit = true
```
CLI (`main.rs`):
```
usage: rustyworm3d [MAP] [options]
  MAP                  a .rwmap file or a built-in map: classic, maze, food-test, playground
  --size N             window size 1..6 (default 3, or the last one used)
  --threads N          cores used for drawing (default: all)
  --watch              start with the robot running
  --headless SECONDS   no window: run the robot on MAP and print what it does
  --shot FILE          draw one picture of MAP to a PPM file and exit
  --bench              measure drawing speed on MAP (default playground)
  -h, --help
```
`MAP` handling:
- A built-in name → that sample, with `map_file: None`.
- A path → `from_text` of the file, with `map_file` = its stem only when the file is in `~/rustyworm-maps`.
- `--size N` sets `Options.preset = Some(N - 1)`.

Loop:
1. Poll events and pass them to `app.event`.
2. Call `app.update(real dt)`.
3. If `wants_frame()`, then `draw()`, then `upscale2` when the scale is 2, then `present`.
4. If no frame was drawn, sleep 5 ms in Watch mode or 10 ms in Build mode.
5. When the preset changes, call `resize`.
6. Mirror the title from the platform.
7. Stop when `quit()` is true, then call `shutdown()`.

Errors print one line and exit with code 1:
- No display: `rustyworm3d: no X display found. Run it on the Pi desktop or in VNC; over plain SSH use the terminal version (rustyworm).`
- Wrong colour depth: `rustyworm3d: the screen must use 24-bit colour (this one uses N-bit).`

`--bench` works like the spike's:
- For each preset, it measures with all cores and then with 1 core.
- Each step warms up for 0.7 s, then measures frames for `--bench-secs` (hidden, default 3).
- Each frame sends `Key::Right` to turn the orbit, calls `App::draw` in Watch mode with the run paused (so the robot and panel count), and presents the frame.
- It prints the spike's table between `=== RustyWorm 3D benchmark: copy from here ===` and `=== to here ===`.

`examples/xpoke.rs` is `xpoke move X Y | click X Y [1|2|3] | drag X1 Y1 X2 Y2 [button] | key NAME…`, using XTEST. Key names are X keysym names (`Tab`, `Return`, `Down`, letters), with `ctrl+` and `shift+` prefixes.

- [ ] **Step 1: Write the failing tests** in `native/xwin.rs` and `native/files.rs`.
```rust
#[test] fn keys_translate() { assert_eq!(translate_key(&[0xff09], false), Some(Key::Tab)); assert_eq!(translate_key(&[0xfe20], true), Some(Key::Tab)); assert_eq!(translate_key(&[0x3d, 0x2b], true), Some(Key::Char('+'))); assert_eq!(translate_key(&[0x61, 0x41], false), Some(Key::Char('a'))); assert_eq!(translate_key(&[0xff55], false), Some(Key::PageUp)); assert_eq!(translate_key(&[0xffe1], false), None); }
#[test] fn saves_with_backup_and_lists() { let d = tempdir(); let mut p = NativePlatform::with_dir(d.clone()); p.write_map("a", "one").unwrap(); p.write_map("a", "two").unwrap(); assert_eq!(std::fs::read_to_string(d.join("a.rwmap.bak")).unwrap(), "one"); p.write_autosave("x").unwrap(); assert_eq!(p.list_maps(), vec!["a".to_string()]); }
#[test] fn write_failure_leaves_old_file() { let d = tempdir(); let mut p = NativePlatform::with_dir(d.clone()); p.write_map("a", "one").unwrap(); std::fs::create_dir(d.join("a.rwmap.tmp")).unwrap(); assert!(p.write_map("a", "two").is_err()); assert_eq!(std::fs::read_to_string(d.join("a.rwmap")).unwrap(), "one"); }
```
`tempdir()` is a helper that makes a fresh directory under `std::env::temp_dir()`. The container runs as root, so a read-only folder would not stop the write. A directory in the way of the temporary file fails the write even as root.

- [ ] **Step 2: Run `cargo test -p rustyworm3d`.** Expected: FAIL.
- [ ] **Step 3: Implement** the native module, `main.rs` and `xpoke`.
- [ ] **Step 4: Run `cargo test -p rustyworm3d && cargo build -p rustyworm3d --release --examples`.** Expected: PASS.
- [ ] **Step 5: Smoke-test under Xvfb**, and inspect every PNG:
```bash
cd rustyworm && export HOME=$(mktemp -d)
./target/release/rustyworm3d --headless 30 food-test | tail -1          # "done: …"
./target/release/rustyworm3d playground --shot /tmp/claude-0/s/631125409915/scratchpad/p.ppm
xvfb-run -a -s "-screen 0 1280x900x24" sh -c '
  ./target/release/rustyworm3d & sleep 2
  ./target/release/examples/xpoke click 330 230; sleep 0.5          # place a block
  ./target/release/examples/xpoke key Tab; sleep 3                  # watch
  import -window root /tmp/claude-0/s/631125409915/scratchpad/x1.png
  grep VmHWM /proc/$!/status                                        # peak memory
  ./target/release/examples/xpoke key ctrl+s; sleep 0.3; ./target/release/examples/xpoke key b o x Return; sleep 0.5
  ./target/release/examples/xpoke key ctrl+o Down Return; sleep 1   # open classic
  import -window root /tmp/claude-0/s/631125409915/scratchpad/x2.png
  ./target/release/examples/xpoke key q; sleep 1'
ls "$HOME/rustyworm-maps"   # box.rwmap, .autosave.rwmap, .settings
```
  Expected:
  - x1 shows the block, and the robot moves in watch mode.
  - VmHWM is under 100 MB.
  - x2 shows classic.
  - `box.rwmap` exists, and the process exits.
- [ ] **Step 6: Commit** `rustyworm3d: native X11 front-end, files, CLI, bench`.

---

### Task 11: Web front-end

**Files:**
- Create: `rustyworm/3d/web/Cargo.toml` (package `rustyworm3d-web`, `[lib] crate-type = ["cdylib"]`, dependency `rustyworm3d = { path = ".." }`), `rustyworm/3d/web/src/lib.rs`, `rustyworm/3d/web/shell.html`, `rustyworm/3d/web/build.sh`, `rustyworm/3d/web/inline.py`, `rustyworm/3d/web/e2e.cjs`
- Modify: `rustyworm/Cargo.toml` (`members = ["3d", "3d/web"]`)

**Interfaces:**
- Consumes: `App`, `Options`, `Event`, `Key`, `Mods`, `Button`, `Platform`, `Frame`, `PixelFormat::RGBA`.
- Produces the wasm exports, `#[no_mangle] extern "C"`, with one App in a `thread_local!` `RefCell`:
```rust
rw_init();                                   // default preset index 4 (960×600); panic hook → js_log
rw_frame(dt: f64) -> u32;                    // update(dt); if wants_frame { draw; 1 } else { 0 }
rw_pixels() -> *const u32; rw_width() -> u32; rw_height() -> u32;
rw_mouse(kind: u32, button: u32, x: i32, y: i32, mods: u32); // kind 0 move,1 down,2 up; button 0 L,1 M,2 R (DOM numbering)
rw_wheel(steps: i32, x: i32, y: i32, mods: u32);
rw_key(code: u32, ch: u32, mods: u32);       // code 0 Char(ch),1 Tab,2 Enter,3 Esc,4 Backspace,5 Delete,6 Left,7 Right,8 Up,9 Down,10 PageUp,11 PageDown,12 Home,13 F1; mods bit0 shift, bit1 ctrl|meta
rw_alloc(len: u32) -> *mut u8; rw_import(ptr: *mut u8, len: u32); // takes ownership; Event::Import(text)
rw_shutdown();
rw_debug_project(x: f32, y: f32, z: f32) -> u32;     // (sx << 16) | sy, or u32::MAX
rw_debug_block(x: u32, layer: u32, z: u32) -> i32;   // colour or -1
rw_debug_mode() -> u32; rw_debug_run_time() -> f64; rw_debug_dirty() -> u32;
```
- Produces the JS imports (module `env`):
```rust
fn js_storage_get(key: *const u8, key_len: u32) -> i32;   // byte length or -1; bytes held in JS until js_take
fn js_storage_keys(prefix: *const u8, prefix_len: u32) -> i32; // newline-joined names; then js_take
fn js_take(dst: *mut u8);
fn js_storage_set(key: *const u8, key_len: u32, val: *const u8, val_len: u32) -> i32; // 0 ok, 1 failed
fn js_export(name: *const u8, name_len: u32, text: *const u8, text_len: u32) -> i32; // 0 downloaded, 1 clipboard, 2 shown as text
fn js_import();
fn js_set_title(p: *const u8, len: u32);
fn js_log(p: *const u8, len: u32);
```
`WebPlatform`:
- localStorage keys: `rustyworm3d/map/NAME`, `rustyworm3d/autosave`, `rustyworm3d/settings`.
- Export messages:
  - 0 → `downloaded NAME.rwmap`
  - 1 → `copied NAME to the clipboard - paste it into a .rwmap file to share`
  - 2 → `map text is shown - copy it to share`
- Import message: `choose a .rwmap file, or drop one on the window, or paste map text`.
- `threads() = 1`, `can_quit() = false`.

`shell.html`:
- One `<canvas>`, letterboxed and scaled with CSS to fit the window. A one-line footer reads: "Build with the mouse, Tab to release the robot, H for help. Maps are kept in this browser and are lost if its data is cleared: press Ctrl+E to export the ones you want to keep."
- An inline script decodes `__WASM_BASE64__` and instantiates the module.
- It sets `window.rwReady = true` when ready.
- It calls `rw_frame` in a `requestAnimationFrame` loop with dt capped at 0.25. After each drawn frame it rebuilds the `Uint8ClampedArray` view over `memory.buffer`, because memory can grow, and calls `putImageData`.
- **Mouse:** mouse and wheel events go through `{passive: false}` handlers with `preventDefault`. `mousemove` and `mouseup` listen on `window`, so a drag that leaves the canvas still ends. Coordinates are scaled to render pixels. `contextmenu` is suppressed.
- **Keys:** a window keydown handler maps the keys and calls `preventDefault` for Tab, Space, the arrows, PageUp/PageDown, Home, F1 and Ctrl/Meta + s/o/e/i/z/y.
- **Import routes:**
  - `paste`: text starting with `rustyworm-map` → `rw_import`.
  - Drag-and-drop of a file → `rw_import`.
  - A hidden `<input type=file accept=".rwmap,text/plain">`, opened by `js_import`.
- **`js_export` routes,** tried in order:
  1. The Claude `downloads` capability, when `window.claude` exists. Read `describe_capabilities` for `downloads` first and follow its API.
  2. A Blob download, when the page is not framed.
  3. `navigator.clipboard.writeText`.
  4. A textarea overlay.
- `beforeunload` → `rw_shutdown`.
- Use only APIs that Chrome, Edge and Firefox all have (no File System Access API). Only Chromium is tested here.

`build.sh` and `inline.py`:
- `cargo build -p rustyworm3d-web --release --target wasm32-unknown-unknown`.
- Then `python3 3d/web/inline.py 3d/web/shell.html target/wasm32-unknown-unknown/release/rustyworm3d_web.wasm dist/rustyworm3d.html`.
- The placeholder must occur exactly once, otherwise the script exits with code 1.

- [ ] **Step 1: Write the failing end-to-end test**, `e2e.cjs`: `node 3d/web/e2e.cjs dist/rustyworm3d.html OUTDIR`, using `require('playwright')` and Chromium. It fails on any `pageerror`, any console error, and any panic log. The checks, in order:
  1. Wait for `rwReady`. The canvas is 960×600.
  2. Click the screen point of floor cell (3,3) from `rw_debug_project(3.5, 0, 3.5)`, scaled to CSS pixels. `rw_debug_block(3,0,3)` is ≥ 0.
  3. Press Tab, wait 1.5 s. `rw_debug_mode() == 1` and `rw_debug_run_time() > 0`. Take a screenshot. Press Tab again.
  4. Ctrl+S, type `e2e-room`, Enter. `localStorage['rustyworm3d/map/e2e-room']` starts with `rustyworm-map 1`.
  5. Reload the page. The block at (3,3) is still there (resume).
  6. Ctrl+E. A download event delivers a file whose text starts with `rustyworm-map 1`.
  7. Ctrl+I opens the file chooser (`page.waitForEvent('filechooser')`); give it `3d/maps/maze.rwmap`. The map is replaced: the cell of the file's first `block` line shows `rw_debug_block` ≥ 0.
  8. Press `1`. The canvas becomes 320×200. Take a screenshot.
- [ ] **Step 2: Run `bash 3d/web/build.sh`.** Expected: FAIL (crate missing).
- [ ] **Step 3: Implement** the web crate, `shell.html`, `build.sh` and `inline.py`.
- [ ] **Step 4: Run `bash 3d/web/build.sh && node 3d/web/e2e.cjs dist/rustyworm3d.html /tmp/claude-0/s/631125409915/scratchpad/e2e`.** Expected: `e2e: all checks passed`. Look at the screenshots. `dist/rustyworm3d.html` must be under 3 MB.
- [ ] **Step 5: Commit** `rustyworm3d: web version (wasm, single HTML file) with browser e2e test`.

---

### Task 12: Delivery

**Files:**
- Modify: `rustyworm/build-pi.sh`, `rustyworm/README.md`, `rustyworm/Cargo.toml` (drop `exclude`), `rustyworm/dist/SHA256SUMS`
- Create: `rustyworm/dist/rustyworm3d-arm64`, `rustyworm/dist/rustyworm3d-armhf`, `rustyworm/dist/rustyworm3d.html`
- Delete: `rustyworm/spike3d/`

- [ ] **Step 1: Check speed against the spike** on x86, both under `xvfb-run -a -s "-screen 0 1400x900x24"`.
  - Run `spike3d --bench --bench-secs 2` (built from `spike3d/`).
  - Run `rustyworm3d --bench --bench-secs 2 MAP` for each sample.
  - Also bench square maps of 24, 32, 48 and 64 blocks with the same wall pattern, generated in the scratchpad and not shipped, for the README's note on big maps.
  - Expected: each sample's draw ms at preset 3 with all cores is ≤ the spike's. If one is slower, profile it, then cull or simplify that sample until it passes. Keep the numbers in the commit message.
- [ ] **Step 2: Extend `build-pi.sh`** so it also builds `rustyworm3d` for `aarch64-unknown-linux-musl` → `dist/rustyworm3d-arm64` and for `armv7-unknown-linux-musleabihf` → `dist/rustyworm3d-armhf`. It runs `3d/web/build.sh` and rewrites `SHA256SUMS` for every file in `dist/`. Run it. Expected: `file dist/rustyworm3d-*` reports static ARM executables.
- [ ] **Step 3: Delete `spike3d/`** and the workspace `exclude`. Run `cargo test --workspace` (all PASS) and `node 3d/web/e2e.cjs dist/rustyworm3d.html …` (PASS).
- [ ] **Step 4: Update the README.** Add a Korean "3D판" section to `README.md` covering:
  - what it is
  - running it on the Pi: `uname -m`, then wget for arm64 or armhf, then chmod
  - the web version: download `dist/rustyworm3d.html` and open it in a browser (the Claude link is private to the user, so it stays out of the README)
  - mouse and key tables from spec §5.5–5.6
  - maps: where they live and how to share them
  - the two smell modes, with the caveat that the robot may not find food
  - big maps: how draw time grew with map size on x86 (Step 1); `--bench` on the Pi gives the real numbers
  - building: cargo, `build-pi.sh`, `3d/web/build.sh`
- [ ] **Step 5: Commit and push** `rustyworm3d: Pi binaries, web file, README; remove spike3d`. Then `git push -u origin claude-and-jicsee/keen-meitner-0gtsta`.
- [ ] **Step 6: Publish the web version.**
  - Call `guide` with intent `other`, then with topic `pages`.
  - Then `publish_files` with `dist/rustyworm3d.html` as `index.html`, title `RustyWorm 3D`, icon `cube`.
  - If the shell uses the `downloads` capability, declare it with `declare_capabilities`.
  - Open the artifact in the real viewer (`anthropic-skills:artifact-emulator`). Check that `rwReady` becomes true, a click places a block, and the console has no errors. If WebAssembly is blocked there, give the user the HTML file only and say why (spec §8).
- [ ] **Step 7: Update the PR #2 description** with a short 3D section through `gh api -X PATCH`.
