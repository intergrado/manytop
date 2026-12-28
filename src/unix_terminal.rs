//! Terminal and wakeup bridge for portable Unix builds.
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

static STOP: AtomicBool = AtomicBool::new(false);
static SUSPEND: AtomicBool = AtomicBool::new(false);

extern "C" fn signal(sig: i32) {
    match sig {
        libc::SIGTSTP => SUSPEND.store(true, Ordering::Relaxed),
        libc::SIGWINCH => {}
        _ => STOP.store(true, Ordering::Relaxed),
    }
}

pub fn hostname() -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: name is writable for exactly the requested buffer length.
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
        return None;
    }
    let end = name.iter().position(|&b| b == 0)?;
    std::str::from_utf8(&name[..end]).ok().map(str::to_owned)
}

pub fn clock() -> i32 {
    // SAFETY: time() accepts a null output and localtime_r initializes tm on success.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::MaybeUninit::uninit();
        if libc::localtime_r(&now, tm.as_mut_ptr()).is_null() {
            return 0;
        }
        let t = tm.assume_init();
        t.tm_hour * 10000 + t.tm_min * 100 + t.tm_sec
    }
}

pub fn size(w: &mut i32, h: &mut i32) {
    // SAFETY: TIOCGWINSZ writes a winsize into the supplied storage on success.
    let mut size = std::mem::MaybeUninit::<libc::winsize>::uninit();
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, size.as_mut_ptr()) } == 0 {
        // SAFETY: successful ioctl above initialized the output.
        let size = unsafe { size.assume_init() };
        if size.ws_col > 0 && size.ws_row > 0 {
            *w = i32::from(size.ws_col);
            *h = i32::from(size.ws_row);
        }
    }
}

pub struct Wake(UnixStream);

impl Wake {
    pub fn notify(&self) {
        // The socket is nonblocking. If it is full, an earlier notification
        // is already waiting. When the main loop leaves, the peer is closed.
        let _ = (&self.0).write(&[1]);
    }
}

pub struct Terminal {
    wake: Arc<Wake>,
    read: UnixStream,
    saved: Option<libc::termios>,
}

impl Terminal {
    pub fn open(interactive: bool) -> io::Result<Self> {
        let (read, write) = UnixStream::pair()?;
        read.set_nonblocking(true)?;
        write.set_nonblocking(true)?;
        let mut terminal = Self {
            wake: Arc::new(Wake(write)),
            read,
            saved: None,
        };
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
        if interactive {
            terminal.enter()?;
        }
        Ok(terminal)
    }

    pub fn waker(&self) -> Arc<Wake> {
        self.wake.clone()
    }

    fn enter(&mut self) -> io::Result<()> {
        // SAFETY: the attribute structure is initialized by tcgetattr and
        // copied by tcsetattr. Read and modify only after successful return.
        unsafe {
            let mut raw = std::mem::MaybeUninit::uninit();
            if libc::tcgetattr(0, raw.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut current = raw.assume_init();
            self.saved = Some(current);
            current.c_lflag &= !(libc::ECHO | libc::ICANON | libc::IEXTEN);
            current.c_iflag &= !(libc::IXON | libc::ICRNL);
            current.c_cc[libc::VMIN] = 0;
            current.c_cc[libc::VTIME] = 0;
            if libc::tcsetattr(0, libc::TCSANOW, &current) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        crate::stdio::write_all(
            1,
            b"\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?1006h\x1b[?1000h\x1b[2J",
        )
    }

    fn leave(&mut self) {
        if let Some(saved) = self.saved.take() {
            // Terminal restoration must proceed even after a broken output.
            let _ = crate::stdio::write_all(
                1,
                b"\x1b[?1000l\x1b[?1006l\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l",
            );
            // SAFETY: these are the exact attributes obtained for this descriptor.
            while unsafe { libc::tcsetattr(0, libc::TCSANOW, &saved) } != 0 {
                if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break;
                }
            }
        }
    }

    pub fn wait(&mut self, timeout_ms: i32, keys: &mut [u8]) -> i32 {
        if STOP.load(Ordering::Relaxed) {
            return -1;
        }
        if SUSPEND.swap(false, Ordering::Relaxed) {
            let resume = self.saved.is_some();
            self.leave();
            // SAFETY: only suspend our own process, with the terminal restored.
            unsafe {
                libc::raise(libc::SIGSTOP);
            }
            if resume && self.enter().is_err() {
                return -1;
            }
            return -2;
        }
        let mut fds = [
            libc::pollfd {
                fd: self.read.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: if self.saved.is_some() { 0 } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: the array has exactly the advertised number of writable entries.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout_ms) } < 0 {
            return if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                0
            } else {
                -1
            };
        }
        if fds[0].revents & libc::POLLIN != 0 {
            // Drain one batch of notifications. More bytes keep poll readable.
            let _ = self.read.read(&mut [0u8; 256]);
        }
        if fds[1].revents & (libc::POLLHUP | libc::POLLNVAL | libc::POLLERR) != 0 {
            return -1;
        }
        if fds[1].revents & libc::POLLIN == 0 {
            return 0;
        }
        // SAFETY: the buffer is writable for the supplied length and borrowed
        // only for this call. No buffered stdin reads compete with the console.
        let n = unsafe { libc::read(0, keys.as_mut_ptr().cast(), keys.len()) };
        if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            0
        } else {
            n as i32
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.leave();
    }
}
