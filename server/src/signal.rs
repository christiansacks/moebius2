//! Ctrl-C / SIGTERM handling without a dependency: a handler that only sets a flag.

use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn shutdown_requested() -> bool {
    REQUESTED.load(Ordering::SeqCst)
}

#[cfg(unix)]
pub fn install() {
    extern "C" fn on_signal(_: i32) {
        REQUESTED.store(true, Ordering::SeqCst);
    }
    extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // SAFETY: `signal` is the C library function; the handler only touches an atomic.
    unsafe {
        signal(2, on_signal as extern "C" fn(i32) as usize); // SIGINT
        signal(15, on_signal as extern "C" fn(i32) as usize); // SIGTERM
    }
}

#[cfg(windows)]
pub fn install() {
    extern "system" fn on_ctrl(_: u32) -> i32 {
        REQUESTED.store(true, Ordering::SeqCst);
        1
    }
    extern "system" {
        fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
    }
    // SAFETY: documented Win32 call; the handler only touches an atomic.
    unsafe {
        SetConsoleCtrlHandler(on_ctrl, 1);
    }
}

#[cfg(not(any(unix, windows)))]
pub fn install() {}
