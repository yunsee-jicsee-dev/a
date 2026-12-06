//! RustyWorm 3D on the Pi: an X11 window, maps in ~/rustyworm-maps.

mod native;

use native::files::{io_text, read_file, NativePlatform};
use native::stop;
use native::xwin::Xwin;
use rustyworm3d::app::{App, Mode, Options, PRESETS};
use rustyworm3d::map::Map;
use rustyworm3d::mapfile::{from_text, valid_name};
use rustyworm3d::platform::MemoryPlatform;
use rustyworm3d::render::upscale2;
use rustyworm3d::run::headless;
use rustyworm3d::samples::{sample, SAMPLE_NAMES};
use std::path::Path;
use std::time::{Duration, Instant};

const USAGE: &str = "usage: rustyworm3d [MAP] [options]
  MAP                  a .rwmap file or a built-in map: classic, maze, food-test, playground
  --size N             window size 1..6 (default 3, or the last one used)
  --threads N          cores used for drawing (default: all)
  --watch              start with the robot running
  --headless SECONDS   no window: run the robot on MAP and print what it does
  --shot FILE          draw one picture of MAP to a PPM file and exit
  --bench              measure drawing speed on MAP (default playground)
  -h, --help";

/// Size 3 (640×400) when nothing else says.
const DEFAULT_PRESET: usize = 2;

/// What the command line asked for.
#[derive(Debug, PartialEq)]
struct Cli {
    map: Option<String>,
    size: Option<usize>,
    threads: Option<usize>,
    watch: bool,
    headless: Option<f64>,
    shot: Option<String>,
    bench: bool,
    bench_secs: f64,
    help: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Cli, String> {
    let mut c = Cli { map: None, size: None, threads: None, watch: false, headless: None, shot: None, bench: false, bench_secs: 3.0, help: false };
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => c.help = true,
            "--watch" => c.watch = true,
            "--bench" => c.bench = true,
            "--size" => c.size = Some(whole(&value()?, &a, 6)?),
            "--threads" => c.threads = Some(whole(&value()?, &a, 1024)?),
            "--headless" => c.headless = Some(seconds(&value()?, &a)?),
            "--bench-secs" => c.bench_secs = seconds(&value()?, &a)?,
            "--shot" => c.shot = Some(value()?),
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}")),
            _ if c.map.is_some() => return Err(format!("only one map, please (got {} and {a})", c.map.as_deref().unwrap_or(""))),
            _ => c.map = Some(a),
        }
    }
    Ok(c)
}

/// A whole number from 1 to `max`.
fn whole(v: &str, option: &str, max: usize) -> Result<usize, String> {
    match v.parse::<usize>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        _ => Err(format!("{option} takes a whole number from 1 to {max}, not {v}")),
    }
}

/// A number of seconds above 0.
fn seconds(v: &str, option: &str) -> Result<f64, String> {
    match v.parse::<f64>() {
        Ok(s) if s.is_finite() && s > 0.0 => Ok(s),
        _ => Err(format!("{option} takes a number of seconds above 0, not {v}")),
    }
}

/// The map the command line names: a built-in name, a saved map's name, or
/// a file. The file name is kept only for files in the maps folder.
fn load_map_arg(arg: &str, maps_dir: &Path) -> Result<(Map, Option<String>), String> {
    if let Some(m) = sample(arg) {
        return Ok((m, None));
    }
    let saved = maps_dir.join(format!("{arg}.rwmap"));
    let path = if valid_name(arg) && !Path::new(arg).exists() && saved.is_file() { saved } else { Path::new(arg).to_path_buf() };
    if !path.exists() {
        return Err(format!("{arg}: no such file, built-in map ({}) or saved map", SAMPLE_NAMES.join(", ")));
    }
    let text = read_file(&path).map_err(|e| format!("can't open {}: {e}", path.display()))?;
    let loaded = from_text(&text).map_err(|e| format!("can't open {}: {e}", path.display()))?;
    for w in &loaded.warnings {
        eprintln!("rustyworm3d: {}: {w}", path.display());
    }
    let in_maps = match (path.canonicalize(), maps_dir.canonicalize()) {
        (Ok(p), Ok(d)) => p.parent() == Some(d.as_path()),
        _ => false,
    };
    let stem = path.file_stem().and_then(|s| s.to_str()).filter(|s| valid_name(s));
    let rwmap = path.extension().is_some_and(|e| e == "rwmap");
    let file = (in_maps && rwmap).then(|| stem.map(str::to_string)).flatten();
    Ok((loaded.map, file))
}

