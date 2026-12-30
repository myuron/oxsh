//! Signal handling for the interactive shell (POSIX.1-2017 XCU 2.11,
//! sh ASYNCHRONOUS EVENTS).
//!
//! An interactive shell must not be terminated by SIGINT, SIGQUIT or SIGTERM.
//! Instead of ignoring them (an ignored disposition would be inherited by
//! every command across `execve`), the shell catches them with a handler that
//! only records the signal. Caught signals are reset to their default action
//! by `execve`, so child processes get the default behaviour without any work
//! between `fork` and `exec`.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set by the handler when SIGINT arrives; cleared by [`take_interrupt`].
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Signals an interactive shell survives.
const SHELL_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM];

extern "C" fn on_signal(sig: libc::c_int) {
    // Only async-signal-safe work here: an atomic store.
    if sig == libc::SIGINT {
        INTERRUPTED.store(true, Ordering::SeqCst);
    }
}

/// Installs the interactive shell's handlers for SIGINT, SIGQUIT and SIGTERM.
///
/// A signal that was ignored when the shell started stays ignored, as with
/// other shells. `SA_RESTART` is not set so that a blocking read of the
/// command line returns `EINTR` on Ctrl-C.
pub fn init_interactive() -> io::Result<()> {
    for sig in SHELL_SIGNALS {
        if is_ignored(sig)? {
            continue;
        }
        // SAFETY: a zeroed sigaction is a valid starting value; the handler
        // only performs an atomic store, which is async-signal-safe.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = 0;
        // SAFETY: `action.sa_mask` is a valid sigset_t owned by us.
        unsafe { libc::sigemptyset(&mut action.sa_mask) };
        // SAFETY: `action` is fully initialised; the old action is not needed.
        if unsafe { libc::sigaction(sig, &action, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Returns whether `sig` is currently ignored.
fn is_ignored(sig: libc::c_int) -> io::Result<bool> {
    // SAFETY: a zeroed sigaction is a valid output buffer.
    let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: a null new action only queries the current disposition.
    if unsafe { libc::sigaction(sig, std::ptr::null(), &mut old) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(old.sa_sigaction == libc::SIG_IGN)
}

/// Exit status of a command line cut short by SIGINT (128 + SIGINT).
pub const INTERRUPT_STATUS: i32 = 128 + libc::SIGINT;

/// Returns whether SIGINT arrived and is still pending, without clearing it.
///
/// The executor checks this after each command and before each list item,
/// AND-OR operand and loop iteration, so that Ctrl-C abandons the whole
/// command line. The flag can only be set once [`init_interactive`] has
/// run, so a non-interactive shell is not affected.
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Returns whether SIGINT arrived since the last call, and clears the flag.
pub fn take_interrupt() -> bool {
    INTERRUPTED.swap(false, Ordering::SeqCst)
}

/// Sets the SIGINT flag as the handler would, for unit tests.
#[cfg(test)]
pub(crate) fn set_interrupted_for_test() {
    INTERRUPTED.store(true, Ordering::SeqCst);
}
