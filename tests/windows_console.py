"""Drive ManyTop inside a new, isolated Windows console, including mouse input."""
from ctypes import (Structure, Union, POINTER, WinDLL, WinError, byref, create_unicode_buffer,
                    get_last_error, sizeof, c_void_p)
from ctypes.wintypes import BOOL, DWORD, HANDLE, LPCWSTR, SHORT, WCHAR, WORD
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import time
import traceback


class Coord(Structure):
    _fields_ = [("x", SHORT), ("y", SHORT)]


class Rect(Structure):
    _fields_ = [(name, SHORT) for name in ("left", "top", "right", "bottom")]


class Screen(Structure):
    _fields_ = [("size", Coord), ("cursor", Coord), ("attrs", WORD),
                ("view", Rect), ("maximum", Coord)]


class Mouse(Structure):
    _fields_ = [("pos", Coord), ("buttons", DWORD), ("modifiers", DWORD), ("flags", DWORD)]


class Key(Structure):
    _fields_ = [("down", BOOL), ("repeat", WORD), ("vk", WORD), ("scan", WORD),
                ("char", WCHAR), ("modifiers", DWORD)]


class Data(Union):
    _fields_ = [("mouse", Mouse), ("key", Key)]


class Record(Structure):
    _fields_ = [("kind", WORD), ("data", Data)]


kernel = WinDLL("kernel32", use_last_error=True)
kernel.CreateFileW.argtypes = [LPCWSTR, DWORD, DWORD, c_void_p, DWORD, DWORD, HANDLE]
kernel.CreateFileW.restype = HANDLE
kernel.CloseHandle.argtypes = [HANDLE]
kernel.GetConsoleMode.argtypes = [HANDLE, POINTER(DWORD)]
kernel.GetConsoleScreenBufferInfo.argtypes = [HANDLE, POINTER(Screen)]
kernel.ReadConsoleOutputCharacterW.argtypes = [HANDLE, POINTER(WCHAR), DWORD, Coord, POINTER(DWORD)]
kernel.WriteConsoleInputW.argtypes = [HANDLE, POINTER(Record), DWORD, POINTER(DWORD)]


def success(ok):
    if not ok:
        raise WinError(get_last_error())


def handle(name):
    value = kernel.CreateFileW(name, 0xC0000000, 3, None, 3, 0, None)
    success(value != HANDLE(-1).value)
    return value


def mode(name):
    h = handle(name)
    try:
        value = DWORD()
        success(kernel.GetConsoleMode(h, byref(value)))
        return value.value
    finally:
        kernel.CloseHandle(h)


def screen():
    # Reopen the active buffer after ManyTop switches to the alternate screen.
    out = handle("CONOUT$")
    try:
        info = Screen()
        success(kernel.GetConsoleScreenBufferInfo(out, byref(info)))
        w = info.size.x
        n = w * (info.view.bottom - info.view.top + 1)
        if not (0 < n <= 2_000_000):
            raise AssertionError("unexpected console dimensions")
        contents = create_unicode_buffer(n)
        count = DWORD()
        success(kernel.ReadConsoleOutputCharacterW(out, contents, n, Coord(0, info.view.top), byref(count)))
        return "\n".join(contents[start:start+w] for start in range(0, count.value, w)), info.view.top
    finally:
        kernel.CloseHandle(out)


def send(*events):
    inp = handle("CONIN$")
    try:
        count = DWORD()
        success(kernel.WriteConsoleInputW(inp, (Record * len(events))(*events), len(events), byref(count)))
        if count.value != len(events):
            raise AssertionError("partial console input")
    finally:
        kernel.CloseHandle(inp)


def key(char):
    vk = ord(char.upper())
    send(Record(1, Data(key=Key(1, 1, vk, 0, char, 0))),
         Record(1, Data(key=Key(0, 1, vk, 0, char, 0))))


def click(label, button=1, twice=False):
    text, top = screen()
    for y, line in enumerate(text.splitlines(), top):
        if label in line:
            point = Coord(line.index(label) + 1, y)
            down = Record(2, Data(mouse=Mouse(point, button, 0, 0)))
            up = Record(2, Data(mouse=Mouse(point, 0, 0, 0)))
            double = Record(2, Data(mouse=Mouse(point, button, 0, 2)))
            send(*([down, up, double, up] if twice else [down, up]))
            return
    raise AssertionError(f"missing click target {label!r}")


def wait_for(child, needle):
    until = time.monotonic() + 8
    while time.monotonic() < until:
        text, _ = screen()
        if needle in text:
            return
        if child.poll() is not None:
            break
        time.sleep(0.05)
    raise AssertionError(f"missing {needle!r}, status {child.poll()}, screen {text[:400]!r}")


def drive(exe):
    assert sizeof(Record) == 20
    saved = mode("CONIN$"), mode("CONOUT$")
    labels = Path(sys.argv[2]).with_name("fan names.conf")
    labels.write_text("[delta-04]\nCPU = Cooler 4\n", encoding="utf-8-sig")
    env = dict(os.environ, MANYTOP_FAN_LABELS=str(labels))
    child = subprocess.Popen([exe, "--demo", "--no-color", "--ascii"], env=env)
    try:
        wait_for(child, "birch-02")
        click("[+]")
        wait_for(child, " 2s ")
        click("[-]")
        wait_for(child, " 1s ")
        click("birch-02")
        wait_for(child, "> 02 birch-02")
        click("delta-04", twice=True)
        wait_for(child, "PROCESSES")
        wait_for(child, "Cooler 4")
        click("PROCESSES", button=2)
        wait_for(child, "birch-02")
        key("\r")
        wait_for(child, "PROCESSES")
        key("q")
        assert child.wait(timeout=5) == 0
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
    assert saved == (mode("CONIN$"), mode("CONOUT$")), "console modes were not restored"


def exercise_console(exe):
    # The helper and all input records are private to this new console. Never
    # read, type into or modify the caller's console.
    with tempfile.TemporaryDirectory() as work:
        result = Path(work) / "result.txt"
        info = subprocess.STARTUPINFO()
        info.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        info.wShowWindow = subprocess.SW_HIDE
        status = subprocess.run([sys.executable, "-B", __file__, exe, str(result)],
                                startupinfo=info, creationflags=subprocess.CREATE_NEW_CONSOLE,
                                timeout=90)
        if status.returncode != 0:
            raise AssertionError(result.read_text(encoding="utf-8") if result.exists()
                                 else "could not start isolated Windows console")
        print("Windows console clicks, keys and mode restoration passed", flush=True)


if __name__ == "__main__":
    try:
        drive(sys.argv[1])
    except Exception:
        Path(sys.argv[2]).write_text(traceback.format_exc(), encoding="utf-8")
        sys.exit(1)
