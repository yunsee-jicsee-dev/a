//! Fake mouse and keys on an X display, to drive the window under Xvfb.
//!
//! usage: xpoke move X Y | click X Y [1|2|3] | drag X1 Y1 X2 Y2 [button] | key NAME… | close
//!
//! Key names are X keysym names (Tab, Return, Down, a, F1) or single
//! characters, with `ctrl+` and `shift+` in front for held keys. `close`
//! asks RustyWorm 3D's window to close, as a window manager's close button
//! does.

use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const USAGE: &str = "usage: xpoke move X Y | click X Y [1|2|3] | drag X1 Y1 X2 Y2 [button] | key NAME... | close";
const KEY_PRESS: u8 = 2;
const KEY_RELEASE: u8 = 3;
const BUTTON_PRESS: u8 = 4;
const BUTTON_RELEASE: u8 = 5;
const MOTION: u8 = 6;
const SHIFT_L: u32 = 0xffe1;
const CONTROL_L: u32 = 0xffe3;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = poke(&args) {
        eprintln!("xpoke: {e}\n{USAGE}");
        std::process::exit(1);
    }
}

struct Display {
    conn: RustConnection,
    root: u32,
    min_keycode: u8,
    per: usize,
    keymap: Vec<u32>,
}

impl Display {
    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), String> {
        self.conn.xtest_fake_input(kind, detail, 0, self.root, x, y, 0).map_err(|e| e.to_string())?;
        self.conn.sync().map_err(|e| e.to_string())
    }

    /// The key code that types `sym`, and whether it needs Shift.
    fn keycode(&self, sym: u32) -> Result<(u8, bool), String> {
        for (i, syms) in self.keymap.chunks(self.per.max(1)).enumerate() {
            if let Some(col) = syms.iter().take(2).position(|&s| s == sym) {
                return Ok((self.min_keycode + i as u8, col == 1));
            }
        }
        Err(format!("no key types keysym {sym:#x}"))
    }

    fn key(&self, spec: &str) -> Result<(), String> {
        let (mut ctrl, mut shift, mut name) = (false, false, spec);
        loop {
            if let Some(rest) = name.strip_prefix("ctrl+") {
                (ctrl, name) = (true, rest);
            } else if let Some(rest) = name.strip_prefix("shift+") {
                (shift, name) = (true, rest);
            } else {
                break;
            }
        }
        let sym = keysym(name).ok_or_else(|| format!("unknown key {name}"))?;
        let (code, needs_shift) = self.keycode(sym)?;
        let mut held = Vec::new();
        if ctrl {
            held.push(self.keycode(CONTROL_L)?.0);
        }
        if shift || needs_shift {
            held.push(self.keycode(SHIFT_L)?.0);
        }
        for &m in &held {
            self.fake(KEY_PRESS, m, 0, 0)?;
        }
        self.fake(KEY_PRESS, code, 0, 0)?;
        self.fake(KEY_RELEASE, code, 0, 0)?;
        for &m in held.iter().rev() {
            self.fake(KEY_RELEASE, m, 0, 0)?;
        }
        std::thread::sleep(Duration::from_millis(30));
        Ok(())
    }

    /// Send WM_DELETE_WINDOW to every top-level RustyWorm 3D window.
    fn close(&self) -> Result<(), String> {
        let e = |e: &dyn std::fmt::Display| e.to_string();
        let atom = |n: &[u8]| -> Result<u32, String> { Ok(self.conn.intern_atom(false, n).map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?.atom) };
        let (protocols, delete) = (atom(b"WM_PROTOCOLS")?, atom(b"WM_DELETE_WINDOW")?);
        let tree = self.conn.query_tree(self.root).map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?;
        let mut sent = 0;
        for w in tree.children {
            let class = self.conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?;
            if class.value.starts_with(b"rustyworm3d\0") {
                let msg = ClientMessageEvent::new(32, w, protocols, [delete, 0, 0, 0, 0]);
                self.conn.send_event(false, w, EventMask::NO_EVENT, msg).map_err(|x| e(&x))?;
                sent += 1;
            }
        }
        self.conn.sync().map_err(|x| e(&x))?;
        if sent == 0 {
            return Err("no RustyWorm 3D window".to_string());
        }
        Ok(())
    }
}

/// The keysym for a name: a single printable character is its own code.
fn keysym(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if (' '..='~').contains(&c) {
            return Some(c as u32);
        }
    }
    Some(match name {
        "Tab" => 0xff09,
        "Return" | "Enter" => 0xff0d,
        "Escape" | "Esc" => 0xff1b,
        "BackSpace" => 0xff08,
        "Delete" => 0xffff,
        "Home" => 0xff50,
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "Page_Up" | "Prior" => 0xff55,
        "Page_Down" | "Next" => 0xff56,
        "F1" => 0xffbe,
        "space" => 0x20,
        "plus" => 0x2b,
        "minus" => 0x2d,
        "equal" => 0x3d,
        "comma" => 0x2c,
        "period" => 0x2e,
        "slash" => 0x2f,
        "bracketleft" => 0x5b,
        "bracketright" => 0x5d,
        _ => return None,
    })
}

fn number(args: &[String], i: usize) -> Result<i16, String> {
    let s = args.get(i).ok_or("a number is missing")?;
    s.parse().map_err(|_| format!("{s} is not a number"))
}

fn button(args: &[String], i: usize) -> Result<u8, String> {
    match args.get(i).map(String::as_str) {
        None => Ok(1),
        Some(s @ ("1" | "2" | "3")) => Ok(s.parse().unwrap()),
        Some(s) => Err(format!("button {s}? use 1, 2 or 3")),
    }
}

fn poke(args: &[String]) -> Result<(), String> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| format!("no X display: {e}"))?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
    let km = conn
        .get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let d = Display { conn, root, min_keycode, per: km.keysyms_per_keycode as usize, keymap: km.keysyms };
    match args.first().map(String::as_str) {
        Some("move") => d.fake(MOTION, 0, number(args, 1)?, number(args, 2)?),
        Some("click") => {
            let (x, y, b) = (number(args, 1)?, number(args, 2)?, button(args, 3)?);
            d.fake(MOTION, 0, x, y)?;
            std::thread::sleep(Duration::from_millis(30));
            d.fake(BUTTON_PRESS, b, x, y)?;
            std::thread::sleep(Duration::from_millis(30));
            d.fake(BUTTON_RELEASE, b, x, y)
        }
        Some("drag") => {
            let (x1, y1, x2, y2) = (number(args, 1)?, number(args, 2)?, number(args, 3)?, number(args, 4)?);
            let b = button(args, 5)?;
            d.fake(MOTION, 0, x1, y1)?;
            std::thread::sleep(Duration::from_millis(30));
            d.fake(BUTTON_PRESS, b, x1, y1)?;
            const STEPS: i32 = 10;
            for i in 1..=STEPS {
                let x = x1 as i32 + (x2 as i32 - x1 as i32) * i / STEPS;
                let y = y1 as i32 + (y2 as i32 - y1 as i32) * i / STEPS;
                std::thread::sleep(Duration::from_millis(20));
                d.fake(MOTION, 0, x as i16, y as i16)?;
            }
            std::thread::sleep(Duration::from_millis(30));
            d.fake(BUTTON_RELEASE, b, x2, y2)
        }
        Some("key") if args.len() > 1 => args[1..].iter().try_for_each(|k| d.key(k)),
        Some("close") => d.close(),
        _ => Err("what should I do?".to_string()),
    }
}
