//! Maps as files in `~/rustyworm-maps`: NAME.rwmap, the autosave
//! `.autosave.rwmap` and the settings `.settings`. A save goes to a
//! temporary file first and then takes the old file's place, keeping the
//! old one as NAME.rwmap.bak, so a power cut never leaves half a map.

use rustyworm3d::mapfile::{valid_name, MAX_BYTES};
use rustyworm3d::platform::Platform;
use rustyworm3d::render::PixelFormat;
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const AUTOSAVE: &str = ".autosave.rwmap";
const SETTINGS: &str = ".settings";

pub struct NativePlatform {
    dir: PathBuf,
    title: Rc<RefCell<String>>,
    threads: usize,
    format: PixelFormat,
}

impl NativePlatform {
    /// Maps in `$HOME/rustyworm-maps`.
    pub fn new() -> NativePlatform {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        NativePlatform::with_dir(home.join("rustyworm-maps"))
    }

    pub fn with_dir(dir: PathBuf) -> NativePlatform {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        NativePlatform { dir, title: Rc::default(), threads, format: PixelFormat::XRGB }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The window title the app last set, shared so the window can follow it.
    pub fn title(&self) -> Rc<RefCell<String>> {
        self.title.clone()
    }

    pub fn set_threads(&mut self, n: usize) {
        self.threads = n.max(1);
    }

    pub fn set_format(&mut self, f: PixelFormat) {
        self.format = f;
    }

    fn map_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.rwmap"))
    }

    /// The folder as the person would type it: `~/…` under the home folder.
    fn shown_dir(&self) -> String {
        shown(&self.dir)
    }

    fn read(&self, path: &Path) -> Option<String> {
        read_file(path).ok()
    }

    /// Write `text` to `path` through `path.tmp`, so the old file stays
    /// whole until the new one is complete.
    fn write_whole(&self, path: &Path, text: &str, keep_backup: bool) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| io_text(&e))?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let written = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })();
        if let Err(e) = written {
            if tmp.is_file() {
                let _ = std::fs::remove_file(&tmp);
            }
            return Err(io_text(&e));
        }
        if keep_backup && path.is_file() {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            let bak = PathBuf::from(bak);
            let _ = std::fs::remove_file(&bak);
            if std::fs::hard_link(path, &bak).is_err() {
                let _ = std::fs::copy(path, &bak);
            }
        }
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            io_text(&e)
        })
    }
}

impl Default for NativePlatform {
    fn default() -> NativePlatform {
        NativePlatform::new()
    }
}

/// A path as the person would type it: `~/…` under the home folder.
pub fn shown(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if !home.as_os_str().is_empty() {
            if let Ok(rest) = path.strip_prefix(&home) {
                return if rest.as_os_str().is_empty() { "~".to_string() } else { format!("~/{}", rest.display()) };
            }
        }
    }
    path.display().to_string()
}

