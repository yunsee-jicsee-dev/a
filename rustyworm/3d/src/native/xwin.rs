//! The Pi's window: an X11 window the frames are sent to, and the
//! keyboard and mouse events that come back.

use rustyworm3d::app::{Button, Event, Held, Key, Mods};
use rustyworm3d::render::PixelFormat;
use std::fmt::Display;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::WmSizeHints;
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, KeyButMask, PropMode, WindowClass,
};
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub const NO_DISPLAY: &str = "no X display found. Run it on the Pi desktop or in VNC; over plain SSH use the terminal version (rustyworm).";

/// X11 errors as one line of text.
trait Text<T> {
    fn text(self) -> Result<T, String>;
}

impl<T, E: Display> Text<T> for Result<T, E> {
    fn text(self) -> Result<T, String> {
        self.map_err(|e| format!("X11: {e}"))
    }
}

pub struct Xwin {
    conn: RustConnection,
    win: u32,
    gc: u32,
    depth: u8,
    format: PixelFormat,
    max_bytes: usize,
    min_keycode: u8,
    per: usize,
    keymap: Vec<u32>,
    wm_delete: u32,
    net_wm_name: u32,
    utf8: u32,
    exposed: bool,
    /// The X server's name and version, for the benchmark.
    pub vendor: String,
}

