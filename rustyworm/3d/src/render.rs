//! The CPU renderer from the spike: flat-shaded quads with outlined edges,
//! a sky gradient and fog, drawn into a pixel buffer, optionally in bands
//! on several threads.
//!
//! Lengths are in blocks; y is up.

use crate::math::{v3, V3};

/// Nothing closer to the eye than this is drawn.
const NEAR: f32 = 0.2;
/// By default fog starts this far from the eye and is complete
/// FOG_RANGE further on (the spike's values; a camera can move them).
const FOG_NEAR: f32 = 24.0;
const FOG_RANGE: f32 = 22.0;
const SKY_TOP: [f32; 3] = [0.42, 0.62, 0.94];
const SKY_LOW: [f32; 3] = [0.80, 0.88, 0.97];
/// Where the light comes from (normalised when used).
const LIGHT: V3 = v3(0.45, 1.0, 0.3);

/// How a face is coloured across its surface.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pattern {
    Flat,
    /// A checkerboard: tile floor(u·tiles_u) + floor(v·tiles_v), even tiles
    /// in `rgb` and odd ones in `rgb2`; every tile gets the border.
    Checker { tiles_u: f32, tiles_v: f32, rgb2: [f32; 3] },
}

/// A flat four-cornered face; corners map to uv (0,0) (1,0) (1,1) (0,1).
#[derive(Clone, Copy, Debug)]
pub struct Quad {
    pub p: [V3; 4],
    pub n: V3,
    pub rgb: [f32; 3],
    /// Within this distance of the face's (or tile's) border, in uv, the
    /// colour is multiplied by `border_k`, which outlines every block.
    pub border: f32,
    pub border_k: f32,
    pub pattern: Pattern,
}

/// Where the red, green and blue bytes go in a pixel, and what to OR in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PixelFormat {
    pub r_shift: u32,
    pub g_shift: u32,
    pub b_shift: u32,
    pub alpha: u32,
}

impl PixelFormat {
    /// X11 TrueColor.
    pub const XRGB: PixelFormat = PixelFormat { r_shift: 16, g_shift: 8, b_shift: 0, alpha: 0 };
    /// X11 with red in the low byte.
    pub const XBGR: PixelFormat = PixelFormat { r_shift: 0, g_shift: 8, b_shift: 16, alpha: 0 };
    /// A canvas ImageData on a little-endian machine.
    pub const RGBA: PixelFormat = PixelFormat { r_shift: 0, g_shift: 8, b_shift: 16, alpha: 0xFF00_0000 };

    /// Components 0..=255.
    pub fn pack(self, rgb: [f32; 3]) -> u32 {
        let c = |v: f32| v.clamp(0.0, 255.0) as u32;
        (c(rgb[0]) << self.r_shift) | (c(rgb[1]) << self.g_shift) | (c(rgb[2]) << self.b_shift) | self.alpha
    }

    pub fn pack8(self, rgb: [u8; 3]) -> u32 {
        ((rgb[0] as u32) << self.r_shift) | ((rgb[1] as u32) << self.g_shift) | ((rgb[2] as u32) << self.b_shift) | self.alpha
    }
}

/// A pinhole camera.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    eye: V3,
    right: V3,
    up: V3,
    fwd: V3,
    f: f32,
    cx: f32,
    cy: f32,
    fog_near: f32,
    fog_scale: f32,
}

impl Cam {
    /// From `eye` towards `target` with a vertical field of view, for a
    /// w×h picture. Looking straight down, the top of the picture is -z.
    pub fn look(eye: V3, target: V3, fov_deg: f32, w: usize, h: usize) -> Cam {
        let fwd = target.sub(eye).norm();
        let side = fwd.cross(v3(0.0, 1.0, 0.0));
        let right = if side.len() < 1e-6 { v3(1.0, 0.0, 0.0) } else { side.norm() };
        let up = right.cross(fwd);
        let f = (h as f32 * 0.5) / (fov_deg.to_radians() * 0.5).tan();
        Cam { eye, right, up, fwd, f, cx: w as f32 * 0.5, cy: h as f32 * 0.5, fog_near: FOG_NEAR, fog_scale: 1.0 / FOG_RANGE }
    }

