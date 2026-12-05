//! RustyWorm 3D spike: a THROWAWAY test, not the real program.
//!
//! The question it answers: how fast can a Raspberry Pi draw a block world on
//! the CPU and show it in an X11 window (and from there over VNC)? It draws a
//! slowly turning scene of blocks with a wriggling worm, shows fps on screen,
//! and has a benchmark mode that tries several sizes and thread counts and
//! prints a table to paste back.

use std::error::Error;
use std::time::Instant;

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask,
    ImageFormat, PropMode, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type Res<T> = Result<T, Box<dyn Error>>;

/// Render size and the factor it is enlarged by on screen.
const PRESETS: [(usize, usize, usize); 6] = [
    (320, 200, 2),
    (480, 300, 2),
    (640, 400, 1),
    (800, 500, 1),
    (960, 600, 1),
    (1280, 800, 1),
];

const USAGE: &str = "\
RustyWorm 3D spike (throwaway test)

usage: spike3d [options]

  (no options)      open a window with a turning 3D block world and fps
  --bench           try every size with all cores and with one core (~45 s),
                    then print a table to copy back, and quit
  --size N          start at size N (1-6, default 3 = 640x400)
  --threads N       draw with N threads (default: all cores)
  --shot FILE       no window: draw one frame to a PPM image file and quit
  -h, --help        this text

keys in the window: 1-6 size, t threads (all/one), b benchmark,
space pause, q or Esc quit";

// ---------------------------------------------------------------- math

#[derive(Clone, Copy, Debug, Default)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl std::ops::Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl std::ops::Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl std::ops::Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, k: f32) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl V3 {
    fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    fn norm(self) -> V3 {
        self * (1.0 / self.dot(self).sqrt())
    }
}

// --------------------------------------------------------------- scene

/// A flat four-cornered face; corners map to uv (0,0) (1,0) (1,1) (0,1).
struct Quad {
    p: [V3; 4],
    n: V3,
    rgb: [f32; 3],
    /// Within this distance of the face's border (in uv) the colour is
    /// multiplied by `border_k`, which outlines every block.
    border: f32,
    border_k: f32,
}

const GRID: usize = 24;
const HALF: f32 = 12.0;

/// Adds the five faces of a box (no bottom); `hide` skips top, +x, -x, +z, -z.
fn add_box(out: &mut Vec<Quad>, lo: V3, size: V3, rgb: [f32; 3], border: f32, k: f32, hide: [bool; 5]) {
    let (x0, y0, z0) = (lo.x, lo.y, lo.z);
    let (x1, y1, z1) = (lo.x + size.x, lo.y + size.y, lo.z + size.z);
    let faces = [
        ([v3(x0, y1, z0), v3(x1, y1, z0), v3(x1, y1, z1), v3(x0, y1, z1)], v3(0.0, 1.0, 0.0)),
        ([v3(x1, y0, z0), v3(x1, y0, z1), v3(x1, y1, z1), v3(x1, y1, z0)], v3(1.0, 0.0, 0.0)),
        ([v3(x0, y0, z1), v3(x0, y0, z0), v3(x0, y1, z0), v3(x0, y1, z1)], v3(-1.0, 0.0, 0.0)),
        ([v3(x1, y0, z1), v3(x0, y0, z1), v3(x0, y1, z1), v3(x1, y1, z1)], v3(0.0, 0.0, 1.0)),
        ([v3(x0, y0, z0), v3(x1, y0, z0), v3(x1, y1, z0), v3(x0, y1, z0)], v3(0.0, 0.0, -1.0)),
    ];
    for (i, (p, n)) in faces.into_iter().enumerate() {
        if !hide[i] {
            out.push(Quad { p, n, rgb, border, border_k: k });
        }
    }
}

