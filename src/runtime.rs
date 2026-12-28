//! OS bridge for Cargo builds. Only the UI thread touches the session. A
//! bounded channel per stream keeps slow SSH peers out of the paint loop.
use crate::collector::Collector;
use crate::terminal::{Terminal, Wake};
use std::cell::RefCell;
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use std::thread;
use std::time::Instant;

pub use crate::terminal::{clock as rf_clock, hostname, size as rf_size};

const BLOCK: usize = 8192;
const SLOTS: usize = 64;

thread_local! {
    static START: Instant = Instant::now();
    static STATE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

pub fn rf_now() -> u64 {
    // Zero is reserved for "no sample yet" in the scheduling code.
    START.with(|t| t.elapsed().as_millis() as u64 + 1)
}

pub fn rf_interactive() -> i32 {
    i32::from(io::stdin().is_terminal() && io::stdout().is_terminal())
}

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

struct Session {
    terminal: Terminal,
    slots: Vec<Option<Peer>>,
    consumed: bool,
}

struct Reader {
    queue: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    start: usize,
}

impl Reader {
    fn new() -> (SyncSender<Vec<u8>>, Self) {
        let (sender, queue) = mpsc::sync_channel(4);
        (
            sender,
            Self {
                queue,
                pending: Vec::new(),
                start: 0,
            },
        )
    }

    fn read(&mut self, buf: &mut [u8]) -> i32 {
        if self.start == self.pending.len() {
            match self.queue.try_recv() {
                Ok(data) => {
                    self.pending = data;
                    self.start = 0;
                }
                Err(TryRecvError::Empty) => return 0,
                Err(TryRecvError::Disconnected) => return -1,
            }
        }
        let size = (self.pending.len() - self.start).min(buf.len());
        buf[..size].copy_from_slice(&self.pending[self.start..self.start + size]);
        self.start += size;
        size as i32
    }
}

fn worker(f: impl FnOnce() + Send + 'static) -> io::Result<()> {
    // Reader threads have no recursion. Bound stack reservations on 32-bit hosts.
    thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(f)
        .map(drop)
}

fn pump(
    mut pipe: impl Read + Send + 'static,
    send: SyncSender<Vec<u8>>,
    wake: Arc<Wake>,
) -> io::Result<()> {
    worker(move || {
        let mut block = [0; BLOCK];
        loop {
            let count = match pipe.read(&mut block) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if send.send(block[..count].to_vec()).is_err() {
                break;
            }
            wake.notify();
        }
        drop(send);
        wake.notify();
    })
}

struct Peer {
    child: Option<Child>,
    requests: SyncSender<u8>,
    streams: [Reader; 2],
}

impl Peer {
    fn open(args: &[u8], wake: Arc<Wake>) -> io::Result<Self> {
        let bytes = args.strip_suffix(&[0]).ok_or(io::ErrorKind::InvalidInput)?;
        let text = std::str::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut args = text.split('\0');
        let program = args.next().ok_or(io::ErrorKind::InvalidInput)?;
        let (requests, receive) = mpsc::sync_channel::<u8>(8);
        let (out, stdout) = Reader::new();
        let (err, stderr) = Reader::new();
        let mut peer = Self {
            child: None,
            requests,
            streams: [stdout, stderr],
        };

        // This is the shared UI's self-collector request. Handle it directly
        // on a worker even on systems without Linux's /proc/self/exe.
        if program == "/proc/self/exe" {
            worker(move || {
                let mut collector = Collector::new(true);
                'requests: for op in receive {
                    match collector.response(op) {
                        Ok(data) => {
                            for block in data.chunks(BLOCK) {
                                if out.send(block.to_vec()).is_err() {
                                    break 'requests;
                                }
                                wake.notify();
                            }
                        }
                        Err(message) => {
                            let _ = err.send(message.as_bytes().to_vec());
                            break;
                        }
                    }
                }
                drop(out);
                wake.notify();
            })?;
            return Ok(peer);
        }

        if program != "ssh" && program != "sh" {
            return Err(io::ErrorKind::InvalidInput.into());
        }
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
            command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        let child = peer.child.insert(command.spawn()?);
        let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        pump(
            child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?,
            err,
            wake.clone(),
        )?;
        pump(
            child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
            out,
            wake,
        )?;
        worker(move || {
            for op in receive {
                if input.write_all(&[op, b'\n']).is_err() {
                    break;
                }
            }
        })?;
        Ok(peer)
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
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
}

pub fn rf_setup(interactive: i32) -> i32 {
    let Ok(terminal) = Terminal::open(interactive != 0) else {
        return -1;
    };
    STATE.with(|slot| {
        *slot.borrow_mut() = Some(Session {
            terminal,
            slots: (0..SLOTS).map(|_| None).collect(),
            consumed: false,
        });
    });
    0
}

pub fn shutdown() {
    STATE.with(|slot| drop(slot.borrow_mut().take()));
}

pub fn rf_start(slot: usize, args: &[u8]) -> i32 {
    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return -1;
        };
        let Some(place @ None) = s.slots.get_mut(slot) else {
            return -1;
        };
        match Peer::open(args, s.terminal.waker()) {
            Ok(peer) => {
                *place = Some(peer);
                0
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => 2,
            Err(error) if error.kind() == io::ErrorKind::Unsupported => -2,
            Err(error) => error.raw_os_error().unwrap_or(-1),
        }
    })
}

pub fn rf_stop(slot: usize) {
    STATE.with(|cell| {
        if let Some(peer) = cell
            .borrow_mut()
            .as_mut()
            .and_then(|s| s.slots.get_mut(slot))
        {
            *peer = None;
        }
    });
}

pub fn rf_request(slot: usize, op: u8) -> i32 {
    STATE.with(|cell| {
        let guard = cell.borrow();
        let Some(Some(peer)) = guard.as_ref().and_then(|s| s.slots.get(slot)) else {
            return -1;
        };
        if peer.requests.try_send(op).is_ok() {
            0
        } else {
            -1
        }
    })
}

pub fn rf_read(slot: usize, stream: i32, buf: &mut [u8]) -> i32 {
    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return -1;
        };
        let Some(Some(peer)) = s.slots.get_mut(slot) else {
            return -1;
        };
        let Some(pipe) = peer.streams.get_mut(stream as usize) else {
            return -1;
        };
        let n = pipe.read(buf);
        // Notifications can coalesce. Drain outstanding chunks before waiting.
        s.consumed |= n > 0;
        n
    })
}

pub fn rf_wait(timeout: i32, keys: &mut [u8]) -> i32 {
    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return -1;
        };
        let more = std::mem::take(&mut s.consumed);
        s.terminal.wait(if more { 0 } else { timeout }, keys)
    })
}
