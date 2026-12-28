//! Windows console events share the dashboard's xterm input decoder.
use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{SYSTEMTIME, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::SystemInformation::{
    ComputerNameDnsFullyQualified, ComputerNameDnsHostname, ComputerNameNetBIOS,
    GetComputerNameExW, GetLocalTime,
};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_ADD, VK_C, VK_D, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_L, VK_LEFT, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SUBTRACT, VK_TAB, VK_UP,
};

pub fn hostname() -> Option<String> {
    for kind in [
        ComputerNameDnsFullyQualified,
        ComputerNameDnsHostname,
        ComputerNameNetBIOS,
    ] {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        // SAFETY: length counts writable UTF-16 elements, including space for NUL.
        if unsafe { GetComputerNameExW(kind, name.as_mut_ptr(), &mut length) } != 0 && length != 0 {
            return String::from_utf16(name.get(..length as usize)?).ok();
        }
    }
    None
}

pub fn clock() -> i32 {
    let mut time = SYSTEMTIME::default();
    // SAFETY: the OS writes a single SYSTEMTIME.
    unsafe { GetLocalTime(&mut time) };
    i32::from(time.wHour) * 10000 + i32::from(time.wMinute) * 100 + i32::from(time.wSecond)
}

fn window() -> Option<SMALL_RECT> {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: the handle is borrowed for this call. Redirected output simply
    // fails the query, preserving the caller's snapshot dimensions.
    let ok = unsafe { GetConsoleScreenBufferInfo(io::stdout().as_raw_handle(), &mut info) };
    (ok != 0).then_some(info.srWindow)
}

pub fn size(w: &mut i32, h: &mut i32) {
    if let Some(view) = window() {
        *w = i32::from(view.Right) - i32::from(view.Left) + 1;
        *h = i32::from(view.Bottom) - i32::from(view.Top) + 1;
    }
}

// One auto-reset event coalesces notifications. The last reader or the
// dashboard can exit first without invalidating the other side's handle.
pub struct Wake(OwnedHandle);

impl Wake {
    fn new() -> io::Result<Self> {
        // SAFETY: unnamed, non-inheritable, auto-reset event, initially clear.
        let raw = unsafe { CreateEventW(null(), 0, 0, null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the newly created event transfers to exactly one owner.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(raw) }))
    }

    pub fn notify(&self) {
        // SAFETY: self keeps the event open. A missed notification would
        // still be covered by the dashboard's next timer wake-up.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }
}