/// The fixed part of the test world: a 24x24 floor, a low wall around it,
/// four pillars, a brick wall, steps, a hedge, a table and a piece of food.
fn world() -> Vec<Quad> {
    let mut h = [[0u8; GRID]; GRID];
    let mut c = [[[0.0f32; 3]; GRID]; GRID];
    let stone = [0.62, 0.64, 0.68];
    for j in 0..GRID {
        for i in 0..GRID {
            if i == 0 || j == 0 || i == GRID - 1 || j == GRID - 1 {
                h[j][i] = 1;
                c[j][i] = stone;
            }
        }
    }
    let pillars = [
        ((5, 5), [0.95, 0.60, 0.25]),
        ((18, 5), [0.35, 0.55, 0.95]),
        ((5, 18), [0.70, 0.45, 0.90]),
        ((18, 18), [0.30, 0.80, 0.75]),
    ];
    for ((i, j), col) in pillars {
        h[j][i] = 4;
        c[j][i] = col;
    }
    let brick = [0.85, 0.40, 0.35];
    for i in 8..=14 {
        h[3][i] = 2;
        c[3][i] = brick;
    }
    for j in 4..=5 {
        h[j][14] = 2;
        c[j][14] = brick;
    }
    let gold = [0.95, 0.85, 0.35];
    for (k, j) in (10..=13).enumerate() {
        h[j][19] = k as u8 + 1;
        c[j][19] = gold;
    }
    let moss = [0.45, 0.68, 0.48];
    for i in 2..=6 {
        h[16][i] = 1;
        c[16][i] = moss;
    }
    for j in 17..=20 {
        h[j][6] = 1;
        c[j][6] = moss;
    }
    let wood = [0.66, 0.50, 0.34];
    for i in 10..=12 {
        for j in 18..=20 {
            h[j][i] = 1;
            c[j][i] = wood;
        }
    }

    let mut q = Vec::new();
    for j in 0..GRID {
        for i in 0..GRID {
            if h[j][i] > 0 {
                continue;
            }
            let (x, z) = (i as f32 - HALF, j as f32 - HALF);
            let col = if (i + j) % 2 == 0 { [0.56, 0.74, 0.46] } else { [0.51, 0.69, 0.42] };
            q.push(Quad {
                p: [v3(x, 0.0, z), v3(x + 1.0, 0.0, z), v3(x + 1.0, 0.0, z + 1.0), v3(x, 0.0, z + 1.0)],
                n: v3(0.0, 1.0, 0.0),
                rgb: col,
                border: 0.03,
                border_k: 0.9,
            });
        }
    }
    let height = |i: i32, j: i32| -> u8 {
        if i < 0 || j < 0 || i >= GRID as i32 || j >= GRID as i32 {
            0
        } else {
            h[j as usize][i as usize]
        }
    };
    for j in 0..GRID {
        for i in 0..GRID {
            for k in 0..h[j][i] {
                let (ii, jj) = (i as i32, j as i32);
                let hide = [
                    k + 1 < h[j][i],
                    height(ii + 1, jj) > k,
                    height(ii - 1, jj) > k,
                    height(ii, jj + 1) > k,
                    height(ii, jj - 1) > k,
                ];
                let lo = v3(i as f32 - HALF, k as f32, j as f32 - HALF);
                add_box(&mut q, lo, v3(1.0, 1.0, 1.0), c[j][i], 0.05, 0.72, hide);
            }
        }
    }
    add_box(&mut q, v3(-0.25, 0.0, -0.25), v3(0.5, 0.5, 0.5), [0.55, 0.95, 0.35], 0.12, 0.8, [false; 5]);
    q
}

/// A stand-in worm: 16 small blocks wriggling round the food.
fn worm(t: f32, out: &mut Vec<Quad>) {
    const R: f32 = 5.0;
    let a = t * 1.2 / R;
    for i in 0..16 {
        let s = a - i as f32 * 0.42 / R;
        let n = v3(s.cos(), 0.0, s.sin());
        let wiggle = 0.28 * (t * 6.0 - i as f32 * 0.9).sin();
        let c = n * (R + wiggle);
        let size = if i == 0 { 0.44 } else { 0.40 - i as f32 * 0.008 };
        let rgb = if i == 0 {
            [0.96, 0.62, 0.58]
        } else if i % 2 == 0 {
            [0.93, 0.74, 0.69]
        } else {
            [0.90, 0.70, 0.66]
        };
        let lo = v3(c.x - size * 0.5, 0.0, c.z - size * 0.5);
        add_box(out, lo, v3(size, size * 0.75, size), rgb, 0.14, 0.88, [false; 5]);
    }
}

// -------------------------------------------------------------- render

const NEAR: f32 = 0.2;
const FOG_NEAR: f32 = 24.0;
const FOG_SCALE: f32 = 1.0 / 22.0;
const SKY_TOP: [f32; 3] = [0.42, 0.62, 0.94];
const SKY_LOW: [f32; 3] = [0.80, 0.88, 0.97];

struct Cam {
    eye: V3,
    right: V3,
    up: V3,
    fwd: V3,
    f: f32,
    cx: f32,
    cy: f32,
}

impl Cam {
    fn orbit(angle: f32, w: usize, h: usize) -> Cam {
        let eye = v3(17.0 * angle.cos(), 12.0, 17.0 * angle.sin());
        let fwd = (v3(0.0, 0.0, 0.0) - eye).norm();
        let right = fwd.cross(v3(0.0, 1.0, 0.0)).norm();
        let up = right.cross(fwd);
        let f = (h as f32 * 0.5) / (55f32.to_radians() * 0.5).tan();
        Cam { eye, right, up, fwd, f, cx: w as f32 * 0.5, cy: h as f32 * 0.5 }
    }
}

