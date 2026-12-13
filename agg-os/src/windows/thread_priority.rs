//! The calling thread's priority boost on Windows (feature `thread-priority`):
//! one call that turns it off and one that reads it.
//!
//! Windows raises a thread above its base priority for a moment when a wait
//! it is in ends. A worker pool whose jobs are handed over by the UI thread
//! mid-frame does not want that: the woken worker, boosted above the UI
//! thread, takes the UI thread's own processor when no other one is free.
//! MatterCAD's compute workers (mattercad-model's `objects3d::compute`) call
//! [`disable_priority_boost`] once as each starts, and their test reads it
//! back with [`priority_boost_disabled`]; why, and what was measured, stays
//! with them.

use std::io;

use windows_sys_061::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriorityBoost, SetThreadPriorityBoost,
};

/// Turns off Windows' priority boost for the calling thread, for the rest of
/// its life: `SetThreadPriorityBoost(GetCurrentThread(), TRUE)`. The thread
/// keeps its base priority when a wait ends. On failure, the error is the
/// thread's last OS error, and the boost stays as Windows chooses.
pub fn disable_priority_boost() -> io::Result<()> {
    // SAFETY: `GetCurrentThread` takes nothing and returns a pseudo handle
    // that always names the calling thread and needs no closing;
    // `SetThreadPriorityBoost` takes that handle and a BOOL by value and
    // touches no memory of ours.
    let succeeded = unsafe { SetThreadPriorityBoost(GetCurrentThread(), 1) };
    if succeeded == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Whether Windows' priority boost is off for the calling thread:
/// `GetThreadPriorityBoost(GetCurrentThread())`. A new thread starts with it
/// on. On failure, the error is the thread's last OS error.
pub fn priority_boost_disabled() -> io::Result<bool> {
    let mut disabled = 0;
    // SAFETY: the pseudo handle always names the calling thread and needs no
    // closing; `disabled` is a live BOOL on this stack, the one place the
    // call writes.
    let succeeded = unsafe { GetThreadPriorityBoost(GetCurrentThread(), &mut disabled) };
    if succeeded == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(disabled != 0)
    }
}
