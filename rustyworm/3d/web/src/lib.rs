//! RustyWorm 3D in a web page. The app is compiled to WebAssembly; the
//! page's script (shell.html) passes the person's mouse and keys in, copies
//! each picture to a canvas and keeps maps in the browser's localStorage.
//!
//! Off the web (for `cargo test`), a stand-in plays the page's part.

use rustyworm3d::app::{App, Button, Event, Held, Key, Mode, Mods, Options};
use rustyworm3d::dialog::Dialog;
use rustyworm3d::mapfile::valid_name;
use rustyworm3d::platform::Platform;
use rustyworm3d::render::PixelFormat;
use std::cell::{Cell, RefCell};

/// Where things are kept in localStorage.
const MAP_KEY: &str = "rustyworm3d/map/";
const AUTOSAVE_KEY: &str = "rustyworm3d/autosave";
const SETTINGS_KEY: &str = "rustyworm3d/settings";
/// 960x600 when nothing else says: browser windows are bigger than the Pi's.
const DEFAULT_PRESET: usize = 4;
const STORAGE_FAILED: &str = "the browser would not keep it (its storage is full or blocked)";

/// The page's side, as WebAssembly imports.
#[cfg(target_arch = "wasm32")]
mod js {
    use super::STORAGE_FAILED;

    #[link(wasm_import_module = "env")]
    extern "C" {
        fn js_storage_get(key: *const u8, key_len: u32) -> i32;
        fn js_storage_keys(prefix: *const u8, prefix_len: u32) -> i32;
        fn js_take(dst: *mut u8);
        fn js_storage_set(key: *const u8, key_len: u32, val: *const u8, val_len: u32) -> i32;
        fn js_storage_kept() -> i32;
        fn js_export(name: *const u8, name_len: u32, text: *const u8, text_len: u32) -> i32;
        fn js_import();
        fn js_set_title(p: *const u8, len: u32);
        fn js_log(p: *const u8, len: u32);
    }

    /// The `n` bytes the page is holding for us, as text.
    fn take(n: i32) -> Option<String> {
        let n = usize::try_from(n).ok()?;
        let mut buf = vec![0u8; n];
        // SAFETY: the page writes exactly the n bytes it said it holds.
        unsafe { js_take(buf.as_mut_ptr()) };
        Some(String::from_utf8(buf).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
    }

    pub fn storage_get(key: &str) -> Option<String> {
        // SAFETY: the page only reads the bytes given.
        take(unsafe { js_storage_get(key.as_ptr(), key.len() as u32) })
    }

    pub fn storage_keys(prefix: &str) -> String {
        // SAFETY: as above.
        take(unsafe { js_storage_keys(prefix.as_ptr(), prefix.len() as u32) }).unwrap_or_default()
    }

    pub fn storage_set(key: &str, val: &str) -> Result<(), String> {
        // SAFETY: as above.
        match unsafe { js_storage_set(key.as_ptr(), key.len() as u32, val.as_ptr(), val.len() as u32) } {
            0 => Ok(()),
            _ => Err(STORAGE_FAILED.to_string()),
        }
    }

    /// Whether what is stored lasts after the page closes (1), or only for
    /// this visit (0).
    pub fn storage_kept() -> bool {
        // SAFETY: no arguments.
        unsafe { js_storage_kept() != 0 }
    }

    pub fn export(name: &str, text: &str) -> i32 {
        // SAFETY: as above.
        unsafe { js_export(name.as_ptr(), name.len() as u32, text.as_ptr(), text.len() as u32) }
    }

    pub fn import() {
        // SAFETY: no arguments.
        unsafe { js_import() }
    }

    pub fn set_title(t: &str) {
        // SAFETY: as above.
        unsafe { js_set_title(t.as_ptr(), t.len() as u32) }
    }

    pub fn log(t: &str) {
        // SAFETY: as above.
        unsafe { js_log(t.as_ptr(), t.len() as u32) }
    }
}

/// A stand-in for the page, so the crate builds and its tests run off the
/// web: storage in memory, and a record of what was asked of the page.
#[cfg(not(target_arch = "wasm32"))]
pub mod js {
    use super::STORAGE_FAILED;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct Page {
        pub storage: BTreeMap<String, String>,
        pub fail_writes: bool,
        /// Storage lasts only for this visit, like a browser that blocks it.
        pub keeps_nothing: bool,
        /// What `js_export` answers: how the map was handed over.
        pub export_route: i32,
        pub exported: Vec<(String, String)>,
        pub imports: usize,
        pub title: String,
        pub log: Vec<String>,
    }