/// A screen-space vertex: position, 1/depth, and uv divided by depth.
#[derive(Clone, Copy, Default)]
struct SV {
    x: f32,
    y: f32,
    iw: f32,
    uw: f32,
    vw: f32,
}

#[derive(Clone, Copy)]
struct Tri {
    v: [SV; 3],
    rgb: [f32; 3],
    border: f32,
    k: f32,
}

/// Light, clip at the near plane, project and split a face into triangles.
fn emit(q: &Quad, cam: &Cam, light: V3, w: f32, h: f32, out: &mut Vec<Tri>) {
    if q.n.dot(cam.eye - q.p[0]) <= 0.0 {
        return; // facing away
    }
    let shade = 0.42 + 0.58 * q.n.dot(light).max(0.0);
    let rgb = [q.rgb[0] * shade * 255.0, q.rgb[1] * shade * 255.0, q.rgb[2] * shade * 255.0];
    const UV: [(f32, f32); 4] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut inp = [(V3::default(), 0.0f32, 0.0f32); 4];
    for k in 0..4 {
        let d = q.p[k] - cam.eye;
        inp[k] = (v3(d.dot(cam.right), d.dot(cam.up), d.dot(cam.fwd)), UV[k].0, UV[k].1);
    }
    let mut poly = [(V3::default(), 0.0f32, 0.0f32); 8];
    let mut n = 0;
    for k in 0..4 {
        let (a, b) = (inp[k], inp[(k + 1) % 4]);
        let (ain, bin) = (a.0.z >= NEAR, b.0.z >= NEAR);
        if ain {
            poly[n] = a;
            n += 1;
        }
        if ain != bin {
            let t = (NEAR - a.0.z) / (b.0.z - a.0.z);
            poly[n] = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
            n += 1;
        }
    }
    if n < 3 {
        return;
    }
    let mut sv = [SV::default(); 8];
    let (mut minx, mut maxx, mut miny, mut maxy) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for k in 0..n {
        let (p, u, v) = poly[k];
        let iw = 1.0 / p.z;
        let x = cam.cx + p.x * iw * cam.f;
        let y = cam.cy - p.y * iw * cam.f;
        sv[k] = SV { x, y, iw, uw: u * iw, vw: v * iw };
        minx = minx.min(x);
        maxx = maxx.max(x);
        miny = miny.min(y);
        maxy = maxy.max(y);
    }
    if maxx < 0.0 || maxy < 0.0 || minx > w || miny > h {
        return;
    }
    for k in 1..n - 1 {
        out.push(Tri { v: [sv[0], sv[k], sv[k + 1]], rgb, border: q.border, k: q.border_k });
    }
}

