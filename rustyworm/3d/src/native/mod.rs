//! The Pi's side: the X11 window, maps as files and the benchmark. Only
//! the binary has it, so the library (and the web build) never sees X11.

pub mod bench;
pub mod files;
pub mod stop;
pub mod xwin;

/// How many cores this machine has.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}