    thread_local! {
        pub static PAGE: RefCell<Page> = RefCell::default();
    }

    fn page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
        PAGE.with(|p| f(&mut p.borrow_mut()))
    }

    pub fn storage_get(key: &str) -> Option<String> {
        page(|p| p.storage.get(key).cloned())
    }

    pub fn storage_keys(prefix: &str) -> String {
        page(|p| p.storage.keys().filter_map(|k| k.strip_prefix(prefix)).collect::<Vec<_>>().join("\n"))
    }

    pub fn storage_set(key: &str, val: &str) -> Result<(), String> {
        page(|p| {
            if p.fail_writes {
                return Err(STORAGE_FAILED.to_string());
            }
            p.storage.insert(key.to_string(), val.to_string());
            Ok(())
        })
    }

    pub fn storage_kept() -> bool {
        page(|p| !p.keeps_nothing)
    }

    pub fn export(name: &str, text: &str) -> i32 {
        page(|p| {
            p.exported.push((name.to_string(), text.to_string()));
            p.export_route
        })
    }

    pub fn import() {
        page(|p| p.imports += 1)
    }

    pub fn set_title(t: &str) {
        page(|p| p.title = t.to_string())
    }

    pub fn log(t: &str) {
        page(|p| p.log.push(t.to_string()))
    }
}

/// Maps, the autosave and the settings in localStorage; files go through
/// the page.
pub struct WebPlatform;

impl Platform for WebPlatform {
    fn list_maps(&mut self) -> Vec<String> {
        let mut names: Vec<String> = js::storage_keys(MAP_KEY).lines().filter(|n| valid_name(n)).map(str::to_string).collect();
        names.sort();
        names
    }
    fn read_map(&mut self, name: &str) -> Result<String, String> {
        js::storage_get(&format!("{MAP_KEY}{name}")).ok_or_else(|| format!("there is no map called {name}"))
    }
    fn write_map(&mut self, name: &str, text: &str) -> Result<(), String> {
        js::storage_set(&format!("{MAP_KEY}{name}"), text)
    }
    fn read_autosave(&mut self) -> Option<String> {
        js::storage_get(AUTOSAVE_KEY)
    }
    fn write_autosave(&mut self, text: &str) -> Result<(), String> {
        js::storage_set(AUTOSAVE_KEY, text)
    }
    fn read_settings(&mut self) -> Option<String> {
        js::storage_get(SETTINGS_KEY)
    }
    fn write_settings(&mut self, text: &str) -> Result<(), String> {
        js::storage_set(SETTINGS_KEY, text)
    }
    fn keeps(&self) -> bool {
        js::storage_kept()
    }
    fn export(&mut self, name: &str, text: &str) -> String {
        export_message(name, js::export(name, text))
    }
    fn import(&mut self) -> String {
        js::import();
        "choose a .rwmap file, or drop one on the window, or paste map text".to_string()
    }
    fn threads(&self) -> usize {
        1
    }
    fn can_quit(&self) -> bool {
        false
    }
    fn set_title(&mut self, title: &str) {
        js::set_title(title)
    }
    fn log(&mut self, text: &str) {
        js::log(text)
    }
    fn format(&self) -> PixelFormat {
        PixelFormat::RGBA
    }
}

/// What the page did with an exported map: 0 downloaded it, 1 copied it to
/// the clipboard, 2 showed its text, 3 handed it to claude.ai's save dialog
/// (which takes only some file types, so the name ends in .txt).
fn export_message(name: &str, route: i32) -> String {
    match route {
        0 => format!("downloaded {name}.rwmap"),
        1 => format!("copied {name} to the clipboard - paste it into a .rwmap file to share"),
        3 => format!("saving {name}.rwmap.txt - rename it {name}.rwmap for the Pi"),
        _ => "map text is shown - copy it to share".to_string(),
    }
}