fn main() {
    let cli = match parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("rustyworm3d: {e}\n{USAGE}");
            std::process::exit(2);
        }
    };
    if cli.help {
        println!("{USAGE}");
        return;
    }
    if let Err(e) = start(cli) {
        eprintln!("rustyworm3d: {e}");
        std::process::exit(1);
    }
}

fn start(cli: Cli) -> Result<(), String> {
    let platform = NativePlatform::new();
    let map = match &cli.map {
        Some(a) => Some(load_map_arg(a, platform.dir())?),
        None => None,
    };
    let or_sample = |name: &str| map.clone().map_or_else(|| sample(name).expect("built-in map"), |(m, _)| m);
    if let Some(secs) = cli.headless {
        return match headless(&or_sample("classic"), secs, &mut std::io::stdout().lock()) {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(io_text(&e)),
            _ => Ok(()),
        };
    }
    if let Some(file) = &cli.shot {
        return shot(or_sample("classic"), &cli, file);
    }
    if cli.bench {
        return native::bench::run(&or_sample("playground"), cli.bench_secs);
    }
    window(&cli, platform, map)
}

/// Draw one picture, as the window would show it, to a PPM file.
fn shot(map: Map, cli: &Cli, file: &str) -> Result<(), String> {
    let mut p = MemoryPlatform::new();
    p.threads = cli.threads.unwrap_or_else(native::cores);
    let opts = Options { preset: cli.size.map(|n| n - 1), watch: cli.watch, map: Some(map), map_file: None, default_preset: DEFAULT_PRESET };
    let mut app = App::new(Box::new(p), opts);
    let (_, _, scale) = app.preset();
    let f = app.draw();
    let mut big = Vec::new();
    let (px, w, h) = if scale == 2 {
        upscale2(&f.px, f.w, f.h, &mut big);
        (&big[..], f.w * 2, f.h * 2)
    } else {
        (&f.px[..], f.w, f.h)
    };
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for &c in px {
        out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
    }
    std::fs::write(file, out).map_err(|e| format!("can't write {file}: {}", io_text(&e)))?;
    println!("wrote {file} ({w}x{h})");
    Ok(())
}

/// The window: events in, pictures out, until the person quits or a stop
/// signal comes (Ctrl+C, the terminal closing, the Pi shutting down).
fn window(cli: &Cli, mut platform: NativePlatform, map: Option<(Map, Option<String>)>) -> Result<(), String> {
    if let Some(n) = cli.threads {
        platform.set_threads(n);
    }
    let first = PRESETS[cli.size.map_or(DEFAULT_PRESET, |n| n - 1)];
    let mut x = Xwin::open(first.0 * first.2, first.1 * first.2, "RustyWorm 3D")?;
    platform.set_format(x.format());
    let title = platform.title();
    let (map, map_file) = match map {
        Some((m, f)) => (Some(m), f),
        None => (None, None),
    };
    let opts = Options { preset: cli.size.map(|n| n - 1), watch: cli.watch, map, map_file, default_preset: DEFAULT_PRESET };
    stop::catch();
    let mut app = App::new(Box::new(platform), opts);
    let result = window_loop(&mut x, &mut app, &title, first);
    app.shutdown();
    stop::finish();
    result
}