    /// The same camera with the middle of its view at picture point
    /// (cx, cy) instead of the picture's middle.
    pub fn centred(self, cx: f32, cy: f32) -> Cam {
        Cam { cx, cy, ..self }
    }

    /// The same camera with fog from `near` to `near + range` away.
    pub fn fog(self, near: f32, range: f32) -> Cam {
        Cam { fog_near: near, fog_scale: 1.0 / range.max(1e-3), ..self }
    }

    pub fn eye(&self) -> V3 {
        self.eye
    }

    /// Where a point lands on the picture; None if it is behind the near
    /// plane.
    pub fn project(&self, p: V3) -> Option<(f32, f32)> {
        let d = p.sub(self.eye);
        let z = d.dot(self.fwd);
        if z < NEAR {
            return None;
        }
        Some((self.cx + d.dot(self.right) / z * self.f, self.cy - d.dot(self.up) / z * self.f))
    }

    /// The unit direction from the eye through the picture point (sx, sy).
    pub fn ray(&self, sx: f32, sy: f32) -> V3 {
        self.fwd.mul(self.f).add(self.right.mul(sx - self.cx)).add(self.up.mul(self.cy - sy)).norm()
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
    /// Shaded colours (0..255): even tiles, odd tiles.
    rgb: [f32; 3],
    rgb2: [f32; 3],
    /// Checker tiles along u and v; 0 for a flat face.
    tiles: (f32, f32),
    border: f32,
    k: f32,
}

/// Light, clip at the near plane, project and split a face into triangles.
fn emit(q: &Quad, cam: &Cam, light: V3, w: f32, h: f32, out: &mut Vec<Tri>) {
    if q.n.dot(cam.eye.sub(q.p[0])) <= 0.0 {
        return; // facing away
    }
    let shade = (0.42 + 0.58 * q.n.dot(light).max(0.0)) * 255.0;
    let lit = |c: [f32; 3]| [c[0] * shade, c[1] * shade, c[2] * shade];
    let (rgb2, tiles) = match q.pattern {
        Pattern::Flat => (q.rgb, (0.0, 0.0)),
        Pattern::Checker { tiles_u, tiles_v, rgb2 } => (rgb2, (tiles_u, tiles_v)),
    };
    const UV: [(f32, f32); 4] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut inp = [(V3::default(), 0.0f32, 0.0f32); 4];
    for k in 0..4 {
        let d = q.p[k].sub(cam.eye);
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
            poly[n] = (a.0.add(b.0.sub(a.0).mul(t)), a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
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
        out.push(Tri {
            v: [sv[0], sv[k], sv[k + 1]],
            rgb: lit(q.rgb),
            rgb2: lit(rgb2),
            tiles,
            border: q.border,
            k: q.border_k,
        });
    }
}

/// The fog's colour (0..255) and where it starts and how fast it thickens.
#[derive(Clone, Copy)]
struct Fog {
    rgb: [f32; 3],
    near: f32,
    scale: f32,
}

/// Fill one horizontal band of the picture: sky, then every triangle.
#[allow(clippy::too_many_arguments)]
fn render_band(tris: &[Tri], y0: usize, w: usize, rows: usize, color: &mut [u32], zbuf: &mut [f32], sky: &[u32], fog: Fog, format: PixelFormat) {
    for r in 0..rows {
        color[r * w..(r + 1) * w].fill(sky[y0 + r]);
    }
    zbuf.fill(0.0);
    for t in tris {
        raster(t, y0, rows, w, color, zbuf, fog, format);
    }
}

#[allow(clippy::too_many_arguments)]
fn raster(t: &Tri, y0: usize, rows: usize, w: usize, color: &mut [u32], zbuf: &mut [f32], fog: Fog, format: PixelFormat) {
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
    let (tiles_u, tiles_v) = t.tiles;
    let checker = tiles_u > 0.0 && tiles_v > 0.0;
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
                    let mut u = (b0 * a.uw + b1 * b.uw + b2 * c.uw) * z;
                    let mut v = (b0 * a.vw + b1 * b.vw + b2 * c.vw) * z;
                    let mut rgb = t.rgb;
                    if checker {
                        let (tu, tv) = (u * tiles_u, v * tiles_v);
                        let (fu, fv) = (tu.floor(), tv.floor());
                        if (fu as i32 + fv as i32) & 1 == 1 {
                            rgb = t.rgb2;
                        }
                        u = tu - fu;
                        v = tv - fv;
                    }
                    let near_edge = u.min(1.0 - u).min(v).min(1.0 - v) < t.border;
                    let k = if near_edge { t.k } else { 1.0 };
                    let f = ((z - fog.near) * fog.scale).clamp(0.0, 1.0);
                    let fog = fog.rgb;
                    let (cr, cg, cb) = (rgb[0] * k, rgb[1] * k, rgb[2] * k);
                    color[idx] = format.pack([cr + (fog[0] - cr) * f, cg + (fog[1] - cg) * f, cb + (fog[2] - cb) * f]);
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

/// A picture being drawn: its pixels and the buffers that go with them.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    pub format: PixelFormat,
    zbuf: Vec<f32>,
    sky: Vec<u32>,
    tris: Vec<Tri>,
}

impl Frame {
    pub fn new(w: usize, h: usize, format: PixelFormat) -> Frame {
        let sky = (0..h)
            .map(|y| {
                let t = (y as f32 / h as f32 * 1.6).min(1.0);
                format.pack(std::array::from_fn(|i| (SKY_TOP[i] + (SKY_LOW[i] - SKY_TOP[i]) * t) * 255.0))
            })
            .collect();
        Frame { w, h, px: vec![0; w * h], format, zbuf: vec![0.0; w * h], sky, tris: Vec::new() }
    }

    /// Draw the sky and the quads seen by the camera, in `threads` bands
    /// (1 or less draws on this thread without spawning).
    pub fn render(&mut self, quads: &[Quad], cam: &Cam, threads: usize) {
        let (w, h, format) = (self.w, self.h, self.format);
        let light = LIGHT.norm();
        self.tris.clear();
        for q in quads {
            emit(q, cam, light, w as f32, h as f32, &mut self.tris);
        }
        let fog = Fog { rgb: SKY_LOW.map(|c| c * 255.0), near: cam.fog_near, scale: cam.fog_scale };
        let tris = &self.tris;
        if threads <= 1 || h == 0 {
            render_band(tris, 0, w, h, &mut self.px, &mut self.zbuf, &self.sky, fog, format);
            return;
        }
        let rows_per = h.div_ceil(threads);
        let sky = &self.sky;
        std::thread::scope(|s| {
            let bands = self.px.chunks_mut(rows_per * w).zip(self.zbuf.chunks_mut(rows_per * w));
            for (k, (c, z)) in bands.enumerate() {
                let rows = c.len() / w;
                s.spawn(move || render_band(tris, k * rows_per, w, rows, c, z, sky, fog, format));
            }
        });
    }
}

/// Double a picture in both directions.
pub fn upscale2(src: &[u32], w: usize, h: usize, dst: &mut Vec<u32>) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    /// One 2×2 quad facing the camera at z = -5.
    fn wall() -> Vec<Quad> {
        vec![Quad {
            p: [v3(-1., -1., -5.), v3(1., -1., -5.), v3(1., 1., -5.), v3(-1., 1., -5.)],
            n: v3(0., 0., 1.),
            rgb: [0.9, 0.3, 0.2],
            border: 0.05,
            border_k: 0.7,
            pattern: Pattern::Flat,
        }]
    }

    /// A 4×4 floor seen from above, 4×4 tiles.
    fn floor() -> Quad {
        Quad {
            p: [v3(0., 0., 0.), v3(4., 0., 0.), v3(4., 0., 4.), v3(0., 0., 4.)],
            n: v3(0., 1., 0.),
            rgb: [0.8, 0.8, 0.8],
            border: 0.0,
            border_k: 1.0,
            pattern: Pattern::Checker { tiles_u: 4.0, tiles_v: 4.0, rgb2: [0.2, 0.3, 0.2] },
        }
    }

    #[test]
    fn renders_quad_in_front() {
        let mut f = Frame::new(64, 40, PixelFormat::XRGB);
        let c = Cam::look(v3(0., 0., 0.), v3(0., 0., -1.), 55.0, 64, 40);
        let sky_mid = {
            f.render(&[], &c, 1);
            f.px[20 * 64 + 32]
        };
        f.render(&wall(), &c, 1);
        assert_ne!(f.px[20 * 64 + 32], sky_mid);
        assert_eq!(f.px[0], {
            let mut g = Frame::new(64, 40, PixelFormat::XRGB);
            g.render(&[], &c, 1);
            g.px[0]
        });
    }

    #[test]
    fn threads_do_not_change_pixels() {
        let mut scene = wall();
        scene.push(floor());
        let c = Cam::look(v3(2., 3., 6.), v3(1., 0., 0.), 55.0, 160, 100);
        let mut one = Frame::new(160, 100, PixelFormat::XRGB);
        let mut four = Frame::new(160, 100, PixelFormat::XRGB);
        one.render(&scene, &c, 1);
        four.render(&scene, &c, 4);
        assert!(one.px.iter().any(|&p| p != one.px[0]));
        assert_eq!(one.px, four.px);
    }

    #[test]
    fn fog_follows_the_camera() {
        // The wall moved 40 away: deep in the default fog (24 + 22).
        let far: Vec<Quad> = wall().into_iter().map(|q| Quad { p: q.p.map(|p| v3(p.x * 8., p.y * 8., -40.)), ..q }).collect();
        let c = Cam::look(v3(0., 0., 0.), v3(0., 0., -1.), 55.0, 64, 40);
        let mut sky = Frame::new(64, 40, PixelFormat::XRGB);
        sky.render(&[], &c, 1);
        let mut fogged = Frame::new(64, 40, PixelFormat::XRGB);
        fogged.render(&far, &c, 1);
        let mut clear = Frame::new(64, 40, PixelFormat::XRGB);
        clear.render(&far, &c.fog(45.0, 30.0), 1);
        let mut near = Frame::new(64, 40, PixelFormat::XRGB);
        near.render(&wall(), &c, 1);
        let green = |p: u32| (p >> 8) & 0xFF;
        let (mid, edge) = (20 * 64 + 32, 20 * 64 + 63);
        assert_eq!(clear.px[mid], near.px[mid]);
        assert!(green(fogged.px[mid]) > green(near.px[mid]) + 60);
        assert_eq!(fogged.px[edge], sky.px[edge]);
    }

    #[test]
    fn centred_moves_the_picture_middle() {
        let c = Cam::look(v3(3., 8., 9.), v3(0., 0., 0.), 55.0, 640, 400).centred(200.0, 150.0);
        let (sx, sy) = c.project(v3(0., 0., 0.)).unwrap();
        assert!((sx - 200.0).abs() < 1e-3 && (sy - 150.0).abs() < 1e-3, "{sx},{sy}");
        let p = v3(1., 0.5, -2.);
        let (sx, sy) = c.project(p).unwrap();
        assert!(p.sub(c.eye()).norm().sub(c.ray(sx, sy)).len() < 1e-3);
    }

    #[test]
    fn rgba_has_alpha() {
        assert_eq!(PixelFormat::RGBA.pack8([255, 0, 0]), 0xFF00_00FF);
        assert_eq!(PixelFormat::XRGB.pack8([255, 0, 0]), 0x00FF_0000);
    }

    #[test]
    fn project_and_ray_agree() {
        let c = Cam::look(v3(3., 8., 9.), v3(0., 0., 0.), 55.0, 640, 400);
        let p = v3(1., 0.5, -2.);
        let (sx, sy) = c.project(p).unwrap();
        let d = c.ray(sx, sy);
        let to = p.sub(c.eye());
        assert!(to.norm().sub(d).len() < 1e-3);
    }

    #[test]
    fn checker_alternates() {
        let c = Cam::look(v3(2., 10., 2.), v3(2., 0., 2.), 55.0, 64, 64);
        let mut f = Frame::new(64, 64, PixelFormat::XRGB);
        f.render(&[floor()], &c, 1);
        let at = |x: f32, z: f32| {
            let (sx, sy) = c.project(v3(x, 0., z)).unwrap();
            f.px[sy as usize * 64 + sx as usize]
        };
        assert_ne!(at(0.5, 0.5), at(1.5, 0.5));
        assert_eq!(at(0.5, 0.5), at(1.5, 1.5));
    }
}
