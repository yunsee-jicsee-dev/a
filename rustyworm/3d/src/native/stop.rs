//! Ctrl+C in the terminal (SIGINT), the terminal closing (SIGHUP) and the
//! Pi shutting down (SIGTERM) end the window the normal way, so the
//! autosave is written, and then end the program as the signal would have.

use std::os::raw::c_int;
use std::sync::atomic::{AtomicI32, Ordering};

pub const SIGHUP: c_int = 1;
pub const SIGINT: c_int = 2;
pub const SIGTERM: c_int = 15;
const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;

extern "C" {
    fn signal(signum: c_int, handler: usize) -> usize;
    fn raise(sig: c_int) -> c_int;
}

/// The stop signal that came, or 0.
static ASKED: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_stop(sig: c_int) {
    ASKED.store(sig, Ordering::SeqCst);
    // A second one ends the program at once, as before, should the window
    // be stuck. signal() may be called from a handler.
    unsafe { signal(sig, SIG_DFL) };
}

/// From now on the stop signals are caught, except one that is already
/// ignored: `nohup` ignores SIGHUP so the program outlives its terminal.
pub fn catch() {
    let on_stop: extern "C" fn(c_int) = on_stop;
    for sig in [SIGHUP, SIGINT, SIGTERM] {
        // SAFETY: the handler only stores to an atomic and resets itself.
        unsafe {
            if signal(sig, on_stop as usize) == SIG_IGN {
                signal(sig, SIG_IGN);
            }
        }
    }
}

/// The stop signal that has come, if any.
pub fn asked() -> Option<c_int> {
    match ASKED.load(Ordering::SeqCst) {
        0 => None,
        sig => Some(sig),
    }
}

/// After the autosave: end the program as the signal would have, so the
/// shell that started it sees how it ended (exit status 128 + the number).
pub fn finish() {
    if let Some(sig) = asked() {
        unsafe {
            signal(sig, SIG_DFL);
            raise(sig);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a signal does now, leaving it as it is.
    fn handler(sig: c_int) -> usize {
        unsafe {
            let h = signal(sig, SIG_DFL);
            signal(sig, h);
            h
        }
    }

    #[test]
    fn stop_signals_are_caught_once_and_ignored_ones_stay_ignored() {
        catch();
        for sig in [SIGHUP, SIGINT, SIGTERM] {
            // Not caught, this ends the test program.
            unsafe { raise(sig) };
            assert_eq!(asked(), Some(sig));
            assert_eq!(handler(sig), SIG_DFL, "a second {sig} ends the program at once");
        }
        // nohup ignores SIGHUP so the program outlives its terminal.
        unsafe { signal(SIGHUP, SIG_IGN) };
        catch();
        assert_eq!(handler(SIGHUP), SIG_IGN);
        unsafe { raise(SIGHUP) };
        assert_eq!(asked(), Some(SIGTERM));
        for sig in [SIGHUP, SIGINT, SIGTERM] {
            unsafe { signal(sig, SIG_DFL) };
        }
        ASKED.store(0, Ordering::SeqCst);
    }
}