/// Key codes from the page: 0 is a character, the rest named keys.
fn key_from(code: u32, ch: u32) -> Option<Key> {
    Some(match code {
        0 => Key::Char(char::from_u32(ch)?),
        1 => Key::Tab,
        2 => Key::Enter,
        3 => Key::Esc,
        4 => Key::Backspace,
        5 => Key::Delete,
        6 => Key::Left,
        7 => Key::Right,
        8 => Key::Up,
        9 => Key::Down,
        10 => Key::PageUp,
        11 => Key::PageDown,
        12 => Key::Home,
        13 => Key::F1,
        _ => return None,
    })
}

/// Bit 0 Shift, bit 1 Ctrl (or the Mac's Cmd).
fn mods_from(bits: u32) -> Mods {
    Mods { shift: bits & 1 != 0, ctrl: bits & 2 != 0 }
}

/// Mouse buttons as the DOM numbers them.
fn button_from(b: u32) -> Option<Button> {
    match b {
        0 => Some(Button::Left),
        1 => Some(Button::Middle),
        2 => Some(Button::Right),
        _ => None,
    }
}

/// The DOM's `buttons` during a move: bit 0 left, bit 1 right, bit 2 middle.
fn held_from(buttons: u32) -> Held {
    Held { left: buttons & 1 != 0, middle: buttons & 4 != 0, right: buttons & 2 != 0 }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// The last picture drawn: where its pixels are, and its size.
    static PICTURE: Cell<(usize, u32, u32)> = const { Cell::new((0, 0, 0)) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

fn send(ev: Event) {
    with_app(|a| a.event(ev));
}

/// Start the app: the last map from this browser, or `classic`.
#[no_mangle]
pub extern "C" fn rw_init() {
    std::panic::set_hook(Box::new(|info| js::log(&format!("panic: {info}"))));
    let opts = Options { preset: None, watch: false, map: None, map_file: None, default_preset: DEFAULT_PRESET };
    let app = App::new(Box::new(WebPlatform), opts);
    APP.with(|a| *a.borrow_mut() = Some(app));
}

/// Let `dt` seconds pass; 1 if a new picture was drawn (see `rw_pixels`).
#[no_mangle]
pub extern "C" fn rw_frame(dt: f64) -> u32 {
    with_app(|a| {
        a.update(dt);
        if !a.wants_frame() {
            return 0;
        }
        let f = a.draw();
        PICTURE.with(|p| p.set((f.px.as_ptr() as usize, f.w as u32, f.h as u32)));
        1
    })
    .unwrap_or(0)
}

/// The last picture's pixels, RGBA bytes, row by row.
#[no_mangle]
pub extern "C" fn rw_pixels() -> *const u32 {
    PICTURE.with(|p| p.get().0 as *const u32)
}

#[no_mangle]
pub extern "C" fn rw_width() -> u32 {
    PICTURE.with(|p| p.get().1)
}

#[no_mangle]
pub extern "C" fn rw_height() -> u32 {
    PICTURE.with(|p| p.get().2)
}

/// kind 0 move, 1 press, 2 release; button 0 left, 1 middle, 2 right,
/// except for a move: the DOM's `buttons` held. Positions are picture pixels.
#[no_mangle]
pub extern "C" fn rw_mouse(kind: u32, button: u32, x: i32, y: i32, mods: u32) {
    let mods = mods_from(mods);
    match (kind, button_from(button)) {
        (0, _) => send(Event::Move { x, y, held: held_from(button) }),
        (1, Some(button)) => send(Event::Down { button, x, y, mods }),
        (2, Some(button)) => send(Event::Up { button, x, y, mods }),
        _ => {}
    }
}

/// Positive steps: the wheel turned away from the person.
#[no_mangle]
pub extern "C" fn rw_wheel(steps: i32, x: i32, y: i32, mods: u32) {
    send(Event::Wheel { steps, x, y, mods: mods_from(mods) });
}

#[no_mangle]
pub extern "C" fn rw_key(code: u32, ch: u32, mods: u32) {
    if let Some(key) = key_from(code, ch) {
        send(Event::Key { key, mods: mods_from(mods) });
    }
}

/// Room for `len` bytes the page wants to hand over with `rw_import`.
#[no_mangle]
pub extern "C" fn rw_alloc(len: u32) -> *mut u8 {
    Box::into_raw(vec![0u8; len as usize].into_boxed_slice()) as *mut u8
}

/// The text of a map file the person chose, dropped or pasted.
///
/// # Safety
/// `ptr` and `len` must be from one `rw_alloc` call; the bytes are freed here.
#[no_mangle]
pub unsafe extern "C" fn rw_import(ptr: *mut u8, len: u32) {
    // SAFETY: rw_alloc made this boxed slice and the page gives it back once.
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len as usize)) };
    send(Event::Import(String::from_utf8_lossy(&bytes).into_owned()));
}