fn window_loop(x: &mut Xwin, app: &mut App, title: &std::cell::RefCell<String>, mut shown: (usize, usize, usize)) -> Result<(), String> {
    let mut shown_title = String::new();
    let mut big = Vec::new();
    let mut redraw = true;
    let mut last = Instant::now();
    loop {
        for e in x.poll(shown.2)? {
            app.event(e);
        }
        let now = Instant::now();
        app.update((now - last).as_secs_f64());
        last = now;
        if app.quit() || stop::asked().is_some() {
            return Ok(());
        }
        let p = app.preset();
        if p != shown {
            x.resize(p.0 * p.2, p.1 * p.2)?;
            shown = p;
            redraw = true;
        }
        if *title.borrow() != shown_title {
            shown_title = title.borrow().clone();
            x.set_title(&shown_title);
        }
        if app.wants_frame() || x.take_exposed() || redraw {
            redraw = false;
            let f = app.draw();
            if p.2 == 2 {
                upscale2(&f.px, f.w, f.h, &mut big);
                x.present(&big, f.w * 2, f.h * 2)?;
            } else {
                x.present(&f.px, f.w, f.h)?;
            }
        } else {
            std::thread::sleep(Duration::from_millis(if app.mode() == Mode::Watch { 5 } else { 10 }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::files::tests::tempdir;
    use rustyworm3d::mapfile::to_text;

    fn args(s: &str) -> impl Iterator<Item = String> + '_ {
        s.split_whitespace().map(str::to_string)
    }

    #[test]
    fn cli_reads_options() {
        let c = parse(args("maze --size 1 --threads 2 --watch")).unwrap();
        assert_eq!((c.map.as_deref(), c.size, c.threads, c.watch, c.bench), (Some("maze"), Some(1), Some(2), true, false));
        let c = parse(args("--headless 30 food-test")).unwrap();
        assert_eq!((c.headless, c.map.as_deref()), (Some(30.0), Some("food-test")));
        let c = parse(args("--bench --bench-secs 0.5 --shot p.ppm")).unwrap();
        assert_eq!((c.bench, c.bench_secs, c.shot.as_deref()), (true, 0.5, Some("p.ppm")));
        assert_eq!(parse(args("")).unwrap().bench_secs, 3.0);
        assert!(parse(args("-h")).unwrap().help);
        for bad in ["--size 7", "--size 0", "--size", "--threads 0", "--headless -1", "--headless x", "--frobnicate", "a b", "--shot"] {
            assert!(parse(args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn map_argument_finds_samples_and_files() {
        let d = tempdir();
        let maps = d.join("rustyworm-maps");
        std::fs::create_dir(&maps).unwrap();
        std::fs::write(maps.join("mine.rwmap"), to_text(&Map::new("mine", 10, 10))).unwrap();
        std::fs::write(d.join("other.rwmap"), to_text(&Map::new("other", 12, 12))).unwrap();
        std::fs::write(d.join("junk.rwmap"), "hello").unwrap();
        let (m, f) = load_map_arg("maze", &maps).unwrap();
        assert_eq!((m.name.as_str(), f), ("maze", None));
        let (m, f) = load_map_arg(maps.join("mine.rwmap").to_str().unwrap(), &maps).unwrap();
        assert_eq!((m.width, f.as_deref()), (10, Some("mine")));
        let (m, f) = load_map_arg("mine", &maps).unwrap();
        assert_eq!((m.width, f.as_deref()), (10, Some("mine")));
        let (m, f) = load_map_arg(d.join("other.rwmap").to_str().unwrap(), &maps).unwrap();
        assert_eq!((m.width, f), (12, None));
        let e = load_map_arg(d.join("nope.rwmap").to_str().unwrap(), &maps).unwrap_err();
        assert!(e.contains("nope.rwmap"), "{e}");
        let e = load_map_arg(d.join("junk.rwmap").to_str().unwrap(), &maps).unwrap_err();
        assert!(e.contains("not a RustyWorm map"), "{e}");
    }
}
