//! Window that keeps the separate session connected. It hosts the Remote Desktop control built
//! into Windows and connects to a child session on this same computer.
use crate::session;
use offhand_core::*;
use serde_json::json;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{
            Com::*,
            LibraryLoader::*,
            Ole::*,
            Threading::GetCurrentThreadId,
            Variant::{VariantChangeType, VARIANT, VAR_CHANGE_FLAGS, VT_I4},
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};
const HOST: i32 = 1;
const FAILED: u32 = WM_APP + 1;
const READY: u32 = WM_APP + 2;
const WIDTH: i32 = 1440;
const HEIGHT: i32 = 900;

#[windows::core::interface("302D8188-0052-4807-806A-362B628F9AC5")]
unsafe trait IMsRdpExtendedSettings: IUnknown {
    fn put_property(&self, name: *mut core::ffi::c_void, value: *const VARIANT) -> HRESULT;
    fn get_property(&self, name: *mut core::ffi::c_void, value: *mut VARIANT) -> HRESULT;
}
unsafe fn invoke(
    d: &IDispatch,
    name: &str,
    kind: DISPATCH_FLAGS,
    arg: Option<VARIANT>,
) -> Result<VARIANT> {
    let text = wide(name);
    let mut id = 0;
    d.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(text.as_ptr()), 1, 0, &mut id)?;
    let mut put = DISPID_PROPERTYPUT;
    let mut args = arg.into_iter().collect::<Vec<_>>();
    let mut p = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as u32,
        ..Default::default()
    };
    if kind == DISPATCH_PROPERTYPUT {
        p.rgdispidNamedArgs = &mut put;
        p.cNamedArgs = 1;
    }
    let mut out = VARIANT::default();
    d.Invoke(id, &GUID::zeroed(), 0, kind, &p, Some(&mut out), None, None)?;
    Ok(out)
}
unsafe fn put(d: &IDispatch, name: &str, v: impl Into<VARIANT>) -> Result<()> {
    invoke(d, name, DISPATCH_PROPERTYPUT, Some(v.into())).map(|_| ())
}
unsafe fn number(d: &IDispatch, name: &str) -> i32 {
    let read = || -> Result<i32> {
        let v = invoke(d, name, DISPATCH_PROPERTYGET, None)?;
        let mut n = VARIANT::default();
        VariantChangeType(&mut n, &v, VAR_CHANGE_FLAGS(0), VT_I4)?;
        i32::try_from(&n)
    };
    read().unwrap_or(-1)
}
unsafe fn connect(h: HWND) -> Result<IDispatch> {
    let atl = LoadLibraryExW(w!("atl.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
    let missing = || Error::new(E_FAIL, "atl.dll");
    let init: extern "system" fn() -> BOOL =
        std::mem::transmute(GetProcAddress(atl, s!("AtlAxWinInit")).ok_or_else(missing)?);
    let control: extern "system" fn(HWND, *mut *mut core::ffi::c_void) -> HRESULT =
        std::mem::transmute(GetProcAddress(atl, s!("AtlAxGetControl")).ok_or_else(missing)?);
    init().ok()?;
    let mut r = RECT::default();
    GetClientRect(h, &mut r)?;
    let host = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("AtlAxWin"),
        // Remote Desktop control, not safe for scripting, version 10 (Windows 8.1 and newer).
        w!("{8B918B82-7985-4C24-89DF-C33AD2BBFBCD}"),
        WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
        0,
        0,
        r.right,
        r.bottom,
        Some(h),
        Some(HMENU(HOST as usize as _)),
        Some(GetModuleHandleW(None)?.into()),
        None,
    )?;
    let mut raw = std::ptr::null_mut();
    control(host, &mut raw).ok()?;
    let rdp: IDispatch = IUnknown::from_raw(raw).cast()?;
    put(&rdp, "Server", "localhost")?;
    put(&rdp, "DesktopWidth", WIDTH)?;
    put(&rdp, "DesktopHeight", HEIGHT)?;
    put(&rdp, "ColorDepth", 32)?;
    let settings = invoke(&rdp, "AdvancedSettings9", DISPATCH_PROPERTYGET, None)?;
    let settings = IDispatch::try_from(&settings)?;
    // Nothing is shared with the session on purpose: no clipboard, drives, printers or cards.
    for name in [
        "RedirectClipboard",
        "RedirectDrives",
        "RedirectPrinters",
        "RedirectPorts",
        "RedirectSmartCards",
        "GrabFocusOnConnect",
    ] {
        let _ = put(&settings, name, false);
    }
    let _ = put(&settings, "EnableCredSspSupport", true);
    let _ = put(&settings, "SmartSizing", true);
    let extended: IMsRdpExtendedSettings = rdp.cast()?;
    let name = BSTR::from("ConnectToChildSession");
    extended
        .put_property(name.as_ptr() as _, &VARIANT::from(true))
        .ok()?;
    invoke(&rdp, "Connect", DISPATCH_METHOD, None)?;
    Ok(rdp)
}
/// The control stops drawing when hidden or minimized, so "hidden" means parked off the desktop.
unsafe fn park(h: HWND, away: bool) {
    let style = if away {
        WS_EX_TOOLWINDOW
    } else {
        WS_EX_APPWINDOW
    };
    let _ = ShowWindow(h, SW_HIDE);
    SetWindowLongPtrW(h, GWL_EXSTYLE, style.0 as isize);
    let (x, y) = if away {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 200,
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        )
    } else {
        let r = rect(h);
        (
            (GetSystemMetrics(SM_CXSCREEN) - (r.right - r.left)) / 2,
            ((GetSystemMetrics(SM_CYSCREEN) - (r.bottom - r.top)) / 2).max(0),
        )
    };
    let _ = SetWindowPos(
        h,
        None,
        x,
        y,
        0,
        0,
        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
}
unsafe extern "system" fn handler(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        VIEWER_SHOW => {
            park(h, w.0 == 0);
            if w.0 == 1 {
                let _ = SetForegroundWindow(h);
            }
        }
        WM_SIZE => {
            if let Ok(host) = GetDlgItem(Some(h), HOST) {
                let size = l.0 as u32;
                let _ = SetWindowPos(
                    host,
                    None,
                    0,
                    0,
                    (size & 0xffff) as i32,
                    (size >> 16) as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        // Keep drawing: hide instead of minimizing.
        WM_SYSCOMMAND if w.0 & 0xfff0 == SC_MINIMIZE as usize => park(h, true),
        WM_CLOSE => {
            session::end();
            let _ = DestroyWindow(h);
        }
        FAILED | READY => {
            event(json!({"t":"session","state":if msg == READY {"ready"} else {"failed"}}));
            if msg == READY {
                park(h, true)
            }
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}
pub fn start() -> std::result::Result<(), String> {
    unsafe { run().map_err(|e| e.message().to_string()) }
}
unsafe fn run() -> Result<()> {
    if FindWindowW(VIEWER, None).is_ok() {
        return Ok(());
    }
    let inst: HINSTANCE = GetModuleHandleW(None)?.into();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(handler),
        hInstance: inst,
        lpszClassName: VIEWER,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(Error::from_thread());
    }
    let s = GetDpiForSystem() as f32 / 96.;
    let name = wide(tr(
        "Offhand · рабочий стол агента",
        "Offhand · agent desktop",
    ));
    let h = CreateWindowExW(
        WS_EX_APPWINDOW,
        VIEWER,
        PCWSTR(name.as_ptr()),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        0,
        0,
        (1120. * s) as i32,
        (740. * s) as i32,
        None,
        None,
        Some(inst),
        None,
    )?;
    park(h, false);
    let rdp = match connect(h) {
        Ok(rdp) => rdp,
        Err(e) => {
            event(json!({"t":"session","state":"failed"}));
            return Err(e);
        }
    };
    let (id, address) = (GetCurrentThreadId(), h.0 as usize);
    std::thread::spawn(move || {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let state = if session::bring_up().is_ok() {
            READY
        } else {
            FAILED
        };
        let _ = PostMessageW(Some(hwnd(address)), state, WPARAM(0), LPARAM(0));
        let _ = id;
    });
    SetTimer(Some(h), 1, 1000, None);
    let mut connected = false;
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.message == WM_TIMER && m.hwnd == h {
            // 0 disconnected, 1 connected, 2 connecting
            let state = number(&rdp, "Connected");
            if state == 1 {
                connected = true
            } else if state == 0 && (connected || panel().is_none()) {
                break;
            }
            if panel().is_none() {
                // The panel is the switch. Without it the session must not keep running.
                session::end();
                break;
            }
        }
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    event(json!({"t":"session","state":"closed"}));
    let _ = invoke(&rdp, "Disconnect", DISPATCH_METHOD, None);
    Ok(())
}
