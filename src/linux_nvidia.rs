//! Only the Linux command bridge lives here. The static Rattle image cannot
//! load the driver's glibc NVML library. Do not involve a shell or the PATH.
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: usize = 4096;

pub fn read(dst: &mut [u8], fans: u8) -> i32 {
    if dst.len() != LIMIT {
        return 0;
    }
    // A nonblocking reader also bounds the wait if a descendant inherits stdout.
    let Ok((mut reader, writer)) = UnixStream::pair() else {
        return 0;
    };
    if reader.set_nonblocking(true).is_err() {
        return 0;
    }
    let mut command = if fans == 0 {
        let mut smi = Command::new("/usr/bin/nvidia-smi");
        smi.args([
            "--query-gpu=index,utilization.gpu,utilization.memory,memory.used,memory.total,fan.speed,name",
            "--format=csv,noheader,nounits",
        ]);
        smi
    } else {
        // Ignore site packages, PYTHONPATH and the working directory. Failure
        // of this optional driver query leaves the ordinary GPU report intact.
        let mut python = Command::new("/usr/bin/python3");
        python.args(["-I", "-S", "-B", "-c", include_str!("nvidia_fans.py")]);
        python
    };
    let Ok(mut child) = command
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .spawn()
    else {
        return 0;
    };
    // Close the parent copy of the write end so a completed reply reaches EOF.
    drop(command);
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return 0,
            Ok(None) if start.elapsed() < Duration::from_millis(500) => {
                std::thread::sleep(Duration::from_millis(4));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return 0;
            }
        }
    }
    // Reject partial output, including oversized replies.
    let mut size = 0;
    while size < dst.len() {
        match reader.read(&mut dst[size..]) {
            Ok(0) => return size as i32,
            Ok(n) => size += n,
            Err(_) => return 0,
        }
    }
    0
}

/// # Safety
/// The Rattle caller supplies one exclusive mutable byte slice valid for
/// this call, passed as a pointer followed by the slice length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rf_nvidia(dst: *mut u8, len: usize, fans: u8) -> i32 {
    if dst.is_null() || len != LIMIT {
        return 0;
    }
    // SAFETY: the live Rattle slice owns the checked 4096 bytes exclusively.
    read(unsafe { std::slice::from_raw_parts_mut(dst, len) }, fans)
}
