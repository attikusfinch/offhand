//! Mouse and keys. In the user's session these are messages addressed to one window, so the real
//! pointer never moves. In the separate session the agent has a pointer of its own and uses it.
use crate::vision::family;
use offhand_core::*;
use std::{thread::sleep, time::Duration};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    Click,
    Double,
    Menu,
}
fn inside(r: &RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}
/// Deepest child of the target under a screen point, whatever covers it on the screen.
pub unsafe fn child_at(h: HWND, p: POINT) -> Result<HWND> {
    let mut w = family(h)
        .into_iter()
        .find(|&w| inside(&rect(w), p))
        .ok_or_else(|| Error::new(E_INVALIDARG, "the point is outside the window"))?;
    loop {
        let mut local = p;
        let _ = ScreenToClient(w, &mut local);
        let c = RealChildWindowFromPoint(w, local);
        if c.0.is_null() || c == w || !IsWindowVisible(c).as_bool() {
            return Ok(w);
        }
        w = c;
    }
}
/// Runs in the window's own scaling mode, so that coordinates mean the same to both sides.
unsafe fn local<T>(w: HWND, p: POINT, client: bool, f: impl FnOnce(LPARAM) -> T) -> T {
    let r = rect(w);
    let mine = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(w));
    let own = rect(w);
    let conv = |v: i32, a: i32, b: i32, c: i32, d: i32| {
        c + ((v - a) as f64 * (d - c) as f64 / (b - a).max(1) as f64).round() as i32
    };
    let mut q = POINT {
        x: conv(p.x, r.left, r.right, own.left, own.right),
        y: conv(p.y, r.top, r.bottom, own.top, own.bottom),
    };
    if client {
        let _ = ScreenToClient(w, &mut q);
    }
    let out = f(LPARAM(
        ((q.y as u32 & 0xffff) << 16 | q.x as u32 & 0xffff) as i32 as isize,
    ));
    SetThreadDpiAwarenessContext(mine);
    out
}
unsafe fn post(w: HWND, msg: u32, keys: usize, l: LPARAM) -> Result<()> {
    PostMessageW(Some(w), msg, WPARAM(keys), l)
}
fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data as u32,
                ..Default::default()
            },
        },
    }
}
unsafe fn send(list: &[INPUT]) -> Result<()> {
    if SendInput(list, size_of::<INPUT>() as i32) as usize == list.len() {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}
/// An open classic menu follows the real mouse and ignores posted clicks.
/// So the item is selected in the menu itself and confirmed with Enter.
unsafe fn pick(menu: HWND, p: POINT) -> Result<()> {
    const MN_GETHMENU: u32 = 0x1e1;
    const MN_SELECTITEM: u32 = 0x1e5;
    const MN_BUTTONDOWN: u32 = 0x1ed;
    const MN_BUTTONUP: u32 = 0x1ef;
    let ask = |msg, i| crate::engine::ask_window(menu, msg, i, 0);
    let handle = ask(MN_GETHMENU, 0)?;
    let list = HMENU(handle as _);
    let i = MenuItemFromPoint(None, list, p);
    if i < 0 {
        return Err(Error::new(E_INVALIDARG, "there is no menu item here"));
    }
    if GetMenuState(list, i as u32, MF_BYPOSITION) & (MF_GRAYED | MF_DISABLED).0 != 0 {
        return Err(Error::new(E_INVALIDARG, "this menu item is unavailable"));
    }
    let opens_more = !GetSubMenu(list, i).is_invalid();
    // A menu that opened while the user held a mouse button waits for its release and
    // ignores keys. Then the button is pressed and released on the item itself.
    for keys in [true, false, true, false] {
        ask(MN_SELECTITEM, i as usize)?;
        if keys {
            post(menu, WM_KEYDOWN, VK_RETURN.0 as usize, LPARAM(1))?;
        } else {
            post(menu, MN_BUTTONDOWN, i as usize, LPARAM(0))?;
            post(menu, MN_BUTTONUP, i as usize, LPARAM(0))?;
        }
        if opens_more {
            return Ok(());
        }
        for _ in 0..15 {
            sleep(Duration::from_millis(10));
            // Windows keeps the closed menu window for the next menu.
            let open = IsWindowVisible(menu).as_bool() && ask(MN_GETHMENU, 0).ok() == Some(handle);
            if !open {
                return Ok(());
            }
        }
    }
    Err(Error::new(E_FAIL, "the menu did not react"))
}
pub unsafe fn press(h: HWND, real: bool, p: POINT, kind: Press) -> Result<()> {
    if real {
        SetCursorPos(p.x, p.y)?;
        sleep(Duration::from_millis(40));
        let (down, up) = if kind == Press::Menu {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        } else {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        };
        let one = [mouse(down, 0), mouse(up, 0)];
        send(&one)?;
        return if kind == Press::Double {
            send(&one)
        } else {
            Ok(())
        };
    }
    let w = child_at(h, p)?;
    if kind == Press::Click && class(w) == "#32768" {
        return pick(w, p);
    }
    local(w, p, true, |l| {
        post(w, WM_MOUSEMOVE, 0, l)?;
        if kind == Press::Menu {
            post(w, WM_RBUTTONDOWN, 2, l)?;
            return post(w, WM_RBUTTONUP, 0, l);
        }
        post(w, WM_LBUTTONDOWN, 1, l)?;
        post(w, WM_LBUTTONUP, 0, l)?;
        if kind == Press::Double {
            post(w, WM_LBUTTONDBLCLK, 1, l)?;
            post(w, WM_LBUTTONUP, 0, l)?;
        }
        Ok(())
    })
}
pub unsafe fn drag(h: HWND, real: bool, a: POINT, b: POINT) -> Result<()> {
    const STEPS: i32 = 16;
    let path = |i: i32| POINT {
        x: a.x + (b.x - a.x) * i / STEPS,
        y: a.y + (b.y - a.y) * i / STEPS,
    };
    if real {
        SetCursorPos(a.x, a.y)?;
        send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0)])?;
        sleep(Duration::from_millis(80));
        for i in 1..=STEPS {
            let p = path(i);
            SetCursorPos(p.x, p.y)?;
            // Drop targets listen to input events, not to the position alone.
            send(&[mouse(MOUSEEVENTF_MOVE, 0)])?;
            sleep(Duration::from_millis(14));
        }
        sleep(Duration::from_millis(80));
        return send(&[mouse(MOUSEEVENTF_LEFTUP, 0)]);
    }
    // Windows gives a dragged pointer to the control where the drag began. So do we.
    let w = child_at(h, a)?;
    local(w, a, true, |l| {
        post(w, WM_MOUSEMOVE, 0, l)?;
        post(w, WM_LBUTTONDOWN, 1, l)
    })?;
    for i in 1..=STEPS {
        sleep(Duration::from_millis(14));
        let moved = local(w, path(i), true, |l| post(w, WM_MOUSEMOVE, 1, l));
        if moved.is_err() {
            break;
        }
    }
    local(w, b, true, |l| post(w, WM_LBUTTONUP, 0, l))
}
pub unsafe fn wheel(h: HWND, real: bool, p: POINT, up: bool) -> Result<()> {
    let delta = if up { 360 } else { -360 };
    if real {
        SetCursorPos(p.x, p.y)?;
        return send(&[mouse(MOUSEEVENTF_WHEEL, delta)]);
    }
    let w = child_at(h, p)?;
    local(w, p, false, |l| {
        post(
            w,
            WM_MOUSEWHEEL,
            ((delta as i16 as u16 as u32) << 16) as usize,
            l,
        )
    })
}
/// The control that has the text cursor in the target's own thread.
unsafe fn focused(h: HWND) -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let _ = GetGUIThreadInfo(GetWindowThreadProcessId(h, None), &mut info);
    let menu = info.hwndMenuOwner;
    if !menu.0.is_null() {
        return menu;
    }
    let f = info.hwndFocus;
    if !f.0.is_null() && family(h).contains(&GetAncestor(f, GA_ROOT)) {
        f
    } else {
        h
    }
}
fn key(code: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
pub unsafe fn type_text(h: HWND, real: bool, at: Option<POINT>, text: &str) -> Result<()> {
    if let Some(p) = at {
        press(h, real, p, Press::Click)?;
        sleep(Duration::from_millis(80));
    }
    if real {
        for c in text.replace("\r\n", "\n").encode_utf16() {
            let pair = if c == 10 {
                [
                    key(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)),
                    key(VK_RETURN, 0, KEYEVENTF_KEYUP),
                ]
            } else {
                [
                    key(VIRTUAL_KEY(0), c, KEYEVENTF_UNICODE),
                    key(VIRTUAL_KEY(0), c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                ]
            };
            send(&pair)?;
        }
        return Ok(());
    }
    let mut w = focused(h);
    if let (true, Some(p)) = (w == h, at) {
        w = child_at(h, p)?;
    }
    let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
    if class(w).eq_ignore_ascii_case("edit") && style & ES_PASSWORD as u32 != 0 {
        return Err(Error::from(E_ACCESSDENIED));
    }
    for c in text.replace("\r\n", "\n").encode_utf16() {
        let c = if c == 10 { 13 } else { c };
        post(w, WM_CHAR, c as usize, LPARAM(1))?;
    }
    Ok(())
}
fn code(name: &str) -> Option<VIRTUAL_KEY> {
    Some(match name {
        "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "backspace" => VK_BACK,
        "delete" => VK_DELETE,
        "space" => VK_SPACE,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "ctrl" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" => VK_LWIN,
        _ => {
            if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                return (1..=12).contains(&n).then_some(VIRTUAL_KEY(0x6f + n));
            }
            let c = name.chars().next()?.to_ascii_uppercase();
            return (name.len() == 1 && c.is_ascii_alphanumeric()).then_some(VIRTUAL_KEY(c as u16));
        }
    })
}
pub unsafe fn hotkey(h: HWND, real: bool, combo: &str) -> Result<()> {
    let bad = || Error::new(E_INVALIDARG, "unknown key");
    let keys = combo
        .to_ascii_lowercase()
        .split('+')
        .map(|k| code(k.trim()))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    let extended = |k: VIRTUAL_KEY| {
        // Arrows, navigation keys and Delete, as opposed to the numeric pad.
        (0x21..=0x28).contains(&k.0) || k == VK_DELETE || k == VK_LWIN
    };
    if real {
        let press = |k: VIRTUAL_KEY, up| {
            let mut f = KEYBD_EVENT_FLAGS(0);
            if extended(k) {
                f |= KEYEVENTF_EXTENDEDKEY
            }
            if up {
                f |= KEYEVENTF_KEYUP
            }
            key(k, MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) as u16, f)
        };
        let mut list = keys.iter().map(|&k| press(k, false)).collect::<Vec<_>>();
        list.extend(keys.iter().rev().map(|&k| press(k, true)));
        return send(&list);
    }
    let [k] = keys[..] else {
        return Err(Error::new(
            E_NOTIMPL,
            "key combinations work only in the separate session",
        ));
    };
    if [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN].contains(&k) {
        return Err(bad());
    }
    let w = focused(h);
    let l = 1
        | (MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) << 16)
        | if extended(k) { 1 << 24 } else { 0 };
    post(w, WM_KEYDOWN, k.0 as usize, LPARAM(l as isize))?;
    post(
        w,
        WM_KEYUP,
        k.0 as usize,
        LPARAM((l | 0xc000_0000) as i32 as isize),
    )
}
