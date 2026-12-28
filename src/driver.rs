//! OS child handles and process-group ownership for the portable runtime.
//! Rattle's standard library has no std::process::Command equivalent yet.
use std::io;
use std::process::{self, Command, Stdio};

#[cfg(target_os = "linux")]
pub fn rf_clock_ticks() -> i64 {
    // SAFETY: sysconf reads a constant OS setting and takes no pointers.
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) as i64 }
}
#[cfg(target_os = "linux")]
pub fn rf_page_bytes() -> i64 {
    // SAFETY: sysconf reads a constant OS setting and takes no pointers.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as i64 }
}

#[cfg(not(target_os = "linux"))]
pub fn rf_clock_ticks() -> i64 {
    1_000_000
}
#[cfg(not(target_os = "linux"))]
pub fn rf_page_bytes() -> i64 {
    1024
}

pub struct Child(process::Child);

pub type Pipes = (
    Child,
    process::ChildStdin,
    process::ChildStdout,
    process::ChildStderr,
);

pub fn launch<'a>(program: &str, args: impl Iterator<Item = &'a str>) -> io::Result<Pipes> {
    #[cfg(not(target_os = "linux"))]
    if program == "sh" {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = Child(command.spawn()?);
    let input = child.0.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let stdout = child.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let stderr = child.0.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
    Ok((child, input, stdout, stderr))
}

impl Drop for Child {
    fn drop(&mut self) {
        let child = &mut self.0;
        #[cfg(unix)]
        {
            // SAFETY: process_group(0) made this child leader. We still own
            // its unreaped PID, so the group cannot have been recycled.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
        }
        // The child can have exited on its own before disconnection.
        let _ = child.kill();
        let _ = child.wait();
    }
}