/// The page is going away (or out of sight): keep the map for next time.
#[no_mangle]
pub extern "C" fn rw_shutdown() {
    with_app(|a| a.shutdown());
}

/// For tests: where a point (in blocks) shows in the picture, as
/// `(x << 16) | y`, or u32::MAX if it does not.
#[no_mangle]
pub extern "C" fn rw_debug_project(x: f32, y: f32, z: f32) -> u32 {
    with_app(|a| match a.cell_to_screen(x, y, z) {
        Some((sx, sy)) if (0..0xffff).contains(&sx) && (0..0xffff).contains(&sy) => ((sx as u32) << 16) | sy as u32,
        _ => u32::MAX,
    })
    .unwrap_or(u32::MAX)
}

/// For tests: the colour of a block, or -1 for an empty cell.
#[no_mangle]
pub extern "C" fn rw_debug_block(x: u32, layer: u32, z: u32) -> i32 {
    with_app(|a| a.editor().map.block(x as usize, layer as usize, z as usize).map_or(-1, i32::from)).unwrap_or(-1)
}

/// For tests: 0 build, 1 watch.
#[no_mangle]
pub extern "C" fn rw_debug_mode() -> u32 {
    with_app(|a| u32::from(a.mode() == Mode::Watch)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn rw_debug_run_time() -> f64 {
    with_app(|a| a.run().time).unwrap_or(0.0)
}

#[no_mangle]
pub extern "C" fn rw_debug_dirty() -> u32 {
    rw_unsaved()
}

/// 1 while the map has changes nothing keeps; where the browser keeps
/// nothing, the page asks before it closes.
#[no_mangle]
pub extern "C" fn rw_unsaved() -> u32 {
    with_app(|a| u32::from(a.editor().dirty)).unwrap_or(0)
}

/// For tests: 1 while a dialog (a question, the help, a list) is open.
#[no_mangle]
pub extern "C" fn rw_debug_dialog() -> u32 {
    with_app(|a| u32::from(*a.dialog() != Dialog::None)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyworm3d::mapfile::HEADER;
    use rustyworm3d::samples::sample_text;

    fn page<R>(f: impl FnOnce(&mut js::Page) -> R) -> R {
        js::PAGE.with(|p| f(&mut p.borrow_mut()))
    }

    #[test]
    fn keys_buttons_and_mods_decode() {
        assert_eq!(key_from(0, 'a' as u32), Some(Key::Char('a')));
        assert_eq!(key_from(1, 0), Some(Key::Tab));
        assert_eq!(key_from(13, 0), Some(Key::F1));
        assert_eq!(key_from(14, 0), None);
        assert_eq!(key_from(0, 0xD800), None);
        assert_eq!(mods_from(3), Mods { shift: true, ctrl: true });
        assert_eq!(mods_from(2), Mods { shift: false, ctrl: true });
        assert_eq!((button_from(0), button_from(2), button_from(3)), (Some(Button::Left), Some(Button::Right), None));
        assert_eq!(held_from(0), Held::NONE);
        assert_eq!(held_from(1), Held::only(Button::Left));
        assert_eq!(held_from(2), Held::only(Button::Right));
        assert_eq!(held_from(4), Held::only(Button::Middle));
        assert_eq!(held_from(5 | 8), Held { left: true, middle: true, right: false });
    }

    #[test]
    fn a_browser_that_keeps_nothing_is_reported() {
        assert!(WebPlatform.keeps());
        page(|pg| pg.keeps_nothing = true);
        assert!(!WebPlatform.keeps());
    }

    #[test]
    fn maps_are_kept_under_their_own_keys() {
        let mut p = WebPlatform;
        p.write_map("b", "two").unwrap();
        p.write_map("a", "one").unwrap();
        p.write_autosave("auto").unwrap();
        p.write_settings("preset 5\n").unwrap();
        page(|pg| pg.storage.insert(format!("{MAP_KEY}bad name"), String::new()));
        assert_eq!(p.list_maps(), vec!["a".to_string(), "b".to_string()]);
        assert_eq!(p.read_map("a").as_deref(), Ok("one"));
        assert!(p.read_map("zz").unwrap_err().contains("no map called zz"));
        page(|pg| {
            assert_eq!(pg.storage.get("rustyworm3d/map/b").map(String::as_str), Some("two"));
            assert_eq!(pg.storage.get("rustyworm3d/autosave").map(String::as_str), Some("auto"));
            assert_eq!(pg.storage.get("rustyworm3d/settings").map(String::as_str), Some("preset 5\n"));
            pg.fail_writes = true;
        });
        assert!(p.write_map("c", "x").unwrap_err().contains("storage is full or blocked"));
        assert_eq!((p.threads(), p.can_quit(), p.format()), (1, false, PixelFormat::RGBA));
    }

    #[test]
    fn export_says_how_the_map_was_handed_over() {
        let mut p = WebPlatform;
        let said: Vec<String> = (0..4)
            .map(|route| {
                page(|pg| pg.export_route = route);
                p.export("room", "text")
            })
            .collect();
        assert_eq!(said[0], "downloaded room.rwmap");
        assert!(said[1].contains("clipboard"));
        assert!(said[2].contains("shown"));
        assert!(said[3].contains("room.rwmap.txt"));
        assert!(p.import().contains("paste map text"));
        assert_eq!(page(|pg| (pg.exported.len(), pg.imports)), (4, 1));
    }

    #[test]
    fn the_exports_drive_the_app() {
        rw_init();
        assert_eq!((rw_frame(0.0), rw_width(), rw_height()), (1, 960, 600));
        assert!(page(|pg| pg.title.contains("classic")));
        let p = rw_debug_project(3.5, 0.0, 3.5);
        assert_ne!(p, u32::MAX);
        let (x, y) = ((p >> 16) as i32, (p & 0xffff) as i32);
        assert_eq!(rw_debug_block(3, 0, 3), -1);
        rw_mouse(0, 0, x, y, 0);
        rw_mouse(1, 0, x, y, 0);
        rw_mouse(2, 0, x, y, 0);
        assert!(rw_debug_block(3, 0, 3) >= 0);
        assert_eq!(rw_debug_dirty(), 1);
        assert_eq!(rw_unsaved(), 1);
        rw_key(1, 0, 0);
        assert_eq!(rw_debug_mode(), 1);
        rw_frame(0.25);
        assert!(rw_debug_run_time() > 0.0);
        rw_key(0, '1' as u32, 0);
        rw_frame(0.0);
        assert_eq!((rw_width(), rw_height()), (320, 200));
        // An import over unsaved work asks first; 'n' goes on without saving.
        let maze = sample_text("maze").unwrap().as_bytes();
        let ptr = rw_alloc(maze.len() as u32);
        // SAFETY: rw_alloc gave room for exactly these bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(maze.as_ptr(), ptr, maze.len());
            rw_import(ptr, maze.len() as u32);
        }
        assert_eq!(rw_debug_dialog(), 1);
        rw_key(0, 'n' as u32, 0);
        assert_eq!(rw_debug_dialog(), 0);
        assert!(rw_debug_block(3, 0, 0) >= 0);
        rw_shutdown();
        assert!(page(|pg| pg.storage.get("rustyworm3d/autosave").is_some_and(|t| t.starts_with(HEADER))));
        assert!(page(|pg| pg.log.iter().all(|l| !l.contains("panic"))));
    }
}