impl Xwin {
    /// A w×h window. The screen must use 24-bit colour in 32-bit pixels,
    /// as the frames are sent as they are.
    pub fn open(w: usize, h: usize, title: &str) -> Result<Xwin, String> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err(NO_DISPLAY.into());
        }
        let (conn, screen_num) = x11rb::connect(None).map_err(|_| NO_DISPLAY.to_string())?;
        let setup = conn.setup();
        let screen = &setup.roots[screen_num];
        let depth = screen.root_depth;
        if depth != 24 {
            return Err(format!("the screen must use 24-bit colour (this one uses {depth}-bit)."));
        }
        let bpp = setup.pixmap_formats.iter().find(|f| f.depth == 24).map_or(0, |f| f.bits_per_pixel);
        if bpp != 32 {
            return Err(format!("the screen must keep 24-bit colour in 32-bit pixels (this one uses {bpp})."));
        }
        let visual = screen.allowed_depths.iter().flat_map(|d| d.visuals.iter()).find(|v| v.visual_id == screen.root_visual);
        let format = if matches!(visual, Some(v) if v.red_mask == 0xff) { PixelFormat::XBGR } else { PixelFormat::XRGB };
        let (root, black) = (screen.root, screen.black_pixel);
        let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
        let vendor = format!("{} {}", String::from_utf8_lossy(&setup.vendor), setup.release_number);

        let win = conn.generate_id().text()?;
        let events = EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY;
        let aux = CreateWindowAux::new().background_pixel(black).event_mask(events);
        conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, win, root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &aux)
            .text()?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"rustyworm3d\0RustyWorm3D\0").text()?;
        let atom = |name: &[u8]| -> Result<u32, String> { Ok(conn.intern_atom(false, name).text()?.reply().text()?.atom) };
        let (wm_protocols, wm_delete) = (atom(b"WM_PROTOCOLS")?, atom(b"WM_DELETE_WINDOW")?);
        let (net_wm_name, utf8) = (atom(b"_NET_WM_NAME")?, atom(b"UTF8_STRING")?);
        conn.change_property32(PropMode::REPLACE, win, wm_protocols, AtomEnum::ATOM, &[wm_delete]).text()?;
        let gc = conn.generate_id().text()?;
        conn.create_gc(gc, win, &CreateGCAux::new()).text()?;
        let km = conn.get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1).text()?.reply().text()?;
        let max_bytes = conn.maximum_request_bytes();
        let x = Xwin {
            conn,
            win,
            gc,
            depth,
            format,
            max_bytes,
            min_keycode,
            per: km.keysyms_per_keycode as usize,
            keymap: km.keysyms,
            wm_delete,
            net_wm_name,
            utf8,
            exposed: false,
            vendor,
        };
        x.size_hints(w, h)?;
        x.set_title(title);
        x.conn.map_window(win).text()?;
        x.conn.flush().text()?;
        Ok(x)
    }

    /// Tell the window manager the window is exactly w×h: the picture does
    /// not stretch.
    fn size_hints(&self, w: usize, h: usize) -> Result<(), String> {
        let mut hints = WmSizeHints::new();
        hints.min_size = Some((w as i32, h as i32));
        hints.max_size = Some((w as i32, h as i32));
        hints.set_normal_hints(&self.conn, self.win).text()?;
        Ok(())
    }

    pub fn resize(&self, w: usize, h: usize) -> Result<(), String> {
        self.size_hints(w, h)?;
        self.conn.configure_window(self.win, &ConfigureWindowAux::new().width(w as u32).height(h as u32)).text()?;
        self.conn.flush().text()
    }

    pub fn set_title(&self, t: &str) {
        let _ = self.conn.change_property8(PropMode::REPLACE, self.win, AtomEnum::WM_NAME, AtomEnum::STRING, t.as_bytes());
        let _ = self.conn.change_property8(PropMode::REPLACE, self.win, self.net_wm_name, self.utf8, t.as_bytes());
        let _ = self.conn.flush();
    }

    /// Send the picture in strips that fit in one request, then wait until
    /// the X server has taken all of it.
    pub fn present(&self, px: &[u32], w: usize, h: usize) -> Result<(), String> {
        // SAFETY: a u32 slice viewed as bytes; u8 needs no alignment.
        let bytes: &[u8] = unsafe { std::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 4) };
        let row = w * 4;
        let rows_per = (self.max_bytes.saturating_sub(64) / row).max(1);
        let mut y = 0;
        while y < h {
            let n = rows_per.min(h - y);
            self.conn
                .put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, w as u16, n as u16, 0, y as i16, 0, self.depth, &bytes[y * row..(y + n) * row])
                .text()?;
            y += n;
        }
        self.conn.sync().text()
    }

    /// The events waiting, with positions divided by `scale` (the picture
    /// is shown `scale` times bigger). Moves in a row keep only the last.
    pub fn poll(&mut self, scale: usize) -> Result<Vec<Event>, String> {
        let s = scale.max(1) as i32;
        let mut out = Vec::new();
        while let Some(ev) = self.conn.poll_for_event().text()? {
            let mods = |state: KeyButMask| {
                let st = u16::from(state);
                Mods { shift: st & u16::from(KeyButMask::SHIFT) != 0, ctrl: st & u16::from(KeyButMask::CONTROL) != 0 }
            };
            let e = match ev {
                XEvent::KeyPress(k) => {
                    let m = mods(k.state);
                    match translate_key(self.keysyms(k.detail), m.shift) {
                        Some(key) => Event::Key { key, mods: m },
                        None => continue,
                    }
                }
                XEvent::ButtonPress(b) => {
                    let (x, y, mods) = (b.event_x as i32 / s, b.event_y as i32 / s, mods(b.state));
                    match b.detail {
                        4 | 5 => Event::Wheel { steps: if b.detail == 4 { 1 } else { -1 }, x, y, mods },
                        d => match button(d) {
                            Some(button) => Event::Down { button, x, y, mods },
                            None => continue,
                        },
                    }
                }
                XEvent::ButtonRelease(b) => match button(b.detail) {
                    Some(button) => Event::Up { button, x: b.event_x as i32 / s, y: b.event_y as i32 / s, mods: mods(b.state) },
                    None => continue,
                },
                XEvent::MotionNotify(m) => {
                    let e = Event::Move { x: m.event_x as i32 / s, y: m.event_y as i32 / s, held: held_from_state(u16::from(m.state)) };
                    if matches!(out.last(), Some(Event::Move { .. })) {
                        out.pop();
                    }
                    e
                }
                XEvent::Expose(_) => {
                    self.exposed = true;
                    continue;
                }
                XEvent::ClientMessage(m) if m.data.as_data32()[0] == self.wm_delete => Event::Close,
                XEvent::Error(e) => {
                    eprintln!("rustyworm3d: X11 error: {e:?}");
                    continue;
                }
                _ => continue,
            };
            out.push(e);
        }
        Ok(out)
    }

    /// Whether the window was uncovered since the last call: what was
    /// on it must be drawn again.
    pub fn take_exposed(&mut self) -> bool {
        std::mem::take(&mut self.exposed)
    }

    pub fn format(&self) -> PixelFormat {
        self.format
    }

    fn keysyms(&self, code: u8) -> &[u32] {
        if code < self.min_keycode {
            return &[];
        }
        let i = (code - self.min_keycode) as usize * self.per;
        self.keymap.get(i..(i + self.per).min(self.keymap.len())).unwrap_or(&[])
    }
}