fn mode(handle: &impl AsRawHandle) -> io::Result<u32> {
    let mut flags = 0;
    // SAFETY: the handle is borrowed and flags is a writable DWORD.
    if unsafe { GetConsoleMode(handle.as_raw_handle(), &mut flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flags)
}

fn set_mode(handle: &impl AsRawHandle, flags: u32) -> io::Result<()> {
    // SAFETY: the borrowed input or output handle stays alive for the call.
    if unsafe { SetConsoleMode(handle.as_raw_handle(), flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn write_console(bytes: &[u8]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(bytes)?;
    output.flush()
}

struct Console {
    input: u32,
    output: u32,
    entered: bool,
    buttons: u32,
}

impl Console {
    fn open() -> io::Result<Self> {
        let mut console = Self {
            input: mode(&io::stdin())?,
            output: mode(&io::stdout())?,
            entered: false,
            buttons: 0,
        };
        // Keep native INPUT_RECORDs. Processing Ctrl-C as a keystroke lets
        // the normal shutdown path restore the screen and console modes.
        let raw = (console.input
            & !(ENABLE_ECHO_INPUT
                | ENABLE_LINE_INPUT
                | ENABLE_PROCESSED_INPUT
                | ENABLE_QUICK_EDIT_MODE
                | ENABLE_VIRTUAL_TERMINAL_INPUT))
            | ENABLE_EXTENDED_FLAGS
            | ENABLE_MOUSE_INPUT
            | ENABLE_WINDOW_INPUT;
        set_mode(&io::stdin(), raw)?;
        set_mode(
            &io::stdout(),
            console.output | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        )?;
        console.entered = true;
        write_console(b"\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?1006h\x1b[?1000h\x1b[2J")?;
        Ok(console)
    }

    fn read(&mut self, pending: &mut VecDeque<u8>) -> io::Result<()> {
        let mut events = [INPUT_RECORD::default(); 32];
        let mut count = 0;
        // SAFETY: the input handle is a signaled console and the output
        // array capacity is given in records. Only the dashboard reads it.
        let ok = unsafe {
            ReadConsoleInputW(
                io::stdin().as_raw_handle(),
                events.as_mut_ptr(),
                events.len() as u32,
                &mut count,
            )
        };
        if ok == 0 || count == 0 {
            return Err(io::Error::last_os_error());
        }
        let view = window();
        for record in events.iter().take(count as usize) {
            // SAFETY: EventType specifies which INPUT_RECORD union field
            // ReadConsoleInputW initialized. Resize events just wake the UI.
            match u32::from(record.EventType) {
                KEY_EVENT => key(unsafe { record.Event.KeyEvent }, pending),
                MOUSE_EVENT => {
                    if let Some(view) = view {
                        mouse(
                            unsafe { record.Event.MouseEvent },
                            view,
                            &mut self.buttons,
                            pending,
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // Also runs when setup failed partway through. Always try both
        // console restores even if the terminal has stopped accepting writes.
        if self.entered {
            let _ = write_console(b"\x1b[?1000l\x1b[?1006l\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l");
        }
        let _ = set_mode(&io::stdout(), self.output);
        let _ = set_mode(&io::stdin(), self.input);
    }
}

const CTRL: u32 = LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED;
const ALT: u32 = LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED;

fn key(event: KEY_EVENT_RECORD, bytes: &mut VecDeque<u8>) {
    if event.bKeyDown == 0 {
        return;
    }
    let modifiers = event.dwControlKeyState;
    let control = modifiers & CTRL != 0 && modifiers & ALT == 0;
    // SAFETY: this record came from the Unicode variant ReadConsoleInputW.
    let unicode = unsafe { event.uChar.UnicodeChar };
    let ascii = [unicode as u8];
    let sequence: &[u8] = match event.wVirtualKeyCode {
        VK_C if control => b"\x03",
        VK_D if control => b"\x04",
        VK_L if control => b"\x0c",
        VK_TAB if modifiers & SHIFT_PRESSED != 0 => b"\x1b[Z",
        VK_TAB => b"\t",
        VK_ESCAPE => b"\x1b",
        VK_RETURN => b"\r",
        VK_UP => b"\x1b[A",
        VK_DOWN => b"\x1b[B",
        VK_RIGHT => b"\x1b[C",
        VK_LEFT => b"\x1b[D",
        VK_HOME => b"\x1b[H",
        VK_END => b"\x1b[F",
        VK_PRIOR => b"\x1b[5~",
        VK_NEXT => b"\x1b[6~",
        VK_ADD => b"+",
        VK_SUBTRACT => b"-",
        _ if (1..=127).contains(&unicode) => &ascii,
        _ => return,
    };
    // Bound a single coalesced key event, including synthesized console input.
    for _ in 0..event.wRepeatCount.clamp(1, 64) {
        bytes.extend(sequence);
    }
}

fn mouse(event: MOUSE_EVENT_RECORD, view: SMALL_RECT, held: &mut u32, bytes: &mut VecDeque<u8>) {
    let point = event.dwMousePosition;
    let buttons = event.dwButtonState & 0xffff;
    let pressed = if event.dwEventFlags == DOUBLE_CLICK {
        buttons // Even if focus changed and the intervening release was lost.
    } else {
        buttons & !*held
    };
    *held = buttons;
    if !(view.Left..=view.Right).contains(&point.X)
        || !(view.Top..=view.Bottom).contains(&point.Y)
        || event.dwControlKeyState & (SHIFT_PRESSED | CTRL | ALT) != 0
    {
        return;
    }
    let button = match event.dwEventFlags {
        MOUSE_WHEELED => match (event.dwButtonState >> 16) as i16 {
            1.. => 64,
            ..=-1 => 65,
            0 => return,
        },
        // DOUBLE_CLICK represents the second press only. The shared UI
        // matches it with the first press and applies the usual hit tests.
        0 | DOUBLE_CLICK => match pressed {
            FROM_LEFT_1ST_BUTTON_PRESSED => 0,
            RIGHTMOST_BUTTON_PRESSED => 2,
            _ => return,
        },
        _ => return, // Dragging or horizontal scroll.
    };
    let x = i32::from(point.X) - i32::from(view.Left) + 1;
    let y = i32::from(point.Y) - i32::from(view.Top) + 1;
    bytes.extend(format!("\x1b[<{button};{x};{y}M").bytes());
}

pub struct Terminal {
    console: Option<Console>,
    wake: Arc<Wake>,
    pending: VecDeque<u8>,
}

impl Terminal {
    pub fn open(interactive: bool) -> io::Result<Self> {
        Ok(Self {
            wake: Arc::new(Wake::new()?),
            console: interactive.then(Console::open).transpose()?,
            pending: VecDeque::new(),
        })
    }

    pub fn waker(&self) -> Arc<Wake> {
        Arc::clone(&self.wake)
    }

    pub fn wait(&mut self, timeout_ms: i32, keys: &mut [u8]) -> i32 {
        if self.pending.is_empty() {
            let input = io::stdin();
            // Put keyboard/mouse first so busy peers cannot starve navigation.
            let handles = [input.as_raw_handle(), self.wake.0.as_raw_handle()];
            let active = if self.console.is_some() {
                &handles[..]
            } else {
                &handles[1..]
            };
            // SAFETY: both owners outlive the wait. Redirected sessions
            // wait only on the auto-reset event and never consume stdin.
            let status = unsafe {
                WaitForMultipleObjects(
                    active.len() as u32,
                    active.as_ptr(),
                    0,
                    timeout_ms.max(0) as u32,
                )
            };
            let wake_index = active.len() as u32 - 1;
            if status == WAIT_TIMEOUT || status == WAIT_OBJECT_0 + wake_index {
                return 0;
            }
            let Some(console) = &mut self.console else {
                return -1;
            };
            if status != WAIT_OBJECT_0 || console.read(&mut self.pending).is_err() {
                return -1;
            }
        }
        let count = self.pending.len().min(keys.len());
        for (byte, dest) in self.pending.drain(..count).zip(keys) {
            *dest = byte;
        }
        count as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_navigation_and_repeat() {
        let mut bytes = VecDeque::new();
        let mut press = KEY_EVENT_RECORD {
            bKeyDown: 1,
            wRepeatCount: 1,
            wVirtualKeyCode: VK_UP,
            ..Default::default()
        };
        key(press, &mut bytes);
        press.wVirtualKeyCode = VK_TAB;
        press.dwControlKeyState = SHIFT_PRESSED;
        key(press, &mut bytes);
        press.wVirtualKeyCode = VK_C;
        press.dwControlKeyState = RIGHT_CTRL_PRESSED;
        key(press, &mut bytes);
        press.wVirtualKeyCode = 0;
        press.dwControlKeyState = 0;
        press.uChar = KEY_EVENT_RECORD_0 {
            UnicodeChar: u16::from(b'+'),
        };
        press.wRepeatCount = 3;
        key(press, &mut bytes);
        press.bKeyDown = 0;
        key(press, &mut bytes);
        assert_eq!(bytes.make_contiguous(), b"\x1b[A\x1b[Z\x03+++");
    }

    #[test]
    fn clicks_relative_to_scrolled_view_and_wheel() {
        let view = SMALL_RECT {
            Left: 4,
            Top: 200,
            Right: 400,
            Bottom: 239,
        };
        let mut stream = VecDeque::new();
        let mut held = 0;
        let mut send = |state, flags| {
            let input = MOUSE_EVENT_RECORD {
                dwMousePosition: COORD { X: 301, Y: 200 },
                dwButtonState: state,
                dwEventFlags: flags,
                ..Default::default()
            };
            mouse(input, view, &mut held, &mut stream);
        };
        send(FROM_LEFT_1ST_BUTTON_PRESSED, 0);
        send(FROM_LEFT_1ST_BUTTON_PRESSED, MOUSE_MOVED);
        send(0, 0);
        send(FROM_LEFT_1ST_BUTTON_PRESSED, DOUBLE_CLICK);
        send(0, 0);
        send(RIGHTMOST_BUTTON_PRESSED, 0);
        send(0, 0);
        send(120 << 16, MOUSE_WHEELED);
        send((-120i32 as u32) << 16, MOUSE_WHEELED);
        assert_eq!(
            stream.make_contiguous(),
            b"\x1b[<0;298;1M\x1b[<0;298;1M\x1b[<2;298;1M\x1b[<64;298;1M\x1b[<65;298;1M"
        );
    }

    #[test]
    fn redirected_wait_drains_one_worker_notification() {
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        let mut terminal = Terminal::open(false).unwrap();
        let wake = terminal.waker();
        std::thread::spawn(move || wake.notify()).join().unwrap();
        let mut keys = [0; 8];
        assert_eq!(terminal.wait(10, &mut keys), 0);
        // SAFETY: the live Terminal owns the event, tested without blocking.
        let status = unsafe { WaitForSingleObject(terminal.wake.0.as_raw_handle(), 0) };
        assert_eq!(status, WAIT_TIMEOUT);
        terminal.waker().notify();
        // SAFETY: the second notification stays set until a waiter consumes it.
        let status = unsafe { WaitForSingleObject(terminal.wake.0.as_raw_handle(), 0) };
        assert_eq!(status, WAIT_OBJECT_0);
        terminal.pending.extend(b"abcd");
        assert_eq!(terminal.wait(0, &mut keys[..1]), 1);
        assert_eq!(&keys[..1], b"a");
        assert_eq!(terminal.wait(0, &mut keys), 3);
        assert_eq!(&keys[..3], b"bcd");
    }
}
