//! Shared by the panel and the agent module: window access list and local messages.
use serde_json::Value;
use std::{cell::RefCell, sync::OnceLock};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Globalization::GetUserDefaultUILanguage,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    },
};
pub const PANEL: PCWSTR = w!("Offhand.Panel.1");
/// The panel lists allowed windows in properties of its own window. No property, no access.
const SLOTS: [PCWSTR; 8] = [
    w!("OH.0"),
    w!("OH.1"),
    w!("OH.2"),
    w!("OH.3"),
    w!("OH.4"),
    w!("OH.5"),
    w!("OH.6"),
    w!("OH.7"),
];
pub const MAX_WINDOWS: usize = SLOTS.len();
const PAUSED: PCWSTR = w!("OH.Paused");
const SESSION: PCWSTR = w!("OH.Session");
/// Key of the separate Windows session where a window handle is otherwise expected.
pub const SESSION_KEY: usize = 1;
pub const EVENT: usize = 0x4f4801;
pub const ASK: usize = 0x4f4802;
pub const REPLY: usize = 0x4f4803;
pub const MAX_PACKET: u32 = 512 * 1024;

/// Window that shows the separate session, and the message that shows (1) or hides (0) it.
pub const VIEWER: PCWSTR = w!("Offhand.Viewer");
pub const VIEWER_SHOW: u32 = WM_APP + 40;

/// Interface text in the language of Windows. OFFHAND_LANG=ru or en overrides it.
pub fn tr<'a>(ru: &'a str, en: &'a str) -> &'a str {
    static RU: OnceLock<bool> = OnceLock::new();
    let ru_ui = *RU.get_or_init(|| match std::env::var("OFFHAND_LANG").as_deref() {
        Ok("ru") => true,
        Ok(_) => false,
        Err(_) => unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x19 },
    });
    if ru_ui {
        ru
    } else {
        en
    }
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn hwnd(id: usize) -> HWND {
    HWND(id as _)
}
pub fn pid(h: HWND) -> u32 {
    unsafe {
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        p
    }
}
pub fn title(h: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 300];
        let n = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
pub fn class(h: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 96];
        let n = GetClassNameW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
pub fn rect(h: HWND) -> RECT {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        r
    }
}
/// The window itself, its own dialogs and its open menus.
pub fn belongs(w: HWND, target: HWND) -> bool {
    unsafe {
        if w == target {
            return true;
        }
        let thread = |h| GetWindowThreadProcessId(h, None);
        if class(w) == "#32768" {
            return thread(w) == thread(target);
        }
        let mut owner = w;
        for _ in 0..8 {
            match GetWindow(owner, GW_OWNER) {
                Ok(h) if h == target => return true,
                Ok(h) if !h.0.is_null() => owner = h,
                _ => return false,
            }
        }
        false
    }
}
pub fn token(h: HWND) -> String {
    format!("{}-{}", pid(h), h.0 as usize)
}
pub fn panel() -> Option<HWND> {
    unsafe { FindWindowW(PANEL, None).ok() }
}
unsafe fn flag(name: PCWSTR) -> bool {
    panel().is_some_and(|p| !GetPropW(p, name).0.is_null())
}
pub fn paused() -> bool {
    unsafe { flag(PAUSED) }
}
pub fn session_allowed() -> bool {
    unsafe { flag(SESSION) }
}
pub fn targets() -> Vec<HWND> {
    unsafe {
        let Some(p) = panel() else { return Vec::new() };
        SLOTS
            .iter()
            .map(|&s| HWND(GetPropW(p, s).0))
            .filter(|h| !h.0.is_null() && IsWindow(Some(*h)).as_bool())
            .collect()
    }
}
pub fn allowed(h: HWND) -> bool {
    targets().contains(&h)
}
/// Publish the access list. Returns false when Windows refused to store it.
pub fn grant(p: HWND, windows: &[HWND], session: bool, pause: bool) -> bool {
    unsafe {
        let put = |name, value: usize| {
            if value == 0 {
                let _ = RemovePropW(p, name);
                true
            } else {
                SetPropW(p, name, Some(HANDLE(value as _))).is_ok()
            }
        };
        let mut ok = true;
        for (i, &name) in SLOTS.iter().enumerate() {
            let h = windows.get(i).map_or(0, |h| h.0 as usize);
            ok &= put(name, if pause { 0 } else { h });
        }
        ok & put(PAUSED, pause as usize) & put(SESSION, (session && !pause) as usize)
    }
}
/// Sends one local message and returns the reply, or 0 when nobody answered in time.
///
/// # Safety
/// `to` must be a window that expects this kind of message.
pub unsafe fn packet(to: HWND, from: HWND, kind: usize, data: &str, wait: u32) -> usize {
    let p = COPYDATASTRUCT {
        dwData: kind,
        cbData: data.len() as u32,
        lpData: data.as_ptr() as _,
    };
    let mut reply = 0;
    let sent = SendMessageTimeoutW(
        to,
        WM_COPYDATA,
        WPARAM(from.0 as usize),
        LPARAM(&p as *const _ as isize),
        SMTO_ABORTIFHUNG,
        wait,
        Some(&mut reply),
    );
    if sent.0 == 0 {
        0
    } else {
        reply
    }
}
/// # Safety
/// `l` must come from a WM_COPYDATA message that is being handled right now.
pub unsafe fn unpack(l: LPARAM) -> Option<(usize, Value)> {
    let p = (l.0 as *const COPYDATASTRUCT).as_ref()?;
    if p.lpData.is_null() || !(1..=MAX_PACKET).contains(&p.cbData) {
        return None;
    }
    let bytes = std::slice::from_raw_parts(p.lpData as *const u8, p.cbData as usize);
    Some((p.dwData, serde_json::from_slice(bytes).ok()?))
}
/// Tell the panel about an action. `None` means refused. A number above 1 is a history entry.
pub fn event(data: Value) -> Option<usize> {
    let n = unsafe { packet(panel()?, HWND::default(), EVENT, &data.to_string(), 750) };
    (n > 0).then_some(n)
}
thread_local! {static ANSWER: RefCell<Option<Value>> = const { RefCell::new(None) };}
unsafe extern "system" fn listen(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        if let Some((REPLY, v)) = unpack(l) {
            ANSWER.with(|a| *a.borrow_mut() = Some(v));
            return LRESULT(1);
        }
    }
    DefWindowProcW(h, msg, w, l)
}
/// Ask the panel a question. It answers with a message while this call is waiting.
pub fn ask(question: Value) -> Option<Value> {
    unsafe {
        let p = panel()?;
        let inst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let name = w!("Offhand.Reply");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(listen),
            hInstance: inst,
            lpszClassName: name,
            ..Default::default()
        });
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            name,
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(inst),
            None,
        )
        .ok()?;
        ANSWER.with(|a| a.borrow_mut().take());
        packet(p, h, ASK, &question.to_string(), 1500);
        let _ = DestroyWindow(h);
        ANSWER.with(|a| a.borrow_mut().take())
    }
}