fn button(detail: u8) -> Option<Button> {
    match detail {
        1 => Some(Button::Left),
        2 => Some(Button::Middle),
        3 => Some(Button::Right),
        _ => None,
    }
}

/// The key for a key code's keysyms (`keysyms[1]` is the shifted one), or
/// None for keys the app does not use (Shift itself, for one).
/// The buttons a motion event says are held (its state's Button1-3 bits).
pub fn held_from_state(state: u16) -> Held {
    let has = |b: KeyButMask| state & u16::from(b) != 0;
    Held { left: has(KeyButMask::BUTTON1), middle: has(KeyButMask::BUTTON2), right: has(KeyButMask::BUTTON3) }
}

pub fn translate_key(keysyms: &[u32], shift: bool) -> Option<Key> {
    let base = *keysyms.first()?;
    let sym = match keysyms.get(1) {
        Some(&s) if shift && s != 0 => s,
        _ => base,
    };
    Some(match sym {
        // Tab, and ISO_Left_Tab (Shift+Tab).
        0xff09 | 0xfe20 => Key::Tab,
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Esc,
        0xff08 => Key::Backspace,
        0xffff | 0xff9f => Key::Delete,
        0xff51 | 0xff96 => Key::Left,
        0xff52 | 0xff97 => Key::Up,
        0xff53 | 0xff98 => Key::Right,
        0xff54 | 0xff99 => Key::Down,
        0xff55 | 0xff9a => Key::PageUp,
        0xff56 | 0xff9b => Key::PageDown,
        0xff50 | 0xff95 => Key::Home,
        0xffbe => Key::F1,
        0xffab => Key::Char('+'),
        0xffad => Key::Char('-'),
        0x20..=0x7e => Key::Char(sym as u8 as char),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_translate() {
        assert_eq!(translate_key(&[0xff09], false), Some(Key::Tab));
        assert_eq!(translate_key(&[0xfe20], true), Some(Key::Tab));
        assert_eq!(translate_key(&[0x3d, 0x2b], true), Some(Key::Char('+')));
        assert_eq!(translate_key(&[0x61, 0x41], false), Some(Key::Char('a')));
        assert_eq!(translate_key(&[0x61, 0x41], true), Some(Key::Char('A')));
        assert_eq!(translate_key(&[0xff55], false), Some(Key::PageUp));
        assert_eq!(translate_key(&[0xffe1], false), None);
        assert_eq!(translate_key(&[], false), None);
        // The keypad's arrows, plus and minus, and Enter.
        assert_eq!(translate_key(&[0xff96, 0xffb4], false), Some(Key::Left));
        assert_eq!(translate_key(&[0xffab], false), Some(Key::Char('+')));
        assert_eq!(translate_key(&[0xff8d], false), Some(Key::Enter));
        assert_eq!(translate_key(&[0xffbe], false), Some(Key::F1));
    }

    #[test]
    fn motion_says_which_buttons_are_held() {
        let (b1, b2, b3) = (u16::from(KeyButMask::BUTTON1), u16::from(KeyButMask::BUTTON2), u16::from(KeyButMask::BUTTON3));
        assert_eq!(held_from_state(0), Held::NONE);
        assert_eq!(held_from_state(b1), Held::only(Button::Left));
        assert_eq!(held_from_state(b2 | u16::from(KeyButMask::SHIFT)), Held::only(Button::Middle));
        assert_eq!(held_from_state(b1 | b3), Held { left: true, middle: false, right: true });
        // The wheel's buttons are not held buttons.
        assert_eq!(held_from_state(u16::from(KeyButMask::BUTTON4)), Held::NONE);
    }
}
