//! `--bench`: how fast each picture size draws, as in the spike.

use super::cores;
use super::xwin::Xwin;
use rustyworm3d::app::{App, Event, Key, Mods, Options, PRESETS};
use rustyworm3d::map::Map;
use rustyworm3d::platform::MemoryPlatform;
use rustyworm3d::render::upscale2;
use std::time::Instant;

/// Seconds each step draws before it starts counting.
const WARM_UP: f64 = 0.7;

/// The board's model and the CPU type, as far as the machine says.
fn machine() -> String {
    let model = std::fs::read_to_string("/proc/device-tree/model")
        .map(|s| s.trim_end_matches('\0').trim().to_string())
        .unwrap_or_else(|_| "unknown machine".into());
    format!("{model} | {}", std::env::consts::ARCH)
}

/// Every size with all cores and then with one, `secs` seconds each,
/// drawing `map` from an orbit that turns a little every frame. The robot
/// stands still (the run is paused) but is drawn, with the watch panel.
pub fn run(map: &Map, secs: f64) -> Result<(), String> {
    let mut steps = Vec::new();
    for p in 0..PRESETS.len() {
        steps.push((p, cores()));
        if cores() > 1 {
            steps.push((p, 1));
        }
    }
    let (w, h, s) = PRESETS[steps[0].0];
    let mut x = Xwin::open(w * s, h * s, "RustyWorm 3D benchmark")?;
    println!("RustyWorm 3D benchmark");
    println!("machine: {} | {} CPUs | X: {}", machine(), cores(), x.vendor);
    println!("benchmark running, about {:.0} seconds... (q stops it)", ((secs + WARM_UP) * steps.len() as f64).ceil());
    let mut rows = Vec::new();
    let mut big = Vec::new();
    for &(preset, threads) in &steps {
        let mut p = MemoryPlatform::new();
        p.threads = threads;
        p.format = x.format();
        let opts = Options { preset: Some(preset), watch: true, map: Some(map.clone()), map_file: None, default_preset: preset };
        let mut app = App::new(Box::new(p), opts);
        app.event(Event::Key { key: Key::Char(' '), mods: Mods::default() });
        let (w, h, s) = PRESETS[preset];
        x.resize(w * s, h * s)?;
        let t0 = Instant::now();
        let (mut frames, mut draw, mut send) = (0u32, 0.0f64, 0.0f64);
        loop {
            for e in x.poll(s)? {
                if matches!(e, Event::Close | Event::Key { key: Key::Esc | Key::Char('q'), .. }) {
                    println!("benchmark stopped");
                    return Ok(());
                }
            }
            app.event(Event::Key { key: Key::Right, mods: Mods::default() });
            let t_draw = Instant::now();
            let f = app.draw();
            let (px, bw, bh) = if s == 2 {
                upscale2(&f.px, f.w, f.h, &mut big);
                (&big[..], f.w * 2, f.h * 2)
            } else {
                (&f.px[..], f.w, f.h)
            };
            let dt_draw = t_draw.elapsed().as_secs_f64();
            let t_send = Instant::now();
            x.present(px, bw, bh)?;
            let dt_send = t_send.elapsed().as_secs_f64();
            let el = t0.elapsed().as_secs_f64();
            if el >= WARM_UP {
                frames += 1;
                draw += dt_draw;
                send += dt_send;
            }
            if el >= WARM_UP + secs {
                let n = frames.max(1) as f64;
                rows.push(format!(
                    "{:<9} {:>5} {:>10} {:>7} {:>7.1} {:>8.1} {:>8.1}",
                    format!("{w}x{h}"),
                    format!("x{s}"),
                    format!("{}x{}", w * s, h * s),
                    threads,
                    frames as f64 / (el - WARM_UP),
                    draw * 1000.0 / n,
                    send * 1000.0 / n
                ));
                break;
            }
        }
    }
    println!();
    println!("=== RustyWorm 3D benchmark: copy from here ===");
    println!("machine: {} | {} CPUs | X: {}", machine(), cores(), x.vendor);
    println!("{:<9} {:>5} {:>10} {:>7} {:>7} {:>8} {:>8}", "size", "scale", "window", "threads", "fps", "draw ms", "send ms");
    for r in &rows {
        println!("{r}");
    }
    println!("=== to here ===");
    Ok(())
}
