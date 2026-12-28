//! Layouts, platform-selected symbols and signal ABI for portable Unix builds.
pub use libc::{
    ECHO, ICANON, ICRNL, IEXTEN, IXON, POLLERR, POLLHUP, POLLIN, POLLNVAL, SIGSTOP, SIGTSTP,
    SIGWINCH, TCSANOW, TIOCGWINSZ, VMIN, VTIME, ioctl, localtime_r, nfds_t, pollfd, termios, time,
    winsize,
};
use std::io;

pub fn last_error() -> io::Error {
    io::Error::last_os_error()
}

pub fn install_signals(signal: extern "C" fn(i32)) -> io::Result<()> {
    // SAFETY: the handler only stores lock-free flags and the OS copies
    // this initialized action. No pointer to a stack value is retained.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = signal as *const () as libc::sighandler_t;
        libc::sigemptyset(&mut action.sa_mask);
        for sig in [
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGTERM,
            libc::SIGQUIT,
            libc::SIGWINCH,
            libc::SIGTSTP,
        ] {
            if libc::sigaction(sig, &action, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}