fn pack(r: f32, g: f32, b: f32, bgr: bool) -> u32 {
    let (r, b) = if bgr { (b, r) } else { (r, b) };
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Fill one horizontal band of the picture: sky, then every triangle.
#[allow(clippy::too_many_arguments)]
fn render_band(tris: &[Tri], y0: usize, w: usize, rows: usize, color: &mut [u32], zbuf: &mut [f32], sky: &[u32], fog: [f32; 3], bgr: bool) {
    for r in 0..rows {
        color[r * w..(r + 1) * w].fill(sky[y0 + r]);
    }
    zbuf.fill(0.0);
    for t in tris {
        raster(t, y0, rows, w, color, zbuf, fog, bgr);
    }
}

#[allow(clippy::too_many_arguments)]
fn raster(t: &Tri, y0: usize, rows: usize, w: usize, color: &mut [u32], zbuf: &mut [f32], fog: [f32; 3], bgr: bool) {
    let [a, mut b, mut c] = t.v;
    let mut area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area < 0.0 {
        std::mem::swap(&mut b, &mut c);
        area = -area;
    }
    if area < 1e-6 {
        return;
    }
    let minx = (a.x.min(b.x).min(c.x).floor() as i32).max(0);
    let maxx = (a.x.max(b.x).max(c.x).ceil() as i32).min(w as i32 - 1);
    let miny = (a.y.min(b.y).min(c.y).floor() as i32).max(y0 as i32);
    let maxy = (a.y.max(b.y).max(c.y).ceil() as i32).min((y0 + rows) as i32 - 1);
    if minx > maxx || miny > maxy {
        return;
    }
    let inv_area = 1.0 / area;
    let edge = |p: SV, q: SV, x: f32, y: f32| (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
    let (px, py) = (minx as f32 + 0.5, miny as f32 + 0.5);
    let (mut r0, mut r1, mut r2) = (edge(b, c, px, py), edge(c, a, px, py), edge(a, b, px, py));
    let (dx0, dx1, dx2) = (b.y - c.y, c.y - a.y, a.y - b.y);
    let (dy0, dy1, dy2) = (c.x - b.x, a.x - c.x, b.x - a.x);
    for y in miny..=maxy {
        let (mut w0, mut w1, mut w2) = (r0, r1, r2);
        let base = (y - y0 as i32) as usize * w;
        for x in minx..=maxx {
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let (b0, b1, b2) = (w0 * inv_area, w1 * inv_area, w2 * inv_area);
                let iz = b0 * a.iw + b1 * b.iw + b2 * c.iw;
                let idx = base + x as usize;
                if iz > zbuf[idx] {
                    zbuf[idx] = iz;
                    let z = 1.0 / iz;
                    let u = (b0 * a.uw + b1 * b.uw + b2 * c.uw) * z;
                    let v = (b0 * a.vw + b1 * b.vw + b2 * c.vw) * z;
                    let near_edge = u.min(1.0 - u).min(v).min(1.0 - v) < t.border;
                    let k = if near_edge { t.k } else { 1.0 };
                    let f = ((z - FOG_NEAR) * FOG_SCALE).clamp(0.0, 1.0);
                    let cr = t.rgb[0] * k;
                    let cg = t.rgb[1] * k;
                    let cb = t.rgb[2] * k;
                    color[idx] = pack(cr + (fog[0] - cr) * f, cg + (fog[1] - cg) * f, cb + (fog[2] - cb) * f, bgr);
                }
            }
            w0 += dx0;
            w1 += dx1;
            w2 += dx2;
        }
        r0 += dy0;
        r1 += dy1;
        r2 += dy2;
    }
}

struct Frame {
    w: usize,
    h: usize,
    color: Vec<u32>,
    zbuf: Vec<f32>,
    sky: Vec<u32>,
}

impl Frame {
    fn new(w: usize, h: usize, bgr: bool) -> Frame {
        let sky = (0..h)
            .map(|y| {
                let t = (y as f32 / h as f32 * 1.6).min(1.0);
                let c: Vec<f32> = (0..3).map(|i| (SKY_TOP[i] + (SKY_LOW[i] - SKY_TOP[i]) * t) * 255.0).collect();
                pack(c[0], c[1], c[2], bgr)
            })
            .collect();
        Frame { w, h, color: vec![0; w * h], zbuf: vec![0.0; w * h], sky }
    }

    fn render(&mut self, tris: &[Tri], threads: usize, bgr: bool) {
        let (w, h) = (self.w, self.h);
        let fog = [SKY_LOW[0] * 255.0, SKY_LOW[1] * 255.0, SKY_LOW[2] * 255.0];
        if threads <= 1 {
            render_band(tris, 0, w, h, &mut self.color, &mut self.zbuf, &self.sky, fog, bgr);
            return;
        }
        let rows_per = h.div_ceil(threads);
        let sky = &self.sky;
        std::thread::scope(|s| {
            let bands = self.color.chunks_mut(rows_per * w).zip(self.zbuf.chunks_mut(rows_per * w));
            for (k, (c, z)) in bands.enumerate() {
                let rows = c.len() / w;
                s.spawn(move || render_band(tris, k * rows_per, w, rows, c, z, sky, fog, bgr));
            }
        });
    }
}

/// Everything that goes into one picture except the on-screen text.
struct Scene {
    statics: Vec<Quad>,
    moving: Vec<Quad>,
    tris: Vec<Tri>,
    light: V3,
}

impl Scene {
    fn new() -> Scene {
        Scene { statics: world(), moving: Vec::new(), tris: Vec::new(), light: v3(0.45, 1.0, 0.3).norm() }
    }

    fn draw(&mut self, fr: &mut Frame, t: f32, threads: usize, bgr: bool) {
        let cam = Cam::orbit(t * 0.18, fr.w, fr.h);
        self.moving.clear();
        worm(t, &mut self.moving);
        self.tris.clear();
        for q in self.statics.iter().chain(self.moving.iter()) {
            emit(q, &cam, self.light, fr.w as f32, fr.h as f32, &mut self.tris);
        }
        fr.render(&self.tris, threads, bgr);
    }
}

fn upscale2(src: &[u32], w: usize, h: usize, dst: &mut Vec<u32>) {
    let dw = w * 2;
    dst.resize(dw * h * 2, 0);
    for y in 0..h {
        let row = &mut dst[2 * y * dw..(2 * y + 1) * dw];
        for (x, &p) in src[y * w..(y + 1) * w].iter().enumerate() {
            row[2 * x] = p;
            row[2 * x + 1] = p;
        }
        dst.copy_within(2 * y * dw..(2 * y + 1) * dw, (2 * y + 1) * dw);
    }
}

// ---------------------------------------------------------------- text

const FONT: &[(char, [&str; 7])] = &[
    ('0', [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."]),
    ('1', ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."]),
    ('2', [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"]),
    ('3', ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."]),
    ('4', ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."]),
    ('5', ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."]),
    ('6', ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."]),
    ('7', ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."]),
    ('8', [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."]),
    ('9', [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."]),
    ('A', [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"]),
    ('B', ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."]),
    ('C', [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."]),
    ('D', ["###..", "#..#.", "#...#", "#...#", "#...#", "#..#.", "###.."]),
    ('E', ["#####", "#....", "#....", "####.", "#....", "#....", "#####"]),
    ('F', ["#####", "#....", "#....", "####.", "#....", "#....", "#...."]),
    ('G', [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".####"]),
    ('H', ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"]),
    ('I', [".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###."]),
    ('J', ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."]),
    ('K', ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"]),
    ('L', ["#....", "#....", "#....", "#....", "#....", "#....", "#####"]),
    ('M', ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"]),
    ('N', ["#...#", "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#"]),
    ('O', [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('P', ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."]),
    ('Q', [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"]),
    ('R', ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"]),
    ('S', [".####", "#....", "#....", ".###.", "....#", "....#", "####."]),
    ('T', ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."]),
    ('U', ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('V', ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."]),
    ('W', ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "#.#.#", ".#.#."]),
    ('X', ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"]),
    ('Y', ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."]),
    ('Z', ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"]),
    ('.', [".....", ".....", ".....", ".....", ".....", ".##..", ".##.."]),
    (':', [".....", ".##..", ".##..", ".....", ".##..", ".##..", "....."]),
    ('-', [".....", ".....", ".....", "#####", ".....", ".....", "....."]),
    ('/', [".....", "....#", "...#.", "..#..", ".#...", "#....", "....."]),
    ('(', ["...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#."]),
    (')', [".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#..."]),
    (',', [".....", ".....", ".....", ".....", ".##..", "..#..", ".#..."]),
    ('+', [".....", "..#..", "..#..", "#####", "..#..", "..#..", "....."]),
    ('=', [".....", ".....", "#####", ".....", "#####", ".....", "....."]),
];

struct Font {
    glyphs: [[u8; 7]; 128],
}

impl Font {
    fn new() -> Font {
        let mut glyphs = [[0u8; 7]; 128];
        for (ch, rows) in FONT {
            for (r, line) in rows.iter().enumerate() {
                for (c, b) in line.bytes().enumerate() {
                    if b == b'#' {
                        glyphs[*ch as usize][r] |= 1 << (4 - c);
                    }
                }
            }
        }
        Font { glyphs }
    }

    fn text(&self, buf: &mut [u32], w: usize, h: usize, x0: usize, y0: usize, s: &str, sc: usize) {
        for (i, ch) in s.chars().enumerate() {
            let ch = ch.to_ascii_uppercase() as usize;
            let g = if ch < 128 { self.glyphs[ch] } else { [0; 7] };
            for (r, bits) in g.iter().enumerate() {
                for c in 0..5 {
                    if bits & (1 << (4 - c)) == 0 {
                        continue;
                    }
                    for dy in 0..sc {
                        for dx in 0..sc {
                            let (x, y) = (x0 + (i * 6 + c) * sc + dx, y0 + r * sc + dy);
                            if x < w && y < h {
                                buf[y * w + x] = 0xffffff;
                            }
                        }
                    }
                }
            }
        }
    }

    /// White text on a darkened box in the top-left corner.
    fn panel(&self, buf: &mut [u32], w: usize, h: usize, lines: &[String], sc: usize) {
        let pad = 3 * sc;
        let width = lines.iter().map(|l| l.len()).max().unwrap_or(0) * 6 * sc + 2 * pad;
        let height = lines.len() * 9 * sc + 2 * pad - 2 * sc;
        for y in 0..height.min(h) {
            for x in 0..width.min(w) {
                let p = &mut buf[y * w + x];
                *p = (*p >> 1) & 0x7f7f7f;
            }
        }
        for (i, l) in lines.iter().enumerate() {
            self.text(buf, w, h, pad, pad + i * 9 * sc, l, sc);
        }
    }
}

// ----------------------------------------------------------------- X11

struct Xwin {
    conn: RustConnection,
    win: u32,
    gc: u32,
    depth: u8,
    bgr: bool,
    max_bytes: usize,
    min_keycode: u8,
    per: usize,
    keymap: Vec<u32>,
    wm_delete: u32,
    vendor: String,
}

impl Xwin {
    fn open(w: usize, h: usize) -> Res<Xwin> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err("no DISPLAY: run this from a terminal on the Pi's desktop \
                        (for example inside the VNC session), not over SSH"
                .into());
        }
        let (conn, screen_num) = x11rb::connect(None)?;
        let setup = conn.setup();
        let screen = &setup.roots[screen_num];
        let depth = screen.root_depth;
        if depth != 24 {
            return Err(format!("the display is {}-bit; this test needs 24-bit colour", depth).into());
        }
        let bpp = setup.pixmap_formats.iter().find(|f| f.depth == 24).map(|f| f.bits_per_pixel);
        if bpp != Some(32) {
            return Err(format!("24-bit images use {:?} bits per pixel here; this test needs 32", bpp).into());
        }
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.visual_id == screen.root_visual);
        let bgr = matches!(visual, Some(v) if v.red_mask == 0xff);
        let (root, black) = (screen.root, screen.black_pixel);
        let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
        let vendor = format!("{} {}", String::from_utf8_lossy(&setup.vendor), setup.release_number);

        let win = conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .background_pixel(black)
            .event_mask(EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::STRUCTURE_NOTIFY);
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            win,
            root,
            0,
            0,
            w as u16,
            h as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &aux,
        )?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"RustyWorm 3D spike")?;
        let wm_protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let wm_delete = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        conn.change_property32(PropMode::REPLACE, win, wm_protocols, AtomEnum::ATOM, &[wm_delete])?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, win, &CreateGCAux::new())?;
        conn.map_window(win)?;
        let km = conn.get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)?.reply()?;
        let max_bytes = conn.maximum_request_bytes();
        conn.flush()?;
        Ok(Xwin {
            conn,
            win,
            gc,
            depth,
            bgr,
            max_bytes,
            min_keycode,
            per: km.keysyms_per_keycode as usize,
            keymap: km.keysyms,
            wm_delete,
            vendor,
        })
    }

    fn resize(&self, w: usize, h: usize) -> Res<()> {
        self.conn
            .configure_window(self.win, &ConfigureWindowAux::new().width(w as u32).height(h as u32))?;
        self.conn.flush()?;
        Ok(())
    }

    /// Send the picture in strips that fit in one request, then wait until
    /// the X server has taken all of it.
    fn present(&self, buf: &[u32], w: usize, h: usize) -> Res<()> {
        // SAFETY: a u32 slice viewed as bytes; alignment of u8 is 1.
        let bytes: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, buf.len() * 4) };
        let row = w * 4;
        let rows_per = (self.max_bytes.saturating_sub(64) / row).max(1);
        let mut y = 0;
        while y < h {
            let n = rows_per.min(h - y);
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                w as u16,
                n as u16,
                0,
                y as i16,
                0,
                self.depth,
                &bytes[y * row..(y + n) * row],
            )?;
            y += n;
        }
        self.conn.sync()?;
        Ok(())
    }

    fn keysym(&self, code: u8) -> u32 {
        if code < self.min_keycode {
            return 0;
        }
        let i = (code - self.min_keycode) as usize * self.per;
        self.keymap.get(i).copied().unwrap_or(0)
    }
}

// ---------------------------------------------------------------- main

struct Opts {
    bench: bool,
    preset: usize,
    threads: Option<usize>,
    shot: Option<String>,
    time: f32,
    bench_secs: f32,
}

fn parse() -> Result<Opts, String> {
    let mut o = Opts { bench: false, preset: 2, threads: None, shot: None, time: 4.0, bench_secs: 3.0 };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => o.bench = true,
            "--size" => {
                let n: usize = it.next().and_then(|v| v.parse().ok()).ok_or("--size needs 1-6")?;
                if !(1..=6).contains(&n) {
                    return Err("--size needs 1-6".into());
                }
                o.preset = n - 1;
            }
            "--threads" => {
                let n: usize = it.next().and_then(|v| v.parse().ok()).ok_or("--threads needs a number")?;
                o.threads = Some(n.max(1));
            }
            "--shot" => o.shot = Some(it.next().ok_or("--shot needs a file name")?),
            "--time" => o.time = it.next().and_then(|v| v.parse().ok()).ok_or("--time needs seconds")?,
            "--bench-secs" => {
                o.bench_secs = it.next().and_then(|v| v.parse().ok()).ok_or("--bench-secs needs seconds")?
            }
            "-h" | "--help" => {
                println!("{}", USAGE);
                std::process::exit(0);
            }
            _ => return Err(format!("unknown option {}\n\n{}", a, USAGE)),
        }
    }
    Ok(o)
}

fn machine() -> String {
    let model = std::fs::read_to_string("/proc/device-tree/model")
        .map(|s| s.trim_end_matches('\0').trim().to_string())
        .unwrap_or_else(|_| "unknown machine".into());
    format!("{} | {}", model, std::env::consts::ARCH)
}

fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

fn overlay(font: &Font, fr: &mut Frame, lines: &[String]) {
    let sc = if fr.w >= 640 { 2 } else { 1 };
    font.panel(&mut fr.color, fr.w, fr.h, lines, sc);
}

fn shot(o: &Opts, path: &str) -> Res<()> {
    let (w, h, s) = PRESETS[o.preset];
    let threads = o.threads.unwrap_or_else(cores);
    let mut fr = Frame::new(w, h, false);
    let mut scene = Scene::new();
    let t0 = Instant::now();
    scene.draw(&mut fr, o.time, threads, false);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let lines = vec![
        "FPS --".to_string(),
        format!("{}X{} X{}  THREADS {}", w, h, s, threads),
        format!("DRAW {:.1} MS  SEND -- MS", ms),
        "1-6 SIZE  T THREADS  B BENCH  SPACE PAUSE  Q QUIT".to_string(),
    ];
    overlay(&Font::new(), &mut fr, &lines);
    let mut big = Vec::new();
    let (buf, bw, bh) = if s == 2 {
        upscale2(&fr.color, w, h, &mut big);
        (&big[..], w * 2, h * 2)
    } else {
        (&fr.color[..], w, h)
    };
    let mut out = format!("P6\n{} {}\n255\n", bw, bh).into_bytes();
    for &p in buf {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::write(path, out)?;
    println!("wrote {} ({}x{}), one frame drawn in {:.1} ms with {} threads", path, bw, bh, ms, threads);
    Ok(())
}

struct Bench {
    steps: Vec<(usize, usize)>,
    idx: usize,
    t0: Instant,
    frames: u32,
    draw: f64,
    send: f64,
    rows: Vec<String>,
    quit_after: bool,
    restore: (usize, usize),
    secs: f32,
}

const WARM_UP: f32 = 0.7;

impl Bench {
    fn new(quit_after: bool, restore: (usize, usize), secs: f32) -> Bench {
        let mut steps = Vec::new();
        for p in 0..PRESETS.len() {
            steps.push((p, cores()));
            if cores() > 1 {
                steps.push((p, 1));
            }
        }
        Bench {
            steps,
            idx: 0,
            t0: Instant::now(),
            frames: 0,
            draw: 0.0,
            send: 0.0,
            rows: Vec::new(),
            quit_after,
            restore,
            secs,
        }
    }
}

fn run(o: &Opts) -> Res<()> {
    let mut preset = o.preset;
    let mut threads = o.threads.unwrap_or_else(cores);
    let mut bench = if o.bench { Some(Bench::new(true, (preset, threads), o.bench_secs)) } else { None };
    if let Some(b) = &bench {
        (preset, threads) = b.steps[0];
    }
    let (w, h, s) = PRESETS[preset];
    let x = Xwin::open(w * s, h * s)?;
    println!("RustyWorm 3D spike (throwaway test)");
    println!("machine: {} | {} CPUs | X: {}", machine(), cores(), x.vendor);
    if let Some(b) = &bench {
        let secs = (o.bench_secs + WARM_UP) * b.steps.len() as f32;
        println!("benchmark running, about {:.0} seconds...", secs.ceil());
    } else {
        println!("keys in the window: 1-6 size, t threads, b benchmark, space pause, q quit");
    }

    let font = Font::new();
    let mut scene = Scene::new();
    let mut fr = Frame::new(w, h, x.bgr);
    let mut big: Vec<u32> = Vec::new();
    let (mut sim_t, mut last, mut paused) = (0.0f32, Instant::now(), false);
    let (mut win_t0, mut wf, mut wd, mut ws) = (Instant::now(), 0u32, 0f64, 0f64);
    let (mut fps, mut draw_ms, mut send_ms) = (0.0f64, 0.0f64, 0.0f64);
    let mut last_print = Instant::now();

    loop {
        let mut new_preset = None;
        let mut quit = false;
        while let Some(ev) = x.conn.poll_for_event()? {
            match ev {
                Event::KeyPress(k) => match x.keysym(k.detail) {
                    0x71 | 0xff1b => quit = true,
                    ks @ 0x31..=0x36 if bench.is_none() => new_preset = Some((ks - 0x31) as usize),
                    0x74 if bench.is_none() => threads = if threads == 1 { cores() } else { 1 },
                    0x20 => paused = !paused,
                    0x62 if bench.is_none() => {
                        let b = Bench::new(false, (preset, threads), o.bench_secs);
                        (preset, threads) = b.steps[0];
                        new_preset = Some(preset);
                        bench = Some(b);
                        println!("benchmark running...");
                    }
                    _ => {}
                },
                Event::ClientMessage(m) if m.data.as_data32()[0] == x.wm_delete => quit = true,
                Event::Error(e) => eprintln!("X11 error: {:?}", e),
                _ => {}
            }
        }
        if quit {
            break;
        }
        if let Some(p) = new_preset {
            preset = p;
            let (w, h, s) = PRESETS[preset];
            x.resize(w * s, h * s)?;
            fr = Frame::new(w, h, x.bgr);
        }
        let (w, h, s) = PRESETS[preset];

        let t_draw = Instant::now();
        let now = Instant::now();
        if !paused {
            sim_t += (now - last).as_secs_f32();
        }
        last = now;
        scene.draw(&mut fr, sim_t, threads, x.bgr);
        let mut lines = vec![
            format!("FPS {:.1}", fps),
            format!("{}X{} X{}  THREADS {}", w, h, s, threads),
            format!("DRAW {:.1} MS  SEND {:.1} MS", draw_ms, send_ms),
        ];
        match &bench {
            Some(b) => lines.push(format!("BENCHMARK {}/{} - PLEASE WAIT", b.idx + 1, b.steps.len())),
            None => lines.push("1-6 SIZE  T THREADS  B BENCH  SPACE PAUSE  Q QUIT".to_string()),
        }
        overlay(&font, &mut fr, &lines);
        let (buf, bw, bh) = if s == 2 {
            upscale2(&fr.color, w, h, &mut big);
            (&big[..], w * 2, h * 2)
        } else {
            (&fr.color[..], w, h)
        };
        let dt_draw = t_draw.elapsed().as_secs_f64();
        let t_send = Instant::now();
        x.present(buf, bw, bh)?;
        let dt_send = t_send.elapsed().as_secs_f64();

        wf += 1;
        wd += dt_draw;
        ws += dt_send;
        let el = win_t0.elapsed().as_secs_f64();
        if el >= 1.0 {
            fps = wf as f64 / el;
            draw_ms = wd * 1000.0 / wf as f64;
            send_ms = ws * 1000.0 / wf as f64;
            (win_t0, wf, wd, ws) = (Instant::now(), 0, 0.0, 0.0);
        }
        if bench.is_none() && last_print.elapsed().as_secs_f32() >= 3.0 {
            println!(
                "{}x{} x{} threads {} | fps {:.1} | draw {:.1} ms | send {:.1} ms",
                w, h, s, threads, fps, draw_ms, send_ms
            );
            last_print = Instant::now();
        }

        let mut finished = false;
        if let Some(b) = bench.as_mut() {
            let el = b.t0.elapsed().as_secs_f32();
            if el >= WARM_UP {
                b.frames += 1;
                b.draw += dt_draw;
                b.send += dt_send;
            }
            if el >= WARM_UP + b.secs {
                let (p, th) = b.steps[b.idx];
                let (pw, ph, ps) = PRESETS[p];
                let n = b.frames.max(1) as f64;
                b.rows.push(format!(
                    "{:<9} {:>5} {:>10} {:>7} {:>7.1} {:>8.1} {:>8.1}",
                    format!("{}x{}", pw, ph),
                    format!("x{}", ps),
                    format!("{}x{}", pw * ps, ph * ps),
                    th,
                    b.frames as f64 / (el - WARM_UP) as f64,
                    b.draw * 1000.0 / n,
                    b.send * 1000.0 / n
                ));
                b.idx += 1;
                if b.idx < b.steps.len() {
                    (preset, threads) = b.steps[b.idx];
                    (b.frames, b.draw, b.send) = (0, 0.0, 0.0);
                } else {
                    finished = true;
                    (preset, threads) = b.restore;
                }
                let (w, h, s) = PRESETS[preset];
                x.resize(w * s, h * s)?;
                fr = Frame::new(w, h, x.bgr);
                b.t0 = Instant::now();
            }
        }
        if finished {
            let b = bench.take().unwrap();
            println!();
            println!("=== RustyWorm 3D spike benchmark: copy from here ===");
            println!("machine: {} | {} CPUs | X: {}", machine(), cores(), x.vendor);
            println!(
                "{:<9} {:>5} {:>10} {:>7} {:>7} {:>8} {:>8}",
                "size", "scale", "window", "threads", "fps", "draw ms", "send ms"
            );
            for r in &b.rows {
                println!("{}", r);
            }
            println!("=== to here ===");
            if b.quit_after {
                break;
            }
        }
    }
    Ok(())
}

fn main() {
    let o = match parse() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(2);
        }
    };
    let res = match &o.shot {
        Some(path) => shot(&o, path),
        None => run(&o),
    };
    if let Err(e) = res {
        eprintln!("spike3d: {}", e);
        std::process::exit(1);
    }
}