/// An I/O error as the person should read it: without "(os error 2)".
pub fn io_text(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.find(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// A file's text, refusing files too big to be a map before reading them.
pub fn read_file(path: &Path) -> Result<String, String> {
    let len = std::fs::metadata(path).map_err(|e| io_text(&e))?.len();
    if len > MAX_BYTES as u64 {
        return Err(format!("the file is too big for a map (over {} MB)", MAX_BYTES / (1024 * 1024)));
    }
    let bytes = std::fs::read(path).map_err(|e| io_text(&e))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl Platform for NativePlatform {
    fn list_maps(&mut self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".rwmap")).map(str::to_string))
            .filter(|n| valid_name(n))
            .collect();
        names.sort();
        names
    }
    fn read_map(&mut self, name: &str) -> Result<String, String> {
        let path = self.map_path(name);
        if !path.is_file() {
            return Err(format!("there is no map called {name}"));
        }
        read_file(&path)
    }
    fn write_map(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.write_whole(&self.map_path(name), text, true)
    }
    fn read_autosave(&mut self) -> Option<String> {
        self.read(&self.dir.join(AUTOSAVE))
    }
    fn write_autosave(&mut self, text: &str) -> Result<(), String> {
        self.write_whole(&self.dir.join(AUTOSAVE), text, false)
    }
    fn read_settings(&mut self) -> Option<String> {
        self.read(&self.dir.join(SETTINGS))
    }
    fn write_settings(&mut self, text: &str) -> Result<(), String> {
        self.write_whole(&self.dir.join(SETTINGS), text, false)
    }
    fn export(&mut self, name: &str, _text: &str) -> String {
        if self.map_path(name).is_file() {
            format!("maps are files in {} ({name}.rwmap)", self.shown_dir())
        } else {
            format!("maps are files in {}: save it with Ctrl+S first", self.shown_dir())
        }
    }
    fn import(&mut self) -> String {
        format!("copy .rwmap files into {}, then open them with Ctrl+O", self.shown_dir())
    }
    fn threads(&self) -> usize {
        self.threads
    }
    fn can_quit(&self) -> bool {
        true
    }
    fn set_title(&mut self, title: &str) {
        *self.title.borrow_mut() = title.to_string();
    }
    fn log(&mut self, text: &str) {
        // Not eprintln!, which panics once the terminal is gone.
        let _ = writeln!(std::io::stderr(), "rustyworm3d: {text}");
    }
    fn format(&self) -> PixelFormat {
        self.format
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh, empty folder under the system's temporary folder.
    pub fn tempdir() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("rustyworm3d-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn saves_with_backup_and_lists() {
        let d = tempdir();
        let mut p = NativePlatform::with_dir(d.clone());
        p.write_map("a", "one").unwrap();
        p.write_map("a", "two").unwrap();
        assert_eq!(read(d.join("a.rwmap.bak")), "one");
        assert_eq!(p.read_map("a").unwrap(), "two");
        p.write_autosave("x").unwrap();
        p.write_settings("preset 1\n").unwrap();
        std::fs::write(d.join("bad name.rwmap"), "").unwrap();
        std::fs::write(d.join("notes.txt"), "").unwrap();
        p.write_map("B-2", "three").unwrap();
        assert_eq!(p.list_maps(), vec!["B-2".to_string(), "a".to_string()]);
        assert_eq!((p.read_autosave().as_deref(), p.read_settings().as_deref()), (Some("x"), Some("preset 1\n")));
        assert!(!d.join("a.rwmap.tmp").exists());
    }

    #[test]
    fn write_failure_leaves_old_file() {
        let d = tempdir();
        let mut p = NativePlatform::with_dir(d.clone());
        p.write_map("a", "one").unwrap();
        std::fs::create_dir(d.join("a.rwmap.tmp")).unwrap();
        assert!(p.write_map("a", "two").is_err());
        assert_eq!(read(d.join("a.rwmap")), "one");
    }

    #[test]
    fn a_missing_folder_is_made_when_saving() {
        let d = tempdir().join("maps");
        let mut p = NativePlatform::with_dir(d.clone());
        assert!(p.list_maps().is_empty() && p.read_autosave().is_none() && p.read_settings().is_none());
        assert!(p.read_map("a").unwrap_err().contains("no map called a"));
        p.write_map("a", "one").unwrap();
        assert_eq!(p.list_maps(), vec!["a".to_string()]);
    }

    #[test]
    fn export_and_import_say_where_maps_are() {
        let d = tempdir();
        let mut p = NativePlatform::with_dir(d.clone());
        assert!(p.export("a", "x").contains("Ctrl+S"));
        p.write_map("a", "x").unwrap();
        let m = p.export("a", "x");
        assert!(m.contains("a.rwmap") && m.contains(&d.display().to_string()), "{m}");
        assert!(p.import().contains("Ctrl+O"));
        p.set_title("RustyWorm 3D - a");
        assert_eq!(*p.title().borrow(), "RustyWorm 3D - a");
        assert!(p.can_quit() && p.threads() >= 1);
        assert_eq!(p.format(), PixelFormat::XRGB);
    }
}
