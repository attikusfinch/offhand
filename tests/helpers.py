"""Shared by the tests: runs the built programs and looks at their windows. Windows only."""
from ctypes import windll, byref, create_unicode_buffer, wintypes as wt, WINFUNCTYPE
import ctypes as ct, json, os, pathlib, subprocess as sp, time

u = windll.user32
u.SetProcessDpiAwarenessContext(-4)
ROOT = pathlib.Path(__file__).resolve().parents[1]
BIN = ROOT / "target/release"
OH = str(BIN / "oh.exe")
ENV = {**os.environ, "OFFHAND_LANG": os.environ.get("OFFHAND_LANG", "en")}
RUN = 0x8000 + 15


def oh(*args, ok=True):
    p = sp.run([OH, *args], capture_output=True, encoding="utf-8", timeout=30, env=ENV)
    if not ok:
        assert p.returncode, p.stdout
        return p.stderr
    assert not p.returncode, p.stderr
    return json.loads(p.stdout)


def call(tool, ok=True, **args):
    return oh("call", tool, json.dumps(args), ok=ok)


def find(name):
    return u.FindWindowW("Offhand." + name, None)


def area(h):
    r = wt.RECT()
    assert u.GetWindowRect(h, byref(r))
    return r.left, r.top, r.right, r.bottom


def title(h):
    b = create_unicode_buffer(300)
    u.SendMessageW(h, 0xD, 300, b)
    return b.value


def wait_for(fn, t=8):
    stop = time.monotonic() + t
    while time.monotonic() < stop:
        if result := fn():
            return result
        time.sleep(0.05)
    raise RuntimeError("timeout")


def mouse():
    p = wt.POINT()
    u.GetCursorPos(byref(p))
    return p.x, p.y


def markers():
    found = []

    @WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def visit(h, _):
        b = create_unicode_buffer(96)
        u.GetClassNameW(h, b, 96)
        if b.value == "Offhand.Cursor" and u.IsWindowVisible(h):
            found.append(h)
        return True

    u.EnumWindows(visit, 0)
    return found


def tray(h):
    class Icon(ct.Structure):
        _fields_ = [("size", wt.DWORD), ("hwnd", wt.HWND), ("id", wt.UINT), ("guid", ct.c_byte * 16)]

    icon, r = Icon(ct.sizeof(Icon), h, 1), wt.RECT()
    return windll.shell32.Shell_NotifyIconGetRect(byref(icon), byref(r)) >= 0


def shot(h, name, grow=0):
    from PIL import ImageGrab

    a = area(h)
    box = (a[0] - grow, a[1] - grow, a[2] + grow, a[3] + grow)
    ImageGrab.grab(box, include_layered_windows=True, all_screens=True).save(ROOT / f"target/{name}.png")


def press(h, x, y):
    """A click on the panel itself, in its logical coordinates, without the real mouse."""
    k = u.GetDpiForWindow(h) / 96
    l = round(y * k) << 16 | round(x * k)
    u.SendMessageW(h, 0x200, 0, l)
    u.SendMessageW(h, 0x201, 1, l)
    u.SendMessageW(h, 0x202, 0, l)
