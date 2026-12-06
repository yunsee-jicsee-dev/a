//! What the app needs from the machine it runs on: somewhere to keep maps,
//! the autosave and the settings, a way to hand files to the person and
//! take them back, and the window's title and pixel layout.

use crate::render::PixelFormat;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub trait Platform {
    /// The names of the saved maps, in any order.
    fn list_maps(&mut self) -> Vec<String>;
    fn read_map(&mut self, name: &str) -> Result<String, String>;
    fn write_map(&mut self, name: &str, text: &str) -> Result<(), String>;
    fn read_autosave(&mut self) -> Option<String>;
    fn write_autosave(&mut self, text: &str) -> Result<(), String>;
    fn read_settings(&mut self) -> Option<String>;
    fn write_settings(&mut self, text: &str) -> Result<(), String>;
    /// Hand a map's text to the person as a file; returns the message to show.
    fn export(&mut self, name: &str, text: &str) -> String;
    /// Start an import; the text arrives later as `Event::Import`. Returns
    /// the message to show.
    fn import(&mut self) -> String;
    /// How many threads may draw.
    fn threads(&self) -> usize;
    fn can_quit(&self) -> bool;
    fn set_title(&mut self, title: &str);
    /// A line for whoever runs the program: stderr on the Pi, the browser
    /// console on the web.
    fn log(&mut self, text: &str);
    /// How the window packs its pixels.
    fn format(&self) -> PixelFormat {
        PixelFormat::XRGB
    }
    /// Whether what is written is still there after the program or page
    /// closes: false in a browser that keeps nothing for the page.
    fn keeps(&self) -> bool {
        true
    }
}

/// Everything a `MemoryPlatform` keeps, shared so a test can look inside.
#[derive(Default)]
pub struct MemoryStore {
    pub maps: BTreeMap<String, String>,
    pub autosave: Option<String>,
    pub settings: Option<String>,
    pub exported: Vec<(String, String)>,
    pub imports: usize,
    pub title: String,
    pub log: Vec<String>,
    /// Makes every write fail, like a full disk.
    pub fail_writes: bool,
    /// Writes last only until the program closes, like a browser that
    /// keeps nothing for the page.
    pub keeps_nothing: bool,
}

/// A platform that keeps everything in memory: for tests.
pub struct MemoryPlatform {
    pub store: Rc<RefCell<MemoryStore>>,
    pub quit_allowed: bool,
    /// Threads that may draw: 1 unless a test or `--shot` asks for more.
    pub threads: usize,
    pub format: PixelFormat,
}

impl Default for MemoryPlatform {
    fn default() -> MemoryPlatform {
        MemoryPlatform::new()
    }
}

impl MemoryPlatform {
    pub fn new() -> MemoryPlatform {
        MemoryPlatform::shared(Rc::default())
    }

    pub fn shared(store: Rc<RefCell<MemoryStore>>) -> MemoryPlatform {
        MemoryPlatform { store, quit_allowed: false, threads: 1, format: PixelFormat::XRGB }
    }

    fn write(&self, f: impl FnOnce(&mut MemoryStore)) -> Result<(), String> {
        let mut s = self.store.borrow_mut();
        if s.fail_writes {
            return Err("the disk is full".to_string());
        }
        f(&mut s);
        Ok(())
    }
}

impl Platform for MemoryPlatform {
    fn list_maps(&mut self) -> Vec<String> {
        self.store.borrow().maps.keys().cloned().collect()
    }
    fn read_map(&mut self, name: &str) -> Result<String, String> {
        self.store.borrow().maps.get(name).cloned().ok_or_else(|| format!("there is no map called {name}"))
    }
    fn write_map(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.write(|s| {
            s.maps.insert(name.to_string(), text.to_string());
        })
    }
    fn read_autosave(&mut self) -> Option<String> {
        self.store.borrow().autosave.clone()
    }
    fn write_autosave(&mut self, text: &str) -> Result<(), String> {
        self.write(|s| s.autosave = Some(text.to_string()))
    }
    fn read_settings(&mut self) -> Option<String> {
        self.store.borrow().settings.clone()
    }
    fn write_settings(&mut self, text: &str) -> Result<(), String> {
        self.write(|s| s.settings = Some(text.to_string()))
    }
    fn export(&mut self, name: &str, text: &str) -> String {
        match self.write(|s| s.exported.push((name.to_string(), text.to_string()))) {
            Ok(()) => format!("exported {name}.rwmap"),
            Err(e) => format!("can't export: {e}"),
        }
    }
    fn import(&mut self) -> String {
        self.store.borrow_mut().imports += 1;
        "choose a map file to import".to_string()
    }
    fn threads(&self) -> usize {
        self.threads.max(1)
    }
    fn can_quit(&self) -> bool {
        self.quit_allowed
    }
    fn set_title(&mut self, title: &str) {
        self.store.borrow_mut().title = title.to_string();
    }
    fn log(&mut self, text: &str) {
        self.store.borrow_mut().log.push(text.to_string());
    }
    fn format(&self) -> PixelFormat {
        self.format
    }
    fn keeps(&self) -> bool {
        !self.store.borrow().keeps_nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_platform_keeps_what_it_is_given() {
        let store = Rc::new(RefCell::new(MemoryStore::default()));
        let mut p = MemoryPlatform::shared(store.clone());
        p.write_map("b", "two").unwrap();
        p.write_map("a", "one").unwrap();
        p.write_autosave("auto").unwrap();
        p.write_settings("preset 3\n").unwrap();
        p.set_title("RustyWorm 3D - a");
        p.log("hello");
        let msg = p.export("a", "one");
        assert!(msg.contains('a'), "{msg}");
        p.import();
        assert_eq!(p.list_maps(), vec!["a".to_string(), "b".to_string()]);
        assert_eq!(p.read_map("a").as_deref(), Ok("one"));
        assert!(p.read_map("zz").is_err());
        assert_eq!(p.read_autosave().as_deref(), Some("auto"));
        assert_eq!(p.read_settings().as_deref(), Some("preset 3\n"));
        assert_eq!((p.threads(), p.can_quit(), p.format()), (1, false, PixelFormat::XRGB));
        let s = store.borrow();
        assert_eq!(s.exported, vec![("a".to_string(), "one".to_string())]);
        assert_eq!((s.imports, s.title.as_str(), s.log.len()), (1, "RustyWorm 3D - a", 1));
    }

    #[test]
    fn threads_and_format_can_be_chosen() {
        let mut p = MemoryPlatform::new();
        p.threads = 4;
        p.format = PixelFormat::RGBA;
        assert_eq!((p.threads(), p.format()), (4, PixelFormat::RGBA));
    }

    #[test]
    fn failing_writes_change_nothing() {
        let mut p = MemoryPlatform::new();
        p.store.borrow_mut().fail_writes = true;
        assert!(p.write_map("a", "x").is_err());
        assert!(p.write_autosave("x").is_err());
        assert!(p.write_settings("x").is_err());
        assert!(p.export("a", "x").contains("can't"));
        let s = p.store.borrow();
        assert!(s.maps.is_empty() && s.autosave.is_none() && s.settings.is_none() && s.exported.is_empty());
    }
}
